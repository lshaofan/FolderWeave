//! 真实文件操作按批次持久化。预演只保留本窗口的扫描凭据，不与画布历史混用。
use super::*;
use weave_app::{
    browser::{TransferDir, TransferStamp},
    file_ops::history::FileOpKind,
};
type Permit = Arc<dyn Fn() -> bool + Send + Sync>;
fn check(permit: &Permit) -> Result<()> {
    if permit() {
        Ok(())
    } else {
        Err(weave_app::browser::catalog::CatalogError::Cancelled.into())
    }
}
mod batch_rename;
mod continuation;
pub(super) struct ProcessEdge<'a> {
    pub(super) base: &'a str,
    pub(super) end: &'a str,
    pub(super) reason: &'a str,
    pub(super) source: &'a str,
    pub(super) at: u64,
    pub(super) original: &'a TransferStamp,
    pub(super) copy: &'a TransferStamp,
}
pub(super) use continuation::Record;
mod create;
mod disk;
mod grants;
mod plan;
pub(crate) mod rules;
mod single;
#[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
mod tests;

fn fault(code: &'static str) -> Error {
    Error::Query { code }
}
fn invalid() -> Error {
    fault("INVALID_INPUT")
}
fn changed() -> Error {
    fault("SOURCE_CHANGED")
}
fn stale() -> Error {
    WorkspaceError::StaleRevision.into()
}
fn uuid() -> String {
    Uuid::new_v4().to_string()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Action {
    Create,
    Copy,
    Move,
    Trash,
    Rename,
    BatchRename,
    Undo,
    Redo,
    Resume,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Place {
    project_id: String,
    folder_id: String,
    rel_path: Vec<String>,
    catalog_revision: String,
    #[serde(default)]
    inbox_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    space_id: String,
    expected_revision: u64,
    action: Action,
    #[serde(default)]
    sources: Vec<Place>,
    destination: Option<Place>,
    create: Option<create::Input>,
    batch_id: Option<String>,
    new_name: Option<String>,
    new_names: Option<Vec<String>>,
    rule_proofs: Option<Vec<String>>,
    retention_days: Option<u32>,
    continuation: Option<continuation::Input>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    batch_rename: bool,
    operation: FileOpKind,
    reverse: bool,
    preview_id: String,
    action: Action,
    batch_id: String,
    rebindings: Vec<grants::Rebinding>,
    items: Vec<Item>,
    can_apply: bool,
    continuation: bool,
    requires_apfs_ack: bool,
    requires_snapshot: bool,
    initialize_private_project: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    trash: Option<single::TrashView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    impact: Option<single::Impact>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Route {
    project_id: String,
    folder_id: String,
    rel_path: Vec<String>,
}
impl Route {
    fn from_place(place: &Place, name: Option<&str>) -> Self {
        let mut rel_path = place.rel_path.clone();
        if let Some(name) = name {
            rel_path.push(name.to_owned());
        }
        Self {
            project_id: place.project_id.clone(),
            folder_id: place.folder_id.clone(),
            rel_path,
        }
    }
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    source: Option<Route>,
    #[serde(skip_serializing_if = "Option::is_none")]
    create_kind: Option<create::Kind>,
    destination: Route,
    completed: bool,
    name: String,
    size: u64,
    cross_volume: bool,
    conflict: Option<&'static str>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Status {
    Pending,
    Completed,
    Undone,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Vault {
    #[serde(default)]
    at_root: bool,
    id: String,
    key: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Stored {
    slot: String,
    stamp: TransferStamp,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Staging {
    slot: String,
    created: Option<TransferStamp>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Step {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    staging: Option<Staging>,
    source: Place,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    continuation: Option<continuation::Draft>,
    source_parent: String,
    original: TransferStamp,
    cross_volume: bool,
    source_vault: Option<Vault>,
    dest_vault: Option<Vault>,
    copy: Option<Stored>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Batch {
    id: String,
    action: FileOpKind,
    created_at: u64,
    #[serde(default)]
    last_success_revision: u64,
    status: Status,
    reverse: bool,
    destination: Place,
    dest_parent: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    roots: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    creation: Option<create::Creation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    single: Option<single::Single>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rename_batch: Option<batch_rename::Renames>,
    steps: Vec<Step>,
    requests: BTreeMap<String, String>,
}

impl Batch {
    pub(in crate::session::workbench_hub) fn touches_project(&self, project_id: &str) -> bool {
        self.destination.project_id == project_id
            || self
                .steps
                .iter()
                .any(|step| step.source.project_id == project_id)
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct History {
    batch_rename: bool,
    reverse: bool,
    batch_id: String,
    action: FileOpKind,
    status: Status,
    count: usize,
    continuation: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    continuation_destination: Option<Route>,
    created_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    trash: Option<single::TrashView>,
}
pub(in crate::session) struct Issued {
    redirect_restore: bool,
    id: String,
    session: String,
    space: String,
    revision: u64,
    scans: plan::Scans,
    snapshot: Option<plan::SnapshotPlan>,
    impact: Option<single::Impact>,
    batch: Batch,
}
// 中断不改变收件展示状态，原批次仍独占这一行，直到续做或撤销提交。
pub(super) fn check_inbox_claim(
    transfers: &BTreeMap<String, Batch>,
    id: &str,
    owner: Option<&str>,
) -> Result<()> {
    if transfers.values().any(|b| {
        b.status == Status::Pending && owner != Some(b.id.as_str()) && b.contains_inbox(id)
    }) {
        return Err(fault("TRANSFER_PENDING"));
    }
    Ok(())
}

impl Batch {
    // 批次可能正处于任一方向的中间态。无论哪端当前为空，两端位置都要留给原操作。
    fn endpoints(&self) -> Result<BTreeSet<(&str, String)>> {
        let mut keys = BTreeSet::new();
        for f in self.singles() {
            keys.insert((self.dest_parent.as_str(), TransferDir::name_key(&f.name)));
            if let Some(to) = &f.rename_to {
                keys.insert((self.dest_parent.as_str(), TransferDir::name_key(to)));
            }
        }
        if let Some(c) = &self.creation {
            keys.insert((
                self.dest_parent.as_str(),
                TransferDir::name_key(&c.input.name),
            ));
        }
        for step in &self.steps {
            keys.insert((
                step.source_parent.as_str(),
                TransferDir::name_key(step.source.name()?),
            ));
            keys.insert((
                self.dest_parent.as_str(),
                TransferDir::name_key(step.output_name()?),
            ));
        }
        Ok(keys)
    }
    // 省略 inboxId 或经其他已授权根打开同一件时，也不能移动正在恢复的原件或副本。
    fn holds_parent_of(&self, other: &Batch) -> bool {
        self.creation
            .as_ref()
            .and_then(|c| c.ready.as_ref())
            .is_some_and(|stamp| {
                stamp.matches_directory(&other.dest_parent)
                    || other
                        .steps
                        .iter()
                        .any(|step| stamp.matches_directory(&step.source_parent))
            })
    }

    // 在登记完成前，原件和待发布副本都不能被当作无版本的独立交付件。
    pub(super) fn blocks_delivery(
        &self,
        parent: &str,
        name: &str,
        stamp: Option<&TransferStamp>,
    ) -> bool {
        self.status == Status::Pending
            && (!self
                .endpoints()
                .is_ok_and(|keys| !keys.contains(&(parent, TransferDir::name_key(name))))
                || stamp.is_some_and(|s| {
                    self.singles().any(|f| f.proof.same_identity(s))
                        || self
                            .creation
                            .as_ref()
                            .and_then(|c| c.ready.as_ref())
                            .is_some_and(|f| f.same_identity(s))
                        || self.steps.iter().any(|f| {
                            f.original.same_identity(s)
                                || f.copy.as_ref().is_some_and(|c| c.stamp.same_identity(s))
                        })
                }))
    }
    fn check_pending_files(&self, state: &HubState) -> Result<()> {
        let endpoints = self.endpoints()?;
        for pending in state
            .transfers
            .values()
            .filter(|b| b.status == Status::Pending && b.id != self.id)
        {
            if !endpoints.is_disjoint(&pending.endpoints()?)
                || self.holds_parent_of(pending)
                || pending.holds_parent_of(self)
            {
                return Err(fault("TRANSFER_PENDING"));
            }
            for (batch, other) in [(pending, self), (self, pending)] {
                for f in batch.singles() {
                    if other.singles().any(|v| v.proof.same_identity(&f.proof))
                        || other
                            .creation
                            .as_ref()
                            .and_then(|c| c.ready.as_ref())
                            .is_some_and(|v| v.same_identity(&f.proof))
                        || other.steps.iter().any(|step| {
                            step.original.same_identity(&f.proof)
                                || step
                                    .copy
                                    .as_ref()
                                    .is_some_and(|c| c.stamp.same_identity(&f.proof))
                        })
                    {
                        return Err(fault("TRANSFER_PENDING"));
                    }
                }
            }
            if pending
                .creation
                .as_ref()
                .and_then(|c| c.ready.as_ref())
                .is_some_and(|stamp| self.steps.iter().any(|n| n.original.same_identity(stamp)))
            {
                return Err(fault("TRANSFER_PENDING"));
            }
            for old in &pending.steps {
                for next in &self.steps {
                    if next.original.same_identity(&old.original)
                        || old
                            .copy
                            .as_ref()
                            .is_some_and(|c| c.stamp.same_identity(&next.original))
                        || next
                            .copy
                            .as_ref()
                            .is_some_and(|c| c.stamp.same_identity(&old.original))
                    {
                        return Err(fault("TRANSFER_PENDING"));
                    }
                }
            }
        }
        Ok(())
    }
    pub(in crate::session::workbench_hub) fn reserves(&self, id: &str) -> bool {
        self.requests.contains_key(id)
    }
    pub(super) fn contains_inbox(&self, id: &str) -> bool {
        self.steps
            .iter()
            .any(|s| s.source.inbox_id.as_deref() == Some(id))
            && self.status != Status::Undone
    }
    fn places(&self) -> impl Iterator<Item = &Place> {
        std::iter::once(&self.destination).chain(self.steps.iter().map(|step| &step.source))
    }
    // 进度回执可以落后于原件的一次排他移动，不得依据 cursor 或当前授权推断托管槽为空。
    fn project_hold(&self) -> Option<&'static str> {
        match (self.status, self.action) {
            (Status::Pending, _) => Some("TRANSFER_PENDING"),
            (Status::Completed, FileOpKind::Trash) => Some("TRANSFER_TRASH_HELD"),
            _ => None,
        }
    }
    fn set_collection(&self, state: &mut HubState) -> Result<()> {
        self.check_pending_files(state)?;
        for step in &self.steps {
            if let Some(id) = &step.source.inbox_id {
                state.change_file_placement(id, &self.id, self.reverse)?;
            }
        }
        Ok(())
    }
}
impl HubState {
    pub(in crate::session::workbench_hub) fn check_transfer_project_removal(
        &self,
        project: &str,
    ) -> Result<()> {
        for batch in self.transfers.values() {
            if let Some(code) = batch.project_hold() {
                if batch.places().any(|p| p.project_id == project) {
                    return Err(fault(code));
                }
            }
        }
        Ok(())
    }
    // 文件操作记录不会随业务备份回退。恢复必须保留批次使用的原授权和收件归属，
    // 否则磁盘操作已完成、续做或撤销却无法再更新唯一关联的收件行。
    pub(in crate::session::workbench_hub) fn check_transfer_restore(
        &self,
        next: &HubState,
    ) -> Result<()> {
        if self.transfers.is_empty() {
            return Ok(());
        }
        let before: BTreeMap<_, _> = self.collection.iter().map(|r| (&r.id, r)).collect();
        let after: BTreeMap<_, _> = next.collection.iter().map(|r| (&r.id, r)).collect();
        let retained: BTreeSet<_> = next
            .projects
            .iter()
            .flat_map(|p| p.folders.iter().map(|f| (&p.id, &f.id)))
            .collect();
        for batch in self.transfers.values() {
            batch.check_continuation_restore(self, next)?;
            for place in batch.places() {
                if batch.project_hold().is_some()
                    && next
                        .projects
                        .iter()
                        .filter(|p| p.id == place.project_id)
                        .count()
                        != 1
                {
                    return Err(fault("TRANSFER_RESTORE_CONFLICT"));
                }
                if self.root_bindings.contains_key(&place.folder_id)
                    && !retained.contains(&(&place.project_id, &place.folder_id))
                {
                    return Err(fault("TRANSFER_RESTORE_CONFLICT"));
                }
                if let Some(id) = &place.inbox_id {
                    if !before.contains_key(id) || before.get(id) != after.get(id) {
                        return Err(fault("TRANSFER_RESTORE_CONFLICT"));
                    }
                }
            }
        }
        Ok(())
    }
}
impl Desktop {
    pub fn hub_transfer_history(&self, s: &str, space_id: &str) -> Result<Vec<History>> {
        let mut inner = self.active(s)?;
        if inner.store()?.current()?.active_id != space_id {
            return Err(WorkspaceError::StaleSession.into());
        }
        let state = self.load_hub_state_raw(space_id)?;
        let mut roots = single::HistoryRoots::new();
        // 快捷键从返回顺序选首个对应状态。旧批次缺少成功顺序，保留原创建时间排序。
        let mut rows: Vec<_> = state.transfers.values().collect();
        rows.sort_by_key(|b| std::cmp::Reverse((b.last_success_revision, b.created_at)));
        Ok(rows
            .into_iter()
            .map(|b| History {
                batch_rename: b.rename_batch.is_some(),
                reverse: b.reverse,
                continuation: b.continuation().is_some(),
                continuation_destination: b
                    .visible_continuation(self, &state, &mut inner, s, &mut roots),
                batch_id: b.id.clone(),
                action: b.action,
                status: b.status,
                count: b.steps.len() + usize::from(b.creation.is_some()) + b.singles().count(),
                trash: b.visible_trash(self, &state, &mut inner, s, &mut roots),
                created_at: b.created_at,
            })
            .collect())
    }
    #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
    pub fn hub_transfer_apply(
        &self,
        s: &str,
        guard: HubWriteGuard,
        preview_id: &str,
        confirmed: bool,
    ) -> Result<HubState> {
        self.apply_transfer_confirmed(s, guard, preview_id, confirmed, false, false)
    }
    pub fn apply_transfer_confirmed(
        &self,
        s: &str,
        guard: HubWriteGuard,
        preview_id: &str,
        confirmed: bool,
        apfs_acknowledged: bool,
        initialize_private_project: bool,
    ) -> Result<HubState> {
        if !confirmed
            || guard.operation_id.is_empty()
            || guard.operation_id.len() > 128
            || !guard
                .operation_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_:.".contains(&b))
        {
            return Err(invalid());
        }
        let (mut inner, space) = self.active_space_for_original_write(s)?;
        if space != guard.space_id {
            return Err(WorkspaceError::StaleSession.into());
        }
        let mut state = self.load_hub_state_raw(&space)?;
        let paths = self.load_private_paths(&space)?;
        let op = ("transfer", &space, guard.expected_revision, preview_id);
        let encoded = if apfs_acknowledged || initialize_private_project {
            serde_json::to_vec(&(op, apfs_acknowledged, initialize_private_project))
        } else {
            serde_json::to_vec(&op)
        }
        .map_err(|_| invalid())?;
        let digest = weave_app::sha256_hex(&encoded);
        if let Some(prior) = state.operations.get(&guard.operation_id) {
            if prior.request_sha256 != digest {
                return Err(fault("OPERATION_CONFLICT"));
            }
            return Ok(self.hydrate_state(state, &paths));
        }
        for batch in state.transfers.values() {
            if let Some(prior) = batch.requests.get(&guard.operation_id) {
                return Err(fault(if prior == &digest {
                    "TRANSFER_PENDING"
                } else {
                    "OPERATION_CONFLICT"
                }));
            }
        }
        let window = inner.window(&self.label)?;
        if !window.transfer_preview.as_ref().is_some_and(|i| {
            i.id == preview_id
                && i.space == space
                && i.session == s
                && i.revision == state.revision
                && i.revision == guard.expected_revision
        }) {
            return Err(stale());
        }
        let pending = window.transfer_preview.as_ref().ok_or_else(stale)?;
        if pending.batch.action == FileOpKind::Rename {
            if !apfs_acknowledged {
                return Err(fault("APFS_ACK_REQUIRED"));
            }
            if pending.snapshot.as_ref().is_some_and(|v| v.initialize())
                && !initialize_private_project
            {
                return Err(fault("SNAPSHOT_INIT_REQUIRED"));
            }
        }
        let issued = window.transfer_preview.take().ok_or_else(stale)?;
        issued.scans.validate(self, s, &mut inner)?;
        let mut batch = issued.batch;
        issued
            .scans
            .check_continuation(&mut inner, s, &batch, &state, &paths)?;
        if issued.scans.single_impact(&mut inner, s, &batch, &state)? != issued.impact {
            return Err(stale());
        }
        batch.update_inbox_grants(&mut state)?;
        let mut projected = state.clone();
        batch.set_collection(&mut projected)?;
        if !batch
            .inspect(&state, &paths, issued.scans.permit())?
            .iter()
            .all(|item| item.conflict.is_none())
        {
            return Err(changed());
        }
        if issued.redirect_restore {
            batch.require_stored_trash(&state, &paths, issued.scans.permit())?;
        }
        issued.scans.rename_records(&mut inner, s, &batch, false)?;
        let _held_batch = batch.hold_renames(&state, &paths, issued.scans.permit())?;
        let _held = batch.hold_single(&state, &paths, issued.scans.permit())?;
        if let Some(plan) = issued.snapshot {
            issued
                .scans
                .protect(&mut inner, s, &mut batch, &plan, preview_id)?;
            if batch
                .inspect(&state, &paths, issued.scans.permit())?
                .iter()
                .any(|item| item.conflict.is_some())
            {
                return Err(changed());
            }
        }
        batch.requests.insert(guard.operation_id, digest);
        batch.status = Status::Pending;
        self.save_transfer(&mut state, &batch)?;
        inner.clear_folder_pages();
        for w in inner.windows.values_mut() {
            w.clear_versions();
            w.transfer_preview = None;
        }
        self.complete_transfer(&mut state, &paths, &mut batch, &mut inner, s, &issued.scans)
            .map_err(|_| fault("TRANSFER_PENDING"))?;
        Ok(self.hydrate_state(state, &paths))
    }
    // 只从上次受控操作留下的完整凭据推进。外部改过时间或换过身份时不接续。
    // 中断后恢复依赖已经完成的每一步，不等整批结束才记录父目录的变化。
    fn record_parents(
        &self,
        state: &mut HubState,
        batch: &Batch,
        changes: [(TransferStamp, TransferStamp); 2],
    ) -> Result<()> {
        let mut updated = false;
        for prior in state
            .transfers
            .values_mut()
            .filter(|b| b.status == Status::Completed)
        {
            let Some(stamp) = prior
                .creation
                .as_mut()
                .filter(|c| c.input.kind == create::Kind::Folder)
                .and_then(|c| c.ready.as_mut())
            else {
                continue;
            };
            if let Some((_, next)) = changes.iter().find(|(before, after)| {
                before.matches_recorded(stamp) && before.same_permissions(after)
            }) {
                *stamp = next.clone();
                updated = true;
            }
        }
        if updated {
            self.save_transfer(state, batch)?
        }
        Ok(())
    }
    fn save_transfer(&self, state: &mut HubState, batch: &Batch) -> Result<()> {
        state.transfers.insert(batch.id.clone(), batch.clone());
        self.persist_hub_state(state)?;
        #[cfg(unix)]
        fs::File::open(
            self.hub_state_path(&state.space_id)
                .parent()
                .ok_or_else(invalid)?,
        )
        .and_then(|d| d.sync_all())
        .map_err(|_| WorkspaceError::StorageError)?;
        Ok(())
    }
    fn complete_transfer(
        &self,
        state: &mut HubState,
        paths: &BTreeMap<String, PathBuf>,
        batch: &mut Batch,
        inner: &mut Inner,
        s: &str,
        scans: &plan::Scans,
    ) -> Result<()> {
        if batch.creation.is_some() {
            self.complete_creation(state, paths, batch)?;
        } else if batch.rename_batch.is_some() {
            self.complete_renames(state, paths, batch)?;
            scans.rename_records(inner, s, batch, true)?;
            #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
            if tests::STOP_AFTER_REGISTRATION.take() {
                return Err(changed());
            }
            if !batch
                .inspect_renames(state, paths, Arc::new(|| true))?
                .iter()
                .all(|i| i.completed && i.conflict.is_none())
            {
                return Err(changed());
            }
        } else if batch.single.is_some() {
            self.complete_single(state, paths, batch)?;
        }
        for n in 0..batch.steps.len() {
            if batch.steps[n].copy.is_none() {
                batch.allocate(state, paths, n)?;
                self.save_transfer(state, batch)?;
                // 槽名先于排他创建，创建凭据先于任何内容写入。恢复只复用同一件。
                if batch.reserve(state, paths, n)? {
                    #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
                    if tests::STOP_AFTER_RESERVE.take() {
                        return Err(changed());
                    }
                    self.save_transfer(state, batch)?;
                }
                batch.prepare(state, paths, n)?;
                #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
                if tests::BEFORE_RECEIPT.take() {
                    return Err(changed());
                }
                self.save_transfer(state, batch)?;
            }
            #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
            tests::checkpoint();
            batch.execute(self, state, paths, n)?;
            #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
            tests::after_item()?;
        }
        batch.verify_finished(state, paths)?;
        if batch.continuation().is_some() {
            scans.register_continuation(inner, s, batch, state, paths)?;
            #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
            if tests::STOP_AFTER_REGISTRATION.take() {
                return Err(changed());
            }
            batch.verify_finished(state, paths)?;
        }
        batch.set_collection(state)?;
        batch.status = if batch.reverse {
            Status::Undone
        } else {
            Status::Completed
        };
        // 仅最终状态和回执原子落盘时推进，中断、预演及相同请求重放都不改变顺序。
        batch.record_activity(state)?;
        batch.last_success_revision = state.revision + 1;
        for (id, request_sha256) in std::mem::take(&mut batch.requests) {
            state.operations.insert(
                id,
                HubWriteReceipt {
                    request_sha256,
                    revision: batch.last_success_revision,
                },
            );
        }
        self.save_transfer(state, batch)
    }
}

impl Batch {
    // 仅在最后一次核验通过后登记，恢复中断批次时所有请求共享这一条完成事件。
    fn record_activity(&self, state: &mut HubState) -> Result<()> {
        if let Some(draft) = self.continuation() {
            return draft.record_activity(state, self);
        }
        let action = if self.reverse {
            "file.undo"
        } else if self.last_success_revision != 0 {
            "file.redo"
        } else if self.rename_batch.is_some() {
            "file.batchRename"
        } else {
            match self.action {
                FileOpKind::Create => "file.create",
                FileOpKind::Copy => "file.copy",
                FileOpKind::Move => "file.move",
                FileOpKind::Rename => "file.rename",
                FileOpKind::Trash => "file.trash",
                FileOpKind::BatchRename => "file.batchRename",
                FileOpKind::Restore => "file.restore",
            }
        };
        let projects: BTreeSet<_> = self.places().map(|p| &p.project_id).collect();
        for pid in projects {
            let p = unique_target(state.projects.iter().filter(|p| &p.id == pid))?;
            let title = if let Some(c) = &self.creation {
                c.input.name.clone()
            } else if let Some(x) = &self.single {
                x.name.clone()
            } else if self.rename_batch.is_some() {
                format!("批量改名（{} 件）", self.singles().count())
            } else if self.steps.len() == 1 {
                self.steps[0].source.name()?.into()
            } else {
                format!(
                    "{} 件资料",
                    self.steps
                        .iter()
                        .filter(|step| pid == &self.destination.project_id
                            || &step.source.project_id == pid)
                        .count()
                )
            };
            let mut snapshot = activity::Snapshot::new(
                p,
                state.revision + 1,
                activity::Kind::File,
                action,
                "transfer",
                &self.id,
                &title,
            );
            if let Some(x) = &self.single {
                snapshot.event.reason = x.rename_to.clone().unwrap_or_default();
            }
            snapshot.roots = self
                .places()
                .filter(|x| &x.project_id == pid)
                .map(|x| x.folder_id.clone())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            state.timeline.push(snapshot);
        }
        Ok(())
    }
}

impl Batch {
    pub(in super::super) fn visible_in_activity(
        &self,
        access: &mut activity_access::Access<'_>,
        pid: &str,
        title: &str,
        original_roots: &[String],
    ) -> bool {
        if !original_roots.iter().all(|id| self.roots.contains_key(id))
            || !self.places().all(|place| {
                self.roots
                    .get(&place.folder_id)
                    .is_some_and(|key| access.batch_root(&place.project_id, &place.folder_id, key))
            })
        {
            return false;
        }
        let d = &self.destination;
        if d.project_id == pid {
            let dest = |name: &str| Route::from_place(d, Some(name)).rel_path;
            if let Some(c) = &self.creation {
                return access.route(
                    &d.folder_id,
                    &dest(&c.input.name),
                    c.input.kind == create::Kind::Folder,
                );
            }
            if self.single.is_some() && !access.route(&d.folder_id, &dest(title), false) {
                return false;
            }
            for f in self.singles() {
                if access.hidden(&f.stable_id)
                    || !access.route(&d.folder_id, &f.original, false)
                    || f.rename_to
                        .as_ref()
                        .is_some_and(|n| !access.route(&d.folder_id, &dest(n), false))
                {
                    return false;
                }
            }
            if self.steps.iter().any(|step| {
                step.output_name()
                    .map_or(true, |name| !access.route(&d.folder_id, &dest(name), false))
            }) {
                return false;
            }
        }
        self.steps
            .iter()
            .filter(|step| step.source.project_id == pid)
            .all(|step| access.route(&step.source.folder_id, &step.source.rel_path, false))
    }
}
