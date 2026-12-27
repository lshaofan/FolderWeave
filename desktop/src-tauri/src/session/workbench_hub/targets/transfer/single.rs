//! 单个原件的移动只发生在授权根和同卷托管槽之间，永不覆盖或永久删除。
use super::*;
use weave_app::{
    file_ops::trash::{TrashMode, DEFAULT_RETENTION_DAYS, MAX_RETENTION_DAYS, MIN_RETENTION_DAYS},
    first_save::rename,
};
type Paths = BTreeMap<String, PathBuf>;
// 同一次历史读取按授权根复用目录证据，退出后不保留路径或会话。
pub(super) type HistoryRoots =
    BTreeMap<(String, String), Option<(read_grant::FolderRead, Browser)>>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Single {
    pub(super) original: Vec<String>,
    pub(super) name: String,
    pub(super) stable_id: String,
    pub(super) rename_to: Option<String>,
    pub(super) snapshot_id: Option<String>,
    pub(super) proof: TransferStamp,
    vault: Option<Vault>,
    pub(super) slot: String,
    retention_days: u32,
    trashed_at_ms: Option<u64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TrashView {
    mode: TrashMode,
    original: Route,
    retention_days: u32,
    trashed_at_ms: Option<u64>,
    size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Impact {
    references: usize,
    links: usize,
    todos: usize,
    pub(super) version_groups: usize,
}

impl Batch {
    pub(super) fn for_single(
        source: &Place,
        dir: &TransferDir,
        stable_id: String,
        days: Option<u32>,
        rename_to: Option<String>,
    ) -> Result<Self> {
        let retention_days = days.unwrap_or(DEFAULT_RETENTION_DAYS);
        if !(MIN_RETENTION_DAYS..=MAX_RETENTION_DAYS).contains(&retention_days) {
            return Err(invalid());
        }
        let mut destination = source.clone();
        let name = destination.rel_path.pop().ok_or_else(invalid)?;
        let action = if rename_to.is_some() {
            FileOpKind::Rename
        } else {
            FileOpKind::Trash
        };
        let single = Single {
            rename_to,
            snapshot_id: None,
            original: source.rel_path.clone(),
            proof: dir.inspect(&name)?,
            name,
            stable_id,
            vault: None,
            slot: uuid(),
            retention_days,
            trashed_at_ms: None,
        };
        Ok(Self {
            id: uuid(),
            action,
            created_at: now_ms(),
            last_success_revision: 0,
            status: Status::Pending,
            reverse: false,
            destination,
            dest_parent: dir.key().into(),
            roots: BTreeMap::new(),
            creation: None,
            single: Some(single),
            rename_batch: None,
            steps: vec![],
            requests: BTreeMap::new(),
        })
    }
    // 另存恢复后再次回收，原位置和保留期均从本次实际操作起算。
    pub(super) fn prepare_retrash(&mut self) -> Result<()> {
        let file = self.single.as_mut().ok_or_else(invalid)?;
        file.original = self.destination.rel_path.clone();
        file.original.push(file.name.clone());
        file.trashed_at_ms = None;
        Ok(())
    }

    pub(super) fn impact(&self, state: &HubState, ids: &BTreeSet<String>) -> Option<Impact> {
        let project = state
            .projects
            .iter()
            .find(|p| p.id == self.destination.project_id)?;
        let hit = |t: &TodoTarget| {
            t.space_id == state.space_id
                && t.kind == TargetKind::File
                && t.project_id == project.id
                && t.folder_id == self.destination.folder_id
                && ids.contains(&t.stable_id)
        };
        let linked = |t: &Option<canvas::Endpoint>| t.as_ref().is_some_and(|e| hit(&e.target));
        Some(Impact {
            references: project
                .canvas_meta
                .free_cards
                .iter()
                .filter(|c| linked(&c.reference))
                .count(),
            links: project
                .canvas_meta
                .links
                .iter()
                .filter(|l| linked(&l.from_target) || linked(&l.to_target))
                .count(),
            todos: state
                .todos
                .iter()
                .filter(|t| t.target.as_ref().is_some_and(hit))
                .count(),
            version_groups: state.version_index.get(&project.id).map_or(0, |v| {
                v.groups
                    .iter()
                    .filter(|g| g.members.iter().any(|m| ids.contains(m)))
                    .count()
            }),
        })
    }
    pub(super) fn visible_trash(
        &self,
        host: &Desktop,
        state: &HubState,
        inner: &mut Inner,
        s: &str,
        roots: &mut HistoryRoots,
    ) -> Option<TrashView> {
        let f = self.single.as_ref()?;
        if self.action != FileOpKind::Trash {
            return None;
        }
        // 重授只投影当前可用的同根目录。历史本身仅在确认续做或恢复时更新。
        let mut rebound;
        let batch = if !state
            .root_bindings
            .contains_key(&self.destination.folder_id)
        {
            rebound = self.clone();
            let action = match self.status {
                Status::Completed => Action::Undo,
                Status::Pending => Action::Resume,
                Status::Undone => return None,
            };
            rebound.authorize_history(state, action).ok()?;
            &rebound
        } else {
            self
        };
        let p = &batch.destination;
        let original = Route {
            project_id: p.project_id.clone(),
            folder_id: p.folder_id.clone(),
            rel_path: f.original.clone(),
        };
        batch.history_route(host, state, inner, s, roots, &original)?;
        Some(TrashView {
            mode: TrashMode::Managed,
            original,
            retention_days: f.retention_days,
            trashed_at_ms: f.trashed_at_ms,
            size: f.proof.size,
        })
    }
    pub(super) fn history_route<'a>(
        &self,
        host: &Desktop,
        state: &HubState,
        inner: &mut Inner,
        s: &str,
        roots: &'a mut HistoryRoots,
        p: &Route,
    ) -> Option<&'a read_grant::FolderRead> {
        let (read, browser) = roots
            .entry((p.project_id.clone(), p.folder_id.clone()))
            .or_insert_with(|| {
                let read = read_grant::FolderRead::capture(
                    host,
                    inner,
                    &host.label,
                    s,
                    &p.project_id,
                    &p.folder_id,
                )
                .ok()?;
                let browser = Browser::scan_verified(&read.root, &read.observed_key).ok()?;
                Some((read, browser))
            })
            .as_ref()?;
        if self.roots.get(&p.folder_id) != Some(&read.observed_key) {
            return None;
        }
        let meta = &state
            .projects
            .iter()
            .find(|v| v.id == p.project_id)?
            .canvas_meta;
        if meta
            .node_styles
            .get(&format!("{}::", p.folder_id))
            .is_some_and(|m| m.hidden)
            || !p.rel_path.iter().enumerate().all(|(i, n)| {
                pages::visible(
                    read,
                    meta,
                    false,
                    &p.rel_path[..i],
                    n,
                    i + 1 < p.rel_path.len(),
                )
            })
            || !browser
                .file_operation_visible(inner.store().ok()?, s, &p.rel_path)
                .ok()?
        {
            return None;
        }
        Some(read)
    }
    // 改向前只凭同一授权根中的托管槽及完整原件凭据确认，旧父目录可能已不存在。
    pub(super) fn require_stored_trash(
        &self,
        state: &HubState,
        paths: &Paths,
        permit: Permit,
    ) -> Result<()> {
        let f = self.single.as_ref().ok_or_else(invalid)?;
        if self.action != FileOpKind::Trash || !self.reverse || f.rename_to.is_some() {
            return Err(invalid());
        }
        let mut route = self.destination.clone();
        route.rel_path.clear();
        let root = route.open(state, paths, true, permit)?;
        let vault = f
            .vault
            .as_ref()
            .filter(|v| v.at_root)
            .ok_or_else(changed)?
            .open(&root)?;
        if !vault.occupied(&f.slot)? || !vault.inspect(&f.slot)?.matches_recorded(&f.proof) {
            return Err(changed());
        }
        Ok(())
    }
    pub(super) fn single_dir(
        &self,
        state: &HubState,
        paths: &Paths,
        permit: Permit,
    ) -> Result<TransferDir> {
        let dir = self.destination.open(state, paths, true, permit)?;
        if dir.key() != self.dest_parent {
            return Err(changed());
        }
        Ok(dir)
    }
    pub(super) fn hold_single(
        &self,
        state: &HubState,
        paths: &Paths,
        permit: Permit,
    ) -> Result<Option<fs::File>> {
        let Some(f) = &self.single else {
            return Ok(None);
        };
        let dir = self.single_dir(state, paths, permit)?;
        if let Some(v) = &f.vault {
            let vault = v.open(&dir)?;
            if vault.occupied(&f.slot)? {
                return Ok(Some(vault.hold_file(&f.slot, &f.proof)?));
            }
        }
        let name = if let Some(to) = &f.rename_to {
            if dir.spelled(to)? {
                to
            } else {
                &f.name
            }
        } else {
            &f.name
        };
        Ok(Some(dir.hold_file(name, &f.proof)?))
    }
    pub(super) fn inspect_single(
        &self,
        state: &HubState,
        paths: &Paths,
        permit: Permit,
    ) -> Result<Vec<Item>> {
        let f = self.single.as_ref().ok_or_else(invalid)?;
        if !matches!(
            (self.action, f.rename_to.is_some()),
            (FileOpKind::Trash, false) | (FileOpKind::Rename, true)
        ) || self.creation.is_some()
            || !self.steps.is_empty()
            || !rename::valid_file_name(&f.name)
        {
            return Err(invalid());
        }
        originals::check_name(&f.name)?;
        let dir = self.single_dir(state, paths, permit)?;
        let current = Route::from_place(&self.destination, Some(&f.name));
        let dest = f.rename_to.as_ref().unwrap_or(&f.name);
        if let Some(n) = &f.rename_to {
            originals::check_name(n)?;
            if !rename::valid_file_name(n) || n == &f.name {
                return Err(invalid());
            }
        }
        let outcome = if f.rename_to.is_some() {
            f.rename_state(&dir, self.status, self.reverse)
                .and_then(|s| {
                    // 空请求表的 Pending 只是新预演，外部先行改名不能冒充已执行的历史。
                    if self.status == Status::Pending
                        && self.requests.is_empty()
                        && s != Position::Ready
                    {
                        return Err(changed());
                    }
                    Ok(s == Position::Done)
                })
        } else {
            f.inspect_trash(&dir, self.status, self.reverse)
        };
        let (completed, conflict) = match outcome {
            Ok(done) => (done, None),
            Err(Error::Query {
                code: "TARGET_EXISTS",
            }) => (false, Some("TARGET_EXISTS")),
            Err(_) => (false, Some("SOURCE_CHANGED")),
        };
        Ok(vec![Item {
            source: Some(current),
            create_kind: None,
            destination: Route::from_place(&self.destination, Some(dest)),
            completed,
            name: dest.clone(),
            size: f.proof.size,
            cross_volume: false,
            conflict,
        }])
    }
}
#[derive(PartialEq, Eq)]
enum Position {
    Ready,
    Middle,
    Done,
}
impl Single {
    fn case_only(&self) -> bool {
        self.rename_to
            .as_ref()
            .is_some_and(|to| rename::case_only(&self.name, to))
    }
    fn rename_state(&self, dir: &TransferDir, status: Status, reverse: bool) -> Result<Position> {
        let to = self.rename_to.as_ref().ok_or_else(invalid)?;
        let (src, dst) = if reverse {
            (to, &self.name)
        } else {
            (&self.name, to)
        };
        let occupied = |name: &str| {
            if self.case_only() {
                dir.spelled(name)
            } else {
                dir.occupied(name)
            }
        };
        let from = occupied(src)?;
        let target = occupied(dst)?;
        let vault = self.vault.as_ref().map(|v| v.open(dir)).transpose()?;
        let staged = if let Some(v) = &vault {
            v.occupied(&self.slot)?
        } else {
            false
        };
        if target && (from || staged || status != Status::Pending) {
            return Err(fault("TARGET_EXISTS"));
        }
        if staged {
            if from
                || !self.case_only()
                || status != Status::Pending
                || !vault
                    .as_ref()
                    .ok_or_else(changed)?
                    .inspect(&self.slot)?
                    .matches_recorded(&self.proof)
            {
                return Err(changed());
            }
            return Ok(Position::Middle);
        }
        if from == target
            || !dir
                .inspect(if from { src } else { dst })?
                .matches_recorded(&self.proof)
        {
            return Err(changed());
        }
        Ok(if from {
            Position::Ready
        } else {
            Position::Done
        })
    }
}
impl Single {
    fn inspect_trash(&self, dir: &TransferDir, status: Status, reverse: bool) -> Result<bool> {
        let vault = self.vault.as_ref().map(|v| v.open(dir)).transpose()?;
        let stored = match &vault {
            Some(v) => v.occupied(&self.slot)?,
            None => false,
        };
        if stored {
            if !vault
                .as_ref()
                .ok_or_else(changed)?
                .inspect(&self.slot)?
                .matches_recorded(&self.proof)
                || status == Status::Undone
            {
                return Err(changed());
            }
            if reverse && dir.occupied(&self.name)? {
                return Err(fault("TARGET_EXISTS"));
            }
        } else if status == Status::Completed
            || !dir.inspect(&self.name)?.matches_recorded(&self.proof)
        {
            return Err(changed());
        }
        Ok(stored != reverse)
    }
}
impl Desktop {
    pub(super) fn complete_single(
        &self,
        state: &mut HubState,
        paths: &Paths,
        batch: &mut Batch,
    ) -> Result<()> {
        let dir = batch.single_dir(state, paths, Arc::new(|| true))?;
        let f = batch.single.as_mut().ok_or_else(invalid)?;
        if f.rename_to.is_some() && !batch.reverse && f.snapshot_id.is_none() {
            return Err(fault("SNAPSHOT_REQUIRED"));
        }
        if f.vault.is_none() && (f.rename_to.is_none() || f.case_only()) {
            let id = uuid();
            let vault = dir.recovery_at_root(&id, true)?;
            f.vault = Some(Vault {
                at_root: true,
                id,
                key: vault.key().into(),
            });
            self.save_transfer(state, batch)?;
        }
        #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
        tests::checkpoint();
        let dir = batch.single_dir(state, paths, Arc::new(|| true))?;
        let f = batch.single.as_ref().ok_or_else(invalid)?;
        if let Some(to) = &f.rename_to {
            let (src, dst) = if batch.reverse {
                (to, &f.name)
            } else {
                (&f.name, to)
            };
            let pos = f.rename_state(&dir, Status::Pending, batch.reverse)?;
            if pos != Position::Done {
                if f.case_only() {
                    let vault = f.vault.as_ref().ok_or_else(changed)?.open(&dir)?;
                    if pos == Position::Ready {
                        let changes = dir.move_to(src, &vault, &f.slot, &f.proof)?;
                        self.record_parents(state, batch, changes)?;
                        #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
                        tests::after_item()?;
                    }
                    let fresh = batch.single_dir(state, paths, Arc::new(|| true))?;
                    if f.rename_state(&fresh, Status::Pending, batch.reverse)? != Position::Middle {
                        return Err(changed());
                    }
                    let changes = vault.move_to(&f.slot, &fresh, dst, &f.proof)?;
                    self.record_parents(state, batch, changes)?;
                } else {
                    let changes = dir.move_to(src, &dir, dst, &f.proof)?;
                    self.record_parents(state, batch, changes)?;
                }
            }
        } else if !f.inspect_trash(&dir, Status::Pending, batch.reverse)? {
            let vault = f.vault.as_ref().ok_or_else(changed)?.open(&dir)?;
            let changes = if batch.reverse {
                vault.move_to(&f.slot, &dir, &f.name, &f.proof)?
            } else {
                dir.move_to(&f.name, &vault, &f.slot, &f.proof)?
            };
            self.record_parents(state, batch, changes)?;
        }
        #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
        tests::after_item()?;
        if !batch.inspect_single(state, paths, Arc::new(|| true))?[0].completed {
            return Err(changed());
        }
        if batch.action == FileOpKind::Trash && !batch.reverse {
            batch.single.as_mut().ok_or_else(changed)?.trashed_at_ms = Some(now_ms());
        }
        Ok(())
    }
}
