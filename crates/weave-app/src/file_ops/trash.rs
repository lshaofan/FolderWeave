//! C08 统一回收站（Q28、Q29）：托管回收、原位或指定位置无覆盖恢复、保留期管理与不可靠卷禁删。

use super::{
    atomic_write_json, ensure_real_dir, hex_lower, map_exclusive_io_error, now_ms,
    resolve_relative_path, sha256_file, validate_entry_name, STREAM_BUF_SIZE,
};
use crate::project::ProjectError;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub const TRASH_FORMAT_VERSION: u32 = 1;
pub const DEFAULT_RETENTION_DAYS: u32 = 30;
pub const MIN_RETENTION_DAYS: u32 = 1;
pub const MAX_RETENTION_DAYS: u32 = 3650;

const MS_PER_DAY: u64 = 86_400_000;
const MANIFEST_FILE: &str = "manifest.json";
const ITEMS_DIR: &str = "items";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TrashMode {
    System,
    Managed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashEntry {
    pub id: String,
    pub record_id: String,
    pub original_path: Vec<String>,
    pub trashed_at_ms: u64,
    pub size: u64,
    pub retention_days: u32,
    pub sha256: String,
    pub mode: TrashMode,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashSummary {
    pub version: u32,
    pub retention_days: u32,
    pub can_delete: bool,
    pub items: Vec<TrashEntry>,
}

impl TrashSummary {
    pub fn empty_readonly() -> Self {
        Self {
            version: TRASH_FORMAT_VERSION,
            retention_days: DEFAULT_RETENTION_DAYS,
            can_delete: false,
            items: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoredFile {
    pub entry_id: String,
    pub record_id: String,
    pub restored_path: PathBuf,
    pub sha256: String,
    pub size: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TrashManifest {
    version: u32,
    retention_days: u32,
    items: Vec<TrashEntry>,
}

#[derive(Clone, Debug)]
pub struct ManagedTrash {
    trash_root: PathBuf,
    payload_dir: PathBuf,
    manifest_path: PathBuf,
    retention_days: u32,
    entries: Vec<TrashEntry>,
}

fn validate_retention_days(days: u32) -> Result<(), ProjectError> {
    if (MIN_RETENTION_DAYS..=MAX_RETENTION_DAYS).contains(&days) {
        Ok(())
    } else {
        Err(ProjectError::InvalidMetadata)
    }
}

fn stream_copy_exclusive_verified(
    src_path: &Path,
    dst_path: &Path,
    expected_sha256: &str,
    expected_size: u64,
) -> Result<(), ProjectError> {
    let mut src = File::open(src_path)?;
    let mut dst = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dst_path)
        .map_err(map_exclusive_io_error)?;

    let mut hasher = Sha256::new();
    let mut buf = [0u8; STREAM_BUF_SIZE];
    let mut copied = 0u64;
    let copy_result: io::Result<()> = (|| {
        loop {
            let n = src.read(&mut buf)?;
            if n == 0 {
                break;
            }
            dst.write_all(&buf[..n])?;
            hasher.update(&buf[..n]);
            copied = copied.saturating_add(n as u64);
        }
        dst.sync_all()
    })();

    drop(dst);
    if let Err(err) = copy_result {
        let _ = fs::remove_file(dst_path);
        return Err(err.into());
    }

    let stream_sha = hex_lower(&hasher.finalize());
    if copied != expected_size || stream_sha != expected_sha256 {
        let _ = fs::remove_file(dst_path);
        return Err(ProjectError::StorageChanged);
    }

    let (disk_sha, disk_size) = match sha256_file(dst_path) {
        Ok(res) => res,
        Err(err) => {
            let _ = fs::remove_file(dst_path);
            return Err(err);
        }
    };
    if disk_size != expected_size || disk_sha != expected_sha256 {
        let _ = fs::remove_file(dst_path);
        return Err(ProjectError::StorageChanged);
    }
    Ok(())
}

impl ManagedTrash {
    /// 打开或初始化托管回收站。已存在清单时沿用已落盘保留期与条目列表。
    pub fn open(trash_root: &Path, retention_days: u32) -> Result<Self, ProjectError> {
        validate_retention_days(retention_days)?;
        fs::create_dir_all(trash_root)?;
        ensure_real_dir(trash_root)?;

        let payload_dir = trash_root.join(ITEMS_DIR);
        fs::create_dir_all(&payload_dir)?;
        ensure_real_dir(&payload_dir)?;

        let manifest_path = trash_root.join(MANIFEST_FILE);
        match fs::symlink_metadata(&manifest_path) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.is_file() {
                    return Err(ProjectError::InvalidProject);
                }
                let raw = fs::read(&manifest_path)?;
                #[derive(Deserialize)]
                struct Header {
                    version: u32,
                }
                let header: Header =
                    serde_json::from_slice(&raw).map_err(|_| ProjectError::InvalidProject)?;
                if header.version > TRASH_FORMAT_VERSION {
                    return Err(ProjectError::NewerFormat);
                }
                let manifest: TrashManifest =
                    serde_json::from_slice(&raw).map_err(|_| ProjectError::InvalidProject)?;
                validate_retention_days(manifest.retention_days)?;
                Ok(Self {
                    trash_root: trash_root.to_path_buf(),
                    payload_dir,
                    manifest_path,
                    retention_days: manifest.retention_days,
                    entries: manifest.items,
                })
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                let trash = Self {
                    trash_root: trash_root.to_path_buf(),
                    payload_dir,
                    manifest_path,
                    retention_days,
                    entries: Vec::new(),
                };
                trash.persist()?;
                Ok(trash)
            }
            Err(err) => Err(err.into()),
        }
    }

    /// 卷无法提供可靠恢复能力时直接禁删。
    pub fn can_safely_delete(volume_reliable: bool) -> bool {
        volume_reliable
    }

    pub fn trash_root(&self) -> &Path {
        &self.trash_root
    }

    pub fn retention_days(&self) -> u32 {
        self.retention_days
    }

    pub fn entries(&self) -> &[TrashEntry] {
        &self.entries
    }

    pub fn get(&self, id: &str) -> Option<&TrashEntry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    pub fn summary(&self, volume_reliable: bool) -> TrashSummary {
        TrashSummary {
            version: TRASH_FORMAT_VERSION,
            retention_days: self.retention_days,
            can_delete: Self::can_safely_delete(volume_reliable),
            items: self.entries.clone(),
        }
    }

    /// 调整回收站保留天数（1..=3650）并落盘。
    pub fn set_retention_days(&mut self, days: u32) -> Result<(), ProjectError> {
        validate_retention_days(days)?;
        self.retention_days = days;
        self.persist()
    }

    /// 将文件托管移入回收站。仅在 `volume_reliable == true` 时允许执行。
    pub fn trash_file(
        &mut self,
        root: &Path,
        rel_path: &[String],
        record_id: &str,
        volume_reliable: bool,
    ) -> Result<TrashEntry, ProjectError> {
        if !Self::can_safely_delete(volume_reliable) {
            return Err(ProjectError::NoRecovery);
        }
        if record_id.trim().is_empty() {
            return Err(ProjectError::InvalidMetadata);
        }
        let src_path = resolve_relative_path(root, rel_path)?;
        let (src_sha, src_size) = sha256_file(&src_path)?;

        let id = Uuid::new_v4().to_string();
        let payload_path = self.payload_dir.join(&id);
        stream_copy_exclusive_verified(&src_path, &payload_path, &src_sha, src_size)?;

        // 移除原件前再次核验源文件未在拷贝期间被外部修改。
        let (recheck_sha, recheck_size) = match sha256_file(&src_path) {
            Ok(res) => res,
            Err(err) => {
                let _ = fs::remove_file(&payload_path);
                return Err(err);
            }
        };
        if recheck_sha != src_sha || recheck_size != src_size {
            let _ = fs::remove_file(&payload_path);
            return Err(ProjectError::StorageChanged);
        }

        let entry = TrashEntry {
            id: id.clone(),
            record_id: record_id.to_owned(),
            original_path: rel_path.to_vec(),
            trashed_at_ms: now_ms(),
            size: src_size,
            retention_days: self.retention_days,
            sha256: src_sha,
            mode: TrashMode::Managed,
        };

        self.entries.push(entry.clone());
        if let Err(err) = self.persist() {
            self.entries.pop();
            let _ = fs::remove_file(&payload_path);
            return Err(err);
        }

        if let Err(err) = fs::remove_file(&src_path) {
            self.entries.pop();
            let _ = self.persist();
            let _ = fs::remove_file(&payload_path);
            return Err(err.into());
        }

        Ok(entry)
    }

    /// 恢复回收站条目至 `dest_dir`（可选 `custom_name`），沿用原 `record_id`。
    /// 绝不覆盖目标目录同名文件：冲突时返回 `AlreadyExists` 并完整保留双方。
    pub fn restore_entry(
        &mut self,
        id: &str,
        dest_dir: &Path,
        custom_name: Option<&str>,
    ) -> Result<RestoredFile, ProjectError> {
        ensure_real_dir(dest_dir)?;
        let idx = self
            .entries
            .iter()
            .position(|entry| entry.id == id)
            .ok_or(ProjectError::NoRecovery)?;
        let entry = self.entries[idx].clone();

        let target_name = match custom_name {
            Some(name) => {
                validate_entry_name(name)?;
                name.to_owned()
            }
            None => {
                let orig = entry
                    .original_path
                    .last()
                    .ok_or(ProjectError::InvalidName)?;
                validate_entry_name(orig)?;
                orig.clone()
            }
        };

        let payload_path = self.payload_dir.join(&entry.id);
        let (payload_sha, payload_size) = match sha256_file(&payload_path) {
            Ok(res) => res,
            Err(_) => return Err(ProjectError::NoRecovery),
        };
        if payload_sha != entry.sha256 || payload_size != entry.size {
            return Err(ProjectError::StorageChanged);
        }

        let dest_path = dest_dir.join(&target_name);
        stream_copy_exclusive_verified(&payload_path, &dest_path, &entry.sha256, entry.size)?;

        self.entries.remove(idx);
        if let Err(err) = self.persist() {
            // 清单保存失败时回滚条目记录，保留已恢复副本但暴露存储错误。
            self.entries.insert(idx, entry);
            return Err(err);
        }
        let _ = fs::remove_file(&payload_path);

        Ok(RestoredFile {
            entry_id: entry.id,
            record_id: entry.record_id,
            restored_path: dest_path,
            sha256: entry.sha256,
            size: entry.size,
        })
    }

    /// 原位恢复到项目根下的 `original_path`（自动补建缺失的安全父目录，仍禁止覆盖同名文件）。
    pub fn restore_to_original(
        &mut self,
        id: &str,
        project_root: &Path,
    ) -> Result<RestoredFile, ProjectError> {
        ensure_real_dir(project_root)?;
        let entry = self.get(id).ok_or(ProjectError::NoRecovery)?.clone();
        if entry.original_path.is_empty() {
            return Err(ProjectError::InvalidName);
        }
        let mut parent = project_root.to_path_buf();
        let parent_segments = &entry.original_path[..entry.original_path.len() - 1];
        for seg in parent_segments {
            validate_entry_name(seg)?;
            parent.push(seg);
            match fs::symlink_metadata(&parent) {
                Ok(meta) => {
                    if meta.file_type().is_symlink() || !meta.is_dir() {
                        return Err(ProjectError::InvalidProject);
                    }
                }
                Err(err) if err.kind() == io::ErrorKind::NotFound => {
                    fs::create_dir(&parent)?;
                }
                Err(err) => return Err(err.into()),
            }
        }
        self.restore_entry(id, &parent, None)
    }

    /// 清理已超过各自保留期的条目，未过期条目原样保留。
    pub fn purge_expired(&mut self, current_ms: u64) -> Result<Vec<TrashEntry>, ProjectError> {
        let mut expired = Vec::new();
        let mut retained = Vec::with_capacity(self.entries.len());
        for entry in self.entries.drain(..) {
            let expire_at = entry
                .trashed_at_ms
                .saturating_add(u64::from(entry.retention_days).saturating_mul(MS_PER_DAY));
            if current_ms >= expire_at {
                expired.push(entry);
            } else {
                retained.push(entry);
            }
        }
        self.entries = retained;
        self.persist()?;
        for entry in &expired {
            let _ = fs::remove_file(self.payload_dir.join(&entry.id));
        }
        Ok(expired)
    }

    fn persist(&self) -> Result<(), ProjectError> {
        let manifest = TrashManifest {
            version: TRASH_FORMAT_VERSION,
            retention_days: self.retention_days,
            items: self.entries.clone(),
        };
        atomic_write_json(&self.manifest_path, &manifest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn matches_safety_v1_trash_summary_contract() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../../tests/safety-v1.json")).unwrap();
        let summary = TrashSummary::empty_readonly();
        assert_eq!(
            serde_json::to_value(&summary).unwrap(),
            fixture["trashSummary"]
        );
    }

    #[test]
    fn blocks_delete_when_volume_is_unreliable() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("project");
        let trash_dir = dir.path().join("trash");
        fs::create_dir_all(&root).unwrap();
        let file_path = root.join("重要合同.pdf");
        fs::write(&file_path, b"contract-content").unwrap();

        let mut trash = ManagedTrash::open(&trash_dir, DEFAULT_RETENTION_DAYS).unwrap();
        assert!(!ManagedTrash::can_safely_delete(false));
        assert!(!trash.summary(false).can_delete);

        let err = trash
            .trash_file(&root, &["重要合同.pdf".into()], "rec-01", false)
            .unwrap_err();
        assert_eq!(err, ProjectError::NoRecovery);
        assert!(file_path.exists());
        assert_eq!(fs::read(&file_path).unwrap(), b"contract-content");
        assert!(trash.entries().is_empty());
    }

    #[test]
    fn trashes_persists_and_restores_preserving_record_id_without_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("project");
        let sub = root.join("方案");
        let trash_dir = dir.path().join("trash");
        let restore_alt = dir.path().join("alt-restore");
        fs::create_dir_all(&sub).unwrap();
        fs::create_dir_all(&restore_alt).unwrap();

        let orig_file = sub.join("立面图.dwg");
        let content = b"dwg-binary-payload-v1";
        fs::write(&orig_file, content).unwrap();

        let mut trash = ManagedTrash::open(&trash_dir, DEFAULT_RETENTION_DAYS).unwrap();
        let entry = trash
            .trash_file(
                &root,
                &["方案".into(), "立面图.dwg".into()],
                "record-uuid-42",
                true,
            )
            .unwrap();
        assert!(!orig_file.exists());
        assert_eq!(entry.record_id, "record-uuid-42");
        assert_eq!(entry.original_path, ["方案", "立面图.dwg"]);
        assert_eq!(entry.size, content.len() as u64);
        assert_eq!(entry.retention_days, 30);
        assert_eq!(entry.mode, TrashMode::Managed);

        // 重启后重新打开，清单完整保留
        let mut reopened = ManagedTrash::open(&trash_dir, DEFAULT_RETENTION_DAYS).unwrap();
        assert_eq!(reopened.entries().len(), 1);
        assert_eq!(reopened.entries()[0], entry);

        // 在原位置放置外部新文件，尝试原位恢复必须返回 AlreadyExists 且保留双方
        fs::write(&orig_file, b"brand-new-external-file").unwrap();
        let conflict = reopened.restore_to_original(&entry.id, &root).unwrap_err();
        assert_eq!(conflict, ProjectError::AlreadyExists);
        assert_eq!(fs::read(&orig_file).unwrap(), b"brand-new-external-file");
        assert_eq!(reopened.entries().len(), 1);

        // 改名恢复到指定目录成功，且沿用原 record_id
        let restored = reopened
            .restore_entry(&entry.id, &restore_alt, Some("立面图_恢复.dwg"))
            .unwrap();
        assert_eq!(restored.record_id, "record-uuid-42");
        assert_eq!(restored.sha256, entry.sha256);
        assert_eq!(fs::read(&restored.restored_path).unwrap(), content);
        assert_eq!(fs::read(&orig_file).unwrap(), b"brand-new-external-file");
        assert!(reopened.entries().is_empty());
    }

    #[test]
    fn enforces_retention_days_bounds_and_persistence() {
        let dir = tempfile::tempdir().unwrap();
        let trash_dir = dir.path().join("trash");
        assert_eq!(
            ManagedTrash::open(&trash_dir, 0).unwrap_err(),
            ProjectError::InvalidMetadata
        );
        assert_eq!(
            ManagedTrash::open(&trash_dir, 3651).unwrap_err(),
            ProjectError::InvalidMetadata
        );

        let mut trash = ManagedTrash::open(&trash_dir, 30).unwrap();
        assert_eq!(
            trash.set_retention_days(0).unwrap_err(),
            ProjectError::InvalidMetadata
        );
        assert_eq!(
            trash.set_retention_days(4000).unwrap_err(),
            ProjectError::InvalidMetadata
        );
        trash.set_retention_days(90).unwrap();
        assert_eq!(trash.retention_days(), 90);

        let reopened = ManagedTrash::open(&trash_dir, 30).unwrap();
        assert_eq!(reopened.retention_days(), 90);
        assert_eq!(reopened.summary(true).retention_days, 90);
    }

    #[test]
    fn detects_corrupted_trash_payload_on_restore() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("project");
        let trash_dir = dir.path().join("trash");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("note.txt"), b"original-note").unwrap();

        let mut trash = ManagedTrash::open(&trash_dir, 30).unwrap();
        let entry = trash
            .trash_file(&root, &["note.txt".into()], "rec-note", true)
            .unwrap();

        // 外部篡改回收站正文
        fs::write(trash_dir.join(ITEMS_DIR).join(&entry.id), b"tampered-note").unwrap();

        let err = trash.restore_entry(&entry.id, &root, None).unwrap_err();
        assert_eq!(err, ProjectError::StorageChanged);
        assert!(!root.join("note.txt").exists());
        assert_eq!(trash.entries().len(), 1);
    }
}
