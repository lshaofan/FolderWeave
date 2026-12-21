//! G08 知识库整库排他导出、层级目录与附件复制、相对链接重写及完整性校验（Q76、Q139、Q140）。

use crate::knowledge::blocks::{
    blocks_to_markdown, validate_page, validate_page_hierarchy, Block, KnowledgePage,
};
use crate::output_guard::Visibility;
use crate::project::ProjectError;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};

pub const KNOWLEDGE_EXPORT_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KnowledgeExportFormat {
    MarkdownBundle,
    Html,
    Pdf,
    Docx,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportAttachment {
    pub id: String,
    pub filename: String,
    pub bytes: Vec<u8>,
    #[serde(default = "default_public_visibility")]
    pub visibility: Visibility,
    #[serde(default = "default_true")]
    pub authorized: bool,
}

fn default_public_visibility() -> Visibility {
    Visibility::Public
}

fn default_true() -> bool {
    true
}

impl ExportAttachment {
    pub fn public(id: impl Into<String>, filename: impl Into<String>, bytes: Vec<u8>) -> Self {
        Self {
            id: id.into(),
            filename: filename.into(),
            bytes,
            visibility: Visibility::Public,
            authorized: true,
        }
    }
}

/// 严格对齐 `tests/library-knowledge-v1.json#knowledgeExport`。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeExportResult {
    pub version: u32,
    pub format: KnowledgeExportFormat,
    pub page_count: usize,
    pub attachment_count: usize,
    pub relative_links_rewritten: bool,
    pub lossy_conversions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeBundleVerification {
    pub valid: bool,
    pub missing_pages: Vec<String>,
    pub missing_attachments: Vec<String>,
    pub broken_links: Vec<String>,
}

/// 预览整库导出到指定格式时的有损转换清单（不写磁盘）。
pub fn preview_export_lossy_conversions(
    pages: &[KnowledgePage],
    format: KnowledgeExportFormat,
) -> Vec<String> {
    let mut lossy = Vec::new();
    for page in pages {
        if !page.authorized || page.visibility == Visibility::Private {
            continue;
        }
        let exported = blocks_to_markdown(&page.blocks);
        for item in exported.lossy_conversions {
            if !lossy.contains(&item) {
                lossy.push(item);
            }
        }
    }
    match format {
        KnowledgeExportFormat::Pdf => {
            let note = "PDF 导出为静态分页文档，交互式双链与折叠状态不可编辑".to_owned();
            if !lossy.contains(&note) {
                lossy.push(note);
            }
        }
        KnowledgeExportFormat::Docx => {
            let note = "DOCX 导出将双链转为普通文本或书签引用".to_owned();
            if !lossy.contains(&note) {
                lossy.push(note);
            }
        }
        KnowledgeExportFormat::MarkdownBundle | KnowledgeExportFormat::Html => {}
    }
    lossy
}

/// 排他导出整库目录结构：
/// - 严格排他创建 `dest_dir`（若目标目录已存在则返回 `Err(ProjectError::AlreadyExists)`，绝不覆盖）；
/// - 自动排除 `Visibility::Private` 及未授权页面/附件（不泄漏私密正文与标题路径）；
/// - 按多级父子层级输出 Markdown 文件与 `attachments/` 副本；
/// - 自动将内部 `[[双链]]` 与附件路径重写为相对路径链接；
/// - 写完后校验所有页面文件、附件与相对链接在目标目录内完整可读。
pub fn export_knowledge_bundle_exclusive(
    pages: &[KnowledgePage],
    attachments: &[ExportAttachment],
    dest_dir: &Path,
) -> Result<KnowledgeExportResult, ProjectError> {
    let parent = dest_dir.parent().ok_or(ProjectError::InvalidProject)?;
    let parent_meta = fs::symlink_metadata(parent)?;
    if parent_meta.file_type().is_symlink() || !parent_meta.is_dir() {
        return Err(ProjectError::InvalidProject);
    }

    // 过滤未授权与私密页面/附件；收集私密页面标题集合以便阻止泄漏链接。
    let mut excluded_private_titles: HashSet<String> = HashSet::new();
    let mut included_pages: Vec<KnowledgePage> = Vec::new();
    for page in pages {
        validate_page(page)?;
        if !page.authorized || page.visibility == Visibility::Private {
            excluded_private_titles.insert(page.title.trim().to_lowercase());
            excluded_private_titles.insert(page.id.to_lowercase());
            continue;
        }
        included_pages.push(page.clone());
    }

    // 若可见子页面的父页面被过滤为私密，将其提升为导出根级，避免悬空祖先或泄漏私密父目录名。
    let included_ids: HashSet<String> = included_pages.iter().map(|p| p.id.clone()).collect();
    for page in &mut included_pages {
        if let Some(pid) = &page.parent_id {
            if !included_ids.contains(pid) {
                page.parent_id = None;
            }
        }
    }
    validate_page_hierarchy(&included_pages)?;

    let included_attachments: Vec<&ExportAttachment> = attachments
        .iter()
        .filter(|att| att.authorized && att.visibility != Visibility::Private)
        .collect();

    // 排他创建目标目录：已存在则直接报错，绝不静默覆盖。
    fs::create_dir(dest_dir).map_err(|err| {
        if err.kind() == std::io::ErrorKind::AlreadyExists {
            ProjectError::AlreadyExists
        } else {
            err.into()
        }
    })?;

    let result = write_bundle_contents(
        &included_pages,
        &included_attachments,
        &excluded_private_titles,
        dest_dir,
    );
    if result.is_err() {
        let _ = fs::remove_dir_all(dest_dir);
    }
    result
}

fn write_bundle_contents(
    pages: &[KnowledgePage],
    attachments: &[&ExportAttachment],
    excluded_private_titles: &HashSet<String>,
    dest_dir: &Path,
) -> Result<KnowledgeExportResult, ProjectError> {
    // 1. 规划每个页面的层级相对路径（例如 root.md、root/child.md）
    let page_paths = compute_page_relative_paths(pages);

    // 标题/ID -> 导出相对路径映射，用于重写内部 [[双链]]
    let mut target_to_rel_path: HashMap<String, PathBuf> = HashMap::new();
    for page in pages {
        if let Some(rel) = page_paths.get(&page.id) {
            target_to_rel_path.insert(page.id.to_lowercase(), rel.clone());
            target_to_rel_path
                .entry(page.title.trim().to_lowercase())
                .or_insert_with(|| rel.clone());
        }
    }

    // 2. 排他写入 attachments/ 目录及附件副本
    let mut attachment_lookup: HashMap<String, PathBuf> = HashMap::new();
    let mut expected_attachment_rel_paths: Vec<PathBuf> = Vec::new();
    if !attachments.is_empty() {
        let attach_dir = dest_dir.join("attachments");
        fs::create_dir(&attach_dir)?;
        let mut used_names: HashSet<String> = HashSet::new();
        for att in attachments {
            let safe_name = unique_sanitized_filename(&att.filename, &mut used_names);
            let rel_att_path = PathBuf::from("attachments").join(&safe_name);
            write_exclusive_file(&dest_dir.join(&rel_att_path), &att.bytes)?;
            attachment_lookup.insert(att.id.to_lowercase(), rel_att_path.clone());
            attachment_lookup.insert(att.filename.to_lowercase(), rel_att_path.clone());
            attachment_lookup.insert(
                format!("attachments/{}", att.filename).to_lowercase(),
                rel_att_path.clone(),
            );
            attachment_lookup.insert(
                posix_string(&rel_att_path).to_lowercase(),
                rel_att_path.clone(),
            );
            expected_attachment_rel_paths.push(rel_att_path);
        }
    }

    // 3. 序列化页面 Markdown、重写相对双链与附件路径、汇总有损降级
    let mut lossy_conversions = Vec::new();
    let mut expected_page_rel_paths: Vec<PathBuf> = Vec::new();
    let mut any_relative_links_rewritten = false;
    let mut had_internal_links = false;

    for page in pages {
        let rel_page_path = page_paths.get(&page.id).ok_or(ProjectError::StorageError)?;
        let current_dir = rel_page_path.parent().unwrap_or_else(|| Path::new(""));

        let rewritten_blocks =
            rewrite_attachment_paths_in_blocks(&page.blocks, current_dir, &attachment_lookup);
        let md_export = blocks_to_markdown(&rewritten_blocks);
        for lossy in md_export.lossy_conversions {
            if !lossy_conversions.contains(&lossy) {
                lossy_conversions.push(lossy);
            }
        }

        let (rewritten_md, page_had_links, page_rewrote_links) = rewrite_wiki_links_to_relative(
            &md_export.markdown,
            current_dir,
            &target_to_rel_path,
            excluded_private_titles,
        );
        if page_had_links {
            had_internal_links = true;
        }
        if page_rewrote_links {
            any_relative_links_rewritten = true;
        }

        let full_page_path = dest_dir.join(rel_page_path);
        if let Some(parent_dir) = full_page_path.parent() {
            fs::create_dir_all(parent_dir)?;
        }
        write_exclusive_file(&full_page_path, rewritten_md.as_bytes())?;
        expected_page_rel_paths.push(rel_page_path.clone());
    }

    // 4. 核验导出目录、页面、附件与全部相对链接完整
    let verification = verify_exported_bundle(
        dest_dir,
        &expected_page_rel_paths,
        &expected_attachment_rel_paths,
    )?;
    if !verification.valid {
        return Err(ProjectError::StorageError);
    }

    Ok(KnowledgeExportResult {
        version: KNOWLEDGE_EXPORT_VERSION,
        format: KnowledgeExportFormat::MarkdownBundle,
        page_count: pages.len(),
        attachment_count: expected_attachment_rel_paths.len(),
        relative_links_rewritten: any_relative_links_rewritten || !had_internal_links,
        lossy_conversions,
    })
}

/// 核验已导出的整库目录：逐一确认所有页面文件、附件文件与 Markdown 相对链接目标均存在。
pub fn verify_exported_bundle(
    dest_dir: &Path,
    expected_pages: &[PathBuf],
    expected_attachments: &[PathBuf],
) -> Result<KnowledgeBundleVerification, ProjectError> {
    let mut missing_pages = Vec::new();
    let mut missing_attachments = Vec::new();
    let mut broken_links = Vec::new();

    for rel in expected_pages {
        let full = dest_dir.join(rel);
        if !full.is_file() {
            missing_pages.push(posix_string(rel));
            continue;
        }
        let content = fs::read_to_string(&full)?;
        let base_dir = full.parent().unwrap_or(dest_dir);
        for link_target in extract_markdown_link_targets(&content) {
            if link_target.starts_with("http://")
                || link_target.starts_with("https://")
                || link_target.starts_with('#')
            {
                continue;
            }
            let target_without_anchor = link_target.split('#').next().unwrap_or("");
            if target_without_anchor.is_empty() {
                continue;
            }
            let resolved = normalize_path(&base_dir.join(target_without_anchor));
            if !resolved.starts_with(normalize_path(dest_dir)) || !resolved.is_file() {
                broken_links.push(format!("{} -> {link_target}", posix_string(rel)));
            }
        }
    }

    for rel in expected_attachments {
        if !dest_dir.join(rel).is_file() {
            missing_attachments.push(posix_string(rel));
        }
    }

    let valid =
        missing_pages.is_empty() && missing_attachments.is_empty() && broken_links.is_empty();
    Ok(KnowledgeBundleVerification {
        valid,
        missing_pages,
        missing_attachments,
        broken_links,
    })
}

/// 将单页离线导出为独立可读的 HTML（自动对正文做 HTML 转义，无外部网络资源引用）。
pub fn export_page_html(page: &KnowledgePage) -> Result<String, ProjectError> {
    validate_page(page)?;
    if !page.authorized || page.visibility == Visibility::Private {
        return Err(ProjectError::ReadOnly);
    }
    let md = blocks_to_markdown(&page.blocks).markdown;
    let title = escape_html(&page.title);
    let body = escape_html(&md);
    Ok(format!(
        "<!DOCTYPE html>\n<html lang=\"zh-CN\">\n<head><meta charset=\"utf-8\"><title>{title}</title></head>\n<body><article><h1>{title}</h1><pre>{body}</pre></article></body>\n</html>\n"
    ))
}

fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn compute_page_relative_paths(pages: &[KnowledgePage]) -> HashMap<String, PathBuf> {
    let by_id: HashMap<&str, &KnowledgePage> = pages.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut used_paths: HashSet<String> = HashSet::new();
    let mut slug_by_id: HashMap<&str, String> = HashMap::new();
    let mut result: HashMap<String, PathBuf> = HashMap::new();

    for page in pages {
        let slug = sanitize_segment(&page.title, &page.id);
        slug_by_id.insert(page.id.as_str(), slug);
    }

    for page in pages {
        let mut ancestors: Vec<&str> = Vec::new();
        let mut cursor = page.parent_id.as_deref();
        while let Some(pid) = cursor {
            ancestors.push(pid);
            cursor = by_id.get(pid).and_then(|p| p.parent_id.as_deref());
        }
        ancestors.reverse();

        let mut dir_path = PathBuf::new();
        for anc_id in ancestors {
            let seg = slug_by_id.get(anc_id).map(String::as_str).unwrap_or("page");
            dir_path.push(seg);
        }

        let base_slug = slug_by_id
            .get(page.id.as_str())
            .map(String::as_str)
            .unwrap_or("page");
        let mut candidate = dir_path.join(format!("{base_slug}.md"));
        let mut suffix = 2usize;
        while !used_paths.insert(posix_string(&candidate).to_lowercase()) {
            candidate = dir_path.join(format!("{base_slug}-{suffix}.md"));
            suffix += 1;
        }
        result.insert(page.id.clone(), candidate);
    }
    result
}

fn sanitize_segment(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(['.', ' ']);
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        fallback
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            .collect::<String>()
            .chars()
            .take(64)
            .collect()
    } else {
        trimmed.chars().take(80).collect()
    }
}

fn unique_sanitized_filename(raw: &str, used: &mut HashSet<String>) -> String {
    let path = Path::new(raw);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| sanitize_segment(s, "attachment"))
        .unwrap_or_else(|| "attachment".to_owned());
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            e.chars()
                .filter(char::is_ascii_alphanumeric)
                .collect::<String>()
        })
        .filter(|e| !e.is_empty());

    let make = |n: Option<usize>| match (n, &ext) {
        (None, Some(ext)) => format!("{stem}.{ext}"),
        (None, None) => stem.clone(),
        (Some(k), Some(ext)) => format!("{stem}-{k}.{ext}"),
        (Some(k), None) => format!("{stem}-{k}"),
    };

    let mut candidate = make(None);
    let mut idx = 2usize;
    while !used.insert(candidate.to_lowercase()) {
        candidate = make(Some(idx));
        idx += 1;
    }
    candidate
}

fn rewrite_attachment_paths_in_blocks(
    blocks: &[Block],
    current_dir: &Path,
    attachment_lookup: &HashMap<String, PathBuf>,
) -> Vec<Block> {
    blocks
        .iter()
        .map(|block| {
            let mut cloned = block.clone();
            if let Some(orig_path) = &block.attachment_path {
                let key = orig_path.trim().to_lowercase();
                let by_name = Path::new(orig_path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(str::to_lowercase);
                let matched_rel = attachment_lookup
                    .get(&key)
                    .or_else(|| by_name.as_deref().and_then(|n| attachment_lookup.get(n)));
                if let Some(target_rel) = matched_rel {
                    cloned.attachment_path =
                        Some(compute_relative_posix_link(current_dir, target_rel));
                }
            }
            cloned.children =
                rewrite_attachment_paths_in_blocks(&block.children, current_dir, attachment_lookup);
            cloned
        })
        .collect()
}

fn rewrite_wiki_links_to_relative(
    markdown: &str,
    current_dir: &Path,
    target_to_rel_path: &HashMap<String, PathBuf>,
    excluded_private_titles: &HashSet<String>,
) -> (String, bool, bool) {
    let mut out = String::with_capacity(markdown.len());
    let bytes = markdown.as_bytes();
    let mut i = 0usize;
    let mut had_links = false;
    let mut rewrote_any = false;

    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'[' && bytes[i + 1] == b'[' {
            let start = i + 2;
            if let Some(rel_end) = markdown[start..].find("]]") {
                let raw = &markdown[start..start + rel_end];
                if !raw.contains("[[") && !raw.contains('\n') {
                    had_links = true;
                    let mut parts = raw.splitn(2, '|');
                    let target = parts.next().unwrap_or("").trim();
                    let label = parts
                        .next()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(target);
                    let target_key = target.to_lowercase();

                    if excluded_private_titles.contains(&target_key) {
                        // 私密目标已排除：剥离链接防止暴露目标路径，仅保留无链接占位说明
                        out.push_str("[已省略受限引用]");
                        rewrote_any = true;
                    } else if let Some(target_rel) = target_to_rel_path.get(&target_key) {
                        let rel_link = compute_relative_posix_link(current_dir, target_rel);
                        out.push('[');
                        out.push_str(label);
                        out.push_str("](");
                        out.push_str(&rel_link);
                        out.push(')');
                        rewrote_any = true;
                    } else {
                        out.push_str(&markdown[i..start + rel_end + 2]);
                    }
                    i = start + rel_end + 2;
                    continue;
                }
            }
        }
        let ch = markdown[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    (out, had_links, rewrote_any)
}

fn compute_relative_posix_link(from_dir: &Path, to_file: &Path) -> String {
    let from_parts: Vec<&str> = from_dir
        .components()
        .filter_map(|c| match c {
            Component::Normal(p) => p.to_str(),
            _ => None,
        })
        .collect();
    let to_parts: Vec<&str> = to_file
        .components()
        .filter_map(|c| match c {
            Component::Normal(p) => p.to_str(),
            _ => None,
        })
        .collect();

    let mut common = 0usize;
    while common < from_parts.len()
        && common < to_parts.len()
        && from_parts[common] == to_parts[common]
    {
        common += 1;
    }

    let mut rel_parts: Vec<String> = Vec::new();
    for _ in common..from_parts.len() {
        rel_parts.push("..".to_owned());
    }
    for part in &to_parts[common..] {
        rel_parts.push((*part).to_owned());
    }
    if rel_parts.is_empty() {
        ".".to_owned()
    } else if !rel_parts[0].starts_with('.') {
        format!("./{}", rel_parts.join("/"))
    } else {
        rel_parts.join("/")
    }
}

fn extract_markdown_link_targets(markdown: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let bytes = markdown.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b']' && i + 1 < bytes.len() && bytes[i + 1] == b'(' {
            let start = i + 2;
            if let Some(end_rel) = markdown[start..].find(')') {
                let target = markdown[start..start + end_rel].trim();
                if !target.is_empty() && !target.contains('\n') {
                    targets.push(target.to_owned());
                }
                i = start + end_rel + 1;
                continue;
            }
        }
        i += 1;
    }
    targets
}

fn write_exclusive_file(path: &Path, bytes: &[u8]) -> Result<(), ProjectError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|err| {
            if err.kind() == std::io::ErrorKind::AlreadyExists {
                ProjectError::AlreadyExists
            } else {
                err.into()
            }
        })?;
    if let Err(err) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(err.into());
    }
    Ok(())
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

fn posix_string(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(p) => p.to_str(),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::knowledge::blocks::{KnowledgeScope, LOSSY_TOGGLE_DEGRADED};

    #[test]
    fn exports_hierarchical_bundle_exclusively_rewrites_links_and_excludes_private() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("knowledge-bundle");

        let root_page = KnowledgePage::new(
            "p-root",
            KnowledgeScope::Space,
            "民用建筑设计统一标准",
            vec![
                Block::heading("b1", 1, "总则"),
                Block::toggle(
                    "b2",
                    "展开修订说明",
                    vec![Block::paragraph("b2-1", "参见 [[设计规范核对笔记]]")],
                ),
            ],
        );

        let mut child_page = KnowledgePage::new(
            "p-child",
            KnowledgeScope::Project,
            "设计规范核对笔记",
            vec![
                Block::paragraph("c1", "依据 [[民用建筑设计统一标准]]，并排除 [[机密造价表]]"),
                Block::attachment(
                    "c2",
                    "疏散示意图.png",
                    "attachments/evac.png",
                    Some("image/png".into()),
                ),
            ],
        );
        child_page.parent_id = Some("p-root".to_owned());

        let mut private_page = KnowledgePage::new(
            "p-private",
            KnowledgeScope::Project,
            "机密造价表",
            vec![Block::paragraph("s1", "核心机密报价 999 万")],
        );
        private_page.visibility = Visibility::Private;

        let attachments = vec![
            ExportAttachment::public("att-1", "evac.png", b"PNGDATA".to_vec()),
            ExportAttachment {
                id: "att-secret".into(),
                filename: "secret.pdf".into(),
                bytes: b"SECRET".to_vec(),
                visibility: Visibility::Private,
                authorized: true,
            },
        ];

        let result = export_knowledge_bundle_exclusive(
            &[root_page, child_page, private_page],
            &attachments,
            &dest,
        )
        .unwrap();

        assert_eq!(result.version, KNOWLEDGE_EXPORT_VERSION);
        assert_eq!(result.format, KnowledgeExportFormat::MarkdownBundle);
        assert_eq!(result.page_count, 2);
        assert_eq!(result.attachment_count, 1);
        assert!(result.relative_links_rewritten);
        assert_eq!(result.lossy_conversions, vec![LOSSY_TOGGLE_DEGRADED]);

        // 校验目录层级、附件与相对链接改写
        let root_md = fs::read_to_string(dest.join("民用建筑设计统一标准.md")).unwrap();
        assert!(root_md.contains("[设计规范核对笔记](./民用建筑设计统一标准/设计规范核对笔记.md)"));

        let child_md =
            fs::read_to_string(dest.join("民用建筑设计统一标准/设计规范核对笔记.md")).unwrap();
        assert!(child_md.contains("[民用建筑设计统一标准](../民用建筑设计统一标准.md)"));
        assert!(child_md.contains("[疏散示意图.png](../attachments/evac.png)"));
        // 私密页面与私密附件绝不落盘，也不暴露私密标题
        assert!(!child_md.contains("机密造价表"));
        assert!(!dest.join("机密造价表.md").exists());
        assert!(dest.join("attachments/evac.png").is_file());
        assert!(!dest.join("attachments/secret.pdf").exists());

        // 再次向同一目录导出必须排他失败，绝不覆盖
        assert_eq!(
            export_knowledge_bundle_exclusive(&[], &[], &dest).unwrap_err(),
            ProjectError::AlreadyExists
        );
    }

    #[test]
    fn previews_lossy_conversions_and_blocks_private_html_export() {
        let pub_page = KnowledgePage::new(
            "p-pub",
            KnowledgeScope::Space,
            "公开笔记",
            vec![Block::toggle(
                "t1",
                "细节",
                vec![Block::paragraph("t2", "内容")],
            )],
        );
        let mut priv_page = KnowledgePage::new(
            "p-priv",
            KnowledgeScope::Project,
            "私密笔记",
            vec![Block::paragraph("s1", "机密")],
        );
        priv_page.visibility = Visibility::Private;

        let pdf_lossy = preview_export_lossy_conversions(
            &[pub_page.clone(), priv_page.clone()],
            KnowledgeExportFormat::Pdf,
        );
        assert!(pdf_lossy.iter().any(|m| m == LOSSY_TOGGLE_DEGRADED));
        assert!(pdf_lossy.iter().any(|m| m.contains("PDF")));

        let html = export_page_html(&pub_page).unwrap();
        assert!(html.contains("公开笔记"));
        assert_eq!(
            export_page_html(&priv_page).unwrap_err(),
            ProjectError::ReadOnly
        );
    }
}
