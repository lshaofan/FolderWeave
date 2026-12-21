//! H07 交付中心、H08 交付差异与多格式报表、H09 项目冻结与完整归档、
//! H12 跨模块检索/报表一致性聚合、H13 十九类节点跨版本入口复核（Q36、Q79、Q94、Q95、Q97、Q139、Q140）。

use crate::archive::{build_zip_bytes, extract_selected_entries, list_zip_entries, ArchiveLimits};
use crate::exchange::{sha256_hex, validate_relative_path, PackageOrigin};
use crate::output_guard::{
    check_output, OutputItem, OutputPolicy, Visibility, REASON_PRIVATE_REFERENCE_LEAK,
    REASON_REVOKED_OR_UNKNOWN_SOURCE,
};
use crate::project::ProjectError;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub const FORMAT_DELIVERY_MANIFEST: &str = "folderweave.delivery";
pub const DELIVERY_SCHEMA_VERSION: u32 = 1;
pub const DELIVERY_MANIFEST_FILENAME: &str = "delivery-manifest.json";
pub const ARCHIVE_MANIFEST_FILENAME: &str = "archive-manifest.json";
pub const FORMAT_ARCHIVE_MANIFEST: &str = "folderweave.project";

/// H07/H08 交付与报表错误码。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DeliveryError {
    AutoSendForbidden,
    PreflightBlocked { reasons: Vec<String> },
    ConfirmationStale,
    InvalidPath { path: String },
    AlreadyExists { path: String },
    InvalidPeriod,
    VerificationFailed { reason: String },
    StorageError { message: String },
}

// ============================================================================
// H07 交付中心（预检、确认摘要校验、排他生成与事后字节核验）
// ============================================================================

/// 交付包输出形态。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OutputMode {
    Folder,
    Zip,
}

/// 交付候选文件条目。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryCandidate {
    pub id: String,
    pub relative_path: String,
    pub source_path: PathBuf,
    pub visibility: Visibility,
    pub authorized: bool,
    pub is_final: bool,
    pub references: Vec<String>,
    pub has_absolute_path: bool,
    pub has_gps: bool,
    pub has_internal_notes: bool,
}

/// 交付包生成请求。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryRequest {
    pub delivery_id: String,
    pub project_id: String,
    pub recipient: String,
    pub purpose: String,
    pub notes: String,
    pub output_mode: OutputMode,
    pub output_name: String,
    pub snapshot_ref: Option<String>,
    pub require_final_only: bool,
    pub allow_internal: bool,
    /// 硬红线：禁止自动发送，恒应为 `false`。
    pub auto_send: bool,
}

/// 交付清单内的单个已校验文件。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryManifestItem {
    pub id: String,
    pub relative_path: String,
    pub sha256: String,
    pub size: u64,
    pub visibility: Visibility,
}

/// H07 交付预检结果（含 `confirmation_digest`，任何来源或可见性变化都将令确认失效）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryPreflightResult {
    pub allowed: bool,
    pub auto_send: bool,
    pub missing_finals: Vec<String>,
    pub duplicate_groups: Vec<Vec<String>>,
    pub filename_conflicts: Vec<String>,
    pub private_blocked_ids: Vec<String>,
    pub revoked_blocked_ids: Vec<String>,
    pub missing_bytes_ids: Vec<String>,
    pub blocked_reasons: Vec<String>,
    pub confirmation_digest: String,
    pub items: Vec<DeliveryManifestItem>,
}

/// 交付包内 `delivery-manifest.json` 持久化结构。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryManifest {
    pub format: String,
    pub schema_version: u32,
    pub delivery_id: String,
    pub project_id: String,
    pub recipient: String,
    pub purpose: String,
    pub notes: String,
    pub output_mode: OutputMode,
    pub auto_send: bool,
    pub snapshot_ref: Option<String>,
    pub confirmation_digest: String,
    pub files: Vec<DeliveryManifestItem>,
}

/// 交付执行记录：可随时重开并逐字节核验当时的交付内容。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryRecord {
    pub manifest: DeliveryManifest,
    pub output_path: PathBuf,
    pub archive_sha256: Option<String>,
}

/// 重开交付记录后的字节核验报告。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryVerificationReport {
    pub delivery_id: String,
    pub verified_files: usize,
    pub matched_all_bytes: bool,
    pub mismatched_paths: Vec<String>,
}

fn push_unique_reason(list: &mut Vec<String>, reason: &str) {
    if !list.iter().any(|existing| existing == reason) {
        list.push(reason.to_owned());
    }
}

fn validate_single_output_name(name: &str) -> Result<(), DeliveryError> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.ends_with(' ')
        || name.ends_with('.')
        || name.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
    {
        return Err(DeliveryError::InvalidPath {
            path: name.to_owned(),
        });
    }
    Ok(())
}

/// H07 交付前统一预检：
/// - 阻断自动发送（`auto_send == true`）；
/// - 检查接收方、非定稿缺失、同哈希重复、目标文件名冲突；
/// - 联动 `crate::output_guard` 阻断直接及多跳私密/撤权来源泄漏；
/// - 基于所有候选来源的真实字节 SHA-256、可见性与授权状态计算 `confirmation_digest`。
pub fn preflight_delivery(
    request: &DeliveryRequest,
    candidates: &[DeliveryCandidate],
) -> DeliveryPreflightResult {
    let mut blocked_reasons = Vec::new();
    let mut missing_finals = Vec::new();
    let mut filename_conflicts = Vec::new();
    let mut private_blocked_ids = Vec::new();
    let mut revoked_blocked_ids = Vec::new();
    let mut missing_bytes_ids = Vec::new();

    if request.auto_send {
        push_unique_reason(&mut blocked_reasons, "AUTO_SEND_FORBIDDEN");
    }
    if request.recipient.trim().is_empty() {
        push_unique_reason(&mut blocked_reasons, "MISSING_RECIPIENT");
    }
    if validate_single_output_name(&request.output_name).is_err() {
        push_unique_reason(&mut blocked_reasons, "INVALID_OUTPUT_NAME");
    }

    // 通过统一输出守卫检查多跳私密/撤权引用。
    let output_items: Vec<OutputItem> = candidates
        .iter()
        .map(|c| OutputItem {
            id: c.id.clone(),
            label: c.relative_path.clone(),
            visibility: c.visibility,
            references: c.references.clone(),
            authorized: c.authorized,
            has_absolute_path: c.has_absolute_path,
            has_gps: c.has_gps,
            has_internal_notes: c.has_internal_notes,
            is_final: c.is_final,
        })
        .collect();
    let selected_ids: Vec<String> = candidates.iter().map(|c| c.id.clone()).collect();
    let policy = OutputPolicy {
        allow_internal: request.allow_internal,
        allow_private: false,
        strip_absolute_path: true,
        strip_gps: true,
        strip_internal_notes: true,
        require_final_only: false,
    };
    let guard_check = check_output(&selected_ids, &output_items, &policy, false);
    for reason in &guard_check.blocked_reasons {
        if reason == REASON_PRIVATE_REFERENCE_LEAK {
            push_unique_reason(&mut blocked_reasons, "PRIVATE_SOURCE_BLOCKED");
        } else if reason == REASON_REVOKED_OR_UNKNOWN_SOURCE {
            push_unique_reason(&mut blocked_reasons, "REVOKED_SOURCE_BLOCKED");
        } else {
            push_unique_reason(&mut blocked_reasons, reason);
        }
    }

    let mut seen_rel_paths: HashSet<String> = HashSet::new();
    let mut by_hash: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut manifest_items = Vec::new();
    let mut digest_lines: Vec<String> = Vec::new();

    for cand in candidates {
        if !cand.authorized {
            revoked_blocked_ids.push(cand.id.clone());
            push_unique_reason(&mut blocked_reasons, "REVOKED_SOURCE_BLOCKED");
        }
        if cand.visibility == Visibility::Private {
            private_blocked_ids.push(cand.id.clone());
            push_unique_reason(&mut blocked_reasons, "PRIVATE_SOURCE_BLOCKED");
        }
        if cand.visibility == Visibility::Internal && !request.allow_internal {
            private_blocked_ids.push(cand.id.clone());
            push_unique_reason(&mut blocked_reasons, "INTERNAL_SOURCE_NOT_ALLOWED");
        }
        if request.require_final_only && !cand.is_final {
            missing_finals.push(cand.relative_path.clone());
            push_unique_reason(&mut blocked_reasons, "MISSING_FINALS");
        }

        if validate_relative_path(&cand.relative_path).is_err()
            || cand.relative_path == DELIVERY_MANIFEST_FILENAME
        {
            filename_conflicts.push(cand.relative_path.clone());
            push_unique_reason(&mut blocked_reasons, "INVALID_DELIVERY_PATH");
        } else {
            let norm_key = cand.relative_path.to_ascii_lowercase();
            if !seen_rel_paths.insert(norm_key) {
                filename_conflicts.push(cand.relative_path.clone());
                push_unique_reason(&mut blocked_reasons, "FILENAME_CONFLICT");
            }
        }

        let (file_hash, file_size) = match fs::symlink_metadata(&cand.source_path) {
            Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => {
                match fs::read(&cand.source_path) {
                    Ok(bytes) => {
                        let hash = sha256_hex(&bytes);
                        let size = bytes.len() as u64;
                        by_hash
                            .entry(hash.clone())
                            .or_default()
                            .push(cand.relative_path.clone());
                        manifest_items.push(DeliveryManifestItem {
                            id: cand.id.clone(),
                            relative_path: cand.relative_path.clone(),
                            sha256: hash.clone(),
                            size,
                            visibility: cand.visibility,
                        });
                        (hash, size)
                    }
                    Err(_) => {
                        missing_bytes_ids.push(cand.id.clone());
                        push_unique_reason(&mut blocked_reasons, "MISSING_SOURCE_BYTES");
                        ("MISSING".to_owned(), 0)
                    }
                }
            }
            _ => {
                missing_bytes_ids.push(cand.id.clone());
                push_unique_reason(&mut blocked_reasons, "MISSING_SOURCE_BYTES");
                ("MISSING".to_owned(), 0)
            }
        };

        digest_lines.push(format!(
            "{}|{}|{:?}|{}|{}|{}|{}",
            cand.id,
            cand.relative_path,
            cand.visibility,
            cand.authorized,
            cand.is_final,
            file_hash,
            file_size
        ));
    }

    let mut duplicate_groups = Vec::new();
    for paths in by_hash.into_values() {
        if paths.len() > 1 {
            duplicate_groups.push(paths);
            push_unique_reason(&mut blocked_reasons, "DUPLICATE_FILES");
        }
    }

    digest_lines.sort();
    let digest_input = format!(
        "recipient={}\nmode={:?}\nallow_internal={}\nrequire_final={}\n{}",
        request.recipient.trim(),
        request.output_mode,
        request.allow_internal,
        request.require_final_only,
        digest_lines.join("\n")
    );
    let confirmation_digest = sha256_hex(digest_input.as_bytes());
    manifest_items.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));

    DeliveryPreflightResult {
        allowed: blocked_reasons.is_empty(),
        auto_send: false,
        missing_finals,
        duplicate_groups,
        filename_conflicts,
        private_blocked_ids,
        revoked_blocked_ids,
        missing_bytes_ids,
        blocked_reasons,
        confirmation_digest,
        items: manifest_items,
    }
}

/// H07 生成交付包（文件夹或 ZIP）：
/// - 执行前再次计算确认摘要；若预检后任意源文件字节或可见性/授权状态发生变化，
///   立即使确认失效并返回 `DeliveryError::ConfirmationStale`，零写入；
/// - 强制使用排他无覆盖写入（`create_new(true)`），绝不覆盖已有交付包；
/// - 输出 `delivery-manifest.json`、可选快照引用与 `DeliveryRecord`。
pub fn build_delivery_package(
    request: &DeliveryRequest,
    candidates: &[DeliveryCandidate],
    preflight: &DeliveryPreflightResult,
    dest_dir: &Path,
) -> Result<DeliveryRecord, DeliveryError> {
    if request.auto_send {
        return Err(DeliveryError::AutoSendForbidden);
    }
    if !preflight.allowed {
        return Err(DeliveryError::PreflightBlocked {
            reasons: preflight.blocked_reasons.clone(),
        });
    }
    validate_single_output_name(&request.output_name)?;

    // 二次实时复检：防止预检通过后、正式打包前来源内容或可见性发生漂移。
    let fresh = preflight_delivery(request, candidates);
    if !fresh.allowed || fresh.confirmation_digest != preflight.confirmation_digest {
        return Err(DeliveryError::ConfirmationStale);
    }

    let dir_meta = fs::symlink_metadata(dest_dir).map_err(|e| DeliveryError::StorageError {
        message: e.to_string(),
    })?;
    if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
        return Err(DeliveryError::InvalidPath {
            path: dest_dir.display().to_string(),
        });
    }

    let manifest = DeliveryManifest {
        format: FORMAT_DELIVERY_MANIFEST.to_owned(),
        schema_version: DELIVERY_SCHEMA_VERSION,
        delivery_id: request.delivery_id.clone(),
        project_id: request.project_id.clone(),
        recipient: request.recipient.clone(),
        purpose: request.purpose.clone(),
        notes: request.notes.clone(),
        output_mode: request.output_mode,
        auto_send: false,
        snapshot_ref: request.snapshot_ref.clone(),
        confirmation_digest: fresh.confirmation_digest.clone(),
        files: fresh.items.clone(),
    };
    let manifest_bytes =
        serde_json::to_vec_pretty(&manifest).map_err(|e| DeliveryError::StorageError {
            message: e.to_string(),
        })?;

    let cand_by_rel: HashMap<&str, &DeliveryCandidate> = candidates
        .iter()
        .map(|c| (c.relative_path.as_str(), c))
        .collect();

    // 先在内存中读取并二次校验每一个待交付文件的精确字节，确保期间未发生篡改。
    let mut verified_payloads: Vec<(String, Vec<u8>)> = Vec::with_capacity(manifest.files.len());
    for item in &manifest.files {
        let Some(&cand) = cand_by_rel.get(item.relative_path.as_str()) else {
            return Err(DeliveryError::ConfirmationStale);
        };
        let bytes = fs::read(&cand.source_path).map_err(|_| DeliveryError::ConfirmationStale)?;
        if bytes.len() as u64 != item.size || sha256_hex(&bytes) != item.sha256 {
            return Err(DeliveryError::ConfirmationStale);
        }
        verified_payloads.push((item.relative_path.clone(), bytes));
    }

    match request.output_mode {
        OutputMode::Folder => {
            let out_folder = dest_dir.join(&request.output_name);
            if fs::symlink_metadata(&out_folder).is_ok() {
                return Err(DeliveryError::AlreadyExists {
                    path: out_folder.display().to_string(),
                });
            }
            fs::create_dir(&out_folder).map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    DeliveryError::AlreadyExists {
                        path: out_folder.display().to_string(),
                    }
                } else {
                    DeliveryError::StorageError {
                        message: e.to_string(),
                    }
                }
            })?;

            // 排他写入清单与所有文件
            let write_exclusive = |rel: &str, data: &[u8]| -> Result<(), DeliveryError> {
                let target = out_folder.join(rel);
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(|e| DeliveryError::StorageError {
                        message: e.to_string(),
                    })?;
                }
                let mut f = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&target)
                    .map_err(|e| {
                        if e.kind() == std::io::ErrorKind::AlreadyExists {
                            DeliveryError::AlreadyExists {
                                path: rel.to_owned(),
                            }
                        } else {
                            DeliveryError::StorageError {
                                message: e.to_string(),
                            }
                        }
                    })?;
                f.write_all(data).and_then(|()| f.sync_all()).map_err(|e| {
                    DeliveryError::StorageError {
                        message: e.to_string(),
                    }
                })
            };

            write_exclusive(DELIVERY_MANIFEST_FILENAME, &manifest_bytes)?;
            for (rel, bytes) in &verified_payloads {
                write_exclusive(rel, bytes)?;
            }

            Ok(DeliveryRecord {
                manifest,
                output_path: out_folder,
                archive_sha256: None,
            })
        }
        OutputMode::Zip => {
            let zip_name = if request.output_name.ends_with(".zip") {
                request.output_name.clone()
            } else {
                format!("{}.zip", request.output_name)
            };
            let out_zip = dest_dir.join(&zip_name);
            if fs::symlink_metadata(&out_zip).is_ok() {
                return Err(DeliveryError::AlreadyExists {
                    path: out_zip.display().to_string(),
                });
            }

            let mut entries: Vec<(&str, &[u8])> = Vec::with_capacity(verified_payloads.len() + 1);
            entries.push((DELIVERY_MANIFEST_FILENAME, manifest_bytes.as_slice()));
            for (rel, bytes) in &verified_payloads {
                entries.push((rel.as_str(), bytes.as_slice()));
            }
            let zip_bytes = build_zip_bytes(&entries).map_err(|e| DeliveryError::StorageError {
                message: format!("{e:?}"),
            })?;
            let archive_hash = sha256_hex(&zip_bytes);

            let mut f = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&out_zip)
                .map_err(|e| {
                    if e.kind() == std::io::ErrorKind::AlreadyExists {
                        DeliveryError::AlreadyExists {
                            path: out_zip.display().to_string(),
                        }
                    } else {
                        DeliveryError::StorageError {
                            message: e.to_string(),
                        }
                    }
                })?;
            f.write_all(&zip_bytes)
                .and_then(|()| f.sync_all())
                .map_err(|e| {
                    let _ = fs::remove_file(&out_zip);
                    DeliveryError::StorageError {
                        message: e.to_string(),
                    }
                })?;

            Ok(DeliveryRecord {
                manifest,
                output_path: out_zip,
                archive_sha256: Some(archive_hash),
            })
        }
    }
}

/// H07 重开交付记录并逐字节核验当时的交付文件 SHA-256。
pub fn verify_delivery_record(
    record: &DeliveryRecord,
) -> Result<DeliveryVerificationReport, DeliveryError> {
    let mut mismatched_paths = Vec::new();

    match record.manifest.output_mode {
        OutputMode::Folder => {
            let manifest_disk = fs::read(record.output_path.join(DELIVERY_MANIFEST_FILENAME))
                .map_err(|e| DeliveryError::VerificationFailed {
                    reason: format!("missing manifest: {e}"),
                })?;
            let parsed: DeliveryManifest = serde_json::from_slice(&manifest_disk).map_err(|e| {
                DeliveryError::VerificationFailed {
                    reason: format!("invalid manifest: {e}"),
                }
            })?;
            if parsed.confirmation_digest != record.manifest.confirmation_digest {
                mismatched_paths.push(DELIVERY_MANIFEST_FILENAME.to_owned());
            }
            for item in &record.manifest.files {
                let p = record.output_path.join(&item.relative_path);
                match fs::read(&p) {
                    Ok(bytes)
                        if bytes.len() as u64 == item.size && sha256_hex(&bytes) == item.sha256 => {
                    }
                    _ => mismatched_paths.push(item.relative_path.clone()),
                }
            }
        }
        OutputMode::Zip => {
            let zip_bytes =
                fs::read(&record.output_path).map_err(|e| DeliveryError::VerificationFailed {
                    reason: format!("missing zip: {e}"),
                })?;
            if let Some(expected_zip_hash) = &record.archive_sha256 {
                if sha256_hex(&zip_bytes) != *expected_zip_hash {
                    mismatched_paths.push(record.output_path.display().to_string());
                }
            }
            let limits = ArchiveLimits::default();
            let entries =
                list_zip_entries(&zip_bytes).map_err(|e| DeliveryError::VerificationFailed {
                    reason: format!("invalid zip: {e:?}"),
                })?;
            let names: Vec<&str> = entries
                .iter()
                .filter(|e| !e.is_dir)
                .map(|e| e.name.as_str())
                .collect();
            let tmp = tempfile::tempdir().map_err(|e| DeliveryError::StorageError {
                message: e.to_string(),
            })?;
            extract_selected_entries(&zip_bytes, &names, tmp.path(), &limits).map_err(|e| {
                DeliveryError::VerificationFailed {
                    reason: format!("extract failed: {e:?}"),
                }
            })?;
            for item in &record.manifest.files {
                let p = tmp.path().join(&item.relative_path);
                match fs::read(&p) {
                    Ok(bytes)
                        if bytes.len() as u64 == item.size && sha256_hex(&bytes) == item.sha256 => {
                    }
                    _ => mismatched_paths.push(item.relative_path.clone()),
                }
            }
        }
    }

    Ok(DeliveryVerificationReport {
        delivery_id: record.manifest.delivery_id.clone(),
        verified_files: record.manifest.files.len(),
        matched_all_bytes: mismatched_paths.is_empty(),
        mismatched_paths,
    })
}

// ============================================================================
// H08 交付差异、增量交付清单、签收表与五种格式报表
// ============================================================================

/// H08 两次交付间的差异摘要（显式标注 `PackageOrigin::DeliveryDiff`，严禁替代项目增量包）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryDiff {
    pub origin: PackageOrigin,
    pub from_delivery_id: String,
    pub to_delivery_id: String,
    pub added: Vec<DeliveryManifestItem>,
    pub modified: Vec<DeliveryManifestItem>,
    pub removed: Vec<DeliveryManifestItem>,
    pub can_substitute_project_incremental: bool,
}

/// 对比前后两次交付清单，生成交付差异（带 `PackageOrigin::DeliveryDiff` 不可替代标记）。
pub fn diff_deliveries(prev: &DeliveryManifest, curr: &DeliveryManifest) -> DeliveryDiff {
    let prev_map: BTreeMap<&str, &DeliveryManifestItem> = prev
        .files
        .iter()
        .map(|f| (f.relative_path.as_str(), f))
        .collect();
    let curr_map: BTreeMap<&str, &DeliveryManifestItem> = curr
        .files
        .iter()
        .map(|f| (f.relative_path.as_str(), f))
        .collect();

    let mut added = Vec::new();
    let mut modified = Vec::new();
    let mut removed = Vec::new();

    for (path, curr_item) in &curr_map {
        match prev_map.get(path) {
            None => added.push((*curr_item).clone()),
            Some(prev_item) if prev_item.sha256 != curr_item.sha256 => {
                modified.push((*curr_item).clone());
            }
            Some(_) => {}
        }
    }
    for (path, prev_item) in &prev_map {
        if !curr_map.contains_key(path) {
            removed.push((*prev_item).clone());
        }
    }

    DeliveryDiff {
        origin: PackageOrigin::DeliveryDiff,
        from_delivery_id: prev.delivery_id.clone(),
        to_delivery_id: curr.delivery_id.clone(),
        added,
        modified,
        removed,
        can_substitute_project_incremental: false,
    }
}

/// 签收状态。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SignoffStatus {
    Pending,
    Signed,
    Rejected,
}

/// 签收表条目。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignoffRow {
    pub relative_path: String,
    pub sha256: String,
    pub size: u64,
    pub status: SignoffStatus,
}

/// 结构化签收表。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignoffSheet {
    pub delivery_id: String,
    pub recipient: String,
    pub purpose: String,
    pub items: Vec<SignoffRow>,
    pub status: SignoffStatus,
}

/// 根据交付记录生成结构化签收表。
pub fn generate_signoff_sheet(record: &DeliveryRecord) -> SignoffSheet {
    let items = record
        .manifest
        .files
        .iter()
        .map(|f| SignoffRow {
            relative_path: f.relative_path.clone(),
            sha256: f.sha256.clone(),
            size: f.size,
            status: SignoffStatus::Pending,
        })
        .collect();
    SignoffSheet {
        delivery_id: record.manifest.delivery_id.clone(),
        recipient: record.manifest.recipient.clone(),
        purpose: record.manifest.purpose.clone(),
        items,
        status: SignoffStatus::Pending,
    }
}

/// 报表周期（周报、月报、自选周期）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReportPeriod {
    Weekly,
    Monthly,
    Custom { from: String, to: String },
}

impl ReportPeriod {
    pub fn label(&self) -> String {
        match self {
            Self::Weekly => "weekly".to_owned(),
            Self::Monthly => "monthly".to_owned(),
            Self::Custom { from, to } => format!("custom({from}..{to})"),
        }
    }
}

/// 报表输出格式（与 `tests/delivery-crypto-v1.json` 的 `reportFormats` 逐一对应）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportFormat {
    Csv,
    Markdown,
    Html,
    ExcelXml,
    PdfSummary,
}

impl ReportFormat {
    pub const ALL: [Self; 5] = [
        Self::Csv,
        Self::Markdown,
        Self::Html,
        Self::ExcelXml,
        Self::PdfSummary,
    ];
}

/// 报表汇总源条目。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportItem {
    pub id: String,
    pub module: String,
    pub title: String,
    pub space_id: String,
    pub visibility: Visibility,
    pub authorized: bool,
    pub recorded_at: String,
    pub status: String,
    pub sha256: Option<String>,
    pub original_bytes_present: bool,
}

/// 报表生成请求。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportRequest {
    pub title: String,
    pub space_id: String,
    pub period: ReportPeriod,
    pub format: ReportFormat,
}

/// 报表生成产物。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedReport {
    pub format: ReportFormat,
    pub period: ReportPeriod,
    pub included_count: usize,
    pub excluded_private_count: usize,
    pub excluded_revoked_count: usize,
    pub excluded_other_space_count: usize,
    pub missing_bytes_count: usize,
    /// 硬红线：只要存在缺少原字节的记录，绝不声称可复现（恒为 `false`）。
    pub reproducible: bool,
    pub content: String,
}

fn csv_escape(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_owned()
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn pdf_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            _ => out.push('?'),
        }
    }
    out
}

/// H08 生成全场景报表（CSV / Markdown / HTML / ExcelXml / PdfSummary）：
/// - 严格隔离空间并剔除全部 `Private` 来源与未授权/已撤权来源，任何格式均不泄漏；
/// - 缺失原字节（`original_bytes_present == false`）时强制 `reproducible = false`，文本中也显式标记不可复现。
pub fn generate_report(
    request: &ReportRequest,
    items: &[ReportItem],
) -> Result<GeneratedReport, DeliveryError> {
    if let ReportPeriod::Custom { from, to } = &request.period {
        if from.trim().is_empty() || to.trim().is_empty() || from.trim() > to.trim() {
            return Err(DeliveryError::InvalidPeriod);
        }
    }

    let mut included: Vec<&ReportItem> = Vec::new();
    let mut excluded_private_count = 0usize;
    let mut excluded_revoked_count = 0usize;
    let mut excluded_other_space_count = 0usize;

    for item in items {
        if item.space_id != request.space_id {
            excluded_other_space_count += 1;
            continue;
        }
        if !item.authorized {
            excluded_revoked_count += 1;
            continue;
        }
        if item.visibility == Visibility::Private {
            excluded_private_count += 1;
            continue;
        }
        if let ReportPeriod::Custom { from, to } = &request.period {
            if item.recorded_at.as_str() < from.as_str() || item.recorded_at.as_str() > to.as_str()
            {
                continue;
            }
        }
        included.push(item);
    }

    let missing_bytes_count = included
        .iter()
        .filter(|item| !item.original_bytes_present)
        .count();
    let reproducible = missing_bytes_count == 0;
    let repro_label = if reproducible {
        "reproducible"
    } else {
        "not_reproducible_missing_bytes"
    };
    let period_label = request.period.label();

    let content = match request.format {
        ReportFormat::Csv => {
            let mut lines = vec![
                format!(
                    "# title={},period={},reproducibility={}",
                    csv_escape(&request.title),
                    csv_escape(&period_label),
                    repro_label
                ),
                "id,module,title,recorded_at,status,sha256,original_bytes_present".to_owned(),
            ];
            for item in &included {
                lines.push(format!(
                    "{},{},{},{},{},{},{}",
                    csv_escape(&item.id),
                    csv_escape(&item.module),
                    csv_escape(&item.title),
                    csv_escape(&item.recorded_at),
                    csv_escape(&item.status),
                    csv_escape(item.sha256.as_deref().unwrap_or("")),
                    item.original_bytes_present
                ));
            }
            lines.join("\n")
        }
        ReportFormat::Markdown => {
            let mut out = String::new();
            out.push_str(&format!("# {}\n\n", request.title));
            out.push_str(&format!(
                "- Period: `{period_label}`\n- Reproducibility: `{repro_label}`\n- Included: `{}`\n\n",
                included.len()
            ));
            out.push_str("| ID | Module | Title | Date | Status | Bytes Present |\n");
            out.push_str("| --- | --- | --- | --- | --- | --- |\n");
            for item in &included {
                out.push_str(&format!(
                    "| {} | {} | {} | {} | {} | {} |\n",
                    item.id,
                    item.module,
                    item.title.replace('|', "\\|"),
                    item.recorded_at,
                    item.status,
                    item.original_bytes_present
                ));
            }
            out
        }
        ReportFormat::Html => {
            let mut out = String::new();
            out.push_str("<!DOCTYPE html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\">");
            out.push_str(&format!(
                "<title>{}</title></head><body>",
                xml_escape(&request.title)
            ));
            out.push_str(&format!("<h1>{}</h1>", xml_escape(&request.title)));
            out.push_str(&format!(
                "<p data-period=\"{}\" data-reproducible=\"{}\">Period: {} | Status: {}</p>",
                xml_escape(&period_label),
                reproducible,
                xml_escape(&period_label),
                repro_label
            ));
            out.push_str("<table><thead><tr><th>ID</th><th>Module</th><th>Title</th><th>Date</th><th>Status</th><th>Bytes</th></tr></thead><tbody>");
            for item in &included {
                out.push_str(&format!(
                    "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                    xml_escape(&item.id),
                    xml_escape(&item.module),
                    xml_escape(&item.title),
                    xml_escape(&item.recorded_at),
                    xml_escape(&item.status),
                    item.original_bytes_present
                ));
            }
            out.push_str("</tbody></table></body></html>");
            out
        }
        ReportFormat::ExcelXml => {
            let mut out = String::new();
            out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
            out.push_str("<Workbook xmlns=\"urn:schemas-microsoft-com:office:spreadsheet\" xmlns:ss=\"urn:schemas-microsoft-com:office:spreadsheet\">\n");
            out.push_str(&format!(
                "<Worksheet ss:Name=\"{}\"><Table>\n",
                xml_escape(&request.title.chars().take(31).collect::<String>())
            ));
            out.push_str(&format!(
                "<Row><Cell><Data ss:Type=\"String\">Period</Data></Cell><Cell><Data ss:Type=\"String\">{}</Data></Cell><Cell><Data ss:Type=\"String\">Reproducibility</Data></Cell><Cell><Data ss:Type=\"String\">{}</Data></Cell></Row>\n",
                xml_escape(&period_label),
                repro_label
            ));
            out.push_str("<Row><Cell><Data ss:Type=\"String\">ID</Data></Cell><Cell><Data ss:Type=\"String\">Module</Data></Cell><Cell><Data ss:Type=\"String\">Title</Data></Cell><Cell><Data ss:Type=\"String\">Date</Data></Cell><Cell><Data ss:Type=\"String\">Status</Data></Cell></Row>\n");
            for item in &included {
                out.push_str(&format!(
                    "<Row><Cell><Data ss:Type=\"String\">{}</Data></Cell><Cell><Data ss:Type=\"String\">{}</Data></Cell><Cell><Data ss:Type=\"String\">{}</Data></Cell><Cell><Data ss:Type=\"String\">{}</Data></Cell><Cell><Data ss:Type=\"String\">{}</Data></Cell></Row>\n",
                    xml_escape(&item.id),
                    xml_escape(&item.module),
                    xml_escape(&item.title),
                    xml_escape(&item.recorded_at),
                    xml_escape(&item.status),
                ));
            }
            out.push_str("</Table></Worksheet></Workbook>");
            out
        }
        ReportFormat::PdfSummary => {
            let mut text_stream = String::new();
            text_stream.push_str("BT /F1 12 Tf 40 760 Td ");
            text_stream.push_str(&format!(
                "({} | period={} | {}) Tj ",
                pdf_escape(&request.title),
                pdf_escape(&period_label),
                repro_label
            ));
            for item in &included {
                text_stream.push_str(&format!(
                    "0 -16 Td ({} [{}] {} - {} bytes={}) Tj ",
                    pdf_escape(&item.id),
                    pdf_escape(&item.module),
                    pdf_escape(&item.title),
                    pdf_escape(&item.status),
                    item.original_bytes_present
                ));
            }
            text_stream.push_str("ET");
            format!(
                "%PDF-1.4\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >> endobj\n4 0 obj << /Length {} >> stream\n{}\nendstream endobj\n%%EOF",
                text_stream.len(),
                text_stream
            )
        }
    };

    Ok(GeneratedReport {
        format: request.format,
        period: request.period.clone(),
        included_count: included.len(),
        excluded_private_count,
        excluded_revoked_count,
        excluded_other_space_count,
        missing_bytes_count,
        reproducible,
        content,
    })
}

// ============================================================================
// H09 项目冻结与完整归档（空环境逐字节复原）
// ============================================================================

/// H09 归档前预检输入。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchivePreflightState {
    pub unresolved_tasks: Vec<String>,
    pub unresolved_reviews: Vec<String>,
    pub external_space_dependencies: Vec<String>,
    pub broken_links: Vec<String>,
}

/// H09 归档预检报告。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchivePreflightReport {
    pub ready_without_warnings: bool,
    pub unresolved_tasks: Vec<String>,
    pub unresolved_reviews: Vec<String>,
    pub external_space_dependencies: Vec<String>,
    pub broken_links: Vec<String>,
    pub warnings: Vec<String>,
}

/// H09 检查未完成任务、未闭环审查、失联项与跨空间外部依赖。
pub fn preflight_archive(state: &ArchivePreflightState) -> ArchivePreflightReport {
    let mut warnings = Vec::new();
    if !state.unresolved_tasks.is_empty() {
        warnings.push(format!("UNRESOLVED_TASKS:{}", state.unresolved_tasks.len()));
    }
    if !state.unresolved_reviews.is_empty() {
        warnings.push(format!(
            "UNRESOLVED_REVIEWS:{}",
            state.unresolved_reviews.len()
        ));
    }
    if !state.external_space_dependencies.is_empty() {
        warnings.push(format!(
            "EXTERNAL_SPACE_DEPENDENCIES:{}",
            state.external_space_dependencies.len()
        ));
    }
    if !state.broken_links.is_empty() {
        warnings.push(format!("BROKEN_LINKS:{}", state.broken_links.len()));
    }

    ArchivePreflightReport {
        ready_without_warnings: warnings.is_empty(),
        unresolved_tasks: state.unresolved_tasks.clone(),
        unresolved_reviews: state.unresolved_reviews.clone(),
        external_space_dependencies: state.external_space_dependencies.clone(),
        broken_links: state.broken_links.clone(),
        warnings,
    }
}

/// H09 项目冻结守卫：
/// - `freeze()` 阻断所有织档内部写入（`ensure_writable()` 返回 `Err(ProjectError::ReadOnly)`）；
/// - `unfreeze()` 恢复织档可写；
/// - 整个过程绝不修改操作系统文件权限（`os_permissions_modified` 恒为 `false`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectFreezeGuard {
    pub project_id: String,
    pub frozen: bool,
    pub os_permissions_modified: bool,
}

impl ProjectFreezeGuard {
    pub fn new(project_id: impl Into<String>) -> Self {
        Self {
            project_id: project_id.into(),
            frozen: false,
            os_permissions_modified: false,
        }
    }

    pub fn freeze(&mut self) {
        self.frozen = true;
        self.os_permissions_modified = false;
    }

    pub fn unfreeze(&mut self) {
        self.frozen = false;
        self.os_permissions_modified = false;
    }

    pub fn ensure_writable(&self) -> Result<(), ProjectError> {
        if self.frozen {
            return Err(ProjectError::ReadOnly);
        }
        Ok(())
    }
}

/// 完整归档内的单文件记录。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveFileRecord {
    pub relative_path: String,
    pub sha256: String,
    pub size: u64,
}

/// H09 完整归档清单。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FullArchiveManifest {
    pub format: String,
    pub schema_version: u32,
    pub archive_id: String,
    pub project_id: String,
    pub files: Vec<ArchiveFileRecord>,
}

fn collect_files_recursive(
    base: &Path,
    current: &Path,
    out: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), ProjectError> {
    let mut entries: Vec<_> = fs::read_dir(current)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            return Err(ProjectError::InvalidProject);
        }
        if meta.is_dir() {
            collect_files_recursive(base, &path, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(base)
                .map_err(|_| ProjectError::InvalidProject)?;
            let rel_str = rel
                .iter()
                .map(|part| part.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            validate_relative_path(&rel_str)?;
            let bytes = fs::read(&path)?;
            out.push((rel_str, bytes));
        }
    }
    Ok(())
}

/// H09 生成可独立复原的完整项目归档包（排他写入，绝不覆盖已有归档文件）。
pub fn create_full_archive(
    project_id: &str,
    source_root: &Path,
    archive_dest_dir: &Path,
    archive_filename: &str,
) -> Result<(PathBuf, FullArchiveManifest), ProjectError> {
    if project_id.trim().is_empty()
        || archive_filename.is_empty()
        || archive_filename.contains(['/', '\\'])
    {
        return Err(ProjectError::InvalidName);
    }
    let src_meta = fs::symlink_metadata(source_root)?;
    if src_meta.file_type().is_symlink() || !src_meta.is_dir() {
        return Err(ProjectError::InvalidProject);
    }
    let dst_meta = fs::symlink_metadata(archive_dest_dir)?;
    if dst_meta.file_type().is_symlink() || !dst_meta.is_dir() {
        return Err(ProjectError::InvalidProject);
    }

    let mut collected = Vec::new();
    collect_files_recursive(source_root, source_root, &mut collected)?;
    collected.sort_by(|a, b| a.0.cmp(&b.0));

    let files: Vec<ArchiveFileRecord> = collected
        .iter()
        .map(|(rel, bytes)| ArchiveFileRecord {
            relative_path: rel.clone(),
            sha256: sha256_hex(bytes),
            size: bytes.len() as u64,
        })
        .collect();

    let manifest = FullArchiveManifest {
        format: FORMAT_ARCHIVE_MANIFEST.to_owned(),
        schema_version: 1,
        archive_id: format!("arch-{}", Uuid::new_v4()),
        project_id: project_id.to_owned(),
        files,
    };
    let manifest_bytes =
        serde_json::to_vec_pretty(&manifest).map_err(|_| ProjectError::StorageError)?;

    let mut zip_entries_owned: Vec<(String, Vec<u8>)> = Vec::with_capacity(collected.len() + 1);
    zip_entries_owned.push((ARCHIVE_MANIFEST_FILENAME.to_owned(), manifest_bytes));
    for (rel, bytes) in collected {
        zip_entries_owned.push((format!("files/{rel}"), bytes));
    }
    let zip_refs: Vec<(&str, &[u8])> = zip_entries_owned
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_slice()))
        .collect();
    let zip_bytes = build_zip_bytes(&zip_refs)?;

    let out_path = archive_dest_dir.join(archive_filename);
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&out_path)
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                ProjectError::AlreadyExists
            } else {
                e.into()
            }
        })?;
    if let Err(err) = f.write_all(&zip_bytes).and_then(|()| f.sync_all()) {
        drop(f);
        let _ = fs::remove_file(&out_path);
        return Err(err.into());
    }

    Ok((out_path, manifest))
}

/// H09 在全新空环境中逐字节复原完整归档包并校验每一个文件 SHA-256。
pub fn restore_full_archive_in_empty_env(
    archive_path: &Path,
    empty_target_dir: &Path,
) -> Result<FullArchiveManifest, ProjectError> {
    let target_meta = fs::symlink_metadata(empty_target_dir)?;
    if target_meta.file_type().is_symlink() || !target_meta.is_dir() {
        return Err(ProjectError::InvalidProject);
    }
    if fs::read_dir(empty_target_dir)?.next().is_some() {
        return Err(ProjectError::AlreadyExists);
    }

    let zip_bytes = fs::read(archive_path)?;
    let limits = ArchiveLimits::default();
    let entries = list_zip_entries(&zip_bytes)?;
    let names: Vec<&str> = entries
        .iter()
        .filter(|e| !e.is_dir)
        .map(|e| e.name.as_str())
        .collect();

    let staging = tempfile::tempdir().map_err(|_| ProjectError::StorageError)?;
    extract_selected_entries(&zip_bytes, &names, staging.path(), &limits)?;

    let manifest_raw = fs::read(staging.path().join(ARCHIVE_MANIFEST_FILENAME))
        .map_err(|_| ProjectError::InvalidProject)?;
    let manifest: FullArchiveManifest =
        serde_json::from_slice(&manifest_raw).map_err(|_| ProjectError::InvalidProject)?;
    if manifest.format != FORMAT_ARCHIVE_MANIFEST || manifest.schema_version != 1 {
        return Err(ProjectError::InvalidProject);
    }

    // 校验所有条目字节与 SHA-256，确保全部完整再落盘到空环境
    let mut verified: Vec<(String, Vec<u8>)> = Vec::with_capacity(manifest.files.len());
    for file_rec in &manifest.files {
        validate_relative_path(&file_rec.relative_path)?;
        let staged_file = staging.path().join("files").join(&file_rec.relative_path);
        let bytes = fs::read(&staged_file).map_err(|_| ProjectError::InvalidProject)?;
        if bytes.len() as u64 != file_rec.size || sha256_hex(&bytes) != file_rec.sha256 {
            return Err(ProjectError::InvalidProject);
        }
        verified.push((file_rec.relative_path.clone(), bytes));
    }

    for (rel, bytes) in verified {
        let dest = empty_target_dir.join(&rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&dest)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
    }

    Ok(manifest)
}

// ============================================================================
// H12 跨模块聚合索引（8 模块 Ctrl/Cmd+K 与报表零偏差）
// H13 19 类规范节点入口复核（零占位）
// ============================================================================

/// H12 全部 8 个跨模块检索与报表聚合模块（与 `tests/delivery-crypto-v1.json` 严格一致）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrossModuleKind {
    Versions,
    Reviews,
    Library,
    Knowledge,
    BackupHealth,
    Delivery,
    Timeline,
    Workbench,
}

impl CrossModuleKind {
    pub const ALL: [Self; 8] = [
        Self::Versions,
        Self::Reviews,
        Self::Library,
        Self::Knowledge,
        Self::BackupHealth,
        Self::Delivery,
        Self::Timeline,
        Self::Workbench,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Versions => "versions",
            Self::Reviews => "reviews",
            Self::Library => "library",
            Self::Knowledge => "knowledge",
            Self::BackupHealth => "backup_health",
            Self::Delivery => "delivery",
            Self::Timeline => "timeline",
            Self::Workbench => "workbench",
        }
    }
}

/// H13 / Q36 全部 19 类规范节点类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeEntryKind {
    Project,
    Folder,
    File,
    FileReference,
    FolderReference,
    VersionGroup,
    Topic,
    Text,
    StickyNote,
    Image,
    Video,
    Audio,
    WebLink,
    Task,
    Knowledge,
    Library,
    SourceExcerpt,
    CanvasReference,
    GroupContainer,
}

impl NodeEntryKind {
    pub const ALL: [Self; 19] = [
        Self::Project,
        Self::Folder,
        Self::File,
        Self::FileReference,
        Self::FolderReference,
        Self::VersionGroup,
        Self::Topic,
        Self::Text,
        Self::StickyNote,
        Self::Image,
        Self::Video,
        Self::Audio,
        Self::WebLink,
        Self::Task,
        Self::Knowledge,
        Self::Library,
        Self::SourceExcerpt,
        Self::CanvasReference,
        Self::GroupContainer,
    ];

    pub fn requires_album_visibility(self) -> bool {
        matches!(self, Self::Image | Self::Video)
    }
}

/// 跨模块单条索引记录。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrossModuleRecord {
    pub id: String,
    pub module: CrossModuleKind,
    pub title: String,
    pub space_id: String,
    pub visibility: Visibility,
    pub authorized: bool,
    pub redacted: bool,
    pub source_record_id: String,
    pub node_kind: NodeEntryKind,
    pub recorded_at: String,
}

/// H12 跨 8 模块聚合索引。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrossModuleIndex {
    records: Vec<CrossModuleRecord>,
}

impl CrossModuleIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_record(&mut self, record: CrossModuleRecord) {
        self.records.push(record);
    }

    pub fn records(&self) -> &[CrossModuleRecord] {
        &self.records
    }

    pub fn covered_modules(&self) -> BTreeSet<CrossModuleKind> {
        self.records.iter().map(|r| r.module).collect()
    }
}

/// H12 统一检索（Ctrl/Cmd+K）与报表摘要的一致性查询结果。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrossModuleQueryResult {
    pub quick_search_hits: Vec<CrossModuleRecord>,
    pub report_summary_rows: Vec<CrossModuleRecord>,
    pub parity_matched: bool,
    pub hidden_other_space_count: usize,
    pub hidden_private_or_redacted_count: usize,
}

/// H12 跨模块检索与报表同源查询：保证 Ctrl/Cmd+K 与报表摘要逐项一致，严格隔离空间与脱敏/私密项。
pub fn query_cross_module(
    index: &CrossModuleIndex,
    query: &str,
    space_id: &str,
    allow_private: bool,
) -> CrossModuleQueryResult {
    query_cross_module_with_lock(index, query, space_id, allow_private, false)
}

/// 支持应用锁定态（`locked == true` 时双入口均返回空集，杜绝旧响应泄漏）。
pub fn query_cross_module_with_lock(
    index: &CrossModuleIndex,
    query: &str,
    space_id: &str,
    allow_private: bool,
    locked: bool,
) -> CrossModuleQueryResult {
    if locked {
        return CrossModuleQueryResult {
            quick_search_hits: Vec::new(),
            report_summary_rows: Vec::new(),
            parity_matched: true,
            hidden_other_space_count: 0,
            hidden_private_or_redacted_count: index.records.len(),
        };
    }

    let q = query.trim().to_ascii_lowercase();
    let mut hidden_other_space_count = 0usize;
    let mut hidden_private_or_redacted_count = 0usize;
    let mut matched = Vec::new();

    for rec in &index.records {
        if rec.space_id != space_id {
            hidden_other_space_count += 1;
            continue;
        }
        if !rec.authorized
            || rec.redacted
            || (rec.visibility == Visibility::Private && !allow_private)
        {
            hidden_private_or_redacted_count += 1;
            continue;
        }
        if !q.is_empty() {
            let haystack_hit = rec.title.to_ascii_lowercase().contains(&q)
                || rec.source_record_id.to_ascii_lowercase().contains(&q)
                || rec.module.as_str().contains(&q);
            if !haystack_hit {
                continue;
            }
        }
        matched.push(rec.clone());
    }

    matched.sort_by(|a, b| a.id.cmp(&b.id));
    let quick_search_hits = matched.clone();
    let report_summary_rows = matched;
    let parity_matched = quick_search_hits == report_summary_rows;

    CrossModuleQueryResult {
        quick_search_hits,
        report_summary_rows,
        parity_matched,
        hidden_other_space_count,
        hidden_private_or_redacted_count,
    }
}

/// H13 单类节点跨版本入口实测输入。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeEntryAuditInput {
    pub kind: NodeEntryKind,
    pub entry_id: String,
    pub created: bool,
    pub navigated_and_reopened: bool,
    pub in_album: bool,
    pub in_timeline: bool,
    pub in_report: bool,
    pub is_placeholder: bool,
}

/// H13 19 类节点与相册/时间线/报表/工作台全链路复核结果。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrossVersionAuditReport {
    pub expected_node_kind_count: usize,
    pub verified_node_kind_count: usize,
    pub missing_kinds: Vec<NodeEntryKind>,
    pub failed_kinds: Vec<(NodeEntryKind, Vec<String>)>,
    pub placeholder_kinds: Vec<NodeEntryKind>,
    pub album_synced: bool,
    pub timeline_synced: bool,
    pub report_synced: bool,
    pub workbench_and_reminders_synced: bool,
    pub all_passed: bool,
}

/// H13 复核全部 19 类规范节点入口、定位重开、相册、时间线、报表与工作台提醒，严禁任何占位项。
pub fn audit_cross_version_entries(
    entries: &[NodeEntryAuditInput],
    album_synced: bool,
    timeline_synced: bool,
    report_synced: bool,
    workbench_and_reminders_synced: bool,
) -> CrossVersionAuditReport {
    let mut by_kind: HashMap<NodeEntryKind, Vec<&NodeEntryAuditInput>> = HashMap::new();
    for entry in entries {
        by_kind.entry(entry.kind).or_default().push(entry);
    }

    let mut missing_kinds = Vec::new();
    let mut failed_kinds = Vec::new();
    let mut placeholder_kinds = Vec::new();
    let mut verified_count = 0usize;

    for kind in NodeEntryKind::ALL {
        let Some(list) = by_kind.get(&kind) else {
            missing_kinds.push(kind);
            continue;
        };

        let mut kind_has_placeholder = false;
        let mut kind_passed = false;
        let mut reasons = Vec::new();

        for item in list {
            if item.is_placeholder {
                kind_has_placeholder = true;
                push_unique_reason(&mut reasons, "PLACEHOLDER_NOT_ALLOWED");
                continue;
            }
            let mut item_reasons = Vec::new();
            if item.entry_id.trim().is_empty() {
                item_reasons.push("EMPTY_ENTRY_ID".to_owned());
            }
            if !item.created {
                item_reasons.push("NOT_CREATED".to_owned());
            }
            if !item.navigated_and_reopened {
                item_reasons.push("REOPEN_FAILED".to_owned());
            }
            if kind.requires_album_visibility() && !item.in_album {
                item_reasons.push("MISSING_IN_ALBUM".to_owned());
            }
            if !item.in_timeline {
                item_reasons.push("MISSING_IN_TIMELINE".to_owned());
            }
            if !item.in_report {
                item_reasons.push("MISSING_IN_REPORT".to_owned());
            }
            if item_reasons.is_empty() {
                kind_passed = true;
            } else {
                for r in item_reasons {
                    push_unique_reason(&mut reasons, &r);
                }
            }
        }

        if kind_has_placeholder {
            placeholder_kinds.push(kind);
        }
        if kind_passed && !kind_has_placeholder {
            verified_count += 1;
        } else {
            failed_kinds.push((kind, reasons));
        }
    }

    let all_passed = missing_kinds.is_empty()
        && failed_kinds.is_empty()
        && placeholder_kinds.is_empty()
        && verified_count == NodeEntryKind::ALL.len()
        && album_synced
        && timeline_synced
        && report_synced
        && workbench_and_reminders_synced;

    CrossVersionAuditReport {
        expected_node_kind_count: NodeEntryKind::ALL.len(),
        verified_node_kind_count: verified_count,
        missing_kinds,
        failed_kinds,
        placeholder_kinds,
        album_synced,
        timeline_synced,
        report_synced,
        workbench_and_reminders_synced,
        all_passed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exchange::{
        preview_incremental_import, IncrementalPackageBundle, IncrementalPackageManifest,
        PackageKind, TargetProjectState,
    };
    use serde_json::Value;

    fn make_candidate(
        dir: &Path,
        id: &str,
        rel: &str,
        content: &[u8],
        visibility: Visibility,
        authorized: bool,
        is_final: bool,
    ) -> DeliveryCandidate {
        let p = dir.join(id);
        fs::write(&p, content).unwrap();
        DeliveryCandidate {
            id: id.to_owned(),
            relative_path: rel.to_owned(),
            source_path: p,
            visibility,
            authorized,
            is_final,
            references: Vec::new(),
            has_absolute_path: false,
            has_gps: false,
            has_internal_notes: false,
        }
    }

    fn base_request(mode: OutputMode, name: &str) -> DeliveryRequest {
        DeliveryRequest {
            delivery_id: "del-2026-01".into(),
            project_id: "proj-1".into(),
            recipient: "业主方审查组".into(),
            purpose: "一期施工图正式交付".into(),
            notes: "附校验清单".into(),
            output_mode: mode,
            output_name: name.into(),
            snapshot_ref: Some("snap-001".into()),
            require_final_only: true,
            allow_internal: false,
            auto_send: false,
        }
    }

    #[test]
    fn delivery_freeze_and_cross_module_match_delivery_crypto_v1_contract() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../tests/delivery-crypto-v1.json")).unwrap();
        assert_eq!(
            fixture["deliveryAndReports"]["autoSendSupported"],
            Value::Bool(false)
        );
        assert_eq!(
            fixture["deliveryAndReports"]["privateSourceBlocked"],
            Value::Bool(true)
        );
        assert_eq!(
            fixture["deliveryAndReports"]["revokedSourceBlocked"],
            Value::Bool(true)
        );
        assert_eq!(
            fixture["deliveryAndReports"]["missingBytesNeverClaimReproducible"],
            Value::Bool(true)
        );
        let expected_formats: Vec<String> = fixture["deliveryAndReports"]["reportFormats"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect();
        let actual_formats: Vec<String> = ReportFormat::ALL
            .iter()
            .map(|f| {
                serde_json::to_value(f)
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect();
        assert_eq!(actual_formats, expected_formats);

        assert_eq!(fixture["crossModule"]["nodeKindCount"], Value::from(19));
        assert_eq!(NodeEntryKind::ALL.len(), 19);

        let expected_mods: Vec<String> = fixture["crossModule"]["verifiedModules"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect();
        let actual_mods: Vec<String> = CrossModuleKind::ALL
            .iter()
            .map(|m| m.as_str().to_owned())
            .collect();
        assert_eq!(actual_mods, expected_mods);
    }

    #[test]
    fn h07_preflight_blocks_private_revoked_duplicates_and_stale_confirmation_invalidates_build() {
        let src = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();

        // 1. 阻断私密、撤权、非定稿、重复文件、自动发送
        let c_priv = make_candidate(
            src.path(),
            "c1",
            "docs/secret.pdf",
            b"secret",
            Visibility::Private,
            true,
            true,
        );
        let c_revoked = make_candidate(
            src.path(),
            "c2",
            "docs/revoked.pdf",
            b"revoked",
            Visibility::Public,
            false,
            true,
        );
        let c_draft = make_candidate(
            src.path(),
            "c3",
            "docs/draft.pdf",
            b"dup-bytes",
            Visibility::Public,
            true,
            false,
        );
        let c_dup = make_candidate(
            src.path(),
            "c4",
            "docs/copy.pdf",
            b"dup-bytes",
            Visibility::Public,
            true,
            true,
        );
        let mut req_auto = base_request(OutputMode::Zip, "bad.zip");
        req_auto.auto_send = true;
        let bad_pre = preflight_delivery(&req_auto, &[c_priv, c_revoked, c_draft, c_dup]);
        assert!(!bad_pre.allowed);
        assert!(!bad_pre.auto_send);
        assert_eq!(bad_pre.private_blocked_ids, vec!["c1"]);
        assert_eq!(bad_pre.revoked_blocked_ids, vec!["c2"]);
        assert_eq!(bad_pre.missing_finals, vec!["docs/draft.pdf"]);
        assert_eq!(bad_pre.duplicate_groups.len(), 1);
        assert!(bad_pre
            .blocked_reasons
            .contains(&"AUTO_SEND_FORBIDDEN".to_owned()));

        // 2. 正常预检通过，但在执行前源文件或可见性变化 -> 确认失效并零写入
        let c_ok = make_candidate(
            src.path(),
            "ok1",
            "plans/site-plan.pdf",
            b"final-v1",
            Visibility::Public,
            true,
            true,
        );
        let req = base_request(OutputMode::Zip, "delivery-v1.zip");
        let pre = preflight_delivery(&req, std::slice::from_ref(&c_ok));
        assert!(pre.allowed);

        // 变更源字节 -> 确认失效
        fs::write(&c_ok.source_path, b"final-v1-tampered").unwrap();
        assert_eq!(
            build_delivery_package(&req, std::slice::from_ref(&c_ok), &pre, out.path())
                .unwrap_err(),
            DeliveryError::ConfirmationStale
        );
        assert!(!out.path().join("delivery-v1.zip").exists());

        // 恢复原字节但改变可见性 -> 确认同样失效
        fs::write(&c_ok.source_path, b"final-v1").unwrap();
        let mut vis_changed = c_ok.clone();
        vis_changed.visibility = Visibility::Private;
        assert_eq!(
            build_delivery_package(&req, &[vis_changed], &pre, out.path()).unwrap_err(),
            DeliveryError::ConfirmationStale
        );
        assert!(!out.path().join("delivery-v1.zip").exists());

        // 3. 正式生成 ZIP 与 Folder 模式，禁止覆盖同名输出，重开逐字节核验通过
        let zip_rec =
            build_delivery_package(&req, std::slice::from_ref(&c_ok), &pre, out.path()).unwrap();
        let zip_ver = verify_delivery_record(&zip_rec).unwrap();
        assert!(zip_ver.matched_all_bytes);
        assert_eq!(zip_ver.verified_files, 1);

        // 二次生成同名输出被排他阻止
        assert!(matches!(
            build_delivery_package(&req, std::slice::from_ref(&c_ok), &pre, out.path()),
            Err(DeliveryError::AlreadyExists { .. })
        ));

        // 文件夹模式生成与重开校验
        let folder_req = base_request(OutputMode::Folder, "delivery-v1-dir");
        let folder_pre = preflight_delivery(&folder_req, std::slice::from_ref(&c_ok));
        let folder_rec = build_delivery_package(
            &folder_req,
            std::slice::from_ref(&c_ok),
            &folder_pre,
            out.path(),
        )
        .unwrap();
        let folder_ver = verify_delivery_record(&folder_rec).unwrap();
        assert!(folder_ver.matched_all_bytes);
        assert_eq!(
            fs::read(folder_rec.output_path.join("plans/site-plan.pdf")).unwrap(),
            b"final-v1"
        );
    }

    #[test]
    fn h08_delivery_diff_signoff_and_all_five_report_formats_strip_private_and_flag_missing_bytes()
    {
        let src = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let f1 = make_candidate(
            src.path(),
            "f1",
            "a.pdf",
            b"a-v1",
            Visibility::Public,
            true,
            true,
        );
        let f2 = make_candidate(
            src.path(),
            "f2",
            "b.pdf",
            b"b-v1",
            Visibility::Public,
            true,
            true,
        );

        let req1 = base_request(OutputMode::Folder, "d1");
        let pre1 = preflight_delivery(&req1, &[f1.clone(), f2.clone()]);
        let rec1 = build_delivery_package(&req1, &[f1.clone(), f2], &pre1, out.path()).unwrap();

        let f1_v2 = make_candidate(
            src.path(),
            "f1",
            "a.pdf",
            b"a-v2",
            Visibility::Public,
            true,
            true,
        );
        let f3 = make_candidate(
            src.path(),
            "f3",
            "c.pdf",
            b"c-v1",
            Visibility::Public,
            true,
            true,
        );
        let mut req2 = base_request(OutputMode::Folder, "d2");
        req2.delivery_id = "del-2026-02".into();
        let pre2 = preflight_delivery(&req2, &[f1_v2.clone(), f3.clone()]);
        let rec2 = build_delivery_package(&req2, &[f1_v2, f3], &pre2, out.path()).unwrap();

        let diff = diff_deliveries(&rec1.manifest, &rec2.manifest);
        assert_eq!(diff.origin, PackageOrigin::DeliveryDiff);
        assert!(!diff.can_substitute_project_incremental);
        assert_eq!(diff.added.len(), 1);
        assert_eq!(diff.modified.len(), 1);
        assert_eq!(diff.removed.len(), 1);

        // 验证带有 PackageOrigin::DeliveryDiff 的包绝不能替代 H06 增量项目导入
        let fake_inc = IncrementalPackageBundle {
            manifest: IncrementalPackageManifest {
                format: "folderweave.project".into(),
                schema_version: 1,
                package_kind: PackageKind::Incremental,
                origin: diff.origin,
                package_id: "diff-as-inc".into(),
                project_id: "proj-1".into(),
                common_baseline_id: "base-1".into(),
                new_baseline_id: "base-2".into(),
                added: Vec::new(),
                modified: Vec::new(),
                deleted: Vec::new(),
            },
            payloads: BTreeMap::new(),
        };
        let state = TargetProjectState {
            project_id: "proj-1".into(),
            root_dir: src.path().to_path_buf(),
            current_baseline_id: "base-1".into(),
            baseline_hashes: BTreeMap::new(),
            applied_package_ids: Vec::new(),
        };
        assert_eq!(
            preview_incremental_import(&state, &fake_inc).unwrap_err(),
            crate::exchange::ExchangeError::DeliveryDiffRejected
        );

        let signoff = generate_signoff_sheet(&rec2);
        assert_eq!(signoff.items.len(), 2);
        assert_eq!(signoff.status, SignoffStatus::Pending);

        // 5 种报表格式均严格剥离私密与撤权来源，且缺原字节时不声称可复现
        let report_items = vec![
            ReportItem {
                id: "pub-1".into(),
                module: "delivery".into(),
                title: "Public Plan".into(),
                space_id: "space-a".into(),
                visibility: Visibility::Public,
                authorized: true,
                recorded_at: "2026-12-18".into(),
                status: "delivered".into(),
                sha256: Some("abc".into()),
                original_bytes_present: true,
            },
            ReportItem {
                id: "missing-1".into(),
                module: "versions".into(),
                title: "Offline Missing Bytes".into(),
                space_id: "space-a".into(),
                visibility: Visibility::Public,
                authorized: true,
                recorded_at: "2026-12-19".into(),
                status: "recorded".into(),
                sha256: None,
                original_bytes_present: false,
            },
            ReportItem {
                id: "priv-secret".into(),
                module: "knowledge".into(),
                title: "TOP_SECRET_PRIVATE".into(),
                space_id: "space-a".into(),
                visibility: Visibility::Private,
                authorized: true,
                recorded_at: "2026-12-19".into(),
                status: "private".into(),
                sha256: None,
                original_bytes_present: true,
            },
            ReportItem {
                id: "revoked-secret".into(),
                module: "reviews".into(),
                title: "REVOKED_SOURCE_DATA".into(),
                space_id: "space-a".into(),
                visibility: Visibility::Public,
                authorized: false,
                recorded_at: "2026-12-19".into(),
                status: "revoked".into(),
                sha256: None,
                original_bytes_present: true,
            },
        ];

        for period in [
            ReportPeriod::Weekly,
            ReportPeriod::Monthly,
            ReportPeriod::Custom {
                from: "2026-12-01".into(),
                to: "2026-12-20".into(),
            },
        ] {
            for format in ReportFormat::ALL {
                let rep = generate_report(
                    &ReportRequest {
                        title: "Project Summary".into(),
                        space_id: "space-a".into(),
                        period: period.clone(),
                        format,
                    },
                    &report_items,
                )
                .unwrap();
                assert_eq!(rep.included_count, 2);
                assert_eq!(rep.excluded_private_count, 1);
                assert_eq!(rep.excluded_revoked_count, 1);
                assert_eq!(rep.missing_bytes_count, 1);
                assert!(!rep.reproducible);
                assert!(!rep.content.contains("TOP_SECRET_PRIVATE"));
                assert!(!rep.content.contains("REVOKED_SOURCE_DATA"));
                assert!(rep.content.contains("not_reproducible_missing_bytes"));
            }
        }
    }

    #[test]
    fn h09_freeze_blocks_weave_writes_unfreeze_preserves_os_perms_and_archive_restores_in_empty_env(
    ) {
        let pre = preflight_archive(&ArchivePreflightState {
            unresolved_tasks: vec!["T-1".into()],
            unresolved_reviews: vec!["R-1".into()],
            external_space_dependencies: vec!["GB-50352".into()],
            broken_links: Vec::new(),
        });
        assert!(!pre.ready_without_warnings);
        assert_eq!(pre.warnings.len(), 3);

        let mut guard = ProjectFreezeGuard::new("proj-freeze");
        guard.ensure_writable().unwrap();
        guard.freeze();
        assert_eq!(guard.ensure_writable().unwrap_err(), ProjectError::ReadOnly);
        assert!(!guard.os_permissions_modified);
        guard.unfreeze();
        guard.ensure_writable().unwrap();
        assert!(!guard.os_permissions_modified);

        // 完整归档并在全新空目录逐字节复原
        let src = tempfile::tempdir().unwrap();
        fs::create_dir_all(src.path().join("drawings")).unwrap();
        fs::write(src.path().join("drawings/plan.txt"), b"plan-bytes-12345").unwrap();
        fs::write(src.path().join("README.md"), b"# Project Archive").unwrap();

        let arch_dir = tempfile::tempdir().unwrap();
        let (arch_path, manifest) =
            create_full_archive("proj-freeze", src.path(), arch_dir.path(), "full.fwproject")
                .unwrap();
        assert_eq!(manifest.files.len(), 2);

        let empty_env = tempfile::tempdir().unwrap();
        let restored = restore_full_archive_in_empty_env(&arch_path, empty_env.path()).unwrap();
        assert_eq!(restored.files, manifest.files);
        assert_eq!(
            fs::read(empty_env.path().join("drawings/plan.txt")).unwrap(),
            b"plan-bytes-12345"
        );
        assert_eq!(
            fs::read(empty_env.path().join("README.md")).unwrap(),
            b"# Project Archive"
        );

        // 非空目标目录拒绝复原
        assert_eq!(
            restore_full_archive_in_empty_env(&arch_path, empty_env.path()).unwrap_err(),
            ProjectError::AlreadyExists
        );
    }

    #[test]
    fn h12_cross_module_search_and_report_parity_with_space_isolation_and_privacy() {
        let mut idx = CrossModuleIndex::new();
        for (i, module) in CrossModuleKind::ALL.iter().enumerate() {
            idx.add_record(CrossModuleRecord {
                id: format!("rec-{i}"),
                module: *module,
                title: format!("Alpha Item {}", module.as_str()),
                space_id: "space-alpha".into(),
                visibility: Visibility::Public,
                authorized: true,
                redacted: false,
                source_record_id: format!("src-{i}"),
                node_kind: NodeEntryKind::File,
                recorded_at: "2026-12-20".into(),
            });
        }
        // 其他空间、私密项与已脱敏项均应被双入口同步过滤
        idx.add_record(CrossModuleRecord {
            id: "rec-other-space".into(),
            module: CrossModuleKind::Delivery,
            title: "Alpha Other Space".into(),
            space_id: "space-beta".into(),
            visibility: Visibility::Public,
            authorized: true,
            redacted: false,
            source_record_id: "src-beta".into(),
            node_kind: NodeEntryKind::Project,
            recorded_at: "2026-12-20".into(),
        });
        idx.add_record(CrossModuleRecord {
            id: "rec-private".into(),
            module: CrossModuleKind::Knowledge,
            title: "Alpha Private".into(),
            space_id: "space-alpha".into(),
            visibility: Visibility::Private,
            authorized: true,
            redacted: false,
            source_record_id: "src-priv".into(),
            node_kind: NodeEntryKind::Knowledge,
            recorded_at: "2026-12-20".into(),
        });
        idx.add_record(CrossModuleRecord {
            id: "rec-redacted".into(),
            module: CrossModuleKind::Reviews,
            title: "Alpha Redacted".into(),
            space_id: "space-alpha".into(),
            visibility: Visibility::Public,
            authorized: true,
            redacted: true,
            source_record_id: "src-red".into(),
            node_kind: NodeEntryKind::Topic,
            recorded_at: "2026-12-20".into(),
        });

        assert_eq!(idx.covered_modules().len(), 8);

        let res = query_cross_module(&idx, "alpha", "space-alpha", false);
        assert!(res.parity_matched);
        assert_eq!(res.quick_search_hits.len(), 8);
        assert_eq!(res.report_summary_rows.len(), 8);
        assert_eq!(res.hidden_other_space_count, 1);
        assert_eq!(res.hidden_private_or_redacted_count, 2);

        // 锁定态下双入口同时返回空集，防止旧响应泄漏
        let locked = query_cross_module_with_lock(&idx, "alpha", "space-alpha", true, true);
        assert!(locked.parity_matched);
        assert!(locked.quick_search_hits.is_empty());
        assert!(locked.report_summary_rows.is_empty());
    }

    #[test]
    fn h13_audits_all_19_canonical_node_kinds_with_zero_placeholders() {
        let mut entries: Vec<NodeEntryAuditInput> = NodeEntryKind::ALL
            .iter()
            .enumerate()
            .map(|(i, &kind)| NodeEntryAuditInput {
                kind,
                entry_id: format!("node-{i:02}"),
                created: true,
                navigated_and_reopened: true,
                in_album: kind.requires_album_visibility(),
                in_timeline: true,
                in_report: true,
                is_placeholder: false,
            })
            .collect();

        let ok = audit_cross_version_entries(&entries, true, true, true, true);
        assert!(ok.all_passed);
        assert_eq!(ok.expected_node_kind_count, 19);
        assert_eq!(ok.verified_node_kind_count, 19);
        assert!(ok.missing_kinds.is_empty());
        assert!(ok.placeholder_kinds.is_empty());

        // 任一节点退化为占位项即整体复核不通过
        entries[5].is_placeholder = true;
        let failed = audit_cross_version_entries(&entries, true, true, true, true);
        assert!(!failed.all_passed);
        assert_eq!(failed.placeholder_kinds, vec![NodeEntryKind::VersionGroup]);

        // 缺失任意一类节点也整体复核不通过
        entries.pop();
        let missing = audit_cross_version_entries(&entries, true, true, true, true);
        assert!(!missing.all_passed);
        assert_eq!(missing.missing_kinds, vec![NodeEntryKind::GroupContainer]);
    }

    #[test]
    fn h07_blocks_indirect_private_reference_leak_and_h08_rejects_invalid_custom_period() {
        let src = tempfile::tempdir().unwrap();
        let mut pub_doc = make_candidate(
            src.path(),
            "pub-doc",
            "docs/public.pdf",
            b"public-body",
            Visibility::Public,
            true,
            true,
        );
        pub_doc.references.push("priv-ref".into());
        let priv_ref = make_candidate(
            src.path(),
            "priv-ref",
            "docs/priv.pdf",
            b"priv-body",
            Visibility::Private,
            true,
            true,
        );
        let req = base_request(OutputMode::Zip, "leak-test.zip");
        let pre = preflight_delivery(&req, &[pub_doc, priv_ref]);
        assert!(!pre.allowed);
        assert!(pre
            .blocked_reasons
            .contains(&"PRIVATE_SOURCE_BLOCKED".to_owned()));

        // H08 非法自选周期（起始日期晚于结束日期）必须拒绝
        let err = generate_report(
            &ReportRequest {
                title: "Bad Period".into(),
                space_id: "space-a".into(),
                period: ReportPeriod::Custom {
                    from: "2026-12-31".into(),
                    to: "2026-12-01".into(),
                },
                format: ReportFormat::Csv,
            },
            &[],
        )
        .unwrap_err();
        assert_eq!(err, DeliveryError::InvalidPeriod);
    }
}
