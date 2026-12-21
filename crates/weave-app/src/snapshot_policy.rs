//! C09 自动快照策略、另存恢复与配额安全清理（Q4、Q25、Q26、Q27）。
//! 自动快照默认关闭；另存恢复绝不覆盖已有文件；配额清理绝不删除受保护快照，
//! 且在最后一条有效引用及活跃恢复任务全部释放前绝不回收磁盘正文。

use crate::{
    project::{
        publish,
        ProjectError::{
            self, AlreadyExists, InvalidName, InvalidProject, NewerFormat, StorageChanged,
        },
    },
    safe_fs,
    snapshots::{valid_sha256, valid_uuid, SnapshotRecord, MAX_SNAPSHOT_BYTES},
    workspace::{WorkspaceError, WorkspaceStore},
};
use cap_fs_ext::{FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
use cap_std::fs::{Dir, Metadata, OpenOptions};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ffi::OsStr,
    io::{self, Read, Write},
    path::Path,
};
use uuid::Uuid;

pub const SNAPSHOT_POLICY_VERSION: u32 = 1;
pub const DEFAULT_PROJECT_LIMIT_BYTES: u64 = 5 * 1024 * 1024 * 1024;
pub const DEFAULT_FILE_LIMIT_BYTES: u64 = 200 * 1024 * 1024;
pub const DEFAULT_MAX_PER_FILE: u32 = 20;
pub const DEFAULT_RETENTION_DAYS: u32 = 30;

const MAX_PROJECT_LIMIT_BYTES: u64 = 1024 * 1024 * 1024 * 1024;
const MAX_FILE_LIMIT_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_PER_FILE_LIMIT: u32 = 10_000;
const MAX_RETENTION_DAYS: u32 = 3_650;
const MAX_PERIODIC_MINUTES: u32 = 10_080;
const MS_PER_DAY: u64 = 86_400_000;
const RESTORE_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoTriggerKind {
    StableSave,
    Periodic,
    SetFinal,
    Delivery,
    BeforeHighRiskOp,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AutoSnapshotTriggers {
    pub on_stable_save: bool,
    pub periodic_minutes: u32,
    pub on_set_final: bool,
    pub on_delivery: bool,
    pub before_high_risk_op: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AutoSnapshotPolicy {
    pub version: u32,
    pub enabled: bool,
    pub project_limit_bytes: u64,
    pub file_limit_bytes: u64,
    pub max_per_file: u32,
    pub retention_days: u32,
    pub triggers: AutoSnapshotTriggers,
}

impl Default for AutoSnapshotPolicy {
    fn default() -> Self {
        Self {
            version: SNAPSHOT_POLICY_VERSION,
            enabled: false,
            project_limit_bytes: DEFAULT_PROJECT_LIMIT_BYTES,
            file_limit_bytes: DEFAULT_FILE_LIMIT_BYTES,
            max_per_file: DEFAULT_MAX_PER_FILE,
            retention_days: DEFAULT_RETENTION_DAYS,
            triggers: AutoSnapshotTriggers::default(),
        }
    }
}

#[derive(Deserialize)]
struct PolicyVersionHeader {
    version: u32,
}

impl AutoSnapshotPolicy {
    /// 校验自动快照策略的版本与各项上限边界。
    pub fn validate(&self) -> Result<(), ProjectError> {
        if self.version > SNAPSHOT_POLICY_VERSION {
            return Err(NewerFormat);
        }
        if self.version != SNAPSHOT_POLICY_VERSION
            || self.project_limit_bytes == 0
            || self.project_limit_bytes > MAX_PROJECT_LIMIT_BYTES
            || self.file_limit_bytes == 0
            || self.file_limit_bytes > MAX_FILE_LIMIT_BYTES
            || self.file_limit_bytes > self.project_limit_bytes
            || self.max_per_file == 0
            || self.max_per_file > MAX_PER_FILE_LIMIT
            || self.retention_days == 0
            || self.retention_days > MAX_RETENTION_DAYS
            || self.triggers.periodic_minutes > MAX_PERIODIC_MINUTES
        {
            return Err(InvalidProject);
        }
        Ok(())
    }

    pub fn parse_json(data: &str) -> Result<Self, ProjectError> {
        let header: PolicyVersionHeader = serde_json::from_str(data).map_err(|_| InvalidProject)?;
        if header.version > SNAPSHOT_POLICY_VERSION {
            return Err(NewerFormat);
        }
        let policy: Self = serde_json::from_str(data).map_err(|_| InvalidProject)?;
        policy.validate()?;
        Ok(policy)
    }

    pub fn to_json(&self) -> Result<String, ProjectError> {
        self.validate()?;
        serde_json::to_string(self).map_err(|_| InvalidProject)
    }

    /// 判断某次自动触发在当前策略下是否应当执行捕获。默认关闭时恒返回 `false`。
    pub fn should_capture_auto(&self, file_size: u64, trigger: AutoTriggerKind) -> bool {
        if !self.enabled || file_size > self.file_limit_bytes {
            return false;
        }
        match trigger {
            AutoTriggerKind::StableSave => self.triggers.on_stable_save,
            AutoTriggerKind::Periodic => self.triggers.periodic_minutes > 0,
            AutoTriggerKind::SetFinal => self.triggers.on_set_final,
            AutoTriggerKind::Delivery => self.triggers.on_delivery,
            AutoTriggerKind::BeforeHighRiskOp => self.triggers.before_high_risk_op,
        }
    }
}

fn map_policy_error(err: ProjectError) -> WorkspaceError {
    match err {
        NewerFormat => WorkspaceError::NewerFormat,
        InvalidName => WorkspaceError::InvalidName,
        _ => WorkspaceError::InvalidLayout,
    }
}

impl WorkspaceStore {
    /// 读取当前工作空间的默认自动快照策略，未配置时返回默认关闭策略。
    pub fn snapshot_policy_read(
        &mut self,
        session: &str,
    ) -> Result<AutoSnapshotPolicy, WorkspaceError> {
        self.validate(session)?;
        if !self.db.table_exists(None, "snapshot_policy_v1")? {
            return Ok(AutoSnapshotPolicy::default());
        }
        let row: Option<String> = self
            .db
            .query_row(
                "SELECT data FROM snapshot_policy_v1 WHERE space_id = (SELECT active_id FROM selection)",
                [],
                |row| row.get(0),
            )
            .optional()?;
        let Some(data) = row else {
            return Ok(AutoSnapshotPolicy::default());
        };
        AutoSnapshotPolicy::parse_json(&data).map_err(map_policy_error)
    }

    /// 保存当前工作空间的自动快照策略到应用私有 `workspaces.db`。
    pub fn snapshot_policy_save(
        &mut self,
        session: &str,
        policy: &AutoSnapshotPolicy,
    ) -> Result<AutoSnapshotPolicy, WorkspaceError> {
        self.validate(session)?;
        let payload = policy.to_json().map_err(map_policy_error)?;
        let tx = self.db.transaction()?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS snapshot_policy_v1 (
                space_id TEXT PRIMARY KEY,
                data TEXT NOT NULL
            )",
        )?;
        tx.execute(
            "INSERT INTO snapshot_policy_v1 (space_id, data)
             VALUES ((SELECT active_id FROM selection), ?1)
             ON CONFLICT(space_id) DO UPDATE SET data = excluded.data",
            [&payload],
        )?;
        tx.commit()?;
        Ok(policy.clone())
    }

    /// 读取当前工作空间下指定项目的自动快照策略，未单独覆盖时回落到默认关闭策略。
    pub fn project_snapshot_policy_read(
        &mut self,
        session: &str,
        project_id: &str,
    ) -> Result<AutoSnapshotPolicy, WorkspaceError> {
        self.validate(session)?;
        if !valid_uuid(project_id) {
            return Err(WorkspaceError::InvalidName);
        }
        if !self.db.table_exists(None, "project_snapshot_policy_v1")? {
            return Ok(AutoSnapshotPolicy::default());
        }
        let row: Option<String> = self
            .db
            .query_row(
                "SELECT data FROM project_snapshot_policy_v1
                 WHERE space_id = (SELECT active_id FROM selection) AND project_id = ?1",
                [project_id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(data) = row else {
            return Ok(AutoSnapshotPolicy::default());
        };
        AutoSnapshotPolicy::parse_json(&data).map_err(map_policy_error)
    }

    /// 保存指定项目在当前工作空间内的自动快照策略。
    pub fn project_snapshot_policy_save(
        &mut self,
        session: &str,
        project_id: &str,
        policy: &AutoSnapshotPolicy,
    ) -> Result<AutoSnapshotPolicy, WorkspaceError> {
        self.validate(session)?;
        if !valid_uuid(project_id) {
            return Err(WorkspaceError::InvalidName);
        }
        let payload = policy.to_json().map_err(map_policy_error)?;
        let tx = self.db.transaction()?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS project_snapshot_policy_v1 (
                space_id TEXT NOT NULL,
                project_id TEXT NOT NULL,
                data TEXT NOT NULL,
                PRIMARY KEY (space_id, project_id)
            )",
        )?;
        tx.execute(
            "INSERT INTO project_snapshot_policy_v1 (space_id, project_id, data)
             VALUES ((SELECT active_id FROM selection), ?1, ?2)
             ON CONFLICT(space_id, project_id) DO UPDATE SET data = excluded.data",
            [project_id, &payload],
        )?;
        tx.commit()?;
        Ok(policy.clone())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RestoreReport {
    pub version: u32,
    pub snapshot_id: String,
    pub dest_name: String,
    pub sha256: String,
    pub bytes_written: u64,
    pub verified: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PruneReport {
    pub removed_records: Vec<String>,
    pub reclaimed_blobs: Vec<String>,
    pub reclaimed_bytes: u64,
    pub quota_exceeded_by_protected: bool,
}

/// 严格校验另存恢复目标名：必须为单组件安全文件名，禁止路径穿越、控制字符与私有保留名。
pub fn validate_restore_dest_name(dest_name: &str) -> Result<(), ProjectError> {
    let stem = dest_name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let lower = dest_name.to_ascii_lowercase();
    let windows_device = matches!(
        stem.as_str(),
        "CON" | "AUX" | "NUL" | "PRN" | "CONIN$" | "CONOUT$"
    ) || ((stem.starts_with("COM") || stem.starts_with("LPT"))
        && matches!(
            stem.get(3..),
            Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
        ));
    if dest_name.is_empty()
        || dest_name.len() > 255
        || dest_name.trim() != dest_name
        || matches!(dest_name, "." | "..")
        || dest_name.ends_with('.')
        || dest_name.contains(['/', '\\', '\0', ':', '*', '?', '"', '<', '>', '|'])
        || dest_name.chars().any(char::is_control)
        || Path::new(dest_name).file_name() != Some(OsStr::new(dest_name))
        || crate::browser::is_private(OsStr::new(dest_name))
        || lower.starts_with(".folderweave-restore-")
        || lower.starts_with(".tmp-")
        || windows_device
    {
        return Err(InvalidName);
    }
    Ok(())
}

fn hex_lower(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

fn same_file(a: &Metadata, b: &Metadata) -> bool {
    a.dev() == b.dev() && a.ino() == b.ino()
}

fn cleanup_staging_file(dest_dir: &Dir, tmp_name: &str, expected: &Metadata) {
    if dest_dir.symlink_metadata(tmp_name).is_ok_and(|current| {
        current.is_file() && same_file(expected, &current) && current.nlink() == 1
    }) {
        let _ = dest_dir.remove_file(tmp_name);
    }
}

/// 将快照正文流式另存为新文件。目标已存在时拒绝覆盖，中断或校验失败时自动清理暂存文件。
pub fn restore_snapshot_to_new_file(
    snapshots_dir: &Dir,
    record: &SnapshotRecord,
    dest_dir: &Dir,
    dest_name: &str,
) -> Result<RestoreReport, ProjectError> {
    restore_snapshot_to_new_file_with_hook(
        snapshots_dir,
        record,
        dest_dir,
        dest_name,
        |_, _| Ok(()),
    )
}

pub(crate) fn restore_snapshot_to_new_file_with_hook<F>(
    snapshots_dir: &Dir,
    record: &SnapshotRecord,
    dest_dir: &Dir,
    dest_name: &str,
    before_publish: F,
) -> Result<RestoreReport, ProjectError>
where
    F: FnOnce(&Dir, &str) -> Result<(), ProjectError>,
{
    if record.id.is_empty() || !valid_sha256(&record.sha256) || record.size > MAX_SNAPSHOT_BYTES {
        return Err(InvalidProject);
    }
    validate_restore_dest_name(dest_name)?;
    match dest_dir.symlink_metadata(dest_name) {
        Ok(_) => return Err(AlreadyExists),
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(err.into()),
    }

    let (mut src_file, src_meta) = safe_fs::open_file(snapshots_dir, record.sha256.as_ref())
        .map_err(|err| match err.kind() {
            io::ErrorKind::NotFound => InvalidProject,
            _ => err.into(),
        })?;
    if src_meta.nlink() != 1 || src_meta.len() != record.size {
        return Err(InvalidProject);
    }

    let tmp_name = format!(".folderweave-restore-{}", Uuid::new_v4());
    let mut options = OpenOptions::new();
    options
        .create_new(true)
        .write(true)
        .follow(FollowSymlinks::No);
    let mut tmp_file = dest_dir.open_with(&tmp_name, &options)?;
    let tmp_meta = tmp_file.metadata()?;

    let result = (|| {
        let mut buf = vec![0u8; RESTORE_CHUNK_BYTES];
        let mut hasher = Sha256::new();
        let mut bytes_written = 0u64;
        loop {
            let read = src_file.read(&mut buf)?;
            if read == 0 {
                break;
            }
            bytes_written = bytes_written.saturating_add(read as u64);
            if bytes_written > record.size {
                return Err(InvalidProject);
            }
            hasher.update(&buf[..read]);
            tmp_file.write_all(&buf[..read])?;
        }
        if bytes_written != record.size {
            return Err(InvalidProject);
        }
        let digest = hex_lower(&hasher.finalize());
        if digest != record.sha256 {
            return Err(InvalidProject);
        }
        let src_after = src_file.metadata()?;
        if !same_file(&src_meta, &src_after)
            || src_after.nlink() != 1
            || src_after.len() != record.size
        {
            return Err(StorageChanged);
        }
        tmp_file.sync_all()?;
        drop(tmp_file);

        before_publish(dest_dir, &tmp_name)?;

        publish::rename_file_exclusive(dest_dir, &tmp_name, dest_name).map_err(|err| match err
            .kind()
        {
            io::ErrorKind::AlreadyExists => AlreadyExists,
            _ => err.into(),
        })?;
        publish::sync(dest_dir)?;

        Ok(RestoreReport {
            version: SNAPSHOT_POLICY_VERSION,
            snapshot_id: record.id.clone(),
            dest_name: dest_name.to_owned(),
            sha256: digest,
            bytes_written,
            verified: true,
        })
    })();

    if result.is_err() {
        cleanup_staging_file(dest_dir, &tmp_name, &tmp_meta);
    }
    result
}

fn validate_policy_for_prune(policy: &AutoSnapshotPolicy) -> Result<(), ProjectError> {
    if policy.version > SNAPSHOT_POLICY_VERSION {
        return Err(NewerFormat);
    }
    if policy.version != SNAPSHOT_POLICY_VERSION
        || policy.project_limit_bytes == 0
        || policy.project_limit_bytes > MAX_PROJECT_LIMIT_BYTES
        || policy.max_per_file == 0
        || policy.max_per_file > MAX_PER_FILE_LIMIT
        || policy.retention_days == 0
        || policy.retention_days > MAX_RETENTION_DAYS
    {
        return Err(InvalidProject);
    }
    Ok(())
}

/// 计算当前快照列表的去重正文总字节数（含受保护与自动快照）。
pub fn deduplicated_snapshot_bytes(records: &[SnapshotRecord]) -> u64 {
    let mut blobs = HashMap::<&str, u64>::new();
    for record in records {
        blobs.entry(record.sha256.as_str()).or_insert(record.size);
    }
    blobs.values().copied().fold(0u64, u64::saturating_add)
}

fn reclaim_unreferenced_blobs(
    remaining: &[SnapshotRecord],
    removed_candidates: BTreeMap<String, u64>,
    active_restore_blobs: &HashSet<String>,
    snapshots_dir: Option<&Dir>,
) -> Result<(Vec<String>, u64), ProjectError> {
    let active_refs: HashSet<&str> = remaining.iter().map(|r| r.sha256.as_str()).collect();
    let mut reclaimed_blobs = Vec::new();
    let mut reclaimed_bytes = 0u64;

    for (sha256, recorded_size) in removed_candidates {
        if active_refs.contains(sha256.as_str()) || active_restore_blobs.contains(&sha256) {
            continue;
        }
        if let Some(dir) = snapshots_dir {
            if !valid_sha256(&sha256) {
                return Err(InvalidProject);
            }
            match safe_fs::file_metadata(dir, sha256.as_ref()) {
                Ok(meta) => {
                    if meta.nlink() != 1 {
                        return Err(InvalidProject);
                    }
                    dir.remove_file(&sha256)?;
                    reclaimed_bytes = reclaimed_bytes.saturating_add(meta.len());
                    reclaimed_blobs.push(sha256);
                }
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                Err(err) => return Err(err.into()),
            }
        } else {
            reclaimed_bytes = reclaimed_bytes.saturating_add(recorded_size);
            reclaimed_blobs.push(sha256);
        }
    }

    if let Some(dir) = snapshots_dir {
        if !reclaimed_blobs.is_empty() {
            publish::sync(dir)?;
        }
    }
    Ok((reclaimed_blobs, reclaimed_bytes))
}

/// 按保留期、单文件份数上限和项目去重总容量安全清理非保护自动快照，
/// 永久保留 `protected == true` 的快照，并仅在引用归零且无活跃恢复时回收磁盘正文。
pub fn prune_auto_snapshots(
    records: &mut Vec<SnapshotRecord>,
    policy: &AutoSnapshotPolicy,
    now_ms: u64,
    active_restore_blobs: &HashSet<String>,
    snapshots_dir: Option<&Dir>,
) -> Result<PruneReport, ProjectError> {
    validate_policy_for_prune(policy)?;

    let mut removed_records = Vec::new();
    let mut removed_candidates = BTreeMap::<String, u64>::new();

    // 1. 清理超出保留期的非保护自动快照（按时间由旧到新）。
    let retention_ms = u64::from(policy.retention_days).saturating_mul(MS_PER_DAY);
    let cutoff_ms = now_ms.saturating_sub(retention_ms);
    let mut expired_indices: Vec<usize> = records
        .iter()
        .enumerate()
        .filter(|(_, r)| !r.protected && r.captured_at_ms < cutoff_ms)
        .map(|(idx, _)| idx)
        .collect();
    expired_indices.sort_by(|&a, &b| {
        records[a]
            .captured_at_ms
            .cmp(&records[b].captured_at_ms)
            .then_with(|| records[a].id.cmp(&records[b].id))
    });
    if !expired_indices.is_empty() {
        let expired_set: HashSet<usize> = expired_indices.iter().copied().collect();
        for &idx in &expired_indices {
            let rec = &records[idx];
            removed_records.push(rec.id.clone());
            removed_candidates
                .entry(rec.sha256.clone())
                .or_insert(rec.size);
        }
        let mut idx = 0usize;
        records.retain(|_| {
            let keep = !expired_set.contains(&idx);
            idx += 1;
            keep
        });
    }

    // 2. 清理超出单文件 max_per_file 的最旧非保护自动快照。
    let mut by_file: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (idx, rec) in records.iter().enumerate() {
        if !rec.protected {
            by_file.entry(rec.record_id.clone()).or_default().push(idx);
        }
    }
    let mut over_limit_indices = Vec::new();
    let max_per_file = policy.max_per_file as usize;
    for indices in by_file.values_mut() {
        if indices.len() > max_per_file {
            indices.sort_by(|&a, &b| {
                records[a]
                    .captured_at_ms
                    .cmp(&records[b].captured_at_ms)
                    .then_with(|| records[a].id.cmp(&records[b].id))
            });
            let excess = indices.len() - max_per_file;
            over_limit_indices.extend_from_slice(&indices[..excess]);
        }
    }
    if !over_limit_indices.is_empty() {
        over_limit_indices.sort_by(|&a, &b| {
            records[a]
                .captured_at_ms
                .cmp(&records[b].captured_at_ms)
                .then_with(|| records[a].id.cmp(&records[b].id))
        });
        let remove_set: HashSet<usize> = over_limit_indices.iter().copied().collect();
        for &idx in &over_limit_indices {
            let rec = &records[idx];
            removed_records.push(rec.id.clone());
            removed_candidates
                .entry(rec.sha256.clone())
                .or_insert(rec.size);
        }
        let mut idx = 0usize;
        records.retain(|_| {
            let keep = !remove_set.contains(&idx);
            idx += 1;
            keep
        });
    }

    // 3. 若去重总占用仍超出 project_limit_bytes，按最旧优先逐条移除非保护自动快照。
    while deduplicated_snapshot_bytes(records) > policy.project_limit_bytes {
        let oldest = records
            .iter()
            .enumerate()
            .filter(|(_, r)| !r.protected)
            .min_by(|(_, a), (_, b)| {
                a.captured_at_ms
                    .cmp(&b.captured_at_ms)
                    .then_with(|| a.id.cmp(&b.id))
            })
            .map(|(idx, _)| idx);
        let Some(idx) = oldest else {
            break;
        };
        let rec = records.remove(idx);
        removed_records.push(rec.id);
        removed_candidates.entry(rec.sha256).or_insert(rec.size);
    }

    let quota_exceeded_by_protected =
        deduplicated_snapshot_bytes(records) > policy.project_limit_bytes;

    // 4. 严格按引用计数与活跃恢复集合回收磁盘正文。
    let (reclaimed_blobs, reclaimed_bytes) = reclaim_unreferenced_blobs(
        records,
        removed_candidates,
        active_restore_blobs,
        snapshots_dir,
    )?;

    Ok(PruneReport {
        removed_records,
        reclaimed_blobs,
        reclaimed_bytes,
        quota_exceeded_by_protected,
    })
}

/// 手工清理指定快照记录；默认拒绝删除受保护快照，且始终遵守引用计数与活跃恢复保护。
pub fn manual_prune_snapshots(
    records: &mut Vec<SnapshotRecord>,
    target_ids: &HashSet<String>,
    allow_protected: bool,
    active_restore_blobs: &HashSet<String>,
    snapshots_dir: Option<&Dir>,
) -> Result<PruneReport, ProjectError> {
    let mut removed_records = Vec::new();
    let mut removed_candidates = BTreeMap::<String, u64>::new();

    records.retain(|rec| {
        if target_ids.contains(&rec.id) && (allow_protected || !rec.protected) {
            removed_records.push(rec.id.clone());
            removed_candidates
                .entry(rec.sha256.clone())
                .or_insert(rec.size);
            false
        } else {
            true
        }
    });

    let (reclaimed_blobs, reclaimed_bytes) = reclaim_unreferenced_blobs(
        records,
        removed_candidates,
        active_restore_blobs,
        snapshots_dir,
    )?;

    Ok(PruneReport {
        removed_records,
        reclaimed_blobs,
        reclaimed_bytes,
        quota_exceeded_by_protected: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshots::SnapshotTrigger;
    use cap_std::ambient_authority;
    use serde_json::Value;
    use tempfile::TempDir;

    fn sha256_of(bytes: &[u8]) -> String {
        hex_lower(&Sha256::digest(bytes))
    }

    fn write_blob(dir: &Dir, content: &[u8]) -> String {
        let digest = sha256_of(content);
        dir.write(&digest, content).unwrap();
        digest
    }

    fn make_record(
        id: &str,
        record_id: &str,
        sha256: &str,
        size: u64,
        captured_at_ms: u64,
        protected: bool,
    ) -> SnapshotRecord {
        SnapshotRecord {
            id: id.to_owned(),
            record_id: record_id.to_owned(),
            path: vec!["方案.pdf".into()],
            sha256: sha256.to_owned(),
            size,
            captured_at_ms,
            trigger: SnapshotTrigger::Manual,
            protected,
            note: None,
        }
    }

    #[test]
    fn default_policy_matches_safety_v1_contract_and_auto_is_disabled() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../tests/safety-v1.json")).unwrap();
        let default_policy = AutoSnapshotPolicy::default();
        assert!(!default_policy.enabled);
        assert!(!default_policy.should_capture_auto(1024, AutoTriggerKind::StableSave));
        assert!(!default_policy.should_capture_auto(1024, AutoTriggerKind::Periodic));
        assert_eq!(
            serde_json::to_value(&default_policy).unwrap(),
            fixture["snapshotPolicy"]
        );
        let parsed =
            AutoSnapshotPolicy::parse_json(&fixture["snapshotPolicy"].to_string()).unwrap();
        assert_eq!(parsed, default_policy);
    }

    #[test]
    fn policy_validation_rejects_out_of_range_and_newer_format() {
        let bad = AutoSnapshotPolicy {
            version: 2,
            ..Default::default()
        };
        assert_eq!(bad.validate(), Err(NewerFormat));

        let newer_json = r#"{"version":99,"enabled":false}"#;
        assert_eq!(AutoSnapshotPolicy::parse_json(newer_json), Err(NewerFormat));

        let zero_limit = AutoSnapshotPolicy {
            project_limit_bytes: 0,
            ..Default::default()
        };
        assert_eq!(zero_limit.validate(), Err(InvalidProject));

        let file_exceeds_project = AutoSnapshotPolicy {
            project_limit_bytes: 1024,
            file_limit_bytes: 2048,
            ..Default::default()
        };
        assert_eq!(file_exceeds_project.validate(), Err(InvalidProject));

        let zero_retention = AutoSnapshotPolicy {
            retention_days: 0,
            ..Default::default()
        };
        assert_eq!(zero_retention.validate(), Err(InvalidProject));

        let zero_per_file = AutoSnapshotPolicy {
            max_per_file: 0,
            ..Default::default()
        };
        assert_eq!(zero_per_file.validate(), Err(InvalidProject));
    }

    #[test]
    fn policy_persists_in_workspaces_db_and_isolates_spaces() {
        let home = TempDir::new().unwrap();
        let mut store = WorkspaceStore::open(home.path()).unwrap();
        let view = store.current().unwrap();
        let session = view.session.clone();

        // 默认空间初次读取必为默认关闭。
        let initial = store.snapshot_policy_read(&session).unwrap();
        assert_eq!(initial, AutoSnapshotPolicy::default());
        assert!(!initial.enabled);

        let custom = AutoSnapshotPolicy {
            version: 1,
            enabled: true,
            project_limit_bytes: 1024 * 1024 * 1024,
            file_limit_bytes: 50 * 1024 * 1024,
            max_per_file: 10,
            retention_days: 14,
            triggers: AutoSnapshotTriggers {
                on_stable_save: true,
                periodic_minutes: 15,
                on_set_final: true,
                on_delivery: false,
                before_high_risk_op: true,
            },
        };
        store.snapshot_policy_save(&session, &custom).unwrap();
        assert_eq!(store.snapshot_policy_read(&session).unwrap(), custom);

        // 项目级策略按项目 ID 独立存储。
        let proj_id = Uuid::new_v4().to_string();
        assert_eq!(
            store
                .project_snapshot_policy_read(&session, &proj_id)
                .unwrap(),
            AutoSnapshotPolicy::default()
        );
        store
            .project_snapshot_policy_save(&session, &proj_id, &custom)
            .unwrap();
        assert_eq!(
            store
                .project_snapshot_policy_read(&session, &proj_id)
                .unwrap(),
            custom
        );

        // 新建并切换到第二个工作空间后，策略完全隔离，恢复默认关闭。
        let next_view = store.create(&session, "项目二").unwrap();
        let next_session = next_view.session;
        assert_eq!(
            store.snapshot_policy_read(&next_session).unwrap(),
            AutoSnapshotPolicy::default()
        );
        assert_eq!(
            store
                .project_snapshot_policy_read(&next_session, &proj_id)
                .unwrap(),
            AutoSnapshotPolicy::default()
        );
    }

    #[test]
    fn restore_snapshot_streams_verifies_bytes_and_never_overwrites_existing() {
        let snap_tmp = TempDir::new().unwrap();
        let dest_tmp = TempDir::new().unwrap();
        let snap_dir = Dir::open_ambient_dir(snap_tmp.path(), ambient_authority()).unwrap();
        let dest_dir = Dir::open_ambient_dir(dest_tmp.path(), ambient_authority()).unwrap();

        // 超过 64 KiB 以覆盖多块流式复制与哈希核验。
        let payload: Vec<u8> = (0..(150 * 1024)).map(|i| (i % 251) as u8).collect();
        let digest = write_blob(&snap_dir, &payload);
        let record = make_record(
            "snap-1",
            "rec-1",
            &digest,
            payload.len() as u64,
            1_000,
            true,
        );

        // 原件先存在于目标目录。
        dest_dir.write("方案.pdf", b"original-untouched").unwrap();

        // 试图覆盖已有文件必须被拒绝，且原件无损。
        assert_eq!(
            restore_snapshot_to_new_file(&snap_dir, &record, &dest_dir, "方案.pdf"),
            Err(AlreadyExists)
        );
        assert_eq!(dest_dir.read("方案.pdf").unwrap(), b"original-untouched");

        // 非法文件名必须被拒绝。
        for bad in [
            "",
            ".",
            "..",
            "../a.pdf",
            "a/b.pdf",
            ".folderweave",
            "a\x01b.pdf",
        ] {
            assert_eq!(
                restore_snapshot_to_new_file(&snap_dir, &record, &dest_dir, bad),
                Err(InvalidName),
                "should reject dest_name {bad:?}"
            );
        }

        // 正常另存为新文件，逐字节一致。
        let report =
            restore_snapshot_to_new_file(&snap_dir, &record, &dest_dir, "方案-恢复.pdf").unwrap();
        assert_eq!(report.version, 1);
        assert_eq!(report.snapshot_id, "snap-1");
        assert_eq!(report.dest_name, "方案-恢复.pdf");
        assert_eq!(report.sha256, digest);
        assert_eq!(report.bytes_written, payload.len() as u64);
        assert!(report.verified);
        assert_eq!(dest_dir.read("方案-恢复.pdf").unwrap(), payload);
        assert_eq!(dest_dir.read("方案.pdf").unwrap(), b"original-untouched");
    }

    #[test]
    fn restore_rejects_corrupted_blob_and_cleans_up_on_interrupt() {
        let snap_tmp = TempDir::new().unwrap();
        let dest_tmp = TempDir::new().unwrap();
        let snap_dir = Dir::open_ambient_dir(snap_tmp.path(), ambient_authority()).unwrap();
        let dest_dir = Dir::open_ambient_dir(dest_tmp.path(), ambient_authority()).unwrap();

        let original_bytes = b"good-snapshot-content";
        let digest = sha256_of(original_bytes);
        let record = make_record(
            "snap-2",
            "rec-1",
            &digest,
            original_bytes.len() as u64,
            2_000,
            true,
        );

        // 1. 磁盘正文被篡改（等长但字节损坏）时，拒绝恢复并清理暂存文件。
        snap_dir.write(&digest, b"bad!-snapshot-content").unwrap();
        dest_dir.write("原件.txt", b"keep-me").unwrap();
        assert_eq!(
            restore_snapshot_to_new_file(&snap_dir, &record, &dest_dir, "恢复失败.txt"),
            Err(InvalidProject)
        );
        let entries: Vec<String> = dest_dir
            .entries()
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["原件.txt"]);

        // 2. 写入完暂存但在排他发布前中断，清理暂存文件且无半份输出、原件无损。
        snap_dir.write(&digest, original_bytes).unwrap();
        let err = restore_snapshot_to_new_file_with_hook(
            &snap_dir,
            &record,
            &dest_dir,
            "中断目标.txt",
            |dir, tmp| {
                assert!(dir.symlink_metadata(tmp).is_ok());
                Err(ProjectError::StorageError)
            },
        )
        .unwrap_err();
        assert_eq!(err, ProjectError::StorageError);
        let entries_after: Vec<String> = dest_dir
            .entries()
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries_after, vec!["原件.txt"]);
        assert_eq!(dest_dir.read("原件.txt").unwrap(), b"keep-me");
    }

    #[test]
    fn prune_protects_manual_snapshots_and_respects_refcount_and_active_restore() {
        let snap_tmp = TempDir::new().unwrap();
        let snap_dir = Dir::open_ambient_dir(snap_tmp.path(), ambient_authority()).unwrap();

        let shared_blob = write_blob(&snap_dir, b"shared-payload-100");
        let restoring_blob = write_blob(&snap_dir, b"restoring-payload!");
        let reclaimable_blob = write_blob(&snap_dir, b"reclaimable-old!!!");
        let protected_big_blob = write_blob(&snap_dir, &[7u8; 80]);

        let day = MS_PER_DAY;
        let now_ms = 100 * day;

        let mut records = vec![
            // 受保护手动快照（即使超 30 天、超容量也绝不删除）
            make_record("p-old", "f1", &shared_blob, 18, day, true),
            make_record("p-big", "f2", &protected_big_blob, 80, 2 * day, true),
            // 过期自动快照，但共享 p-old 的 blob -> 记录删掉，磁盘 blob 绝不删！
            make_record("a-shared-expired", "f1", &shared_blob, 18, 5 * day, false),
            // 过期自动快照，正处于恢复中 -> 记录删掉，磁盘 blob 绝不删！
            make_record(
                "a-restoring-expired",
                "f1",
                &restoring_blob,
                18,
                6 * day,
                false,
            ),
            // 过期自动快照，唯一引用且无活跃恢复 -> 记录与磁盘 blob 均安全回收！
            make_record(
                "a-reclaim-expired",
                "f1",
                &reclaimable_blob,
                18,
                7 * day,
                false,
            ),
        ];

        let policy = AutoSnapshotPolicy {
            version: 1,
            enabled: true,
            project_limit_bytes: 50, // 小于受保护快照占用 (18 + 80 = 98)
            file_limit_bytes: 50,
            max_per_file: 20,
            retention_days: 30,
            triggers: AutoSnapshotTriggers::default(),
        };

        let mut active_restore = HashSet::new();
        active_restore.insert(restoring_blob.clone());

        let report = prune_auto_snapshots(
            &mut records,
            &policy,
            now_ms,
            &active_restore,
            Some(&snap_dir),
        )
        .unwrap();

        // 仅删掉了 3 条非保护记录，2 条受保护记录完好保留。
        assert_eq!(records.len(), 2);
        assert!(records.iter().all(|r| r.protected));
        assert_eq!(
            report.removed_records,
            vec![
                "a-shared-expired",
                "a-restoring-expired",
                "a-reclaim-expired"
            ]
        );
        // 只有唯一引用且不在活跃恢复集合中的 reclaimable_blob 被回收。
        assert_eq!(report.reclaimed_blobs, vec![reclaimable_blob.clone()]);
        assert_eq!(report.reclaimed_bytes, 18);
        // 受保护项仍超 50 字节配额，报告满额但不删保护项。
        assert!(report.quota_exceeded_by_protected);

        assert!(snap_dir.symlink_metadata(&shared_blob).is_ok());
        assert!(snap_dir.symlink_metadata(&restoring_blob).is_ok());
        assert!(snap_dir.symlink_metadata(&protected_big_blob).is_ok());
        assert!(snap_dir.symlink_metadata(&reclaimable_blob).is_err());
    }

    #[test]
    fn prune_enforces_max_per_file_and_project_limit_oldest_first() {
        let snap_tmp = TempDir::new().unwrap();
        let snap_dir = Dir::open_ambient_dir(snap_tmp.path(), ambient_authority()).unwrap();

        let b1 = write_blob(&snap_dir, &[1u8; 30]);
        let b2 = write_blob(&snap_dir, &[2u8; 30]);
        let b3 = write_blob(&snap_dir, &[3u8; 30]);
        let b4 = write_blob(&snap_dir, &[4u8; 30]);

        let now_ms = 50 * MS_PER_DAY;
        let mut records = vec![
            make_record("a1", "f1", &b1, 30, 46 * MS_PER_DAY, false),
            make_record("a2", "f1", &b2, 30, 47 * MS_PER_DAY, false),
            make_record("a3", "f1", &b3, 30, 48 * MS_PER_DAY, false),
            make_record("a4", "f2", &b4, 30, 49 * MS_PER_DAY, false),
        ];

        // max_per_file = 2 先淘汰 f1 最旧的 a1（剩余 a2, a3, a4 共 90 字节），
        // project_limit_bytes = 60 再按全局最旧淘汰 a2（剩余 a3, a4 共 60 字节）。
        let policy = AutoSnapshotPolicy {
            version: 1,
            enabled: true,
            project_limit_bytes: 60,
            file_limit_bytes: 60,
            max_per_file: 2,
            retention_days: 30,
            triggers: AutoSnapshotTriggers::default(),
        };

        let report = prune_auto_snapshots(
            &mut records,
            &policy,
            now_ms,
            &HashSet::new(),
            Some(&snap_dir),
        )
        .unwrap();

        assert_eq!(report.removed_records, vec!["a1", "a2"]);
        assert_eq!(report.reclaimed_bytes, 60);
        assert!(!report.quota_exceeded_by_protected);
        let remaining_ids: Vec<&str> = records.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(remaining_ids, vec!["a3", "a4"]);
        assert!(snap_dir.symlink_metadata(&b1).is_err());
        assert!(snap_dir.symlink_metadata(&b2).is_err());
        assert!(snap_dir.symlink_metadata(&b3).is_ok());
        assert!(snap_dir.symlink_metadata(&b4).is_ok());
    }

    #[test]
    fn manual_prune_respects_protection_and_last_ref_guard() {
        let snap_tmp = TempDir::new().unwrap();
        let snap_dir = Dir::open_ambient_dir(snap_tmp.path(), ambient_authority()).unwrap();
        let b1 = write_blob(&snap_dir, b"manual-protected");
        let b2 = write_blob(&snap_dir, b"auto-removable");

        let mut records = vec![
            make_record("p1", "f1", &b1, 16, 1000, true),
            make_record("a1", "f1", &b2, 14, 2000, false),
        ];
        let targets: HashSet<String> = ["p1".into(), "a1".into()].into_iter().collect();

        // 默认不删受保护项，且 b2 正处于活跃恢复时不删磁盘正文。
        let active: HashSet<String> = [b2.clone()].into_iter().collect();
        let report =
            manual_prune_snapshots(&mut records, &targets, false, &active, Some(&snap_dir))
                .unwrap();
        assert_eq!(report.removed_records, vec!["a1"]);
        assert!(report.reclaimed_blobs.is_empty());
        assert_eq!(report.reclaimed_bytes, 0);
        assert_eq!(records.len(), 1);
        assert!(records[0].protected);
        assert!(snap_dir.symlink_metadata(&b1).is_ok());
        assert!(snap_dir.symlink_metadata(&b2).is_ok());
    }
}
