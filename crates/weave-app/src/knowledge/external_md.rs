//! G07 外部 Markdown 目录：默认只读、第三方配置目录严格保护、显式编辑与外部修改冲突检测（Q77）。

use crate::project::ProjectError;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;

pub const EXTERNAL_MARKDOWN_VERSION: u32 = 1;

/// 任何情况下都禁止读取、修改或删除的第三方工具配置目录（不区分大小写）。
pub const ALWAYS_PROTECTED_CONFIG_DIRS: &[&str] = &[".git", ".obsidian", ".vscode", ".logseq"];

/// 严格对齐 `tests/library-knowledge-v1.json#externalMarkdown`。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalMarkdownConfig {
    pub version: u32,
    pub read_only_by_default: bool,
    pub edit_enabled: bool,
    pub protected_config_dirs: Vec<String>,
    pub conflict_detected: bool,
}

impl Default for ExternalMarkdownConfig {
    fn default() -> Self {
        Self {
            version: EXTERNAL_MARKDOWN_VERSION,
            read_only_by_default: true,
            edit_enabled: false,
            protected_config_dirs: vec![".git".to_owned(), ".obsidian".to_owned()],
            conflict_detected: false,
        }
    }
}

impl ExternalMarkdownConfig {
    pub fn enable_editing(&mut self) {
        self.edit_enabled = true;
    }

    pub fn disable_editing(&mut self) {
        self.edit_enabled = false;
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalMarkdownDoc {
    pub relative_path: String,
    pub content: String,
    pub baseline_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalWriteConflict {
    pub relative_path: String,
    pub baseline_sha256: String,
    pub disk_sha256: String,
    pub disk_content: String,
    pub local_content: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "status")]
pub enum ExternalWriteOutcome {
    Written {
        relative_path: String,
        new_sha256: String,
    },
    Conflict(ExternalWriteConflict),
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// 检查相对路径是否命中受保护的第三方配置目录（`.git` / `.obsidian` / `.vscode` / `.logseq` 及配置追加项）。
pub fn is_protected_config_path(rel_path: &Path, config: &ExternalMarkdownConfig) -> bool {
    for component in rel_path.components() {
        if let Component::Normal(segment) = component {
            let Some(name) = segment.to_str() else {
                return true;
            };
            if ALWAYS_PROTECTED_CONFIG_DIRS
                .iter()
                .any(|dir| name.eq_ignore_ascii_case(dir))
            {
                return true;
            }
            if config
                .protected_config_dirs
                .iter()
                .any(|dir| name.eq_ignore_ascii_case(dir))
            {
                return true;
            }
        }
    }
    false
}

/// 校验外部目录内的相对路径：拒绝绝对路径、`..` 穿越、符号链接逃逸与受保护配置目录。
pub fn validate_external_rel_path(
    root: &Path,
    rel_path: &Path,
    config: &ExternalMarkdownConfig,
) -> Result<PathBuf, ProjectError> {
    if config.version > EXTERNAL_MARKDOWN_VERSION {
        return Err(ProjectError::NewerFormat);
    }
    let root_meta = fs::symlink_metadata(root)?;
    if root_meta.file_type().is_symlink() || !root_meta.is_dir() {
        return Err(ProjectError::InvalidProject);
    }

    if rel_path.as_os_str().is_empty() || rel_path.is_absolute() {
        return Err(ProjectError::InvalidName);
    }

    let mut clean_rel = PathBuf::new();
    for component in rel_path.components() {
        match component {
            Component::Normal(part) => {
                let Some(text) = part.to_str() else {
                    return Err(ProjectError::InvalidName);
                };
                if text.is_empty() || text.chars().any(char::is_control) {
                    return Err(ProjectError::InvalidName);
                }
                clean_rel.push(part);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(ProjectError::InvalidName);
            }
        }
    }

    if clean_rel.as_os_str().is_empty() {
        return Err(ProjectError::InvalidName);
    }
    if is_protected_config_path(&clean_rel, config) {
        return Err(ProjectError::ReadOnly);
    }

    // 逐级检查路径前缀，拒绝任何符号链接避免跳出授权根目录或绕过受保护目录检查。
    let mut cursor = root.to_path_buf();
    for component in clean_rel.components() {
        cursor.push(component);
        match fs::symlink_metadata(&cursor) {
            Ok(meta) if meta.file_type().is_symlink() => return Err(ProjectError::ReadOnly),
            Ok(_) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => break,
            Err(err) => return Err(err.into()),
        }
    }

    Ok(clean_rel)
}

/// 列出外部目录中的全部可访问 Markdown 文件，自动跳过受保护配置目录与符号链接。
pub fn list_external_markdown_files(
    root: &Path,
    config: &ExternalMarkdownConfig,
) -> Result<Vec<String>, ProjectError> {
    let root_meta = fs::symlink_metadata(root)?;
    if root_meta.file_type().is_symlink() || !root_meta.is_dir() {
        return Err(ProjectError::InvalidProject);
    }
    let mut results = Vec::new();
    walk_markdown_dir(root, Path::new(""), config, &mut results)?;
    results.sort();
    Ok(results)
}

fn walk_markdown_dir(
    root: &Path,
    rel_dir: &Path,
    config: &ExternalMarkdownConfig,
    out: &mut Vec<String>,
) -> Result<(), ProjectError> {
    let full_dir = if rel_dir.as_os_str().is_empty() {
        root.to_path_buf()
    } else {
        root.join(rel_dir)
    };
    for entry in fs::read_dir(&full_dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let next_rel = rel_dir.join(&name);
        if is_protected_config_path(&next_rel, config) {
            continue;
        }
        let meta = fs::symlink_metadata(entry.path())?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            walk_markdown_dir(root, &next_rel, config, out)?;
        } else if meta.is_file()
            && next_rel
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
        {
            out.push(posix_rel_string(&next_rel));
        }
    }
    Ok(())
}

/// 读取外部 Markdown 文件并记录内容基线 SHA-256；受保护配置目录一律拒绝读取。
pub fn read_external_markdown(
    root: &Path,
    rel_path: &Path,
    config: &ExternalMarkdownConfig,
) -> Result<ExternalMarkdownDoc, ProjectError> {
    let clean_rel = validate_external_rel_path(root, rel_path, config)?;
    let full = root.join(&clean_rel);
    let meta = fs::symlink_metadata(&full)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(ProjectError::InvalidProject);
    }
    let bytes = fs::read(&full)?;
    let baseline_sha256 = sha256_hex(&bytes);
    let content = String::from_utf8(bytes).map_err(|_| ProjectError::InvalidProject)?;
    Ok(ExternalMarkdownDoc {
        relative_path: posix_rel_string(&clean_rel),
        content,
        baseline_sha256,
    })
}

/// 写回外部 Markdown 文件：
/// 1. 默认只读（`edit_enabled == false`）时直接返回 `Err(ProjectError::ReadOnly)`；
/// 2. 拒绝写入 `.git` / `.obsidian` / `.vscode` / `.logseq` 及受保护配置目录；
/// 3. 写回前比对磁盘当前内容 SHA-256 与读取基线 SHA-256：若外部已修改则拒绝覆盖，
///    置 `config.conflict_detected = true` 并返回双方内容。
pub fn write_external_markdown(
    root: &Path,
    doc: &ExternalMarkdownDoc,
    new_content: &str,
    config: &mut ExternalMarkdownConfig,
) -> Result<ExternalWriteOutcome, ProjectError> {
    if !config.edit_enabled {
        return Err(ProjectError::ReadOnly);
    }
    let clean_rel = validate_external_rel_path(root, Path::new(&doc.relative_path), config)?;
    let full = root.join(&clean_rel);

    let disk_bytes = fs::read(&full)?;
    let disk_sha256 = sha256_hex(&disk_bytes);
    if disk_sha256 != doc.baseline_sha256 {
        config.conflict_detected = true;
        let disk_content = String::from_utf8_lossy(&disk_bytes).into_owned();
        return Ok(ExternalWriteOutcome::Conflict(ExternalWriteConflict {
            relative_path: posix_rel_string(&clean_rel),
            baseline_sha256: doc.baseline_sha256.clone(),
            disk_sha256,
            disk_content,
            local_content: new_content.to_owned(),
        }));
    }

    let parent_dir = full.parent().ok_or(ProjectError::InvalidProject)?;
    let file_name = full
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(ProjectError::InvalidName)?;
    let tmp_path = parent_dir.join(format!(".fw-tmp-{}-{file_name}", Uuid::new_v4()));
    let new_bytes = new_content.as_bytes();

    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp_path)?;
    if let Err(err) = file.write_all(new_bytes).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&tmp_path);
        return Err(err.into());
    }
    drop(file);
    fs::rename(&tmp_path, &full)?;

    config.conflict_detected = false;
    Ok(ExternalWriteOutcome::Written {
        relative_path: posix_rel_string(&clean_rel),
        new_sha256: sha256_hex(new_bytes),
    })
}

/// 删除外部 Markdown 文件：默认只读时拒绝，受保护配置目录一律拒绝。
pub fn delete_external_markdown(
    root: &Path,
    rel_path: &Path,
    config: &ExternalMarkdownConfig,
) -> Result<(), ProjectError> {
    if !config.edit_enabled {
        return Err(ProjectError::ReadOnly);
    }
    let clean_rel = validate_external_rel_path(root, rel_path, config)?;
    let full = root.join(&clean_rel);
    let meta = fs::symlink_metadata(&full)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(ProjectError::InvalidProject);
    }
    fs::remove_file(full)?;
    Ok(())
}

fn posix_rel_string(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_read_only_by_default_and_protects_third_party_config_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("note.md"), "# 原始笔记\n").unwrap();
        for protected in [".git", ".obsidian", ".vscode", ".logseq"] {
            let pdir = root.join(protected);
            fs::create_dir_all(&pdir).unwrap();
            fs::write(pdir.join("config.md"), "secret").unwrap();
        }

        let mut config = ExternalMarkdownConfig::default();
        assert!(config.read_only_by_default);
        assert!(!config.edit_enabled);

        // 1. 列出文件自动跳过所有第三方配置目录
        let listed = list_external_markdown_files(root, &config).unwrap();
        assert_eq!(listed, vec!["note.md"]);

        // 2. 读取常规笔记成功，读取受保护目录一律 ReadOnly
        let doc = read_external_markdown(root, Path::new("note.md"), &config).unwrap();
        for protected in [".git", ".obsidian", ".vscode", ".logseq"] {
            assert_eq!(
                read_external_markdown(root, &Path::new(protected).join("config.md"), &config)
                    .unwrap_err(),
                ProjectError::ReadOnly
            );
        }

        // 3. 默认只读状态下禁止写入与删除，原件纹丝不动
        assert_eq!(
            write_external_markdown(root, &doc, "# 尝试覆盖\n", &mut config).unwrap_err(),
            ProjectError::ReadOnly
        );
        assert_eq!(
            delete_external_markdown(root, Path::new("note.md"), &config).unwrap_err(),
            ProjectError::ReadOnly
        );
        assert_eq!(
            fs::read_to_string(root.join("note.md")).unwrap(),
            "# 原始笔记\n"
        );

        // 4. 即便显式启用编辑，仍绝对禁止读写或删除第三方配置目录
        config.enable_editing();
        for protected in [".git", ".obsidian", ".vscode", ".logseq"] {
            let fake_doc = ExternalMarkdownDoc {
                relative_path: format!("{protected}/config.md"),
                content: "secret".into(),
                baseline_sha256: sha256_hex(b"secret"),
            };
            assert_eq!(
                write_external_markdown(root, &fake_doc, "hacked", &mut config).unwrap_err(),
                ProjectError::ReadOnly
            );
            assert_eq!(
                delete_external_markdown(root, &Path::new(protected).join("config.md"), &config)
                    .unwrap_err(),
                ProjectError::ReadOnly
            );
            assert_eq!(
                fs::read_to_string(root.join(protected).join("config.md")).unwrap(),
                "secret"
            );
        }
    }

    #[test]
    fn detects_external_modification_conflict_and_preserves_both_versions() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("spec.md"), "基线正文\n").unwrap();

        let mut config = ExternalMarkdownConfig::default();
        let doc = read_external_markdown(root, Path::new("spec.md"), &config).unwrap();
        config.enable_editing();

        // 模拟外部软件在读取后修改了磁盘文件
        fs::write(root.join("spec.md"), "外部 Obsidian 修改后的正文\n").unwrap();

        let outcome =
            write_external_markdown(root, &doc, "织档本地修改后的正文\n", &mut config).unwrap();
        assert!(config.conflict_detected);
        match outcome {
            ExternalWriteOutcome::Conflict(conflict) => {
                assert_eq!(conflict.disk_content, "外部 Obsidian 修改后的正文\n");
                assert_eq!(conflict.local_content, "织档本地修改后的正文\n");
                assert_ne!(conflict.disk_sha256, conflict.baseline_sha256);
            }
            ExternalWriteOutcome::Written { .. } => panic!("外部已修改时绝不允许覆盖"),
        }
        // 磁盘上外部修改内容完整保留，零覆盖
        assert_eq!(
            fs::read_to_string(root.join("spec.md")).unwrap(),
            "外部 Obsidian 修改后的正文\n"
        );

        // 重新读取最新基线后再次写入可正常成功并清除冲突标志
        let fresh_doc = read_external_markdown(root, Path::new("spec.md"), &config).unwrap();
        let written =
            write_external_markdown(root, &fresh_doc, "人工合并后的正文\n", &mut config).unwrap();
        assert!(!config.conflict_detected);
        assert!(matches!(written, ExternalWriteOutcome::Written { .. }));
        assert_eq!(
            fs::read_to_string(root.join("spec.md")).unwrap(),
            "人工合并后的正文\n"
        );
    }

    #[test]
    fn rejects_path_traversal_and_case_variant_protected_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let config = ExternalMarkdownConfig::default();

        assert_eq!(
            validate_external_rel_path(root, Path::new("../outside.md"), &config).unwrap_err(),
            ProjectError::InvalidName
        );
        assert_eq!(
            validate_external_rel_path(root, Path::new("/etc/passwd"), &config).unwrap_err(),
            ProjectError::InvalidName
        );
        assert_eq!(
            validate_external_rel_path(root, Path::new(".GIT/HEAD"), &config).unwrap_err(),
            ProjectError::ReadOnly
        );
        assert_eq!(
            validate_external_rel_path(root, Path::new("sub/.Obsidian/app.json"), &config)
                .unwrap_err(),
            ProjectError::ReadOnly
        );
    }
}
