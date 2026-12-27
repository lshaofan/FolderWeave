//! 备份只保存业务数据。交接凭据始终来自本机台账；恢复点以备份原始字节校验，
//! 同一批次重新导入时仍保留旧操作的回执及附件归属，避免旧窗口重放。
use super::*;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Checkpoint {
    hash: String,
    previous: Option<String>,
    pub package: String,
    pub operation: String,
    pub suspended: Option<Record>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Dispatch {
    pub record: Record,
    pub operation: String,
    pub file_name: String,
    pub bytes_hash: String,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Abandon {
    package_id: String,
}

// 普通备份也要记录当时的接收链头。索引独立于可交换的备份正文；
// 写索引在先，尚未发布的备份不会被列出，也不会改变工作台修订。
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BackupMark {
    hash: String,
    head: Option<String>,
}

impl BackupMark {
    // 摘要同时覆盖接收链头与本机备份身份，防止索引行或链头错配。
    fn new(space: &str, id: &str, payload: &str, head: Option<String>) -> Result<Self> {
        let hash = format!("chain:{}", digest((space, id, payload, &head))?);
        Ok(Self { hash, head })
    }
    fn verify(self, space: &str, id: &str, payload: &str) -> Result<Option<String>> {
        if self.hash != Self::new(space, id, payload, self.head.clone())?.hash {
            return Err(fault("HANDOFF_CHECKSUM"));
        }
        Ok(self.head)
    }
}

fn backup_index(host: &Desktop, space: &str) -> Result<(PathBuf, BTreeMap<String, BackupMark>)> {
    let path = host
        .root
        .join("hub-state")
        .join(format!(".handoff-{}.backups", sha256_hex(space.as_bytes())));
    let entries = match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
        Ok(meta) if meta.is_file() => {
            serde_json::from_slice(&fs::read(&path).map_err(|_| WorkspaceError::StorageError)?)
                .map_err(|_| fault("HANDOFF_CHECKSUM"))?
        }
        _ => return Err(WorkspaceError::StorageError.into()),
    };
    Ok((path, entries))
}

impl Ledger {
    pub(in crate::session::workbench_hub) fn confirms_backup(
        host: &Desktop,
        space: &str,
        id: &str,
        raw: &[u8],
    ) -> bool {
        backup_index(host, space)
            .ok()
            .and_then(|(_, mut entries)| entries.remove(id))
            .is_some_and(|mark| mark.verify(space, id, &sha256_hex(raw)).is_ok())
    }

    // 旧版普通备份没有交接索引。仅在首次接收前将本机可识别的同空间备份绑定到
    // 空链，绝不从备份中恢复权限或接收记录。此后即使索引失踪也不重新推断。
    pub(in crate::session::workbench_hub) fn register_legacy(
        &self,
        host: &Desktop,
        space: &str,
    ) -> Result<()> {
        if !self.checkpoints.is_empty() || self.records.values().any(|r| !r.sent) {
            return Ok(());
        }
        let files = match fs::read_dir(host.hub_backups_dir(space)) {
            Ok(files) => files,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err(WorkspaceError::StorageError.into()),
        };
        let (path, mut index) = backup_index(host, space)?;
        let before = index.len();
        for file in files {
            let file = file.map_err(|_| WorkspaceError::StorageError)?;
            let name = file.file_name();
            let Some(name) = name
                .to_str()
                .filter(|n| n.starts_with("backup-") && n.ends_with(".json"))
            else {
                continue;
            };
            if !file.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let raw = fs::read(file.path()).map_err(|_| WorkspaceError::StorageError)?;
            let Ok(doc) = serde_json::from_slice::<HubBackupFile>(&raw) else {
                continue;
            };
            if doc.id.starts_with("auto-")
                || doc.state.space_id != space
                || doc.state.version > HUB_PROTOCOL_VERSION
                || validate_safe_backup_id(&doc.id).is_err()
                || !name.ends_with(&format!("-{}.json", doc.id))
            {
                continue;
            }
            let mark = BackupMark::new(space, &doc.id, &sha256_hex(&raw), None)?;
            index.entry(doc.id).or_insert(mark);
        }
        if index.len() != before {
            atomic_write_json(&path, &index)?;
        }
        Ok(())
    }

    pub(in crate::session::workbench_hub) fn register_backup(
        &self,
        host: &Desktop,
        space: &str,
        id: &str,
        hash: &str,
    ) -> Result<()> {
        let (path, mut entries) = backup_index(host, space)?;
        entries.insert(
            id.to_owned(),
            BackupMark::new(space, id, hash, self.head.clone())?,
        );
        atomic_write_json(&path, &entries)
    }
    pub(super) fn checkpoint(
        &mut self,
        id: String,
        hash: String,
        package: String,
        operation: String,
    ) {
        let previous = self.head.replace(id.clone());
        self.checkpoints.insert(
            id,
            Checkpoint {
                hash,
                previous,
                package,
                operation,
                suspended: None,
            },
        );
    }
    pub(super) fn suspended(&self, package: &str) -> Option<&Record> {
        self.checkpoints
            .values()
            .filter(|c| c.package == package)
            .find_map(|c| c.suspended.as_ref())
    }
    pub(in crate::session::workbench_hub) fn restore(
        &mut self,
        host: &Desktop,
        space: &str,
        id: &str,
        hash: &str,
        todos: &[HubTodo],
    ) -> Result<()> {
        if self.checkpoints.is_empty() && !self.records.values().any(|r| !r.sent) {
            return Ok(());
        }
        let head = if let Some(mark) = self.checkpoints.get(id) {
            if mark.hash != hash {
                return Err(fault("HANDOFF_CHECKSUM"));
            }
            mark.previous.clone()
        } else {
            let (_, mut entries) = backup_index(host, space)?;
            let mark = entries.remove(id).ok_or_else(base_err)?;
            mark.verify(space, id, hash)?
        };
        // 可从另一个已重收的分支恢复。先冻结当前接收链，再只启用精确恢复点的祖先。
        let mut next = self.head.clone();
        let mut seen = BTreeSet::new();
        while let Some(key) = next {
            if !seen.insert(key.clone()) {
                return Err(base_err());
            }
            let point = self.checkpoints.get_mut(&key).ok_or_else(base_err)?;
            point.suspended = Some(self.records.remove(&point.package).ok_or_else(base_err)?);
            next = point.previous.clone();
        }
        seen.clear();
        // 以目标备份实际恢复的任务为准，按链头向前取每个本机任务最近一次收到的附件。
        // 同一包内键在保双后可对应两个任务，不能按包内键去重，也不能跳过共同祖先。
        let mut needed: BTreeSet<_> = todos.iter().map(|t| (t.id.clone(), t.created_at)).collect();
        let mut verified = BTreeSet::new();
        next = head.clone();
        while let Some(key) = next {
            if !seen.insert(key.clone()) {
                return Err(base_err());
            }
            let point = self.checkpoints.get_mut(&key).ok_or_else(base_err)?;
            let prior = point.suspended.take().ok_or_else(base_err)?;
            for link in prior.changed.iter().filter_map(|k| prior.links.get(k)) {
                if link.kind != Kind::Task || !needed.remove(&(link.id.clone(), link.created_at)) {
                    continue;
                }
                for asset in &link.files {
                    if verified.insert(asset.object_id.clone()) {
                        asset.verify(host, space)?;
                    }
                }
            }
            if self.records.insert(point.package.clone(), prior).is_some() {
                return Err(base_err());
            }
            next = point.previous.clone();
        }
        self.head = head;
        Ok(())
    }
}

impl Desktop {
    pub(super) fn confirm_dispatch(
        &self,
        state: &mut HubState,
        id: &str,
        g: &HubWriteGuard,
        hash: String,
    ) -> Result<()> {
        let dispatch = state.handoff.pending.remove(id).ok_or_else(stale)?;
        if let Some(parent) = &dispatch.record.base_package_id {
            state.handoff.baseline(parent, true)?;
        }
        if state
            .handoff
            .records
            .insert(id.to_owned(), dispatch.record)
            .is_some()
        {
            return Err(conflict());
        }
        let result = Outcome {
            package_id: id.to_owned(),
            file_name: Some(dispatch.file_name),
            already_imported: false,
        };
        state
            .handoff
            .results
            .insert(dispatch.operation, result.clone());
        record(state, g, hash, result);
        self.persist_hub_state(state)
    }

    pub fn hub_handoff_abandon(
        &self,
        s: &str,
        input: Abandon,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        let (_inner, space) = self.active_space_for_write(s)?;
        let mut state = self.load_hub_state_raw(&space)?;
        let (hash, prior) = operation(&state, &guard, "handoff.abandon", &input)?;
        let paths = self.load_private_paths(&space)?;
        if prior.is_none() {
            state
                .handoff
                .pending
                .remove(&input.package_id)
                .ok_or_else(stale)?;
            record(
                &mut state,
                &guard,
                hash,
                Outcome {
                    package_id: input.package_id,
                    file_name: None,
                    already_imported: false,
                },
            );
            self.persist_hub_state(&mut state)?;
        }
        Ok(self.hydrate_state(state, &paths))
    }
}
