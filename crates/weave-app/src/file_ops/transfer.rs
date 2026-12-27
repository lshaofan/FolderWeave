//! C07 排他新建、流式双向校验复制与跨卷搬运（Q29、Q22）。
//!
//! 任何目标写入均采用 `create_new(true)` 绝不覆盖已有文件；
//! 跨卷搬运必须在复制与源/目标双向 SHA-256 核验通过、且确认可安全回收后才回收源件。

use super::{
    atomic_write_json, ensure_real_dir, hex_lower, map_exclusive_io_error, now_ms,
    resolve_relative_path, sha256_file, trash::ManagedTrash, validate_entry_name, STREAM_BUF_SIZE,
};
use crate::project::ProjectError;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

pub const TRANSFER_JOURNAL_VERSION: u32 = 1;

/// 基于调用方已核验的文件描述符做有界流式校验。恢复时不重新解析绝对路径。
pub(crate) fn copy_digest(
    mut input: impl Read,
    mut output: impl Write,
    limit: u64,
    active: impl Fn() -> bool,
) -> io::Result<(String, u64)> {
    let mut hasher = Sha256::new();
    let mut size = 0;
    let mut buf = [0u8; STREAM_BUF_SIZE];
    loop {
        if !active() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        if size > limit {
            return Err(io::ErrorKind::InvalidData.into());
        }
        output.write_all(&buf[..n])?;
        hasher.update(&buf[..n]);
    }
    Ok((hex_lower(&hasher.finalize()), size))
}

/// 排他新建普通文件，目标已存在时返回 `AlreadyExists` 且绝不覆盖原内容。
pub fn create_exclusive_file(
    dir: &Path,
    name: &str,
    content: &[u8],
) -> Result<PathBuf, ProjectError> {
    ensure_real_dir(dir)?;
    validate_entry_name(name)?;
    let target = dir.join(name);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(map_exclusive_io_error)?;
    if let Err(err) = file.write_all(content).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&target);
        return Err(err.into());
    }
    Ok(target)
}

/// 排他新建子目录，目标已存在时返回 `AlreadyExists`。
pub fn create_exclusive_dir(dir: &Path, name: &str) -> Result<PathBuf, ProjectError> {
    ensure_real_dir(dir)?;
    validate_entry_name(name)?;
    let target = dir.join(name);
    fs::create_dir(&target).map_err(map_exclusive_io_error)?;
    Ok(target)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyReceipt {
    pub source_path: PathBuf,
    pub destination_path: PathBuf,
    pub sha256: String,
    pub size: u64,
}

/// 流式复制并执行源/目标双向 SHA-256 核验；任意校验失败自动删除残缺目标且保留源文件。
pub fn copy_verified(
    src_dir: &Path,
    src_name: &str,
    dst_dir: &Path,
    dst_name: &str,
) -> Result<CopyReceipt, ProjectError> {
    copy_verified_inner(src_dir, src_name, dst_dir, dst_name, |_, _| {})
}

fn copy_verified_inner<F>(
    src_dir: &Path,
    src_name: &str,
    dst_dir: &Path,
    dst_name: &str,
    after_write_hook: F,
) -> Result<CopyReceipt, ProjectError>
where
    F: FnOnce(&Path, &Path),
{
    ensure_real_dir(src_dir)?;
    ensure_real_dir(dst_dir)?;
    validate_entry_name(src_name)?;
    validate_entry_name(dst_name)?;

    let src_path = src_dir.join(src_name);
    let dst_path = dst_dir.join(dst_name);
    if src_path == dst_path {
        return Err(ProjectError::AlreadyExists);
    }

    let (src_sha_before, src_size_before) = sha256_file(&src_path)?;

    let mut src_file = File::open(&src_path)?;
    let mut dst_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&dst_path)
        .map_err(map_exclusive_io_error)?;

    let mut stream_hasher = Sha256::new();
    let mut buf = [0u8; STREAM_BUF_SIZE];
    let mut copied = 0u64;
    let write_res: io::Result<()> = (|| {
        loop {
            let n = src_file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            dst_file.write_all(&buf[..n])?;
            stream_hasher.update(&buf[..n]);
            copied = copied.saturating_add(n as u64);
        }
        dst_file.sync_all()
    })();
    drop(dst_file);
    drop(src_file);

    if let Err(err) = write_res {
        let _ = fs::remove_file(&dst_path);
        return Err(err.into());
    }

    after_write_hook(&src_path, &dst_path);

    let stream_sha = hex_lower(&stream_hasher.finalize());
    if copied != src_size_before || stream_sha != src_sha_before {
        let _ = fs::remove_file(&dst_path);
        return Err(ProjectError::StorageChanged);
    }

    let (dst_sha, dst_size) = match sha256_file(&dst_path) {
        Ok(res) => res,
        Err(err) => {
            let _ = fs::remove_file(&dst_path);
            return Err(err);
        }
    };
    let (src_sha_after, src_size_after) = match sha256_file(&src_path) {
        Ok(res) => res,
        Err(err) => {
            let _ = fs::remove_file(&dst_path);
            return Err(err);
        }
    };

    if dst_size != src_size_before
        || dst_sha != src_sha_before
        || src_size_after != src_size_before
        || src_sha_after != src_sha_before
    {
        let _ = fs::remove_file(&dst_path);
        return Err(ProjectError::StorageChanged);
    }

    Ok(CopyReceipt {
        source_path: src_path,
        destination_path: dst_path,
        sha256: dst_sha,
        size: dst_size,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TransferStepState {
    Planned,
    CopiedVerified,
    SourceRecycled,
    Completed,
    RolledBack,
    Conflict,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TransferKind {
    Copy,
    CrossVolumeMove,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferPlan {
    pub operation_id: String,
    pub record_id: String,
    pub kind: TransferKind,
    pub src_root: PathBuf,
    pub src_rel_path: Vec<String>,
    pub dst_dir: PathBuf,
    pub dst_name: String,
    pub volume_reliable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferRecord {
    pub operation_id: String,
    pub record_id: String,
    pub kind: TransferKind,
    pub src_root: PathBuf,
    pub src_rel_path: Vec<String>,
    pub dst_dir: PathBuf,
    pub dst_name: String,
    pub state: TransferStepState,
    pub sha256: Option<String>,
    pub size: Option<u64>,
    pub trash_entry_id: Option<String>,
    pub updated_at_ms: u64,
    pub conflict_reason: Option<String>,
}

impl TransferRecord {
    fn matches_plan(&self, plan: &TransferPlan) -> bool {
        self.operation_id == plan.operation_id
            && self.record_id == plan.record_id
            && self.kind == plan.kind
            && self.src_root == plan.src_root
            && self.src_rel_path == plan.src_rel_path
            && self.dst_dir == plan.dst_dir
            && self.dst_name == plan.dst_name
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JournalDisk {
    version: u32,
    records: Vec<TransferRecord>,
}

#[derive(Clone, Debug, Default)]
pub struct TransferJournal {
    path: Option<PathBuf>,
    records: Vec<TransferRecord>,
}

impl TransferJournal {
    pub fn in_memory() -> Self {
        Self::default()
    }

    /// 打开持久化传输日志，重启后可依据 `operation_id` 幂等续接或撤销。
    pub fn open(path: &Path) -> Result<Self, ProjectError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        match fs::symlink_metadata(path) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.is_file() {
                    return Err(ProjectError::InvalidProject);
                }
                let raw = fs::read(path)?;
                #[derive(Deserialize)]
                struct Header {
                    version: u32,
                }
                let header: Header =
                    serde_json::from_slice(&raw).map_err(|_| ProjectError::InvalidProject)?;
                if header.version > TRANSFER_JOURNAL_VERSION {
                    return Err(ProjectError::NewerFormat);
                }
                let disk: JournalDisk =
                    serde_json::from_slice(&raw).map_err(|_| ProjectError::InvalidProject)?;
                Ok(Self {
                    path: Some(path.to_path_buf()),
                    records: disk.records,
                })
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                let journal = Self {
                    path: Some(path.to_path_buf()),
                    records: Vec::new(),
                };
                journal.persist()?;
                Ok(journal)
            }
            Err(err) => Err(err.into()),
        }
    }

    pub fn records(&self) -> &[TransferRecord] {
        &self.records
    }

    pub fn get(&self, operation_id: &str) -> Option<&TransferRecord> {
        self.records
            .iter()
            .find(|rec| rec.operation_id == operation_id)
    }

    fn upsert(&mut self, record: TransferRecord) -> Result<(), ProjectError> {
        if let Some(existing) = self
            .records
            .iter_mut()
            .find(|rec| rec.operation_id == record.operation_id)
        {
            *existing = record;
        } else {
            self.records.push(record);
        }
        self.persist()
    }

    fn persist(&self) -> Result<(), ProjectError> {
        if let Some(path) = &self.path {
            let disk = JournalDisk {
                version: TRANSFER_JOURNAL_VERSION,
                records: self.records.clone(),
            };
            atomic_write_json(path, &disk)?;
        }
        Ok(())
    }
}

fn split_source_dir_and_name(
    src_root: &Path,
    src_rel_path: &[String],
) -> Result<(PathBuf, String), ProjectError> {
    let full = resolve_relative_path(src_root, src_rel_path)?;
    let file_name = src_rel_path
        .last()
        .ok_or(ProjectError::InvalidName)?
        .clone();
    let parent = full
        .parent()
        .ok_or(ProjectError::InvalidProject)?
        .to_path_buf();
    Ok((parent, file_name))
}

fn check_idempotency(
    journal: &TransferJournal,
    plan: &TransferPlan,
) -> Result<Option<TransferRecord>, ProjectError> {
    if plan.operation_id.trim().is_empty() || plan.record_id.trim().is_empty() {
        return Err(ProjectError::InvalidMetadata);
    }
    if let Some(existing) = journal.get(&plan.operation_id) {
        if !existing.matches_plan(plan) {
            return Err(ProjectError::OpConflict);
        }
        if existing.state == TransferStepState::Completed {
            return Ok(Some(existing.clone()));
        }
    }
    Ok(None)
}

/// 执行带操作号幂等与双向校验的复制。
pub fn copy_with_journal(
    journal: &mut TransferJournal,
    plan: &TransferPlan,
) -> Result<TransferRecord, ProjectError> {
    if plan.kind != TransferKind::Copy {
        return Err(ProjectError::InvalidMetadata);
    }
    if let Some(done) = check_idempotency(journal, plan)? {
        return Ok(done);
    }
    let (src_dir, src_name) = split_source_dir_and_name(&plan.src_root, &plan.src_rel_path)?;

    let mut record = TransferRecord {
        operation_id: plan.operation_id.clone(),
        record_id: plan.record_id.clone(),
        kind: plan.kind,
        src_root: plan.src_root.clone(),
        src_rel_path: plan.src_rel_path.clone(),
        dst_dir: plan.dst_dir.clone(),
        dst_name: plan.dst_name.clone(),
        state: TransferStepState::Planned,
        sha256: None,
        size: None,
        trash_entry_id: None,
        updated_at_ms: now_ms(),
        conflict_reason: None,
    };
    journal.upsert(record.clone())?;

    let receipt = copy_verified(&src_dir, &src_name, &plan.dst_dir, &plan.dst_name)?;
    record.sha256 = Some(receipt.sha256);
    record.size = Some(receipt.size);
    record.state = TransferStepState::CopiedVerified;
    record.updated_at_ms = now_ms();
    journal.upsert(record.clone())?;

    record.state = TransferStepState::Completed;
    record.updated_at_ms = now_ms();
    journal.upsert(record.clone())?;
    Ok(record)
}

/// 跨卷安全移动：先流式复制并双向核验 SHA-256，再核验源件未变更与回收站可用后才回收源件。
pub fn cross_volume_move_with_trash(
    journal: &mut TransferJournal,
    trash: &mut ManagedTrash,
    plan: &TransferPlan,
) -> Result<TransferRecord, ProjectError> {
    cross_volume_move_inner(journal, trash, plan, |_, _| {})
}

fn cross_volume_move_inner<F>(
    journal: &mut TransferJournal,
    trash: &mut ManagedTrash,
    plan: &TransferPlan,
    before_recycle_hook: F,
) -> Result<TransferRecord, ProjectError>
where
    F: FnOnce(&Path, &Path),
{
    if plan.kind != TransferKind::CrossVolumeMove {
        return Err(ProjectError::InvalidMetadata);
    }
    if let Some(done) = check_idempotency(journal, plan)? {
        return Ok(done);
    }
    if !ManagedTrash::can_safely_delete(plan.volume_reliable) {
        return Err(ProjectError::NoRecovery);
    }

    let (src_dir, src_name) = split_source_dir_and_name(&plan.src_root, &plan.src_rel_path)?;
    let src_path = src_dir.join(&src_name);

    let mut record = TransferRecord {
        operation_id: plan.operation_id.clone(),
        record_id: plan.record_id.clone(),
        kind: plan.kind,
        src_root: plan.src_root.clone(),
        src_rel_path: plan.src_rel_path.clone(),
        dst_dir: plan.dst_dir.clone(),
        dst_name: plan.dst_name.clone(),
        state: TransferStepState::Planned,
        sha256: None,
        size: None,
        trash_entry_id: None,
        updated_at_ms: now_ms(),
        conflict_reason: None,
    };
    journal.upsert(record.clone())?;

    let receipt = copy_verified(&src_dir, &src_name, &plan.dst_dir, &plan.dst_name)?;
    record.sha256 = Some(receipt.sha256.clone());
    record.size = Some(receipt.size);
    record.state = TransferStepState::CopiedVerified;
    record.updated_at_ms = now_ms();
    journal.upsert(record.clone())?;

    before_recycle_hook(&src_path, &receipt.destination_path);

    // 回收源件前再次确认源件未被外部修改、且目标副本依然完整。
    let source_ok = sha256_file(&src_path)
        .is_ok_and(|(sha, size)| sha == receipt.sha256 && size == receipt.size);
    let dest_ok = sha256_file(&receipt.destination_path)
        .is_ok_and(|(sha, size)| sha == receipt.sha256 && size == receipt.size);
    if !source_ok || !dest_ok {
        if dest_ok {
            let _ = fs::remove_file(&receipt.destination_path);
        }
        record.state = TransferStepState::Conflict;
        record.conflict_reason = Some(
            if !source_ok {
                "SOURCE_CHANGED_AFTER_COPY"
            } else {
                "DESTINATION_VERIFICATION_FAILED"
            }
            .to_owned(),
        );
        record.updated_at_ms = now_ms();
        let _ = journal.upsert(record);
        return Err(ProjectError::StorageChanged);
    }

    let trash_entry = trash.trash_file(
        &plan.src_root,
        &plan.src_rel_path,
        &plan.record_id,
        plan.volume_reliable,
    )?;
    record.trash_entry_id = Some(trash_entry.id);
    record.state = TransferStepState::SourceRecycled;
    record.updated_at_ms = now_ms();
    journal.upsert(record.clone())?;

    record.state = TransferStepState::Completed;
    record.updated_at_ms = now_ms();
    journal.upsert(record.clone())?;
    Ok(record)
}

/// 撤销已完成的复制或跨卷移动。若原路径已被外部新文件占用，保留双方并返回 `OpConflict`。
pub fn undo_transfer(
    journal: &mut TransferJournal,
    trash: &mut ManagedTrash,
    operation_id: &str,
) -> Result<TransferRecord, ProjectError> {
    let mut record = journal
        .get(operation_id)
        .cloned()
        .ok_or(ProjectError::NoRecovery)?;
    if record.state == TransferStepState::RolledBack {
        return Ok(record);
    }
    if record.state != TransferStepState::Completed {
        return Err(ProjectError::OpConflict);
    }

    let expected_sha = record.sha256.clone().ok_or(ProjectError::NoRecovery)?;
    let expected_size = record.size.ok_or(ProjectError::NoRecovery)?;
    let dst_path = record.dst_dir.join(&record.dst_name);

    let dest_unchanged = sha256_file(&dst_path)
        .is_ok_and(|(sha, size)| sha == expected_sha && size == expected_size);
    if !dest_unchanged {
        record.state = TransferStepState::Conflict;
        record.conflict_reason = Some("DESTINATION_MODIFIED_OR_MISSING".to_owned());
        record.updated_at_ms = now_ms();
        let _ = journal.upsert(record);
        return Err(ProjectError::OpConflict);
    }

    match record.kind {
        TransferKind::CrossVolumeMove => {
            let orig_path = resolve_relative_path(&record.src_root, &record.src_rel_path)?;
            if fs::symlink_metadata(&orig_path).is_ok() {
                // 原路径被外部新文件占用：绝不覆盖，保留双方与回收站条目。
                record.state = TransferStepState::Conflict;
                record.conflict_reason = Some("ORIGINAL_PATH_OCCUPIED".to_owned());
                record.updated_at_ms = now_ms();
                let _ = journal.upsert(record);
                return Err(ProjectError::OpConflict);
            }

            let trash_id = record
                .trash_entry_id
                .clone()
                .ok_or(ProjectError::NoRecovery)?;
            match trash.restore_to_original(&trash_id, &record.src_root) {
                Ok(_) => {}
                Err(ProjectError::AlreadyExists) => {
                    record.state = TransferStepState::Conflict;
                    record.conflict_reason = Some("ORIGINAL_PATH_OCCUPIED".to_owned());
                    record.updated_at_ms = now_ms();
                    let _ = journal.upsert(record);
                    return Err(ProjectError::OpConflict);
                }
                Err(err) => return Err(err),
            }

            fs::remove_file(&dst_path)?;
            record.state = TransferStepState::RolledBack;
            record.updated_at_ms = now_ms();
            journal.upsert(record.clone())?;
            Ok(record)
        }
        TransferKind::Copy => {
            let src_path = resolve_relative_path(&record.src_root, &record.src_rel_path)?;
            let source_intact = sha256_file(&src_path)
                .is_ok_and(|(sha, size)| sha == expected_sha && size == expected_size);
            if !source_intact {
                record.state = TransferStepState::Conflict;
                record.conflict_reason = Some("SOURCE_MISSING_OR_MODIFIED".to_owned());
                record.updated_at_ms = now_ms();
                let _ = journal.upsert(record);
                return Err(ProjectError::OpConflict);
            }
            fs::remove_file(&dst_path)?;
            record.state = TransferStepState::RolledBack;
            record.updated_at_ms = now_ms();
            journal.upsert(record.clone())?;
            Ok(record)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file_ops::trash::DEFAULT_RETENTION_DAYS;

    #[test]
    fn exclusive_create_file_and_dir_never_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let file = create_exclusive_file(dir.path(), "draft.md", b"v1").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"v1");
        assert_eq!(
            create_exclusive_file(dir.path(), "draft.md", b"v2").unwrap_err(),
            ProjectError::AlreadyExists
        );
        assert_eq!(fs::read(&file).unwrap(), b"v1");

        let sub = create_exclusive_dir(dir.path(), "附件").unwrap();
        assert!(sub.is_dir());
        assert_eq!(
            create_exclusive_dir(dir.path(), "附件").unwrap_err(),
            ProjectError::AlreadyExists
        );
    }

    #[test]
    fn copy_verified_deletes_corrupt_destination_and_keeps_source() {
        let dir = tempfile::tempdir().unwrap();
        let src_dir = dir.path().join("src");
        let dst_dir = dir.path().join("dst");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&dst_dir).unwrap();
        fs::write(src_dir.join("spec.pdf"), b"authentic-pdf-bytes").unwrap();

        // 模拟落盘后目标文件遭损坏，必须自动清理残缺目标且保留源文件
        let err = copy_verified_inner(&src_dir, "spec.pdf", &dst_dir, "spec.pdf", |_, dst| {
            fs::write(dst, b"corrupted-pdf-bytes").unwrap();
        })
        .unwrap_err();
        assert_eq!(err, ProjectError::StorageChanged);
        assert!(!dst_dir.join("spec.pdf").exists());
        assert_eq!(
            fs::read(src_dir.join("spec.pdf")).unwrap(),
            b"authentic-pdf-bytes"
        );

        // 正常拷贝双向校验通过
        let receipt = copy_verified(&src_dir, "spec.pdf", &dst_dir, "spec.pdf").unwrap();
        assert_eq!(receipt.size, b"authentic-pdf-bytes".len() as u64);
        assert_eq!(
            fs::read(&receipt.destination_path).unwrap(),
            b"authentic-pdf-bytes"
        );
    }

    #[test]
    fn cross_volume_move_aborts_without_recycling_if_unreliable_or_source_changed() {
        let dir = tempfile::tempdir().unwrap();
        let vol_a = dir.path().join("vol_a");
        let vol_b = dir.path().join("vol_b");
        let trash_dir = dir.path().join("trash");
        let journal_path = dir.path().join("journal.json");
        fs::create_dir_all(&vol_a).unwrap();
        fs::create_dir_all(&vol_b).unwrap();
        fs::write(vol_a.join("budget.xlsx"), b"xlsx-original").unwrap();

        let mut trash = ManagedTrash::open(&trash_dir, DEFAULT_RETENTION_DAYS).unwrap();
        let mut journal = TransferJournal::open(&journal_path).unwrap();

        // 1. 卷不可靠时直接拒移，源件保留、目标无写入
        let unreliable_plan = TransferPlan {
            operation_id: "op-unreliable".into(),
            record_id: "rec-1".into(),
            kind: TransferKind::CrossVolumeMove,
            src_root: vol_a.clone(),
            src_rel_path: vec!["budget.xlsx".into()],
            dst_dir: vol_b.clone(),
            dst_name: "budget.xlsx".into(),
            volume_reliable: false,
        };
        assert_eq!(
            cross_volume_move_with_trash(&mut journal, &mut trash, &unreliable_plan).unwrap_err(),
            ProjectError::NoRecovery
        );
        assert!(vol_a.join("budget.xlsx").exists());
        assert!(!vol_b.join("budget.xlsx").exists());

        // 2. 拷贝完成后、回收前源文件被外部修改：绝不回收源文件！
        let mutated_plan = TransferPlan {
            operation_id: "op-mutated".into(),
            record_id: "rec-1".into(),
            kind: TransferKind::CrossVolumeMove,
            src_root: vol_a.clone(),
            src_rel_path: vec!["budget.xlsx".into()],
            dst_dir: vol_b.clone(),
            dst_name: "budget.xlsx".into(),
            volume_reliable: true,
        };
        let err = cross_volume_move_inner(&mut journal, &mut trash, &mutated_plan, |src, _| {
            fs::write(src, b"xlsx-externally-edited").unwrap();
        })
        .unwrap_err();
        assert_eq!(err, ProjectError::StorageChanged);
        assert_eq!(
            fs::read(vol_a.join("budget.xlsx")).unwrap(),
            b"xlsx-externally-edited"
        );
        assert!(!vol_b.join("budget.xlsx").exists());
        assert!(trash.entries().is_empty());
        assert_eq!(
            journal.get("op-mutated").unwrap().state,
            TransferStepState::Conflict
        );
    }

    #[test]
    fn cross_volume_move_is_idempotent_and_undo_preserves_both_on_conflict() {
        let dir = tempfile::tempdir().unwrap();
        let vol_a = dir.path().join("vol_a");
        let vol_b = dir.path().join("vol_b");
        let trash_dir = dir.path().join("trash");
        let journal_path = dir.path().join("journal.json");
        fs::create_dir_all(&vol_a).unwrap();
        fs::create_dir_all(&vol_b).unwrap();
        fs::write(vol_a.join("plan.pdf"), b"plan-v1").unwrap();

        let mut trash = ManagedTrash::open(&trash_dir, DEFAULT_RETENTION_DAYS).unwrap();
        let mut journal = TransferJournal::open(&journal_path).unwrap();

        let plan = TransferPlan {
            operation_id: "op-move-1".into(),
            record_id: "rec-plan".into(),
            kind: TransferKind::CrossVolumeMove,
            src_root: vol_a.clone(),
            src_rel_path: vec!["plan.pdf".into()],
            dst_dir: vol_b.clone(),
            dst_name: "plan.pdf".into(),
            volume_reliable: true,
        };

        let first = cross_volume_move_with_trash(&mut journal, &mut trash, &plan).unwrap();
        assert_eq!(first.state, TransferStepState::Completed);
        assert!(!vol_a.join("plan.pdf").exists());
        assert_eq!(fs::read(vol_b.join("plan.pdf")).unwrap(), b"plan-v1");

        // 重启后同 operation_id 重复执行幂等返回，不报错也不重复写入
        let mut reopened_journal = TransferJournal::open(&journal_path).unwrap();
        let mut reopened_trash = ManagedTrash::open(&trash_dir, DEFAULT_RETENTION_DAYS).unwrap();
        let replay =
            cross_volume_move_with_trash(&mut reopened_journal, &mut reopened_trash, &plan)
                .unwrap();
        assert_eq!(replay, first);

        // 同 operation_id 不同参数触发冲突
        let altered = TransferPlan {
            dst_name: "other.pdf".into(),
            ..plan.clone()
        };
        assert_eq!(
            cross_volume_move_with_trash(&mut reopened_journal, &mut reopened_trash, &altered)
                .unwrap_err(),
            ProjectError::OpConflict
        );

        // 原路径被外部新文件占用时撤销：保留双方，返回 OpConflict
        fs::write(vol_a.join("plan.pdf"), b"new-external-plan").unwrap();
        let conflict =
            undo_transfer(&mut reopened_journal, &mut reopened_trash, "op-move-1").unwrap_err();
        assert_eq!(conflict, ProjectError::OpConflict);
        assert_eq!(
            fs::read(vol_a.join("plan.pdf")).unwrap(),
            b"new-external-plan"
        );
        assert_eq!(fs::read(vol_b.join("plan.pdf")).unwrap(), b"plan-v1");
        assert_eq!(
            reopened_journal.get("op-move-1").unwrap().state,
            TransferStepState::Conflict
        );
    }

    #[test]
    fn undo_cross_volume_move_restores_cleanly_when_original_slot_is_free() {
        let dir = tempfile::tempdir().unwrap();
        let vol_a = dir.path().join("vol_a");
        let vol_b = dir.path().join("vol_b");
        let trash_dir = dir.path().join("trash");
        fs::create_dir_all(&vol_a).unwrap();
        fs::create_dir_all(&vol_b).unwrap();
        fs::write(vol_a.join("photo.png"), b"png-data").unwrap();

        let mut trash = ManagedTrash::open(&trash_dir, DEFAULT_RETENTION_DAYS).unwrap();
        let mut journal = TransferJournal::in_memory();

        let plan = TransferPlan {
            operation_id: "op-move-clean".into(),
            record_id: "rec-photo".into(),
            kind: TransferKind::CrossVolumeMove,
            src_root: vol_a.clone(),
            src_rel_path: vec!["photo.png".into()],
            dst_dir: vol_b.clone(),
            dst_name: "photo.png".into(),
            volume_reliable: true,
        };
        cross_volume_move_with_trash(&mut journal, &mut trash, &plan).unwrap();
        let undone = undo_transfer(&mut journal, &mut trash, "op-move-clean").unwrap();
        assert_eq!(undone.state, TransferStepState::RolledBack);
        assert_eq!(fs::read(vol_a.join("photo.png")).unwrap(), b"png-data");
        assert!(!vol_b.join("photo.png").exists());
        assert!(trash.entries().is_empty());
    }

    #[test]
    fn copy_with_journal_supports_idempotent_replay_and_safe_undo() {
        let dir = tempfile::tempdir().unwrap();
        let src_root = dir.path().join("src");
        let dst_dir = dir.path().join("dst");
        let trash_dir = dir.path().join("trash");
        fs::create_dir_all(&src_root).unwrap();
        fs::create_dir_all(&dst_dir).unwrap();
        fs::write(src_root.join("report.md"), b"report-body").unwrap();

        let mut trash = ManagedTrash::open(&trash_dir, DEFAULT_RETENTION_DAYS).unwrap();
        let mut journal = TransferJournal::in_memory();
        let plan = TransferPlan {
            operation_id: "op-copy-1".into(),
            record_id: "rec-report".into(),
            kind: TransferKind::Copy,
            src_root: src_root.clone(),
            src_rel_path: vec!["report.md".into()],
            dst_dir: dst_dir.clone(),
            dst_name: "report_copy.md".into(),
            volume_reliable: true,
        };
        let done = copy_with_journal(&mut journal, &plan).unwrap();
        assert_eq!(done.state, TransferStepState::Completed);
        assert_eq!(copy_with_journal(&mut journal, &plan).unwrap(), done);

        let undone = undo_transfer(&mut journal, &mut trash, "op-copy-1").unwrap();
        assert_eq!(undone.state, TransferStepState::RolledBack);
        assert!(src_root.join("report.md").exists());
        assert!(!dst_dir.join("report_copy.md").exists());
    }
}
