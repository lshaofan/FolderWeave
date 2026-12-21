//! H04 项目备份与校验恢复（Q32）。
//!
//! 严格遵守冻结红线：
//! - 自动备份默认关闭（`auto_backup_enabled = false`），默认保留策略为日备 7 份、周备 4 份且可配置；
//! - 严禁将备份存放在项目目录（含 `.folderweave/` 及指向项目内的软链接）中；
//! - 加密项目绝不允许产出明文备份，必须经已解锁 `VaultContext` 认证加密后写入 `.fwbackup`；
//! - 原子临时文件写入 + 重读 SHA-256 校验 + 排他发布（绝不覆盖已有备份）；空间不足无残留、不伤原项目；
//! - 恢复前提供完整校验预览（版本、逐条目 SHA-256、缺件、损坏、加密状态与目标冲突），异常或错钥零损伤拒绝。

use crate::{
    crypto::{CryptoError, EncryptedEnvelope, ProtectedTarget, VaultContext},
    project::ProjectError,
};
use base64::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fmt,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Component, Path, PathBuf},
};
use uuid::Uuid;

pub const BACKUP_FORMAT_TAG: &str = "folderweave.backup";
pub const BACKUP_FORMAT_VERSION: u32 = 1;
pub const BACKUP_EXTENSION: &str = ".fwbackup";
pub const BACKUP_HASH_ALGORITHM: &str = "sha256";
pub const DEFAULT_DAILY_KEEP: u32 = 7;
pub const DEFAULT_WEEKLY_KEEP: u32 = 4;

const MAX_DAILY_KEEP: u32 = 3_650;
const MAX_WEEKLY_KEEP: u32 = 520;
const MAX_BACKUP_FILE_BYTES: usize = 256 * 1024 * 1024;

/// 备份与恢复错误码。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BackupError {
    InvalidPolicy,
    InvalidPath,
    InsideProjectDir,
    PlaintextBackupForbidden,
    EncryptionRequired,
    DecryptionFailed,
    InsufficientSpace,
    AlreadyExists,
    CorruptedBackup,
    MissingEntry,
    NewerFormat,
    IoError,
}

impl fmt::Display for BackupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::InvalidPolicy => "备份保留策略参数无效",
            Self::InvalidPath => "备份路径或文件名非法",
            Self::InsideProjectDir => "禁止将备份存储在项目目录或 .folderweave 内部",
            Self::PlaintextBackupForbidden => "加密项目严禁生成明文备份",
            Self::EncryptionRequired => "该备份已加密，恢复前需要解锁有效密钥上下文",
            Self::DecryptionFailed => "备份解密失败（密钥错误或密文已被篡改）",
            Self::InsufficientSpace => "目标存储空间不足，已中止备份或恢复且未改动原有数据",
            Self::AlreadyExists => "目标路径已存在同名文件，拒绝覆盖",
            Self::CorruptedBackup => "备份包损坏或 SHA-256 校验未通过",
            Self::MissingEntry => "备份包缺少清单声明的文件条目",
            Self::NewerFormat => "备份包格式版本高于当前客户端支持范围",
            Self::IoError => "备份或恢复底层文件系统读写失败",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for BackupError {}

impl From<io::Error> for BackupError {
    fn from(err: io::Error) -> Self {
        match err.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Self::InsufficientSpace,
            io::ErrorKind::AlreadyExists => Self::AlreadyExists,
            io::ErrorKind::InvalidData => Self::CorruptedBackup,
            _ => Self::IoError,
        }
    }
}

impl From<BackupError> for ProjectError {
    fn from(err: BackupError) -> Self {
        match err {
            BackupError::InsufficientSpace => ProjectError::InsufficientSpace,
            BackupError::AlreadyExists => ProjectError::AlreadyExists,
            BackupError::NewerFormat => ProjectError::NewerFormat,
            BackupError::InvalidPath => ProjectError::InvalidName,
            BackupError::InsideProjectDir
            | BackupError::PlaintextBackupForbidden
            | BackupError::EncryptionRequired
            | BackupError::DecryptionFailed => ProjectError::ReadOnly,
            BackupError::InvalidPolicy
            | BackupError::CorruptedBackup
            | BackupError::MissingEntry => ProjectError::InvalidProject,
            BackupError::IoError => ProjectError::StorageError,
        }
    }
}

/// 备份类型：手动备份、每日首用备份、周备。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupKind {
    Manual,
    Daily,
    Weekly,
}

/// 项目备份策略（默认关闭自动备份，默认保留 7 日备 + 4 周备）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupPolicy {
    pub version: u32,
    pub auto_backup_enabled: bool,
    pub daily_keep: u32,
    pub weekly_keep: u32,
    pub forbid_inside_project_dir: bool,
    pub encrypted_project_must_stay_encrypted: bool,
    pub hash_algorithm: String,
}

impl Default for BackupPolicy {
    fn default() -> Self {
        Self {
            version: BACKUP_FORMAT_VERSION,
            auto_backup_enabled: false,
            daily_keep: DEFAULT_DAILY_KEEP,
            weekly_keep: DEFAULT_WEEKLY_KEEP,
            forbid_inside_project_dir: true,
            encrypted_project_must_stay_encrypted: true,
            hash_algorithm: BACKUP_HASH_ALGORITHM.to_owned(),
        }
    }
}

#[derive(Deserialize)]
struct VersionHeader {
    #[serde(rename = "schemaVersion", alias = "version")]
    version: u32,
}

impl BackupPolicy {
    pub fn validate(&self) -> Result<(), BackupError> {
        if self.version > BACKUP_FORMAT_VERSION {
            return Err(BackupError::NewerFormat);
        }
        if self.version != BACKUP_FORMAT_VERSION
            || self.daily_keep == 0
            || self.daily_keep > MAX_DAILY_KEEP
            || self.weekly_keep == 0
            || self.weekly_keep > MAX_WEEKLY_KEEP
            || !self.forbid_inside_project_dir
            || !self.encrypted_project_must_stay_encrypted
            || self.hash_algorithm != BACKUP_HASH_ALGORITHM
        {
            return Err(BackupError::InvalidPolicy);
        }
        Ok(())
    }
}

/// 判断指定日期是否应触发每日首次自动备份：
/// - `auto_backup_enabled == false` 时恒返回 `false`；
/// - 开启时每个自然日最多触发一次（`last_backup_day != Some(today_day)`）。
pub fn should_run_daily_backup(
    policy: &BackupPolicy,
    last_backup_day: Option<&str>,
    today_day: &str,
) -> bool {
    if !policy.auto_backup_enabled || policy.validate().is_err() {
        return false;
    }
    let today = today_day.trim();
    if today.is_empty() {
        return false;
    }
    match last_backup_day.map(str::trim) {
        None | Some("") => true,
        Some(prev) => prev != today,
    }
}

fn hex_lower(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex_lower(&Sha256::digest(bytes))
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(comp);
                }
            }
            other => out.push(other),
        }
    }
    out
}

/// 解析路径至规范化目标路径：对最长已存在祖先执行 `fs::canonicalize`（穿透并显露软链接真实落点），
/// 再拼接尚未创建的尾部相对段，防止软链接或 `..` 绕过目录边界检查。
fn resolve_path_strict(path: &Path) -> Result<PathBuf, BackupError> {
    if path.as_os_str().is_empty() {
        return Err(BackupError::InvalidPath);
    }
    let abs = if path.is_absolute() {
        normalize_lexical(path)
    } else {
        let cwd = std::env::current_dir().map_err(|_| BackupError::IoError)?;
        normalize_lexical(&cwd.join(path))
    };

    if abs.exists() {
        return fs::canonicalize(&abs).map_err(|_| BackupError::InvalidPath);
    }

    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut probe = abs.as_path();
    while !probe.exists() {
        let Some(name) = probe.file_name() else {
            return Ok(abs);
        };
        tail.push(name.to_os_string());
        let Some(parent) = probe.parent() else {
            return Ok(abs);
        };
        probe = parent;
    }

    let mut resolved = fs::canonicalize(probe).map_err(|_| BackupError::InvalidPath)?;
    for part in tail.into_iter().rev() {
        resolved.push(part);
    }
    Ok(normalize_lexical(&resolved))
}

fn path_is_same_or_inside(candidate: &Path, root: &Path) -> bool {
    if candidate == root || candidate.starts_with(root) {
        return true;
    }
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let cand_lower = PathBuf::from(candidate.to_string_lossy().to_lowercase());
        let root_lower = PathBuf::from(root.to_string_lossy().to_lowercase());
        if cand_lower == root_lower || cand_lower.starts_with(&root_lower) {
            return true;
        }
    }
    false
}

/// 校验备份目标目录：
/// - 拒绝空路径、文件而非目录、以及任何等于或位于 `project_root` / `project_root/.folderweave` 内部的路径；
/// - 显式解析软链接，拒绝指向项目目录内部的软链接目标。
pub fn validate_backup_destination(
    project_root: &Path,
    dest_dir: &Path,
) -> Result<PathBuf, BackupError> {
    if project_root.as_os_str().is_empty() || dest_dir.as_os_str().is_empty() {
        return Err(BackupError::InvalidPath);
    }

    // 若目标路径已存在且指向非目录（或死链），提前拒绝。
    if let Ok(meta) = fs::symlink_metadata(dest_dir) {
        if meta.file_type().is_symlink() {
            let resolved_meta = fs::metadata(dest_dir).map_err(|_| BackupError::InvalidPath)?;
            if !resolved_meta.is_dir() {
                return Err(BackupError::InvalidPath);
            }
        } else if !meta.is_dir() {
            return Err(BackupError::InvalidPath);
        }
    }

    let canon_project = resolve_path_strict(project_root)?;
    let canon_fw = canon_project.join(".folderweave");
    let canon_dest = resolve_path_strict(dest_dir)?;

    if path_is_same_or_inside(&canon_dest, &canon_project)
        || path_is_same_or_inside(&canon_dest, &canon_fw)
    {
        return Err(BackupError::InsideProjectDir);
    }

    // 额外校验词法路径，避免尚未落盘的嵌套路径绕过检查。
    let lex_project = normalize_lexical(project_root);
    let lex_dest = normalize_lexical(dest_dir);
    if path_is_same_or_inside(&lex_dest, &lex_project)
        || path_is_same_or_inside(&lex_dest, &lex_project.join(".folderweave"))
    {
        return Err(BackupError::InsideProjectDir);
    }

    Ok(canon_dest)
}

fn validate_backup_filename(name: &str) -> Result<(), BackupError> {
    if name.is_empty()
        || name.len() > 255
        || !name.ends_with(BACKUP_EXTENSION)
        || name == BACKUP_EXTENSION
        || name.trim() != name
        || name.starts_with('.')
        || name.contains(['/', '\\', '\0', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(char::is_control)
    {
        return Err(BackupError::InvalidPath);
    }
    Ok(())
}

fn validate_entry_rel_path(rel: &str) -> Result<Vec<&str>, BackupError> {
    if rel.is_empty()
        || rel.starts_with('/')
        || rel.ends_with('/')
        || rel.contains('\\')
        || rel.contains(':')
        || rel.chars().any(char::is_control)
    {
        return Err(BackupError::CorruptedBackup);
    }
    let mut segments = Vec::new();
    for seg in rel.split('/') {
        if seg.is_empty()
            || seg == "."
            || seg == ".."
            || seg.len() > 255
            || seg.ends_with(' ')
            || seg.ends_with('.')
            || seg
                .chars()
                .any(|c| c.is_control() || matches!(c, '*' | '?' | '"' | '<' | '>' | '|'))
        {
            return Err(BackupError::CorruptedBackup);
        }
        segments.push(seg);
    }
    Ok(segments)
}

/// 清单条目（记录相对路径、大小和 SHA-256）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupEntryManifest {
    pub relative_path: String,
    pub size_bytes: u64,
    pub sha256: String,
}

/// 备份负载内的完整文件条目。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupFileEntry {
    pub relative_path: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub content_b64: String,
}

/// 备份负载主体（明文项目直接存储，加密项目整体加密为 `EncryptedEnvelope`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupPayload {
    pub project_id: String,
    pub project_topic: String,
    pub entries: Vec<BackupFileEntry>,
}

/// `.fwbackup` 自描述归档格式。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupPackage {
    pub format: String,
    #[serde(rename = "schemaVersion", alias = "version")]
    pub version: u32,
    pub backup_id: String,
    pub project_id: String,
    pub created_at_day: String,
    pub created_at_ms: u64,
    pub kind: BackupKind,
    pub pinned: bool,
    pub encrypted: bool,
    pub hash_algorithm: String,
    pub entry_count: usize,
    pub total_plain_bytes: u64,
    #[serde(default)]
    pub manifest: Vec<BackupEntryManifest>,
    pub payload_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plain_payload: Option<BackupPayload>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encrypted_payload: Option<EncryptedEnvelope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault_id: Option<String>,
}

fn backup_aad(backup_id: &str, project_id: &str) -> String {
    format!("fwbackup:v1:{backup_id}:{project_id}")
}

/// 创建项目备份请求。
pub struct CreateBackupRequest<'a> {
    pub project_id: &'a str,
    pub project_topic: &'a str,
    pub project_root: &'a Path,
    pub management_dir: &'a Path,
    pub dest_dir: &'a Path,
    pub file_name: &'a str,
    pub kind: BackupKind,
    pub pinned: bool,
    pub created_at_day: &'a str,
    pub created_at_ms: u64,
    pub project_encrypted: bool,
    pub policy: &'a BackupPolicy,
    /// 可选的可用空间预算上限（字节），用于空间校验与无损中止测试。
    pub max_available_bytes: Option<u64>,
}

/// 备份落盘回执。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupReceipt {
    pub backup_id: String,
    pub project_id: String,
    pub file_path: PathBuf,
    pub created_at_day: String,
    pub created_at_ms: u64,
    pub kind: BackupKind,
    pub pinned: bool,
    pub encrypted: bool,
    pub entry_count: usize,
    pub total_plain_bytes: u64,
    pub archive_size_bytes: u64,
    pub archive_sha256: String,
    pub verified: bool,
}

fn collect_management_files(
    base_dir: &Path,
    current_dir: &Path,
    prefix: &str,
    out: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), BackupError> {
    let dir_meta = fs::symlink_metadata(current_dir).map_err(|_| BackupError::InvalidPath)?;
    if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
        return Err(BackupError::InvalidPath);
    }

    let mut children = Vec::new();
    for entry in fs::read_dir(current_dir)? {
        children.push(entry?);
    }
    children.sort_by_key(|e| e.file_name());

    for entry in children {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            return Err(BackupError::InvalidPath);
        };
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            return Err(BackupError::InvalidPath);
        }
        let rel = if prefix.is_empty() {
            name_str.to_owned()
        } else {
            format!("{prefix}/{name_str}")
        };
        if meta.is_dir() {
            collect_management_files(base_dir, &path, &rel, out)?;
        } else if meta.is_file() {
            validate_entry_rel_path(&rel)?;
            let bytes = fs::read(&path)?;
            out.insert(rel, bytes);
        }
    }
    let _ = base_dir;
    Ok(())
}

fn publish_file_exclusive_verified(
    dest_dir: &Path,
    file_name: &str,
    bytes: &[u8],
    expected_sha256: &str,
) -> Result<PathBuf, BackupError> {
    let target_path = dest_dir.join(file_name);
    if fs::symlink_metadata(&target_path).is_ok() {
        return Err(BackupError::AlreadyExists);
    }

    let tmp_path = dest_dir.join(format!(".tmp-{}{}", Uuid::new_v4(), BACKUP_EXTENSION));
    let mut tmp_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp_path)?;

    if let Err(err) = tmp_file.write_all(bytes).and_then(|()| tmp_file.sync_all()) {
        drop(tmp_file);
        let _ = fs::remove_file(&tmp_path);
        return Err(err.into());
    }
    drop(tmp_file);

    // 落盘后重读并校验 SHA-256，确认临时文件完整无损后再排他发布。
    let reread = match fs::read(&tmp_path) {
        Ok(b) => b,
        Err(err) => {
            let _ = fs::remove_file(&tmp_path);
            return Err(err.into());
        }
    };
    if sha256_hex(&reread) != expected_sha256 {
        let _ = fs::remove_file(&tmp_path);
        return Err(BackupError::CorruptedBackup);
    }

    match fs::hard_link(&tmp_path, &target_path) {
        Ok(()) => {
            let _ = fs::remove_file(&tmp_path);
            Ok(target_path)
        }
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
            let _ = fs::remove_file(&tmp_path);
            Err(BackupError::AlreadyExists)
        }
        Err(err)
            if matches!(
                err.kind(),
                io::ErrorKind::Unsupported | io::ErrorKind::PermissionDenied
            ) =>
        {
            let write_res = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target_path)
                .map_err(BackupError::from)
                .and_then(|mut target| {
                    target
                        .write_all(bytes)
                        .and_then(|()| target.sync_all())
                        .map_err(|write_err| {
                            let _ = fs::remove_file(&target_path);
                            BackupError::from(write_err)
                        })
                });
            let _ = fs::remove_file(&tmp_path);
            write_res.map(|()| target_path)
        }
        Err(err) => {
            let _ = fs::remove_file(&tmp_path);
            Err(err.into())
        }
    }
}

/// 执行项目备份并原子排他写入 `.fwbackup`：
/// 1. 校验策略与文件名，拒绝存放在项目目录或 `.folderweave/` 内（含软链接穿透检测）；
/// 2. 加密项目必须提供有效 `VaultContext`，否则立刻以 `PlaintextBackupForbidden` 拒绝且零写入；
/// 3. 收集管理数据目录全部常规文件，逐项计算 SHA-256；
/// 4. 校验可用空间预算（不足时直接返回 `InsufficientSpace` 且不创建任何临时文件）；
/// 5. 临时文件落盘 + `sync_all` + 重读 SHA-256 核验 + 排他发布，绝不覆盖已有备份。
pub fn create_backup(
    req: &CreateBackupRequest<'_>,
    vault: Option<&VaultContext>,
) -> Result<BackupReceipt, BackupError> {
    req.policy.validate()?;
    validate_backup_filename(req.file_name)?;
    if req.project_id.trim().is_empty() || req.created_at_day.trim().is_empty() {
        return Err(BackupError::InvalidPolicy);
    }

    let canon_dest = validate_backup_destination(req.project_root, req.dest_dir)?;
    // 若管理目录位于项目目录外（如 Git 仓库应用私有存储），同样禁止备份写回管理目录内部。
    let _ = validate_backup_destination(req.management_dir, req.dest_dir)?;

    if req.project_encrypted && vault.is_none() {
        return Err(BackupError::PlaintextBackupForbidden);
    }

    let mut raw_files = BTreeMap::new();
    collect_management_files(req.management_dir, req.management_dir, "", &mut raw_files)?;
    if raw_files.is_empty() {
        return Err(BackupError::MissingEntry);
    }

    let mut manifest = Vec::with_capacity(raw_files.len());
    let mut entries = Vec::with_capacity(raw_files.len());
    let mut total_plain_bytes = 0u64;

    for (rel, bytes) in raw_files {
        let size_bytes = bytes.len() as u64;
        let digest = sha256_hex(&bytes);
        total_plain_bytes = total_plain_bytes.saturating_add(size_bytes);
        manifest.push(BackupEntryManifest {
            relative_path: rel.clone(),
            size_bytes,
            sha256: digest.clone(),
        });
        entries.push(BackupFileEntry {
            relative_path: rel,
            size_bytes,
            sha256: digest,
            content_b64: BASE64_STANDARD.encode(&bytes),
        });
    }

    let entry_count = entries.len();
    let backup_id = Uuid::new_v4().to_string();
    let payload = BackupPayload {
        project_id: req.project_id.to_owned(),
        project_topic: req.project_topic.to_owned(),
        entries,
    };

    let (package_manifest, payload_sha256, plain_payload, encrypted_payload, vault_id) = if req
        .project_encrypted
    {
        let ctx = vault.ok_or(BackupError::PlaintextBackupForbidden)?;
        let payload_bytes =
            serde_json::to_vec(&payload).map_err(|_| BackupError::CorruptedBackup)?;
        let aad = backup_aad(&backup_id, req.project_id);
        let envelope = ctx
            .encrypt_metadata_only(ProtectedTarget::BackupPayload, &payload_bytes, Some(&aad))
            .map_err(|_| BackupError::EncryptionRequired)?;
        let env_bytes = serde_json::to_vec(&envelope).map_err(|_| BackupError::CorruptedBackup)?;
        // 加密项目备份不在外层清单暴露明文条目路径与结构。
        (
            Vec::new(),
            sha256_hex(&env_bytes),
            None,
            Some(envelope),
            Some(ctx.vault_id().to_owned()),
        )
    } else {
        let payload_bytes =
            serde_json::to_vec(&payload).map_err(|_| BackupError::CorruptedBackup)?;
        (
            manifest,
            sha256_hex(&payload_bytes),
            Some(payload),
            None,
            None,
        )
    };

    let package = BackupPackage {
        format: BACKUP_FORMAT_TAG.to_owned(),
        version: BACKUP_FORMAT_VERSION,
        backup_id: backup_id.clone(),
        project_id: req.project_id.to_owned(),
        created_at_day: req.created_at_day.to_owned(),
        created_at_ms: req.created_at_ms,
        kind: req.kind,
        pinned: req.pinned,
        encrypted: req.project_encrypted,
        hash_algorithm: BACKUP_HASH_ALGORITHM.to_owned(),
        entry_count,
        total_plain_bytes,
        manifest: package_manifest,
        payload_sha256,
        plain_payload,
        encrypted_payload,
        vault_id,
    };

    let final_bytes = serde_json::to_vec(&package).map_err(|_| BackupError::CorruptedBackup)?;
    let archive_size_bytes = final_bytes.len() as u64;

    if let Some(max_bytes) = req.max_available_bytes {
        if archive_size_bytes > max_bytes {
            return Err(BackupError::InsufficientSpace);
        }
    }

    if !canon_dest.exists() {
        fs::create_dir_all(&canon_dest)?;
    }

    let archive_sha256 = sha256_hex(&final_bytes);
    let file_path =
        publish_file_exclusive_verified(&canon_dest, req.file_name, &final_bytes, &archive_sha256)?;

    Ok(BackupReceipt {
        backup_id,
        project_id: req.project_id.to_owned(),
        file_path,
        created_at_day: req.created_at_day.to_owned(),
        created_at_ms: req.created_at_ms,
        kind: req.kind,
        pinned: req.pinned,
        encrypted: req.project_encrypted,
        entry_count: package.entry_count,
        total_plain_bytes,
        archive_size_bytes,
        archive_sha256,
        verified: true,
    })
}

/// 备份清单项（用于保留期裁剪）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInventoryItem {
    pub backup_id: String,
    pub file_path: PathBuf,
    pub created_at_day: String,
    pub created_at_ms: u64,
    pub kind: BackupKind,
    pub pinned: bool,
    pub valid: bool,
}

/// 保留策略清理报告。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupPruneReport {
    pub kept_ids: Vec<String>,
    pub pruned_ids: Vec<String>,
    pub preserved_sole_valid: bool,
}

/// 按 `daily_keep`（默认 7）与 `weekly_keep`（默认 4）裁剪超额自动备份：
/// - 始终保留 `pinned == true` 与 `Manual` 手动备份；
/// - 绝不删除唯一一份有效备份（若裁剪会导致有效备份归零，则保底保留最新有效备份）；
/// - `delete_files == true` 时同步删除被淘汰的磁盘文件。
pub fn prune_backups(
    items: &[BackupInventoryItem],
    policy: &BackupPolicy,
    delete_files: bool,
) -> Result<BackupPruneReport, BackupError> {
    policy.validate()?;

    let mut keep_set: HashSet<String> = HashSet::new();
    let mut daily_candidates: Vec<&BackupInventoryItem> = Vec::new();
    let mut weekly_candidates: Vec<&BackupInventoryItem> = Vec::new();

    for item in items {
        if item.pinned || item.kind == BackupKind::Manual {
            keep_set.insert(item.backup_id.clone());
            continue;
        }
        match item.kind {
            BackupKind::Daily => daily_candidates.push(item),
            BackupKind::Weekly => weekly_candidates.push(item),
            BackupKind::Manual => {
                keep_set.insert(item.backup_id.clone());
            }
        }
    }

    let newest_first = |a: &&BackupInventoryItem, b: &&BackupInventoryItem| {
        b.created_at_ms
            .cmp(&a.created_at_ms)
            .then_with(|| b.created_at_day.cmp(&a.created_at_day))
            .then_with(|| b.backup_id.cmp(&a.backup_id))
    };

    daily_candidates.sort_by(newest_first);
    for item in daily_candidates
        .into_iter()
        .take(policy.daily_keep as usize)
    {
        keep_set.insert(item.backup_id.clone());
    }

    weekly_candidates.sort_by(newest_first);
    for item in weekly_candidates
        .into_iter()
        .take(policy.weekly_keep as usize)
    {
        keep_set.insert(item.backup_id.clone());
    }

    // 兜底保护：如果存在有效备份，绝不允许裁剪后一份有效备份都不剩。
    let mut preserved_sole_valid = false;
    let valid_items: Vec<&BackupInventoryItem> = items.iter().filter(|i| i.valid).collect();
    if !valid_items.is_empty()
        && !valid_items
            .iter()
            .any(|item| keep_set.contains(&item.backup_id))
    {
        let mut sorted_valid = valid_items;
        sorted_valid.sort_by(newest_first);
        if let Some(best) = sorted_valid.first() {
            keep_set.insert(best.backup_id.clone());
            preserved_sole_valid = true;
        }
    }

    let mut kept_ids = Vec::new();
    let mut pruned_ids = Vec::new();
    for item in items {
        if keep_set.contains(&item.backup_id) {
            kept_ids.push(item.backup_id.clone());
        } else {
            if delete_files {
                match fs::remove_file(&item.file_path) {
                    Ok(()) => {}
                    Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                    Err(err) => return Err(err.into()),
                }
            }
            pruned_ids.push(item.backup_id.clone());
        }
    }

    Ok(BackupPruneReport {
        kept_ids,
        pruned_ids,
        preserved_sole_valid,
    })
}

/// 恢复前校验预览结果。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestorePreview {
    pub version: u32,
    pub backup_id: String,
    pub project_id: String,
    pub project_topic: Option<String>,
    pub encrypted: bool,
    pub key_verified: bool,
    pub integrity_verified: bool,
    pub entry_count: usize,
    pub total_plain_bytes: u64,
    pub entries: Vec<BackupEntryManifest>,
    pub target_dir: PathBuf,
    pub target_has_conflicts: bool,
    pub conflicting_paths: Vec<String>,
    pub can_restore: bool,
    pub issues: Vec<String>,
}

/// 校验恢复完成回执。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreResult {
    pub backup_id: String,
    pub project_id: String,
    pub target_dir: PathBuf,
    pub restored_files: usize,
    pub restored_bytes: u64,
    pub encrypted_source: bool,
    pub verified: bool,
}

struct VerifiedBackup {
    package: BackupPackage,
    payload: BackupPayload,
    decoded_entries: Vec<(String, Vec<u8>, String)>,
}

fn parse_backup_package(backup_path: &Path) -> Result<BackupPackage, BackupError> {
    let meta = fs::symlink_metadata(backup_path).map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            BackupError::MissingEntry
        } else {
            BackupError::from(err)
        }
    })?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(BackupError::InvalidPath);
    }
    if meta.len() as usize > MAX_BACKUP_FILE_BYTES {
        return Err(BackupError::CorruptedBackup);
    }
    let raw = fs::read(backup_path)?;
    let header: VersionHeader =
        serde_json::from_slice(&raw).map_err(|_| BackupError::CorruptedBackup)?;
    if header.version > BACKUP_FORMAT_VERSION {
        return Err(BackupError::NewerFormat);
    }
    let package: BackupPackage =
        serde_json::from_slice(&raw).map_err(|_| BackupError::CorruptedBackup)?;
    if package.version != BACKUP_FORMAT_VERSION
        || package.format != BACKUP_FORMAT_TAG
        || package.hash_algorithm != BACKUP_HASH_ALGORITHM
        || package.backup_id.trim().is_empty()
        || package.project_id.trim().is_empty()
    {
        return Err(BackupError::CorruptedBackup);
    }
    Ok(package)
}

fn verify_and_decode_payload(
    package: BackupPackage,
    vault: Option<&VaultContext>,
) -> Result<VerifiedBackup, BackupError> {
    let payload = if package.encrypted {
        if package.plain_payload.is_some() {
            return Err(BackupError::CorruptedBackup);
        }
        let envelope = package
            .encrypted_payload
            .as_ref()
            .ok_or(BackupError::CorruptedBackup)?;
        let env_bytes = serde_json::to_vec(envelope).map_err(|_| BackupError::CorruptedBackup)?;
        if sha256_hex(&env_bytes) != package.payload_sha256 {
            return Err(BackupError::CorruptedBackup);
        }
        let ctx = vault.ok_or(BackupError::EncryptionRequired)?;
        if let Some(ref expected_vid) = package.vault_id {
            if ctx.vault_id() != expected_vid {
                return Err(BackupError::DecryptionFailed);
            }
        }
        let aad = backup_aad(&package.backup_id, &package.project_id);
        let decrypted = ctx
            .decrypt_bytes(envelope, Some(&aad))
            .map_err(|err| match err {
                CryptoError::NewerFormat => BackupError::NewerFormat,
                CryptoError::AuthenticationFailed | CryptoError::InvalidKey => {
                    BackupError::DecryptionFailed
                }
                _ => BackupError::CorruptedBackup,
            })?;
        serde_json::from_slice::<BackupPayload>(&decrypted)
            .map_err(|_| BackupError::CorruptedBackup)?
    } else {
        if package.encrypted_payload.is_some() {
            return Err(BackupError::CorruptedBackup);
        }
        let plain = package
            .plain_payload
            .as_ref()
            .ok_or(BackupError::CorruptedBackup)?;
        let plain_bytes = serde_json::to_vec(plain).map_err(|_| BackupError::CorruptedBackup)?;
        if sha256_hex(&plain_bytes) != package.payload_sha256 {
            return Err(BackupError::CorruptedBackup);
        }
        plain.clone()
    };

    if payload.project_id != package.project_id {
        return Err(BackupError::CorruptedBackup);
    }
    if payload.entries.len() < package.entry_count {
        return Err(BackupError::MissingEntry);
    }
    if payload.entries.len() != package.entry_count {
        return Err(BackupError::CorruptedBackup);
    }

    let mut seen_paths = HashSet::with_capacity(payload.entries.len());
    let mut decoded_entries = Vec::with_capacity(payload.entries.len());
    let mut actual_by_path: BTreeMap<&str, (u64, &str)> = BTreeMap::new();
    let mut sum_bytes = 0u64;

    for entry in &payload.entries {
        validate_entry_rel_path(&entry.relative_path)?;
        if !seen_paths.insert(entry.relative_path.as_str()) {
            return Err(BackupError::CorruptedBackup);
        }
        let raw_bytes = BASE64_STANDARD
            .decode(&entry.content_b64)
            .map_err(|_| BackupError::CorruptedBackup)?;
        if raw_bytes.len() as u64 != entry.size_bytes {
            return Err(BackupError::CorruptedBackup);
        }
        let actual_hash = sha256_hex(&raw_bytes);
        if actual_hash != entry.sha256 {
            return Err(BackupError::CorruptedBackup);
        }
        sum_bytes = sum_bytes.saturating_add(entry.size_bytes);
        actual_by_path.insert(
            entry.relative_path.as_str(),
            (entry.size_bytes, entry.sha256.as_str()),
        );
        decoded_entries.push((entry.relative_path.clone(), raw_bytes, actual_hash));
    }

    if !package.encrypted {
        if package.manifest.len() != package.entry_count {
            return Err(BackupError::MissingEntry);
        }
        for declared in &package.manifest {
            let Some(&(actual_size, actual_hash)) =
                actual_by_path.get(declared.relative_path.as_str())
            else {
                return Err(BackupError::MissingEntry);
            };
            if actual_size != declared.size_bytes || actual_hash != declared.sha256 {
                return Err(BackupError::CorruptedBackup);
            }
        }
    }

    if sum_bytes != package.total_plain_bytes {
        return Err(BackupError::CorruptedBackup);
    }

    Ok(VerifiedBackup {
        package,
        payload,
        decoded_entries,
    })
}

fn find_target_conflicts(target_dir: &Path, entries: &[(String, Vec<u8>, String)]) -> Vec<String> {
    let mut conflicts = Vec::new();
    if !target_dir.exists() {
        return conflicts;
    }
    for (rel, _, _) in entries {
        let candidate = target_dir.join(rel);
        if fs::symlink_metadata(&candidate).is_ok() {
            conflicts.push(rel.clone());
        }
    }
    conflicts
}

/// 恢复前完整校验预览：
/// - 校验格式版本（未知高版本返回 `NewerFormat`）、整体 `payload_sha256`、逐条目 SHA-256、缺件与篡改；
/// - 对加密备份：若未提供密钥返回 `key_verified = false, can_restore = false` 提示先解锁；
///   若提供错误密钥则返回 `Err(BackupError::DecryptionFailed)`；
/// - 列出目标目录冲突路径，保证预览零写入。
pub fn preview_restore(
    backup_path: &Path,
    target_dir: &Path,
    vault: Option<&VaultContext>,
) -> Result<RestorePreview, BackupError> {
    let package = parse_backup_package(backup_path)?;

    if package.encrypted && vault.is_none() {
        // 未提供密钥时先校验密文信封完整性，再明确告知需要解锁。
        let envelope = package
            .encrypted_payload
            .as_ref()
            .ok_or(BackupError::CorruptedBackup)?;
        if package.plain_payload.is_some() {
            return Err(BackupError::CorruptedBackup);
        }
        let env_bytes = serde_json::to_vec(envelope).map_err(|_| BackupError::CorruptedBackup)?;
        if sha256_hex(&env_bytes) != package.payload_sha256 {
            return Err(BackupError::CorruptedBackup);
        }
        return Ok(RestorePreview {
            version: package.version,
            backup_id: package.backup_id,
            project_id: package.project_id,
            project_topic: None,
            encrypted: true,
            key_verified: false,
            integrity_verified: false,
            entry_count: package.entry_count,
            total_plain_bytes: package.total_plain_bytes,
            entries: Vec::new(),
            target_dir: target_dir.to_path_buf(),
            target_has_conflicts: false,
            conflicting_paths: Vec::new(),
            can_restore: false,
            issues: vec!["ENCRYPTION_KEY_REQUIRED".to_owned()],
        });
    }

    let verified = verify_and_decode_payload(package, vault)?;
    let conflicting_paths = find_target_conflicts(target_dir, &verified.decoded_entries);
    let target_has_conflicts = !conflicting_paths.is_empty();
    let mut issues = Vec::new();
    if target_has_conflicts {
        issues.push("TARGET_CONFLICTS".to_owned());
    }

    let entries: Vec<BackupEntryManifest> = verified
        .payload
        .entries
        .iter()
        .map(|e| BackupEntryManifest {
            relative_path: e.relative_path.clone(),
            size_bytes: e.size_bytes,
            sha256: e.sha256.clone(),
        })
        .collect();

    Ok(RestorePreview {
        version: verified.package.version,
        backup_id: verified.package.backup_id,
        project_id: verified.package.project_id,
        project_topic: Some(verified.payload.project_topic),
        encrypted: verified.package.encrypted,
        key_verified: true,
        integrity_verified: true,
        entry_count: verified.package.entry_count,
        total_plain_bytes: verified.package.total_plain_bytes,
        entries,
        target_dir: target_dir.to_path_buf(),
        target_has_conflicts,
        conflicting_paths,
        can_restore: !target_has_conflicts,
        issues,
    })
}

/// 校验并恢复 `.fwbackup` 到干净目标目录：
/// - 在触碰目标目录前完成全部解密、格式版本、缺件、逐条目 SHA-256 与空间预算核验；
/// - 绝不覆盖已有文件（冲突返回 `AlreadyExists` 且零改动）；
/// - 任何写入或重读核验失败时自动回滚本次新建文件，保证既有数据零损伤。
pub fn restore_backup(
    backup_path: &Path,
    target_dir: &Path,
    vault: Option<&VaultContext>,
    max_available_bytes: Option<u64>,
) -> Result<RestoreResult, BackupError> {
    if target_dir.as_os_str().is_empty() {
        return Err(BackupError::InvalidPath);
    }
    if let Ok(meta) = fs::symlink_metadata(target_dir) {
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(BackupError::InvalidPath);
        }
    }

    let package = parse_backup_package(backup_path)?;
    let verified = verify_and_decode_payload(package, vault)?;

    if let Some(max_bytes) = max_available_bytes {
        if verified.package.total_plain_bytes > max_bytes {
            return Err(BackupError::InsufficientSpace);
        }
    }

    let conflicts = find_target_conflicts(target_dir, &verified.decoded_entries);
    if !conflicts.is_empty() {
        return Err(BackupError::AlreadyExists);
    }

    let mut created_dirs: Vec<PathBuf> = Vec::new();
    let mut created_files: Vec<PathBuf> = Vec::new();

    if !target_dir.exists() {
        fs::create_dir_all(target_dir)?;
        created_dirs.push(target_dir.to_path_buf());
    }

    let write_all_result = (|| -> Result<(), BackupError> {
        for (rel, bytes, expected_sha256) in &verified.decoded_entries {
            let segments = validate_entry_rel_path(rel)?;
            let (leaf, parents) = segments.split_last().ok_or(BackupError::CorruptedBackup)?;
            let mut dir_cursor = target_dir.to_path_buf();
            for seg in parents {
                dir_cursor.push(seg);
                match fs::symlink_metadata(&dir_cursor) {
                    Ok(meta) => {
                        if meta.file_type().is_symlink() || !meta.is_dir() {
                            return Err(BackupError::InvalidPath);
                        }
                    }
                    Err(err) if err.kind() == io::ErrorKind::NotFound => {
                        fs::create_dir(&dir_cursor)?;
                        created_dirs.push(dir_cursor.clone());
                    }
                    Err(err) => return Err(err.into()),
                }
            }

            let out_path = dir_cursor.join(leaf);
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&out_path)?;
            if let Err(err) = file.write_all(bytes).and_then(|()| file.sync_all()) {
                drop(file);
                let _ = fs::remove_file(&out_path);
                return Err(err.into());
            }
            drop(file);
            created_files.push(out_path.clone());

            // 恢复落盘后逐文件重读核验 SHA-256。
            let written = fs::read(&out_path)?;
            if sha256_hex(&written) != *expected_sha256 {
                return Err(BackupError::CorruptedBackup);
            }
        }
        Ok(())
    })();

    if let Err(err) = write_all_result {
        for file in created_files.into_iter().rev() {
            let _ = fs::remove_file(file);
        }
        for dir in created_dirs.into_iter().rev() {
            let _ = fs::remove_dir(dir);
        }
        return Err(err);
    }

    Ok(RestoreResult {
        backup_id: verified.package.backup_id,
        project_id: verified.package.project_id,
        target_dir: target_dir.to_path_buf(),
        restored_files: verified.decoded_entries.len(),
        restored_bytes: verified.package.total_plain_bytes,
        encrypted_source: verified.package.encrypted,
        verified: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::{ProtectionScope, VaultHeader};
    use serde_json::Value;
    use tempfile::TempDir;

    fn make_sample_project(root: &Path) -> PathBuf {
        let fw_dir = root.join(".folderweave");
        let snaps = fw_dir.join("snapshots");
        fs::create_dir_all(&snaps).unwrap();
        fs::write(
            fw_dir.join("project.json"),
            br#"{"id":"11111111-1111-4111-8111-111111111111","formatVersion":1}"#,
        )
        .unwrap();
        fs::write(fw_dir.join("project.db"), b"SQLite-mock-management-db-v1").unwrap();
        fs::write(snaps.join("snap-01.bin"), b"snapshot-payload-bytes-01").unwrap();
        // User original file outside `.folderweave`
        fs::write(root.join("contract-original.pdf"), b"ORIGINAL-PDF-BYTES").unwrap();
        fw_dir
    }

    #[test]
    fn default_policy_matches_delivery_crypto_v1_contract_and_auto_is_off() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../tests/delivery-crypto-v1.json")).unwrap();
        let section = &fixture["backup"];
        let policy = BackupPolicy::default();
        assert!(policy.validate().is_ok());

        assert_eq!(
            policy.auto_backup_enabled,
            section["defaultAutoBackupEnabled"]
        );
        assert_eq!(policy.daily_keep, section["defaultRetention"]["daily"]);
        assert_eq!(policy.weekly_keep, section["defaultRetention"]["weekly"]);
        assert_eq!(
            policy.forbid_inside_project_dir,
            section["forbidInsideProjectDir"]
        );
        assert_eq!(
            policy.encrypted_project_must_stay_encrypted,
            section["encryptedProjectMustStayEncrypted"]
        );
        assert_eq!(policy.hash_algorithm, section["hashAlgorithm"]);

        // Auto backup OFF by default
        assert!(!should_run_daily_backup(&policy, None, "2026-12-20"));

        // Enabled: runs once per calendar day
        let mut enabled = policy;
        enabled.auto_backup_enabled = true;
        assert!(should_run_daily_backup(&enabled, None, "2026-12-20"));
        assert!(should_run_daily_backup(
            &enabled,
            Some("2026-12-19"),
            "2026-12-20"
        ));
        assert!(!should_run_daily_backup(
            &enabled,
            Some("2026-12-20"),
            "2026-12-20"
        ));
    }

    #[test]
    fn rejects_backup_destination_inside_project_or_folderweave_or_symlink() {
        let tmp = TempDir::new().unwrap();
        let project_root = tmp.path().join("my-project");
        let fw_dir = make_sample_project(&project_root);
        let nested = project_root.join("sub").join("backups");
        fs::create_dir_all(&nested).unwrap();
        let outside = tmp.path().join("external-backups");
        fs::create_dir_all(&outside).unwrap();

        // Direct project root rejected
        assert_eq!(
            validate_backup_destination(&project_root, &project_root),
            Err(BackupError::InsideProjectDir)
        );
        // .folderweave rejected
        assert_eq!(
            validate_backup_destination(&project_root, &fw_dir),
            Err(BackupError::InsideProjectDir)
        );
        // Nested subdirectory rejected
        assert_eq!(
            validate_backup_destination(&project_root, &nested),
            Err(BackupError::InsideProjectDir)
        );
        // Uncreated nested subdirectory inside project rejected
        assert_eq!(
            validate_backup_destination(&project_root, &project_root.join("new-dir/bak")),
            Err(BackupError::InsideProjectDir)
        );

        // Symlink outside pointing inside project MUST also be rejected
        #[cfg(unix)]
        {
            let sneaky_link = tmp.path().join("sneaky-link");
            std::os::unix::fs::symlink(&nested, &sneaky_link).unwrap();
            assert_eq!(
                validate_backup_destination(&project_root, &sneaky_link),
                Err(BackupError::InsideProjectDir)
            );
            assert_eq!(
                validate_backup_destination(&project_root, &sneaky_link.join("child")),
                Err(BackupError::InsideProjectDir)
            );
        }

        // Valid external directory accepted, including sibling directory sharing a name prefix
        assert!(validate_backup_destination(&project_root, &outside).is_ok());
        let sibling_prefix = tmp.path().join("my-project-backups");
        fs::create_dir_all(&sibling_prefix).unwrap();
        assert!(validate_backup_destination(&project_root, &sibling_prefix).is_ok());

        // create_backup refuses writing inside project with zero files written
        let req = CreateBackupRequest {
            project_id: "11111111-1111-4111-8111-111111111111",
            project_topic: "项目A",
            project_root: &project_root,
            management_dir: &fw_dir,
            dest_dir: &nested,
            file_name: "bad.fwbackup",
            kind: BackupKind::Manual,
            pinned: false,
            created_at_day: "2026-12-20",
            created_at_ms: 1_700_000_000_000,
            project_encrypted: false,
            policy: &BackupPolicy::default(),
            max_available_bytes: None,
        };
        assert_eq!(
            create_backup(&req, None),
            Err(BackupError::InsideProjectDir)
        );
        assert!(!nested.join("bad.fwbackup").exists());
    }

    #[test]
    fn encrypted_project_forbids_plaintext_backup_and_roundtrips_encrypted() {
        let tmp = TempDir::new().unwrap();
        let project_root = tmp.path().join("secret-proj");
        let fw_dir = make_sample_project(&project_root);
        let backup_dir = tmp.path().join("backups");
        fs::create_dir_all(&backup_dir).unwrap();

        let (header, recovery_key, ctx) =
            VaultHeader::create(ProtectionScope::Project, "os-vault-key", 1_000).unwrap();
        let (_, _, wrong_ctx) =
            VaultHeader::create(ProtectionScope::Project, "other-vault-key", 1_000).unwrap();

        let req = CreateBackupRequest {
            project_id: "11111111-1111-4111-8111-111111111111",
            project_topic: "保密项目",
            project_root: &project_root,
            management_dir: &fw_dir,
            dest_dir: &backup_dir,
            file_name: "secret-20261220.fwbackup",
            kind: BackupKind::Manual,
            pinned: true,
            created_at_day: "2026-12-20",
            created_at_ms: 1_700_000_000_000,
            project_encrypted: true,
            policy: &BackupPolicy::default(),
            max_available_bytes: None,
        };

        // Attempting backup of encrypted project without vault MUST be rejected with zero output
        assert_eq!(
            create_backup(&req, None),
            Err(BackupError::PlaintextBackupForbidden)
        );
        assert!(!backup_dir.join("secret-20261220.fwbackup").exists());

        // Creating encrypted backup with valid vault succeeds
        let receipt = create_backup(&req, Some(&ctx)).unwrap();
        assert!(receipt.encrypted);
        assert!(receipt.verified);
        assert_eq!(receipt.entry_count, 3);

        // Raw .fwbackup on disk MUST NOT contain plaintext payload or filenames
        let raw_text = fs::read_to_string(&receipt.file_path).unwrap();
        assert!(!raw_text.contains("SQLite-mock-management-db-v1"));
        assert!(!raw_text.contains("snapshot-payload-bytes-01"));
        assert!(!raw_text.contains("project.db"));

        // Duplicate filename MUST NOT overwrite existing backup
        assert_eq!(
            create_backup(&req, Some(&ctx)),
            Err(BackupError::AlreadyExists)
        );

        let restore_target = tmp.path().join("restored-secret");

        // Preview without key reports encrypted & requires unlock; restore without key rejected
        let locked_preview = preview_restore(&receipt.file_path, &restore_target, None).unwrap();
        assert!(locked_preview.encrypted);
        assert!(!locked_preview.key_verified);
        assert!(!locked_preview.can_restore);
        assert_eq!(
            restore_backup(&receipt.file_path, &restore_target, None, None),
            Err(BackupError::EncryptionRequired)
        );
        assert!(!restore_target.exists());

        // Preview & restore with wrong key rejected with zero files created
        assert_eq!(
            preview_restore(&receipt.file_path, &restore_target, Some(&wrong_ctx)),
            Err(BackupError::DecryptionFailed)
        );
        assert_eq!(
            restore_backup(&receipt.file_path, &restore_target, Some(&wrong_ctx), None),
            Err(BackupError::DecryptionFailed)
        );
        assert!(!restore_target.exists());

        // Unlock using offline recovery key and restore successfully
        let recovered_ctx = header.unlock_with_recovery_key(&recovery_key).unwrap();
        let preview =
            preview_restore(&receipt.file_path, &restore_target, Some(&recovered_ctx)).unwrap();
        assert!(preview.can_restore);
        assert!(preview.integrity_verified);
        assert_eq!(preview.entry_count, 3);

        let restored = restore_backup(
            &receipt.file_path,
            &restore_target,
            Some(&recovered_ctx),
            None,
        )
        .unwrap();
        assert!(restored.verified);
        assert!(restored.encrypted_source);
        assert_eq!(restored.restored_files, 3);
        assert_eq!(
            fs::read(restore_target.join("project.db")).unwrap(),
            b"SQLite-mock-management-db-v1"
        );
        assert_eq!(
            fs::read(restore_target.join("snapshots/snap-01.bin")).unwrap(),
            b"snapshot-payload-bytes-01"
        );
        // Original user file untouched
        assert_eq!(
            fs::read(project_root.join("contract-original.pdf")).unwrap(),
            b"ORIGINAL-PDF-BYTES"
        );
    }

    #[test]
    fn insufficient_space_corrupted_missing_entry_and_conflict_leave_data_intact() {
        let tmp = TempDir::new().unwrap();
        let project_root = tmp.path().join("proj-safe");
        let fw_dir = make_sample_project(&project_root);
        let backup_dir = tmp.path().join("backups");
        fs::create_dir_all(&backup_dir).unwrap();

        // 1. Insufficient space during backup: fails cleanly, leaves no partial file, project untouched
        let oos_req = CreateBackupRequest {
            project_id: "11111111-1111-4111-8111-111111111111",
            project_topic: "常规项目",
            project_root: &project_root,
            management_dir: &fw_dir,
            dest_dir: &backup_dir,
            file_name: "oos.fwbackup",
            kind: BackupKind::Daily,
            pinned: false,
            created_at_day: "2026-12-20",
            created_at_ms: 1_700_000_000_000,
            project_encrypted: false,
            policy: &BackupPolicy::default(),
            max_available_bytes: Some(32),
        };
        assert_eq!(
            create_backup(&oos_req, None),
            Err(BackupError::InsufficientSpace)
        );
        assert_eq!(fs::read_dir(&backup_dir).unwrap().count(), 0);
        assert_eq!(
            fs::read(fw_dir.join("project.db")).unwrap(),
            b"SQLite-mock-management-db-v1"
        );

        // Create a valid plaintext backup
        let ok_req = CreateBackupRequest {
            file_name: "good.fwbackup",
            max_available_bytes: None,
            ..oos_req
        };
        let receipt = create_backup(&ok_req, None).unwrap();

        // 2. Corrupted backup (bit flip in content) rejected without touching existing target data
        let existing_target = tmp.path().join("existing-target");
        fs::create_dir_all(&existing_target).unwrap();
        fs::write(existing_target.join("keep.txt"), b"DO-NOT-TOUCH").unwrap();

        let corrupted_path = backup_dir.join("corrupted.fwbackup");
        let mut pkg: BackupPackage =
            serde_json::from_slice(&fs::read(&receipt.file_path).unwrap()).unwrap();
        pkg.plain_payload.as_mut().unwrap().entries[0].content_b64 =
            BASE64_STANDARD.encode(b"TAMPERED-CONTENT");
        fs::write(&corrupted_path, serde_json::to_vec(&pkg).unwrap()).unwrap();
        assert_eq!(
            restore_backup(&corrupted_path, &existing_target, None, None),
            Err(BackupError::CorruptedBackup)
        );
        assert_eq!(
            fs::read(existing_target.join("keep.txt")).unwrap(),
            b"DO-NOT-TOUCH"
        );
        assert!(!existing_target.join("project.db").exists());

        // 3. Missing entry declared in manifest rejected with MissingEntry
        let missing_path = backup_dir.join("missing-entry.fwbackup");
        let mut pkg_missing: BackupPackage =
            serde_json::from_slice(&fs::read(&receipt.file_path).unwrap()).unwrap();
        pkg_missing.plain_payload.as_mut().unwrap().entries.pop();
        let recalculated_hash =
            sha256_hex(&serde_json::to_vec(pkg_missing.plain_payload.as_ref().unwrap()).unwrap());
        pkg_missing.payload_sha256 = recalculated_hash;
        fs::write(&missing_path, serde_json::to_vec(&pkg_missing).unwrap()).unwrap();
        assert_eq!(
            restore_backup(&missing_path, &existing_target, None, None),
            Err(BackupError::MissingEntry)
        );
        assert_eq!(
            fs::read(existing_target.join("keep.txt")).unwrap(),
            b"DO-NOT-TOUCH"
        );

        // 4. Insufficient space during restore rejected with zero damage
        assert_eq!(
            restore_backup(&receipt.file_path, &existing_target, None, Some(10)),
            Err(BackupError::InsufficientSpace)
        );
        assert!(!existing_target.join("project.db").exists());

        // 5. Existing conflicting file in target_dir rejected with AlreadyExists and never overwritten
        fs::write(existing_target.join("project.db"), b"EXISTING-LIVE-DB").unwrap();
        let conflict_preview = preview_restore(&receipt.file_path, &existing_target, None).unwrap();
        assert!(conflict_preview.target_has_conflicts);
        assert!(!conflict_preview.can_restore);
        assert_eq!(
            restore_backup(&receipt.file_path, &existing_target, None, None),
            Err(BackupError::AlreadyExists)
        );
        assert_eq!(
            fs::read(existing_target.join("project.db")).unwrap(),
            b"EXISTING-LIVE-DB"
        );

        // 6. Newer format version rejected
        let newer_path = backup_dir.join("future.fwbackup");
        fs::write(&newer_path, br#"{"version":99}"#).unwrap();
        assert_eq!(
            preview_restore(&newer_path, &existing_target, None),
            Err(BackupError::NewerFormat)
        );

        // 7. Plaintext backup restores cleanly into an empty directory with verified bytes
        let clean_restore = tmp.path().join("clean-plain-restore");
        let plain_preview = preview_restore(&receipt.file_path, &clean_restore, None).unwrap();
        assert!(plain_preview.can_restore);
        assert!(plain_preview.integrity_verified);
        assert!(!plain_preview.encrypted);
        let plain_res = restore_backup(&receipt.file_path, &clean_restore, None, None).unwrap();
        assert!(plain_res.verified);
        assert!(!plain_res.encrypted_source);
        assert_eq!(plain_res.restored_files, 3);
        assert_eq!(
            fs::read(clean_restore.join("project.db")).unwrap(),
            b"SQLite-mock-management-db-v1"
        );
    }

    #[test]
    fn retention_pruning_enforces_7_daily_4_weekly_keeps_pinned_manual_and_never_deletes_sole_valid(
    ) {
        let tmp = TempDir::new().unwrap();
        let mut items = Vec::new();

        // 10 daily backups (1 pinned oldest + 9 normal -> 7 newest normal + 1 pinned kept, 2 pruned)
        for day in 1..=10u64 {
            let p = tmp.path().join(format!("daily-{day:02}.fwbackup"));
            fs::write(&p, b"bak").unwrap();
            items.push(BackupInventoryItem {
                backup_id: format!("d-{day:02}"),
                file_path: p,
                created_at_day: format!("2026-12-{day:02}"),
                created_at_ms: day * 86_400_000,
                kind: BackupKind::Daily,
                pinned: day == 1,
                valid: true,
            });
        }

        // 6 weekly backups (-> 4 newest kept, 2 pruned)
        for week in 1..=6u64 {
            let p = tmp.path().join(format!("weekly-{week:02}.fwbackup"));
            fs::write(&p, b"bak").unwrap();
            items.push(BackupInventoryItem {
                backup_id: format!("w-{week:02}"),
                file_path: p,
                created_at_day: format!("2026-11-{:02}", week * 4),
                created_at_ms: week * 7 * 86_400_000,
                kind: BackupKind::Weekly,
                pinned: false,
                valid: true,
            });
        }

        // 1 manual backup (always kept)
        let mp = tmp.path().join("manual-01.fwbackup");
        fs::write(&mp, b"bak").unwrap();
        items.push(BackupInventoryItem {
            backup_id: "m-01".into(),
            file_path: mp.clone(),
            created_at_day: "2026-01-01".into(),
            created_at_ms: 1,
            kind: BackupKind::Manual,
            pinned: false,
            valid: true,
        });

        // Invalid policy (0 keep) MUST be rejected
        let invalid_policy = BackupPolicy {
            daily_keep: 0,
            ..Default::default()
        };
        assert_eq!(
            prune_backups(&items, &invalid_policy, false),
            Err(BackupError::InvalidPolicy)
        );

        let report = prune_backups(&items, &BackupPolicy::default(), true).unwrap();
        assert!(!report.preserved_sole_valid);
        assert_eq!(report.pruned_ids, vec!["d-02", "d-03", "w-01", "w-02"]);
        assert!(report.kept_ids.contains(&"d-01".to_owned())); // pinned
        assert!(report.kept_ids.contains(&"m-01".to_owned())); // manual
        assert!(!tmp.path().join("daily-02.fwbackup").exists());
        assert!(!tmp.path().join("weekly-01.fwbackup").exists());
        assert!(mp.exists());

        // Sole valid backup protection: even if newer backups are invalid and fill the keep window,
        // the sole valid backup MUST NOT be deleted.
        let mut sole_items = Vec::new();
        for i in 1..=8u64 {
            let p = tmp.path().join(format!("sole-{i:02}.fwbackup"));
            fs::write(&p, b"bak").unwrap();
            sole_items.push(BackupInventoryItem {
                backup_id: format!("s-{i:02}"),
                file_path: p,
                created_at_day: format!("2026-12-{i:02}"),
                created_at_ms: i * 1_000,
                kind: BackupKind::Daily,
                pinned: false,
                valid: i == 1, // only oldest is valid; 2..=8 are invalid
            });
        }
        let sole_report = prune_backups(&sole_items, &BackupPolicy::default(), true).unwrap();
        assert!(sole_report.preserved_sole_valid);
        assert!(sole_report.kept_ids.contains(&"s-01".to_owned()));
        assert!(tmp.path().join("sole-01.fwbackup").exists());
    }
}
