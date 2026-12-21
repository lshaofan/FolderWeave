//! H05 整目录搬迁与完整包、H14 增量项目包生成、H06 增量项目包导入（Q15、Q138）。
//!
//! 硬红线：
//! - 锁定状态（`project_locked == true`）或打包期间源文件内容/大小变化立即中止打包；
//! - 增量打包必须存在 `common_baseline_id`，删除仅记录删除清单绝不碰源文件；
//! - 交付差异包（`PackageOrigin::DeliveryDiff`）严禁替代项目增量包导入；
//! - 导入前强制核验空间预算并生成恢复副本，空间不足或留底失败零写入停写；
//! - 冲突策略恒为 `keep_both_never_overwrite`（保留本地原件 + 保存 `<stem>.incoming-<short_pkg_id><ext>`），绝不按时间戳覆盖；
//! - 同包（`package_id`）重复导入幂等返回 `ImportOutcome::AlreadyApplied`，零写入零重复。

use crate::archive::{build_zip_bytes, extract_selected_entries, list_zip_entries, ArchiveLimits};
use crate::exchange::{sha256_hex, validate_relative_path};
use crate::output_guard::Visibility;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub const FORMAT_PROJECT_PACKAGE: &str = "folderweave.project";
pub const PACKAGE_SCHEMA_VERSION: u32 = 1;
pub const CONFLICT_POLICY_KEEP_BOTH: &str = "keep_both_never_overwrite";

/// 交换包类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PackageKind {
    Full,
    Incremental,
}

/// 交换包来源标签：严格区分项目完整包、项目增量包与交付差异包。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackageOrigin {
    ProjectFull,
    ProjectIncremental,
    DeliveryDiff,
}

/// 离线交换与增量导入错误码。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExchangeError {
    ProjectLocked,
    SourceChanged { path: String },
    MissingCommonBaseline,
    InvalidBaseline,
    DeliveryDiffRejected,
    ProjectIdMismatch,
    BaselineMismatch,
    PathTraversal { path: String },
    ChecksumMismatch { path: String },
    InsufficientSpace { required: u64, available: u64 },
    RecoveryBackupFailed { message: String },
    InvalidPackage { reason: String },
    AlreadyExists { path: String },
    StorageError { message: String },
}

/// 完整项目包中的单文件条目。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageFileEntry {
    pub relative_path: String,
    pub sha256: String,
    pub size: u64,
    pub visibility: Visibility,
}

/// 打包时的源文件预期快照。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackSourceItem {
    pub relative_path: String,
    pub visibility: Visibility,
    pub expected_sha256: String,
    pub expected_size: u64,
}

/// H05 完整 `.fwproject` 清单。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FullPackageManifest {
    pub format: String,
    pub schema_version: u32,
    pub package_kind: PackageKind,
    pub origin: PackageOrigin,
    pub package_id: String,
    pub project_id: String,
    pub baseline_id: String,
    pub source_root_label: String,
    pub files: Vec<PackageFileEntry>,
    pub omitted_private_dependencies: Vec<String>,
}

/// H05 完整项目包（清单 + 内容负载）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FullPackageBundle {
    pub manifest: FullPackageManifest,
    pub payloads: BTreeMap<String, Vec<u8>>,
}

/// H05 新环境整目录搬迁/导入结果。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelocationResult {
    pub mapped_root: PathBuf,
    pub original_project_id: String,
    pub effective_project_id: String,
    pub duplicate_project_id_detected: bool,
    pub cloned_as_new_project: bool,
    pub restored_files: Vec<String>,
    pub omitted_private_dependencies: Vec<String>,
}

/// H14 基线文件记录。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaselineFileRecord {
    pub relative_path: String,
    pub sha256: String,
    pub size: u64,
}

/// H14 增量新增/修改条目。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncrementalFileChange {
    pub relative_path: String,
    pub sha256: String,
    pub size: u64,
    pub visibility: Visibility,
}

/// H14 增量删除记录（只写清单，不改源端原件）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeletedFileRecord {
    pub relative_path: String,
    pub previous_sha256: String,
}

/// H14 增量项目包清单。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncrementalPackageManifest {
    pub format: String,
    pub schema_version: u32,
    pub package_kind: PackageKind,
    pub origin: PackageOrigin,
    pub package_id: String,
    pub project_id: String,
    pub common_baseline_id: String,
    pub new_baseline_id: String,
    pub added: Vec<IncrementalFileChange>,
    pub modified: Vec<IncrementalFileChange>,
    pub deleted: Vec<DeletedFileRecord>,
}

/// H14 增量项目包（清单 + 新增/修改文件字节）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncrementalPackageBundle {
    pub manifest: IncrementalPackageManifest,
    pub payloads: BTreeMap<String, Vec<u8>>,
}

/// H06 目标端项目当前状态。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetProjectState {
    pub project_id: String,
    pub root_dir: PathBuf,
    pub current_baseline_id: String,
    pub baseline_hashes: BTreeMap<String, String>,
    pub applied_package_ids: Vec<String>,
}

/// H06 增量导入冲突类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictKind {
    ModifyVsLocalModify,
    ModifyVsLocalDelete,
    DeleteVsLocalModify,
    AddVsLocalExisting,
}

/// H06 单条冲突保留记录（恒为 `keep_both_never_overwrite`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictRecord {
    pub relative_path: String,
    pub kind: ConflictKind,
    pub policy: String,
    pub local_preserved_path: Option<String>,
    pub incoming_preserved_path: Option<String>,
    pub local_sha256: Option<String>,
    pub incoming_sha256: Option<String>,
}

/// H06 增量导入预演结果。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    pub package_id: String,
    pub already_applied: bool,
    pub to_add: Vec<String>,
    pub to_modify: Vec<String>,
    pub to_delete: Vec<String>,
    pub conflicts: Vec<ConflictRecord>,
    pub required_recovery_bytes: u64,
    pub conflict_policy: String,
}

/// H06 增量导入执行结果。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum ImportOutcome {
    AlreadyApplied {
        package_id: String,
    },
    Applied {
        package_id: String,
        new_baseline_id: String,
        recovery_backup_dir: PathBuf,
        added: Vec<String>,
        modified: Vec<String>,
        deleted: Vec<String>,
        conflicts: Vec<ConflictRecord>,
    },
}

fn ensure_safe_rel_path(path: &str) -> Result<Vec<String>, ExchangeError> {
    let segs = validate_relative_path(path).map_err(|_| ExchangeError::PathTraversal {
        path: path.to_owned(),
    })?;
    Ok(segs.into_iter().map(ToOwned::to_owned).collect())
}

fn resolve_safe_path_no_symlink(
    root: &Path,
    relative_path: &str,
) -> Result<PathBuf, ExchangeError> {
    let segments = ensure_safe_rel_path(relative_path)?;
    let root_meta = fs::symlink_metadata(root).map_err(|e| ExchangeError::StorageError {
        message: e.to_string(),
    })?;
    if root_meta.file_type().is_symlink() || !root_meta.is_dir() {
        return Err(ExchangeError::PathTraversal {
            path: root.display().to_string(),
        });
    }

    let mut current = root.to_path_buf();
    for seg in &segments {
        current.push(seg);
        if let Ok(meta) = fs::symlink_metadata(&current) {
            if meta.file_type().is_symlink() {
                return Err(ExchangeError::PathTraversal {
                    path: relative_path.to_owned(),
                });
            }
        }
    }
    Ok(current)
}

fn read_source_checked(
    source_root: &Path,
    relative_path: &str,
    expected_sha256: &str,
    expected_size: u64,
) -> Result<Vec<u8>, ExchangeError> {
    let full_path = resolve_safe_path_no_symlink(source_root, relative_path)?;
    let meta_before =
        fs::symlink_metadata(&full_path).map_err(|_| ExchangeError::SourceChanged {
            path: relative_path.to_owned(),
        })?;
    if !meta_before.is_file() || meta_before.len() != expected_size {
        return Err(ExchangeError::SourceChanged {
            path: relative_path.to_owned(),
        });
    }
    let bytes = fs::read(&full_path).map_err(|_| ExchangeError::SourceChanged {
        path: relative_path.to_owned(),
    })?;
    if bytes.len() as u64 != expected_size || sha256_hex(&bytes) != expected_sha256 {
        return Err(ExchangeError::SourceChanged {
            path: relative_path.to_owned(),
        });
    }
    Ok(bytes)
}

fn reverify_source_unchanged(
    source_root: &Path,
    relative_path: &str,
    expected_sha256: &str,
    expected_size: u64,
) -> Result<(), ExchangeError> {
    let full_path = resolve_safe_path_no_symlink(source_root, relative_path)?;
    let meta_after =
        fs::symlink_metadata(&full_path).map_err(|_| ExchangeError::SourceChanged {
            path: relative_path.to_owned(),
        })?;
    if !meta_after.is_file() || meta_after.len() != expected_size {
        return Err(ExchangeError::SourceChanged {
            path: relative_path.to_owned(),
        });
    }
    let bytes_after = fs::read(&full_path).map_err(|_| ExchangeError::SourceChanged {
        path: relative_path.to_owned(),
    })?;
    if bytes_after.len() as u64 != expected_size || sha256_hex(&bytes_after) != expected_sha256 {
        return Err(ExchangeError::SourceChanged {
            path: relative_path.to_owned(),
        });
    }
    Ok(())
}

fn write_file_exclusive_under_root(
    root: &Path,
    relative_path: &str,
    bytes: &[u8],
) -> Result<PathBuf, ExchangeError> {
    let segments = ensure_safe_rel_path(relative_path)?;
    let (file_name, parents) =
        segments
            .split_last()
            .ok_or_else(|| ExchangeError::PathTraversal {
                path: relative_path.to_owned(),
            })?;
    let mut current = root.to_path_buf();
    for seg in parents {
        current.push(seg);
        if let Ok(meta) = fs::symlink_metadata(&current) {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(ExchangeError::PathTraversal {
                    path: relative_path.to_owned(),
                });
            }
        } else {
            fs::create_dir(&current).map_err(|e| ExchangeError::StorageError {
                message: e.to_string(),
            })?;
        }
    }
    let target = current.join(file_name);
    if let Ok(meta) = fs::symlink_metadata(&target) {
        if meta.file_type().is_symlink() {
            return Err(ExchangeError::PathTraversal {
                path: relative_path.to_owned(),
            });
        }
        return Err(ExchangeError::AlreadyExists {
            path: relative_path.to_owned(),
        });
    }
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                ExchangeError::AlreadyExists {
                    path: relative_path.to_owned(),
                }
            } else {
                ExchangeError::StorageError {
                    message: e.to_string(),
                }
            }
        })?;
    f.write_all(bytes)
        .and_then(|()| f.sync_all())
        .map_err(|e| {
            let _ = fs::remove_file(&target);
            ExchangeError::StorageError {
                message: e.to_string(),
            }
        })?;
    Ok(target)
}

fn write_file_overwrite_existing(
    root: &Path,
    relative_path: &str,
    bytes: &[u8],
) -> Result<(), ExchangeError> {
    let target = resolve_safe_path_no_symlink(root, relative_path)?;
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| ExchangeError::StorageError {
            message: e.to_string(),
        })?;
    }
    let mut f = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&target)
        .map_err(|e| ExchangeError::StorageError {
            message: e.to_string(),
        })?;
    f.write_all(bytes)
        .and_then(|()| f.sync_all())
        .map_err(|e| ExchangeError::StorageError {
            message: e.to_string(),
        })
}

/// 计算冲突保留副本路径：`<dir>/<stem>.incoming-<short_pkg_id><ext>`。
pub fn conflict_incoming_path(relative_path: &str, package_id: &str) -> String {
    let short_pkg: String = package_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(8)
        .collect();
    let suffix = if short_pkg.is_empty() {
        "pkg".to_owned()
    } else {
        short_pkg
    };

    let (dir_prefix, file_name) = match relative_path.rsplit_once('/') {
        Some((dir, name)) => (Some(dir), name),
        None => (None, relative_path),
    };
    let (stem, ext) = match file_name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (file_name, String::new()),
    };
    let new_name = format!("{stem}.incoming-{suffix}{ext}");
    match dir_prefix {
        Some(dir) => format!("{dir}/{new_name}"),
        None => new_name,
    }
}

/// H05 打包完整 `.fwproject` 项目包（无钩子标准入口）。
pub fn pack_full_project_package(
    source_root: &Path,
    project_id: &str,
    baseline_id: &str,
    source_root_label: &str,
    items: &[PackSourceItem],
    private_dependencies: &[String],
    project_locked: bool,
) -> Result<FullPackageBundle, ExchangeError> {
    pack_full_project_package_with_hook(
        source_root,
        project_id,
        baseline_id,
        source_root_label,
        items,
        private_dependencies,
        project_locked,
        || {},
    )
}

/// H05 打包完整 `.fwproject` 项目包（支持测试在打包窗口内注入变更以验证 SourceChanged 停写）。
#[allow(clippy::too_many_arguments)]
pub fn pack_full_project_package_with_hook<F>(
    source_root: &Path,
    project_id: &str,
    baseline_id: &str,
    source_root_label: &str,
    items: &[PackSourceItem],
    private_dependencies: &[String],
    project_locked: bool,
    mut mid_pack_hook: F,
) -> Result<FullPackageBundle, ExchangeError>
where
    F: FnMut(),
{
    if project_locked {
        return Err(ExchangeError::ProjectLocked);
    }
    if project_id.trim().is_empty() || baseline_id.trim().is_empty() {
        return Err(ExchangeError::InvalidPackage {
            reason: "project_id and baseline_id must not be empty".into(),
        });
    }

    let mut seen = HashSet::new();
    let mut files = Vec::new();
    let mut payloads = BTreeMap::new();
    let mut omitted_private = private_dependencies.to_vec();

    for item in items {
        ensure_safe_rel_path(&item.relative_path)?;
        if !seen.insert(item.relative_path.clone()) {
            return Err(ExchangeError::InvalidPackage {
                reason: format!("duplicate path in pack list: {}", item.relative_path),
            });
        }
        // 私密文件不进入外发完整包负载，统一记入未带走的私有依赖清单。
        if item.visibility == Visibility::Private {
            omitted_private.push(item.relative_path.clone());
            continue;
        }
        let bytes = read_source_checked(
            source_root,
            &item.relative_path,
            &item.expected_sha256,
            item.expected_size,
        )?;
        files.push(PackageFileEntry {
            relative_path: item.relative_path.clone(),
            sha256: item.expected_sha256.clone(),
            size: item.expected_size,
            visibility: item.visibility,
        });
        payloads.insert(item.relative_path.clone(), bytes);
    }

    // 打包窗口末尾复验：若任一源文件在打包过程中被外部改写或截断，立即中止并丢弃暂存。
    mid_pack_hook();
    for entry in &files {
        reverify_source_unchanged(source_root, &entry.relative_path, &entry.sha256, entry.size)?;
    }

    files.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    omitted_private.sort();
    omitted_private.dedup();

    Ok(FullPackageBundle {
        manifest: FullPackageManifest {
            format: FORMAT_PROJECT_PACKAGE.to_owned(),
            schema_version: PACKAGE_SCHEMA_VERSION,
            package_kind: PackageKind::Full,
            origin: PackageOrigin::ProjectFull,
            package_id: format!("pkg-full-{}", Uuid::new_v4()),
            project_id: project_id.to_owned(),
            baseline_id: baseline_id.to_owned(),
            source_root_label: source_root_label.to_owned(),
            files,
            omitted_private_dependencies: omitted_private,
        },
        payloads,
    })
}

/// 将完整项目包封装为标准 `.fwproject` ZIP 字节流（含 `manifest.json` 与 `files/<rel>`）。
pub fn serialize_full_package_zip(bundle: &FullPackageBundle) -> Result<Vec<u8>, ExchangeError> {
    let manifest_bytes =
        serde_json::to_vec_pretty(&bundle.manifest).map_err(|e| ExchangeError::InvalidPackage {
            reason: e.to_string(),
        })?;
    let mut owned_entries: Vec<(String, Vec<u8>)> = Vec::with_capacity(bundle.payloads.len() + 1);
    owned_entries.push(("manifest.json".to_owned(), manifest_bytes));
    for (rel, data) in &bundle.payloads {
        ensure_safe_rel_path(rel)?;
        owned_entries.push((format!("files/{rel}"), data.clone()));
    }
    let refs: Vec<(&str, &[u8])> = owned_entries
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_slice()))
        .collect();
    build_zip_bytes(&refs).map_err(|e| ExchangeError::InvalidPackage {
        reason: format!("{e:?}"),
    })
}

/// 从标准 `.fwproject` ZIP 字节流解析完整项目包并核验全部 SHA-256。
pub fn deserialize_full_package_zip(zip_bytes: &[u8]) -> Result<FullPackageBundle, ExchangeError> {
    let limits = ArchiveLimits::default();
    let entries = list_zip_entries(zip_bytes).map_err(|e| ExchangeError::InvalidPackage {
        reason: format!("{e:?}"),
    })?;
    let names: Vec<&str> = entries
        .iter()
        .filter(|e| !e.is_dir)
        .map(|e| e.name.as_str())
        .collect();
    let tmp = tempfile::tempdir().map_err(|e| ExchangeError::StorageError {
        message: e.to_string(),
    })?;
    extract_selected_entries(zip_bytes, &names, tmp.path(), &limits).map_err(|e| {
        ExchangeError::InvalidPackage {
            reason: format!("{e:?}"),
        }
    })?;
    let manifest_raw =
        fs::read(tmp.path().join("manifest.json")).map_err(|e| ExchangeError::InvalidPackage {
            reason: e.to_string(),
        })?;
    let manifest: FullPackageManifest =
        serde_json::from_slice(&manifest_raw).map_err(|e| ExchangeError::InvalidPackage {
            reason: e.to_string(),
        })?;
    let mut payloads = BTreeMap::new();
    for f in &manifest.files {
        ensure_safe_rel_path(&f.relative_path)?;
        let data = fs::read(tmp.path().join("files").join(&f.relative_path)).map_err(|_| {
            ExchangeError::ChecksumMismatch {
                path: f.relative_path.clone(),
            }
        })?;
        if data.len() as u64 != f.size || sha256_hex(&data) != f.sha256 {
            return Err(ExchangeError::ChecksumMismatch {
                path: f.relative_path.clone(),
            });
        }
        payloads.insert(f.relative_path.clone(), data);
    }
    Ok(FullPackageBundle { manifest, payloads })
}

/// H05 在新环境中整目录搬迁 / 导入完整包：
/// - 校验清单与所有文件 SHA-256；
/// - 拦截路径穿越（`..` / 绝对路径 / 符号链接）；
/// - 检测到 `project_id` 冲突时自动派生新项目 ID（克隆隔离），绝不覆盖已有项目；
/// - 使用 `create_new(true)` 排他写入目标目录。
pub fn relocate_full_package(
    bundle: &FullPackageBundle,
    target_root: &Path,
    existing_project_ids: &[String],
) -> Result<RelocationResult, ExchangeError> {
    let manifest = &bundle.manifest;
    if manifest.format != FORMAT_PROJECT_PACKAGE
        || manifest.schema_version != PACKAGE_SCHEMA_VERSION
        || manifest.package_kind != PackageKind::Full
    {
        return Err(ExchangeError::InvalidPackage {
            reason: "invalid full package header".into(),
        });
    }
    if manifest.origin == PackageOrigin::DeliveryDiff {
        return Err(ExchangeError::DeliveryDiffRejected);
    }
    if manifest.project_id.trim().is_empty() {
        return Err(ExchangeError::InvalidPackage {
            reason: "missing project_id".into(),
        });
    }

    // 写入前先完成全量路径与 SHA-256 校验，确保失败时零写入。
    let mut seen = HashSet::new();
    for entry in &manifest.files {
        ensure_safe_rel_path(&entry.relative_path)?;
        if !seen.insert(&entry.relative_path) {
            return Err(ExchangeError::InvalidPackage {
                reason: format!("duplicate file entry: {}", entry.relative_path),
            });
        }
        let Some(bytes) = bundle.payloads.get(&entry.relative_path) else {
            return Err(ExchangeError::ChecksumMismatch {
                path: entry.relative_path.clone(),
            });
        };
        if bytes.len() as u64 != entry.size || sha256_hex(bytes) != entry.sha256 {
            return Err(ExchangeError::ChecksumMismatch {
                path: entry.relative_path.clone(),
            });
        }
    }

    fs::create_dir_all(target_root).map_err(|e| ExchangeError::StorageError {
        message: e.to_string(),
    })?;

    let duplicate_project_id_detected = existing_project_ids
        .iter()
        .any(|existing| existing == &manifest.project_id);
    let effective_project_id = if duplicate_project_id_detected {
        Uuid::new_v4().to_string()
    } else {
        manifest.project_id.clone()
    };

    let mut restored_files = Vec::with_capacity(manifest.files.len());
    for entry in &manifest.files {
        let bytes = &bundle.payloads[&entry.relative_path];
        write_file_exclusive_under_root(target_root, &entry.relative_path, bytes)?;
        restored_files.push(entry.relative_path.clone());
    }

    Ok(RelocationResult {
        mapped_root: target_root.to_path_buf(),
        original_project_id: manifest.project_id.clone(),
        effective_project_id,
        duplicate_project_id_detected,
        cloned_as_new_project: duplicate_project_id_detected,
        restored_files,
        omitted_private_dependencies: manifest.omitted_private_dependencies.clone(),
    })
}

/// H14 生成增量项目包（标准入口）。
#[allow(clippy::too_many_arguments)]
pub fn generate_incremental_package(
    source_root: &Path,
    project_id: &str,
    common_baseline_id: &str,
    new_baseline_id: &str,
    baseline_files: &[BaselineFileRecord],
    current_items: &[PackSourceItem],
    project_locked: bool,
) -> Result<IncrementalPackageBundle, ExchangeError> {
    generate_incremental_package_with_hook(
        source_root,
        project_id,
        common_baseline_id,
        new_baseline_id,
        baseline_files,
        current_items,
        project_locked,
        || {},
    )
}

/// H14 生成增量项目包（支持打包窗口中注入变更以验证 SourceChanged 中止）。
#[allow(clippy::too_many_arguments)]
pub fn generate_incremental_package_with_hook<F>(
    source_root: &Path,
    project_id: &str,
    common_baseline_id: &str,
    new_baseline_id: &str,
    baseline_files: &[BaselineFileRecord],
    current_items: &[PackSourceItem],
    project_locked: bool,
    mut mid_pack_hook: F,
) -> Result<IncrementalPackageBundle, ExchangeError>
where
    F: FnMut(),
{
    if project_locked {
        return Err(ExchangeError::ProjectLocked);
    }
    if common_baseline_id.trim().is_empty() {
        return Err(ExchangeError::MissingCommonBaseline);
    }
    if new_baseline_id.trim().is_empty() || new_baseline_id == common_baseline_id {
        return Err(ExchangeError::InvalidBaseline);
    }
    if project_id.trim().is_empty() {
        return Err(ExchangeError::InvalidPackage {
            reason: "project_id must not be empty".into(),
        });
    }

    let mut baseline_map: BTreeMap<String, &BaselineFileRecord> = BTreeMap::new();
    for rec in baseline_files {
        ensure_safe_rel_path(&rec.relative_path)?;
        baseline_map.insert(rec.relative_path.clone(), rec);
    }

    let mut current_paths = BTreeSet::new();
    let mut added = Vec::new();
    let mut modified = Vec::new();
    let mut payloads = BTreeMap::new();
    let mut packed_verify: Vec<(String, String, u64)> = Vec::new();

    for item in current_items {
        ensure_safe_rel_path(&item.relative_path)?;
        if !current_paths.insert(item.relative_path.clone()) {
            return Err(ExchangeError::InvalidPackage {
                reason: format!("duplicate current item: {}", item.relative_path),
            });
        }
        if item.visibility == Visibility::Private {
            continue;
        }
        match baseline_map.get(&item.relative_path) {
            None => {
                let bytes = read_source_checked(
                    source_root,
                    &item.relative_path,
                    &item.expected_sha256,
                    item.expected_size,
                )?;
                added.push(IncrementalFileChange {
                    relative_path: item.relative_path.clone(),
                    sha256: item.expected_sha256.clone(),
                    size: item.expected_size,
                    visibility: item.visibility,
                });
                packed_verify.push((
                    item.relative_path.clone(),
                    item.expected_sha256.clone(),
                    item.expected_size,
                ));
                payloads.insert(item.relative_path.clone(), bytes);
            }
            Some(base) => {
                if base.sha256 != item.expected_sha256 || base.size != item.expected_size {
                    let bytes = read_source_checked(
                        source_root,
                        &item.relative_path,
                        &item.expected_sha256,
                        item.expected_size,
                    )?;
                    modified.push(IncrementalFileChange {
                        relative_path: item.relative_path.clone(),
                        sha256: item.expected_sha256.clone(),
                        size: item.expected_size,
                        visibility: item.visibility,
                    });
                    packed_verify.push((
                        item.relative_path.clone(),
                        item.expected_sha256.clone(),
                        item.expected_size,
                    ));
                    payloads.insert(item.relative_path.clone(), bytes);
                }
            }
        }
    }

    // 删除项仅写入清单记录，绝不触碰源目录中的任何文件。
    let mut deleted = Vec::new();
    for (rel_path, base) in &baseline_map {
        if !current_paths.contains(rel_path) {
            deleted.push(DeletedFileRecord {
                relative_path: rel_path.clone(),
                previous_sha256: base.sha256.clone(),
            });
        }
    }

    mid_pack_hook();
    for (rel_path, sha, size) in &packed_verify {
        reverify_source_unchanged(source_root, rel_path, sha, *size)?;
    }

    added.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    modified.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    deleted.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));

    Ok(IncrementalPackageBundle {
        manifest: IncrementalPackageManifest {
            format: FORMAT_PROJECT_PACKAGE.to_owned(),
            schema_version: PACKAGE_SCHEMA_VERSION,
            package_kind: PackageKind::Incremental,
            origin: PackageOrigin::ProjectIncremental,
            package_id: format!("pkg-inc-{}", Uuid::new_v4()),
            project_id: project_id.to_owned(),
            common_baseline_id: common_baseline_id.to_owned(),
            new_baseline_id: new_baseline_id.to_owned(),
            added,
            modified,
            deleted,
        },
        payloads,
    })
}

fn read_local_file_state(
    root: &Path,
    relative_path: &str,
) -> Result<Option<(Vec<u8>, String)>, ExchangeError> {
    let full = resolve_safe_path_no_symlink(root, relative_path)?;
    match fs::symlink_metadata(&full) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(ExchangeError::StorageError {
            message: err.to_string(),
        }),
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(ExchangeError::PathTraversal {
                    path: relative_path.to_owned(),
                });
            }
            let bytes = fs::read(&full).map_err(|e| ExchangeError::StorageError {
                message: e.to_string(),
            })?;
            let hash = sha256_hex(&bytes);
            Ok(Some((bytes, hash)))
        }
    }
}

fn dir_total_bytes(root: &Path) -> Result<u64, ExchangeError> {
    let mut total = 0u64;
    if !root.exists() {
        return Ok(0);
    }
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).map_err(|e| ExchangeError::StorageError {
            message: e.to_string(),
        })? {
            let entry = entry.map_err(|e| ExchangeError::StorageError {
                message: e.to_string(),
            })?;
            let meta =
                fs::symlink_metadata(entry.path()).map_err(|e| ExchangeError::StorageError {
                    message: e.to_string(),
                })?;
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push(entry.path());
            } else if meta.is_file() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    Ok(total)
}

fn copy_dir_recursive_for_recovery(src: &Path, dst: &Path) -> Result<(), ExchangeError> {
    fs::create_dir(dst).map_err(|e| ExchangeError::RecoveryBackupFailed {
        message: e.to_string(),
    })?;
    let mut stack = vec![(src.to_path_buf(), dst.to_path_buf())];
    while let Some((cur_src, cur_dst)) = stack.pop() {
        for entry in fs::read_dir(&cur_src).map_err(|e| ExchangeError::RecoveryBackupFailed {
            message: e.to_string(),
        })? {
            let entry = entry.map_err(|e| ExchangeError::RecoveryBackupFailed {
                message: e.to_string(),
            })?;
            let src_path = entry.path();
            let dst_path = cur_dst.join(entry.file_name());
            let meta = fs::symlink_metadata(&src_path).map_err(|e| {
                ExchangeError::RecoveryBackupFailed {
                    message: e.to_string(),
                }
            })?;
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                fs::create_dir(&dst_path).map_err(|e| ExchangeError::RecoveryBackupFailed {
                    message: e.to_string(),
                })?;
                stack.push((src_path, dst_path));
            } else if meta.is_file() {
                let bytes =
                    fs::read(&src_path).map_err(|e| ExchangeError::RecoveryBackupFailed {
                        message: e.to_string(),
                    })?;
                let mut f = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&dst_path)
                    .map_err(|e| ExchangeError::RecoveryBackupFailed {
                        message: e.to_string(),
                    })?;
                f.write_all(&bytes)
                    .and_then(|()| f.sync_all())
                    .map_err(|e| ExchangeError::RecoveryBackupFailed {
                        message: e.to_string(),
                    })?;
            }
        }
    }
    Ok(())
}

/// H06 预演增量项目包导入：
/// 1. 严格拒绝交付差异包（`PackageOrigin::DeliveryDiff`）；
/// 2. 校验 `project_id`、共同基线与路径安全；
/// 3. 同包重放（`package_id` 已在 `applied_package_ids` 中）幂等返回 `already_applied = true`；
/// 4. 计算增/改/删及 `keep_both_never_overwrite` 冲突计划与恢复副本所需空间。
pub fn preview_incremental_import(
    target_state: &TargetProjectState,
    package: &IncrementalPackageBundle,
) -> Result<ImportPreview, ExchangeError> {
    let manifest = &package.manifest;
    if manifest.origin == PackageOrigin::DeliveryDiff {
        return Err(ExchangeError::DeliveryDiffRejected);
    }
    if manifest.format != FORMAT_PROJECT_PACKAGE
        || manifest.schema_version != PACKAGE_SCHEMA_VERSION
        || manifest.package_kind != PackageKind::Incremental
        || manifest.package_id.trim().is_empty()
    {
        return Err(ExchangeError::InvalidPackage {
            reason: "invalid incremental package header".into(),
        });
    }
    if manifest.common_baseline_id.trim().is_empty() {
        return Err(ExchangeError::MissingCommonBaseline);
    }
    if manifest.project_id != target_state.project_id {
        return Err(ExchangeError::ProjectIdMismatch);
    }

    // 幂等重放检查必须在基线比对之前执行：首次成功应用后项目基线已推进，
    // 再次导入同一 package_id 应直接幂等跳过，而非报错或产生重复副本。
    if target_state
        .applied_package_ids
        .iter()
        .any(|applied| applied == &manifest.package_id)
    {
        return Ok(ImportPreview {
            package_id: manifest.package_id.clone(),
            already_applied: true,
            to_add: Vec::new(),
            to_modify: Vec::new(),
            to_delete: Vec::new(),
            conflicts: Vec::new(),
            required_recovery_bytes: 0,
            conflict_policy: CONFLICT_POLICY_KEEP_BOTH.to_owned(),
        });
    }

    if manifest.common_baseline_id != target_state.current_baseline_id {
        return Err(ExchangeError::BaselineMismatch);
    }

    // 校验全部路径与负载 SHA-256。
    let mut incoming_payload_bytes = 0u64;
    for item in manifest.added.iter().chain(manifest.modified.iter()) {
        ensure_safe_rel_path(&item.relative_path)?;
        let Some(bytes) = package.payloads.get(&item.relative_path) else {
            return Err(ExchangeError::ChecksumMismatch {
                path: item.relative_path.clone(),
            });
        };
        if bytes.len() as u64 != item.size || sha256_hex(bytes) != item.sha256 {
            return Err(ExchangeError::ChecksumMismatch {
                path: item.relative_path.clone(),
            });
        }
        incoming_payload_bytes = incoming_payload_bytes.saturating_add(item.size);
    }
    for del in &manifest.deleted {
        ensure_safe_rel_path(&del.relative_path)?;
    }

    let mut to_add = Vec::new();
    let mut to_modify = Vec::new();
    let mut to_delete = Vec::new();
    let mut conflicts = Vec::new();

    for item in &manifest.added {
        match read_local_file_state(&target_state.root_dir, &item.relative_path)? {
            None => to_add.push(item.relative_path.clone()),
            Some((_, local_hash)) if local_hash == item.sha256 => {
                // 本地已存在同内容文件，无需写入或冲突
            }
            Some((_, local_hash)) => {
                let incoming_path =
                    conflict_incoming_path(&item.relative_path, &manifest.package_id);
                conflicts.push(ConflictRecord {
                    relative_path: item.relative_path.clone(),
                    kind: ConflictKind::AddVsLocalExisting,
                    policy: CONFLICT_POLICY_KEEP_BOTH.to_owned(),
                    local_preserved_path: Some(item.relative_path.clone()),
                    incoming_preserved_path: Some(incoming_path),
                    local_sha256: Some(local_hash),
                    incoming_sha256: Some(item.sha256.clone()),
                });
            }
        }
    }

    for item in &manifest.modified {
        let base_hash = target_state.baseline_hashes.get(&item.relative_path);
        match read_local_file_state(&target_state.root_dir, &item.relative_path)? {
            None => {
                // 本地已删除，入包要修改 -> 保留双方：记录本地删除状态并保存入包变体
                let incoming_path =
                    conflict_incoming_path(&item.relative_path, &manifest.package_id);
                conflicts.push(ConflictRecord {
                    relative_path: item.relative_path.clone(),
                    kind: ConflictKind::ModifyVsLocalDelete,
                    policy: CONFLICT_POLICY_KEEP_BOTH.to_owned(),
                    local_preserved_path: None,
                    incoming_preserved_path: Some(incoming_path),
                    local_sha256: None,
                    incoming_sha256: Some(item.sha256.clone()),
                });
            }
            Some((_, local_hash)) if local_hash == item.sha256 => {
                // 本地已与入包一致
            }
            Some((_, local_hash)) if base_hash.is_some_and(|b| b == &local_hash) => {
                to_modify.push(item.relative_path.clone());
            }
            Some((_, local_hash)) => {
                // 本地与共同基线不同，且入包也修改了同一文件 -> 保留双方，绝不按时间戳覆盖
                let incoming_path =
                    conflict_incoming_path(&item.relative_path, &manifest.package_id);
                conflicts.push(ConflictRecord {
                    relative_path: item.relative_path.clone(),
                    kind: ConflictKind::ModifyVsLocalModify,
                    policy: CONFLICT_POLICY_KEEP_BOTH.to_owned(),
                    local_preserved_path: Some(item.relative_path.clone()),
                    incoming_preserved_path: Some(incoming_path),
                    local_sha256: Some(local_hash),
                    incoming_sha256: Some(item.sha256.clone()),
                });
            }
        }
    }

    for del in &manifest.deleted {
        match read_local_file_state(&target_state.root_dir, &del.relative_path)? {
            None => {
                // 本地本就不存在
            }
            Some((_, local_hash)) if local_hash == del.previous_sha256 => {
                to_delete.push(del.relative_path.clone());
            }
            Some((_, local_hash)) => {
                // 入包要求删除，但本地已做修改 -> 保留本地修改文件，绝不静默删除
                conflicts.push(ConflictRecord {
                    relative_path: del.relative_path.clone(),
                    kind: ConflictKind::DeleteVsLocalModify,
                    policy: CONFLICT_POLICY_KEEP_BOTH.to_owned(),
                    local_preserved_path: Some(del.relative_path.clone()),
                    incoming_preserved_path: None,
                    local_sha256: Some(local_hash),
                    incoming_sha256: None,
                });
            }
        }
    }

    let existing_bytes = dir_total_bytes(&target_state.root_dir)?;
    // 预留恢复副本（整目录副本）+ 入包写入空间 + 4 KiB 状态元数据缓冲
    let required_recovery_bytes = existing_bytes
        .saturating_add(incoming_payload_bytes)
        .saturating_add(4096);

    Ok(ImportPreview {
        package_id: manifest.package_id.clone(),
        already_applied: false,
        to_add,
        to_modify,
        to_delete,
        conflicts,
        required_recovery_bytes,
        conflict_policy: CONFLICT_POLICY_KEEP_BOTH.to_owned(),
    })
}

/// H06 执行增量项目包导入：
/// 1. 幂等重放直接返回 `ImportOutcome::AlreadyApplied`，零写入；
/// 2. 空间不足或导入前恢复副本创建失败立即停写，保证目标目录零改动；
/// 3. 冲突严格执行 `keep_both_never_overwrite`：保留本地原件并将入包变体保存为 `<stem>.incoming-<short_pkg_id><ext>`；
/// 4. 成功后将 `package_id` 记入 `applied_package_ids` 并更新 `current_baseline_id`。
pub fn apply_incremental_import(
    target_state: &mut TargetProjectState,
    package: &IncrementalPackageBundle,
    available_bytes: u64,
    recovery_dir: &Path,
) -> Result<ImportOutcome, ExchangeError> {
    let preview = preview_incremental_import(target_state, package)?;
    if preview.already_applied {
        return Ok(ImportOutcome::AlreadyApplied {
            package_id: preview.package_id,
        });
    }

    if available_bytes < preview.required_recovery_bytes {
        return Err(ExchangeError::InsufficientSpace {
            required: preview.required_recovery_bytes,
            available: available_bytes,
        });
    }

    // 必须在任何目标写入之前先完成导入前恢复副本。
    let recovery_meta =
        fs::symlink_metadata(recovery_dir).map_err(|e| ExchangeError::RecoveryBackupFailed {
            message: format!("recovery dir unavailable: {e}"),
        })?;
    if recovery_meta.file_type().is_symlink() || !recovery_meta.is_dir() {
        return Err(ExchangeError::RecoveryBackupFailed {
            message: "recovery_dir must be a real directory".into(),
        });
    }
    if let (Ok(canon_root), Ok(canon_recovery)) = (
        fs::canonicalize(&target_state.root_dir),
        fs::canonicalize(recovery_dir),
    ) {
        if canon_recovery == canon_root || canon_recovery.starts_with(&canon_root) {
            return Err(ExchangeError::RecoveryBackupFailed {
                message: "recovery_dir must be outside target project root".into(),
            });
        }
    }

    let safe_pkg_tag: String = package
        .manifest
        .package_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(32)
        .collect();
    let backup_dir = recovery_dir.join(format!(
        "pre-import-{}-{}",
        if safe_pkg_tag.is_empty() {
            "pkg"
        } else {
            &safe_pkg_tag
        },
        &Uuid::new_v4().to_string()[..8]
    ));
    copy_dir_recursive_for_recovery(&target_state.root_dir, &backup_dir)?;

    // 执行无冲突新增
    for rel in &preview.to_add {
        let bytes = &package.payloads[rel];
        write_file_exclusive_under_root(&target_state.root_dir, rel, bytes)?;
        target_state
            .baseline_hashes
            .insert(rel.clone(), sha256_hex(bytes));
    }

    // 执行无冲突修改
    for rel in &preview.to_modify {
        let bytes = &package.payloads[rel];
        write_file_overwrite_existing(&target_state.root_dir, rel, bytes)?;
        target_state
            .baseline_hashes
            .insert(rel.clone(), sha256_hex(bytes));
    }

    // 执行无冲突删除
    for rel in &preview.to_delete {
        let full = resolve_safe_path_no_symlink(&target_state.root_dir, rel)?;
        if full.exists() {
            fs::remove_file(&full).map_err(|e| ExchangeError::StorageError {
                message: e.to_string(),
            })?;
        }
        target_state.baseline_hashes.remove(rel);
    }

    // 执行冲突保留（keep_both_never_overwrite）：绝不覆盖本地文件，入包变体排他落盘
    for conflict in &preview.conflicts {
        if let Some(incoming_rel) = &conflict.incoming_preserved_path {
            if let Some(bytes) = package.payloads.get(&conflict.relative_path) {
                write_file_exclusive_under_root(&target_state.root_dir, incoming_rel, bytes)?;
            }
        }
    }

    target_state
        .applied_package_ids
        .push(package.manifest.package_id.clone());
    target_state.current_baseline_id = package.manifest.new_baseline_id.clone();

    Ok(ImportOutcome::Applied {
        package_id: package.manifest.package_id.clone(),
        new_baseline_id: package.manifest.new_baseline_id.clone(),
        recovery_backup_dir: backup_dir,
        added: preview.to_add,
        modified: preview.to_modify,
        deleted: preview.to_delete,
        conflicts: preview.conflicts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn write_sample(root: &Path, rel: &str, data: &[u8]) -> PackSourceItem {
        let full = root.join(rel);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&full, data).unwrap();
        PackSourceItem {
            relative_path: rel.to_owned(),
            visibility: Visibility::Public,
            expected_sha256: sha256_hex(data),
            expected_size: data.len() as u64,
        }
    }

    #[test]
    fn offline_exchange_invariants_match_delivery_crypto_v1_contract() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../../tests/delivery-crypto-v1.json"))
                .unwrap();
        let ex = &fixture["offlineExchange"];
        assert_eq!(
            ex["conflictResolution"],
            Value::String(CONFLICT_POLICY_KEEP_BOTH.into())
        );
        assert_eq!(ex["requireCommonBaselineForIncremental"], Value::Bool(true));
        assert_eq!(ex["requirePreImportRecoveryCopy"], Value::Bool(true));
        assert_eq!(ex["idempotentByPackageId"], Value::Bool(true));
        assert_eq!(ex["stopIfSourceChangesDuringPack"], Value::Bool(true));
        assert_eq!(
            ex["deliveryDiffCannotSubstituteIncremental"],
            Value::Bool(true)
        );
    }

    #[test]
    fn h05_full_package_stops_on_lock_or_source_change_and_relocates_with_clone_id() {
        let src = tempfile::tempdir().unwrap();
        let a = write_sample(src.path(), "docs/spec.md", b"spec v1");
        let mut priv_item = write_sample(src.path(), "private/notes.md", b"secret");
        priv_item.visibility = Visibility::Private;

        // 1. 锁定状态下必须拒绝打包
        assert_eq!(
            pack_full_project_package(
                src.path(),
                "proj-1",
                "base-1",
                "SourceRoot",
                std::slice::from_ref(&a),
                &[],
                true,
            )
            .unwrap_err(),
            ExchangeError::ProjectLocked
        );

        // 2. 打包窗口内源文件发生变化必须立即中止
        let src_path = src.path().to_path_buf();
        let err = pack_full_project_package_with_hook(
            src.path(),
            "proj-1",
            "base-1",
            "SourceRoot",
            std::slice::from_ref(&a),
            &[],
            false,
            || {
                fs::write(src_path.join("docs/spec.md"), b"mutated mid-pack").unwrap();
            },
        )
        .unwrap_err();
        assert_eq!(
            err,
            ExchangeError::SourceChanged {
                path: "docs/spec.md".into()
            }
        );

        // 恢复原内容并成功打包 + ZIP 往返
        let a_clean = write_sample(src.path(), "docs/spec.md", b"spec v1");
        let bundle = pack_full_project_package(
            src.path(),
            "proj-1",
            "base-1",
            "SourceRoot",
            &[a_clean, priv_item],
            &["external-private-lib".into()],
            false,
        )
        .unwrap();
        assert_eq!(bundle.manifest.files.len(), 1);
        assert!(bundle
            .manifest
            .omitted_private_dependencies
            .contains(&"private/notes.md".to_owned()));
        assert!(bundle
            .manifest
            .omitted_private_dependencies
            .contains(&"external-private-lib".to_owned()));

        let zip_bytes = serialize_full_package_zip(&bundle).unwrap();
        let decoded = deserialize_full_package_zip(&zip_bytes).unwrap();
        assert_eq!(decoded.manifest.project_id, "proj-1");

        // 3. 搬迁到新环境，检测到重复 project_id 时派生新 ID 不覆盖原项目
        let dst = tempfile::tempdir().unwrap();
        let reloc = relocate_full_package(&decoded, dst.path(), &["proj-1".to_owned()]).unwrap();
        assert!(reloc.duplicate_project_id_detected);
        assert!(reloc.cloned_as_new_project);
        assert_ne!(reloc.effective_project_id, "proj-1");
        assert_eq!(
            fs::read(dst.path().join("docs/spec.md")).unwrap(),
            b"spec v1"
        );
        assert!(!dst.path().join("private/notes.md").exists());

        // 4. 路径穿越被严格拒绝
        let mut bad_bundle = decoded.clone();
        bad_bundle.manifest.files[0].relative_path = "../escape.txt".into();
        let bad_dst = tempfile::tempdir().unwrap();
        assert!(matches!(
            relocate_full_package(&bad_bundle, bad_dst.path(), &[]),
            Err(ExchangeError::PathTraversal { .. })
        ));
    }

    #[test]
    fn h14_incremental_pack_rejects_missing_baseline_and_source_change_and_keeps_deleted_originals()
    {
        let src = tempfile::tempdir().unwrap();
        let kept = write_sample(src.path(), "docs/a.md", b"a-v2");
        let added = write_sample(src.path(), "docs/new.md", b"brand-new");
        // 这个文件在源端物理存在，但在 current_items 中被标记移出（模拟仅生成删除清单不碰物理原件）
        let _untouched_original = write_sample(src.path(), "docs/removed.md", b"original-bytes");

        let baseline = vec![
            BaselineFileRecord {
                relative_path: "docs/a.md".into(),
                sha256: sha256_hex(b"a-v1"),
                size: 4,
            },
            BaselineFileRecord {
                relative_path: "docs/removed.md".into(),
                sha256: sha256_hex(b"original-bytes"),
                size: 14,
            },
        ];

        // 缺少共同基线 -> 拒绝
        assert_eq!(
            generate_incremental_package(
                src.path(),
                "proj-1",
                "   ",
                "base-2",
                &baseline,
                &[kept.clone(), added.clone()],
                false,
            )
            .unwrap_err(),
            ExchangeError::MissingCommonBaseline
        );

        // 打包期间源文件变化 -> 拒绝
        let src_path = src.path().to_path_buf();
        let changed_err = generate_incremental_package_with_hook(
            src.path(),
            "proj-1",
            "base-1",
            "base-2",
            &baseline,
            &[kept.clone(), added.clone()],
            false,
            || {
                fs::write(src_path.join("docs/a.md"), b"mutated!").unwrap();
            },
        )
        .unwrap_err();
        assert_eq!(
            changed_err,
            ExchangeError::SourceChanged {
                path: "docs/a.md".into()
            }
        );

        // 恢复正常打包
        let kept_ok = write_sample(src.path(), "docs/a.md", b"a-v2");
        let pkg = generate_incremental_package(
            src.path(),
            "proj-1",
            "base-1",
            "base-2",
            &baseline,
            &[kept_ok, added],
            false,
        )
        .unwrap();
        assert_eq!(pkg.manifest.origin, PackageOrigin::ProjectIncremental);
        assert_eq!(pkg.manifest.added.len(), 1);
        assert_eq!(pkg.manifest.modified.len(), 1);
        assert_eq!(pkg.manifest.deleted.len(), 1);
        assert_eq!(pkg.manifest.deleted[0].relative_path, "docs/removed.md");
        // 源端物理文件绝未被删除
        assert_eq!(
            fs::read(src.path().join("docs/removed.md")).unwrap(),
            b"original-bytes"
        );
    }

    #[test]
    fn h06_incremental_import_rejects_delivery_diff_low_space_and_preserves_both_on_conflict_and_replays_idempotently(
    ) {
        let src = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let recovery = tempfile::tempdir().unwrap();

        // 初始共同基线：docs/conflict.md, docs/clean_mod.md, docs/del_conflict.md, docs/clean_del.md
        let base_conflict = b"base-conflict";
        let base_clean_mod = b"base-mod";
        let base_del_conflict = b"base-del-keep";
        let base_clean_del = b"base-del-ok";

        let baseline = vec![
            BaselineFileRecord {
                relative_path: "docs/conflict.md".into(),
                sha256: sha256_hex(base_conflict),
                size: base_conflict.len() as u64,
            },
            BaselineFileRecord {
                relative_path: "docs/clean_mod.md".into(),
                sha256: sha256_hex(base_clean_mod),
                size: base_clean_mod.len() as u64,
            },
            BaselineFileRecord {
                relative_path: "docs/del_conflict.md".into(),
                sha256: sha256_hex(base_del_conflict),
                size: base_del_conflict.len() as u64,
            },
            BaselineFileRecord {
                relative_path: "docs/clean_del.md".into(),
                sha256: sha256_hex(base_clean_del),
                size: base_clean_del.len() as u64,
            },
        ];

        // 源端演进：修改 conflict.md、修改 clean_mod.md、新增 added.md、删除 del_conflict.md 与 clean_del.md
        let src_conflict = write_sample(src.path(), "docs/conflict.md", b"incoming-conflict-v2");
        let src_clean_mod = write_sample(src.path(), "docs/clean_mod.md", b"incoming-clean-v2");
        let src_added = write_sample(src.path(), "docs/added.md", b"incoming-added");

        let pkg = generate_incremental_package(
            src.path(),
            "proj-alpha",
            "base-1",
            "base-2",
            &baseline,
            &[src_conflict, src_clean_mod, src_added],
            false,
        )
        .unwrap();

        // 目标端状态：本地修改了 conflict.md 与 del_conflict.md；其余与基线一致
        write_sample(target.path(), "docs/conflict.md", b"local-modified-keep-me");
        write_sample(target.path(), "docs/clean_mod.md", base_clean_mod);
        write_sample(
            target.path(),
            "docs/del_conflict.md",
            b"local-edited-do-not-delete",
        );
        write_sample(target.path(), "docs/clean_del.md", base_clean_del);

        let mut baseline_hashes = BTreeMap::new();
        for b in &baseline {
            baseline_hashes.insert(b.relative_path.clone(), b.sha256.clone());
        }
        let mut target_state = TargetProjectState {
            project_id: "proj-alpha".into(),
            root_dir: target.path().to_path_buf(),
            current_baseline_id: "base-1".into(),
            baseline_hashes,
            applied_package_ids: Vec::new(),
        };

        // 1. 交付差异包严格被拒绝
        let mut fake_delivery_diff = pkg.clone();
        fake_delivery_diff.manifest.origin = PackageOrigin::DeliveryDiff;
        assert_eq!(
            preview_incremental_import(&target_state, &fake_delivery_diff).unwrap_err(),
            ExchangeError::DeliveryDiffRejected
        );

        // 2. 项目 ID / 基线不符拒绝
        let mut wrong_base = pkg.clone();
        wrong_base.manifest.common_baseline_id = "base-999".into();
        assert_eq!(
            preview_incremental_import(&target_state, &wrong_base).unwrap_err(),
            ExchangeError::BaselineMismatch
        );

        // 3. 空间不足 -> 停写，目标目录零写入
        let low_space = apply_incremental_import(&mut target_state, &pkg, 16, recovery.path());
        assert!(matches!(
            low_space,
            Err(ExchangeError::InsufficientSpace { .. })
        ));
        assert!(!target.path().join("docs/added.md").exists());

        // 4. 恢复目录不可用 -> 停写，目标目录零写入
        let bad_recovery = recovery.path().join("does-not-exist");
        let rec_fail =
            apply_incremental_import(&mut target_state, &pkg, 10 * 1024 * 1024, &bad_recovery);
        assert!(matches!(
            rec_fail,
            Err(ExchangeError::RecoveryBackupFailed { .. })
        ));
        assert!(!target.path().join("docs/added.md").exists());

        // 5. 正式应用：冲突保留双方，绝不覆盖本地文件
        let outcome =
            apply_incremental_import(&mut target_state, &pkg, 10 * 1024 * 1024, recovery.path())
                .unwrap();
        let ImportOutcome::Applied {
            recovery_backup_dir,
            conflicts,
            ..
        } = outcome
        else {
            panic!("expected Applied outcome");
        };
        assert!(recovery_backup_dir.join("docs/conflict.md").exists());
        assert_eq!(conflicts.len(), 2);
        assert!(conflicts
            .iter()
            .all(|c| c.policy == CONFLICT_POLICY_KEEP_BOTH));

        // 本地修改的 conflict.md 完好无损，入包变体保存为 .incoming-<short_pkg_id>.md
        assert_eq!(
            fs::read(target.path().join("docs/conflict.md")).unwrap(),
            b"local-modified-keep-me"
        );
        let incoming_variant = conflict_incoming_path("docs/conflict.md", &pkg.manifest.package_id);
        assert_eq!(
            fs::read(target.path().join(&incoming_variant)).unwrap(),
            b"incoming-conflict-v2"
        );
        // 删改冲突保留本地修改文件
        assert_eq!(
            fs::read(target.path().join("docs/del_conflict.md")).unwrap(),
            b"local-edited-do-not-delete"
        );
        // 无冲突新增/修改/删除均已生效
        assert_eq!(
            fs::read(target.path().join("docs/added.md")).unwrap(),
            b"incoming-added"
        );
        assert_eq!(
            fs::read(target.path().join("docs/clean_mod.md")).unwrap(),
            b"incoming-clean-v2"
        );
        assert!(!target.path().join("docs/clean_del.md").exists());

        // 6. 同包幂等重放：零写入、零重复副本
        let replay =
            apply_incremental_import(&mut target_state, &pkg, 10 * 1024 * 1024, recovery.path())
                .unwrap();
        assert_eq!(
            replay,
            ImportOutcome::AlreadyApplied {
                package_id: pkg.manifest.package_id.clone(),
            }
        );
        assert_eq!(target_state.applied_package_ids.len(), 1);
    }

    #[test]
    fn h06_rejects_path_traversal_and_preserves_modify_vs_local_delete_and_add_vs_existing() {
        let target = tempfile::tempdir().unwrap();
        let recovery = tempfile::tempdir().unwrap();
        write_sample(target.path(), "docs/existing.md", b"local-existing-content");

        let mut baseline_hashes = BTreeMap::new();
        baseline_hashes.insert("docs/deleted-locally.md".into(), sha256_hex(b"base-v1"));

        let mut target_state = TargetProjectState {
            project_id: "proj-beta".into(),
            root_dir: target.path().to_path_buf(),
            current_baseline_id: "base-1".into(),
            baseline_hashes,
            applied_package_ids: Vec::new(),
        };

        // 路径穿越直接拒绝
        let mut payloads_bad = BTreeMap::new();
        payloads_bad.insert("../escape.md".into(), b"evil".to_vec());
        let bad_pkg = IncrementalPackageBundle {
            manifest: IncrementalPackageManifest {
                format: FORMAT_PROJECT_PACKAGE.into(),
                schema_version: PACKAGE_SCHEMA_VERSION,
                package_kind: PackageKind::Incremental,
                origin: PackageOrigin::ProjectIncremental,
                package_id: "pkg-bad-path".into(),
                project_id: "proj-beta".into(),
                common_baseline_id: "base-1".into(),
                new_baseline_id: "base-2".into(),
                added: vec![IncrementalFileChange {
                    relative_path: "../escape.md".into(),
                    sha256: sha256_hex(b"evil"),
                    size: 4,
                    visibility: Visibility::Public,
                }],
                modified: Vec::new(),
                deleted: Vec::new(),
            },
            payloads: payloads_bad,
        };
        assert!(matches!(
            preview_incremental_import(&target_state, &bad_pkg),
            Err(ExchangeError::PathTraversal { .. })
        ));

        // 合法包同时触发 AddVsLocalExisting 与 ModifyVsLocalDelete
        let incoming_add = b"incoming-add-variant";
        let incoming_mod = b"incoming-mod-for-deleted";
        let mut payloads = BTreeMap::new();
        payloads.insert("docs/existing.md".into(), incoming_add.to_vec());
        payloads.insert("docs/deleted-locally.md".into(), incoming_mod.to_vec());

        let pkg = IncrementalPackageBundle {
            manifest: IncrementalPackageManifest {
                format: FORMAT_PROJECT_PACKAGE.into(),
                schema_version: PACKAGE_SCHEMA_VERSION,
                package_kind: PackageKind::Incremental,
                origin: PackageOrigin::ProjectIncremental,
                package_id: "pkg-conf-99".into(),
                project_id: "proj-beta".into(),
                common_baseline_id: "base-1".into(),
                new_baseline_id: "base-2".into(),
                added: vec![IncrementalFileChange {
                    relative_path: "docs/existing.md".into(),
                    sha256: sha256_hex(incoming_add),
                    size: incoming_add.len() as u64,
                    visibility: Visibility::Public,
                }],
                modified: vec![IncrementalFileChange {
                    relative_path: "docs/deleted-locally.md".into(),
                    sha256: sha256_hex(incoming_mod),
                    size: incoming_mod.len() as u64,
                    visibility: Visibility::Public,
                }],
                deleted: Vec::new(),
            },
            payloads,
        };

        let outcome =
            apply_incremental_import(&mut target_state, &pkg, 10 * 1024 * 1024, recovery.path())
                .unwrap();
        let ImportOutcome::Applied { conflicts, .. } = outcome else {
            panic!("expected Applied");
        };
        assert_eq!(conflicts.len(), 2);
        // 本地已有文件未被覆盖，入包变体排他保存
        assert_eq!(
            fs::read(target.path().join("docs/existing.md")).unwrap(),
            b"local-existing-content"
        );
        let add_variant = conflict_incoming_path("docs/existing.md", "pkg-conf-99");
        assert_eq!(
            fs::read(target.path().join(add_variant)).unwrap(),
            incoming_add
        );

        // 本地已删除文件未静默覆盖原路径，入包变体排他保存
        assert!(!target.path().join("docs/deleted-locally.md").exists());
        let mod_variant = conflict_incoming_path("docs/deleted-locally.md", "pkg-conf-99");
        assert_eq!(
            fs::read(target.path().join(mod_variant)).unwrap(),
            incoming_mod
        );
    }
}
