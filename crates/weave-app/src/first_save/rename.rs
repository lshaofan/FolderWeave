//! 单项改名只处理当前已建档目录里的普通文件，客户端不能提交源路径。
use super::*;
use crate::{browser::catalog::records::Record, project::ProjectError::*};
use serde::Deserialize;
mod disk;
mod journal;

pub fn valid_file_name(name: &str) -> bool {
    disk::valid(name)
}
pub fn case_only(from: &str, to: &str) -> bool {
    disk::case_only(from, to)
}
/// C06 方案 B：在支持的平台上于「完整管理」模式允许执行单项改名与撤销；
/// macOS APFS 宿主在执行前强制捕获受保护的 C04 内容快照并要求用户显式确认并发替换边界。
pub const EXECUTION_SUPPORTED: bool = cfg!(all(target_os = "macos", target_arch = "aarch64"));
pub const REQUIRES_APFS_RISK_ACK: bool = cfg!(target_os = "macos");

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct History {
    pub version: u32,
    pub can_rename: bool,
    pub operations: Vec<Operation>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub version: u32,
    pub token: String,
    pub record_id: String,
    pub from: Vec<String>,
    pub to: Vec<String>,
    pub case_only: bool,
    pub undo_of: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Operation {
    pub version: u32,
    pub id: String,
    pub from: Vec<String>,
    pub to: Vec<String>,
    pub undo_of: Option<String>,
    pub state: String,
    pub can_undo: bool,
    pub intermediate: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_snapshot_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Scope {
    space: String,
    project: String,
    root: String,
}

struct Access {
    scope: Scope,
    owner: ProjectScope,
    root: AuthorizedRoot,
    revision: String,
    snapshots: Option<crate::snapshots::SnapshotCatalog>,
    writable: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    id: String,
    scope: Scope,
    revision: String,
    catalog: u64,
    rules: String,
    record: String,
    parents: Vec<String>,
    source: String,
    target: String,
    middle: Option<String>,
    // 中间项退回时，仍须核对原本计划的新名未被其他目录项占用。
    rollback_target: Option<String>,
    proof: disk::Proof,
    undo_of: Option<String>,
    #[serde(default)]
    pre_snapshot_id: Option<String>,
}

impl Plan {
    // 私有日志也按不可信输入校验。唯一能读取的隐藏名是本机中断计划的确切中间名。
    fn valid(&self) -> bool {
        let canonical =
            |s: &str| Uuid::try_parse(s).is_ok_and(|u| !u.is_nil() && u.to_string() == s);
        if !canonical(&self.id)
            || !canonical(&self.record)
            || self.parents.len() >= 128
            || self.parents.iter().any(|part| !disk::valid(part))
            || !disk::valid(&self.target)
            || self.source == self.target
            || self
                .undo_of
                .as_ref()
                .is_some_and(|v| !canonical(v) || v == &self.id)
        {
            return false;
        }
        if let Some(other) = &self.rollback_target {
            return self.middle.is_none()
                && disk::valid(other)
                && disk::case_only(&self.target, other)
                && self
                    .undo_of
                    .as_ref()
                    .is_some_and(|prior| self.source == format!(".folderweave-recovery-{prior}"));
        }
        disk::valid(&self.source)
            && self.middle
                == disk::case_only(&self.source, &self.target)
                    .then(|| format!(".folderweave-recovery-{}", self.id))
    }

    fn path(&self, name: &str) -> Vec<String> {
        let mut path = self.parents.clone();
        path.push(name.to_owned());
        path
    }

    // 磁盘空位仍可能是失联项的位置。改到这里会在下次扫描把原件降为待复核。
    // APFS 可按大小写或 Unicode 等价形式打开同一目录项，保守地对每段比较。
    fn check_positions(
        &self,
        rows: &[Record],
        source: &Record,
        recovering_middle: bool,
    ) -> Result<()> {
        let matches = |a: &str, b: &str| a == b || disk::case_only(a, b);
        for other in rows {
            // 中间项只允许按已持久化的原件证据退回，旧位置的占位记录仍保留。
            // 磁盘上只要还有任一实际占位，后续排他检查依然拒绝。
            if (recovering_middle && !other.available && !other.hidden)
                || other.entry.id == source.entry.id
                || other.entry.path.len() != self.parents.len() + 1
            {
                continue;
            }
            let (name, parents) = other.entry.path.split_last().ok_or(IdentityChanged)?;
            if [&self.target]
                .into_iter()
                .chain(&self.middle)
                .chain(&self.rollback_target)
                .any(|candidate| matches(name, candidate))
                && self.parents.iter().zip(parents).all(|(a, b)| matches(a, b))
            {
                return Err(IdentityChanged);
            }
        }
        Ok(())
    }

    fn preview(self, store: &mut WorkspaceStore) -> Result<Preview> {
        if EXECUTION_SUPPORTED {
            journal::offer(&store.db, &self)?;
        }
        Ok(Preview {
            version: 1,
            from: self.path(&self.source),
            to: self.path(&self.target),
            token: self.id,
            record_id: self.record,
            case_only: self.middle.is_some(),
            undo_of: self.undo_of,
        })
    }
}

impl Access {
    fn open(
        store: &mut WorkspaceStore,
        session: &str,
        browser: &Browser,
        cursor: &str,
    ) -> Result<Self> {
        browser.ensure_rename_rules(store, session)?;
        let owner = store.project_scope(session).map_err(|_| StorageChanged)?;
        let tabs = [(browser, cursor, "")];
        let snap = owner.snapshot(cursor, &tabs)?;
        if snap.temporary {
            return Err(ReadOnly);
        }
        let scope = Scope {
            space: owner.space.clone(),
            project: snap.view.project_id.ok_or(InvalidProject)?,
            root: snap.root.key.clone(),
        };
        let writable = owner.mode == AccessMode::Manage
            && snap.view.can_save
            && snap.view.details.status != crate::organization::Status::Archived
            && snap.root.storage == StorageHint::Project
            && allows_project_write(&owner.home)
            && disk::isolated(&snap.root.dir, &owner.home);
        Ok(Self {
            scope,
            owner,
            root: snap.root,
            revision: snap.view.owner_revision,
            snapshots: snap.snapshots,
            writable,
        })
    }

    fn check(&self) -> Result<()> {
        self.writable.then_some(()).ok_or(ReadOnly)
    }

    fn rows(&self, store: &mut WorkspaceStore) -> Result<(u64, Vec<Record>)> {
        let (version, payload) = store
            .catalog_base(&self.owner.session, &self.scope.root)
            .map_err(|_| StorageChanged)?;
        if version == 0 {
            return Err(StorageChanged);
        }
        Ok((
            version,
            serde_json::from_slice(&payload).map_err(|_| StorageChanged)?,
        ))
    }
}

// 只在从原空间、原根、原项目读取的日志里接受历史别名。当前客户端仍须选中本次目录 ID。
fn receipt_record<'a>(rows: &'a [Record], stored: &str) -> Result<&'a str> {
    let mut matches = rows
        .iter()
        .filter(|row| row.entry.id == stored || row.space_ids().any(|alias| alias == stored));
    let row = matches.next().ok_or(IdentityChanged)?;
    if matches.next().is_some() {
        return Err(IdentityChanged);
    }
    Ok(&row.entry.id)
}

fn selection<'a>(rows: &'a [Record], id: &str, missing: bool) -> Result<&'a Record> {
    let mut matched = rows.iter().filter(|r| r.entry.id == id);
    let row = matched.next().ok_or(IdentityChanged)?;
    let available = (row.available && row.entry.state == "present")
        || (missing && !row.available && matches!(row.entry.state.as_str(), "missing" | "review"));
    if matched.next().is_some()
        || row.hidden
        || !available
        || row.entry.kind != "file"
        || row.links != 1
        || !row.identity.reliable()
        || rows.iter().any(|r| {
            r.entry.id != id
                && (r.identity == row.identity || (r.available && r.entry.path == row.entry.path))
        })
    {
        return Err(IdentityChanged);
    }
    Ok(row)
}

impl WorkspaceStore {
    pub fn rename_preview(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
        record_id: &str,
        new_name: &str,
    ) -> Result<Preview> {
        self.rename_plan(session, browser, cursor, record_id, new_name)?
            .preview(self)
    }

    pub fn rename_owner_revision(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
    ) -> Result<String> {
        Ok(Access::open(self, session, browser, cursor)?.revision)
    }

    fn rename_plan(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
        record_id: &str,
        new_name: &str,
    ) -> Result<Plan> {
        let access = Access::open(self, session, browser, cursor)?;
        access.check()?;
        let (rules, visible) = browser
            .review_rules(self, session)
            .map_err(|_| StorageChanged)?;
        let (catalog, rows) = access.rows(self)?;
        let row = selection(&rows, record_id, false)?;
        let (source, parents) = row.entry.path.split_last().ok_or(IdentityChanged)?;
        if !disk::valid(source) || !disk::valid(new_name) || new_name == source {
            return Err(InvalidName);
        }
        let mut target = parents.to_vec();
        target.push(new_name.to_owned());
        if !visible.visible(&row.entry.path, Some(false)) || !visible.visible(&target, Some(false))
        {
            return Err(ReadOnly);
        }
        let parent = disk::Parent::open(&access.root, parents, Some(&rows))?;
        let (proof, _) = parent.inspect(source, row)?;
        let case_only = disk::case_only(source, new_name);
        parent.free(new_name, case_only.then_some(&proof))?;
        let id = Uuid::new_v4().to_string();
        let middle = case_only.then(|| format!(".folderweave-recovery-{id}"));
        if let Some(name) = &middle {
            parent.free(name, None)?;
        }
        let plan = Plan {
            id,
            scope: access.scope,
            revision: access.revision,
            catalog,
            rules,
            record: record_id.to_owned(),
            parents: parents.to_vec(),
            source: source.clone(),
            target: new_name.to_owned(),
            middle,
            rollback_target: None,
            proof,
            undo_of: None,
            pre_snapshot_id: None,
        };
        plan.check_positions(&rows, row, false)?;
        Ok(plan)
    }

    pub fn rename_undo_preview(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
        operation_id: &str,
    ) -> Result<Preview> {
        if !EXECUTION_SUPPORTED {
            return Err(ReadOnly);
        }
        let access = Access::open(self, session, browser, cursor)?;
        access.check()?;
        let saved = journal::get(&self.db, &access.scope, operation_id)?.ok_or(NoRecovery)?;
        let original = saved.plan;
        if saved.undone {
            return Err(NoRecovery);
        }
        let (catalog, rows) = access.rows(self)?;
        let current_id = receipt_record(&rows, &original.record)?;
        if saved.state == "intermediate" {
            let (rules, visible) = browser
                .review_rules(self, session)
                .map_err(|_| StorageChanged)?;
            if !original.visible(|path| visible.visible(path, Some(false))) {
                return Err(ReadOnly);
            }
            let row = selection(&rows, current_id, true)?;
            if row.entry.path != original.path(&original.source) {
                return Err(IdentityChanged);
            }
            let source = original.middle.clone().ok_or(NoRecovery)?;
            original.verify_file(&access, &rows, &source)?;
            let plan = Plan {
                id: Uuid::new_v4().to_string(),
                scope: access.scope,
                revision: access.revision,
                catalog,
                rules,
                record: current_id.to_owned(),
                parents: original.parents,
                source,
                target: original.source,
                middle: None,
                rollback_target: Some(original.target),
                proof: original.proof,
                undo_of: Some(original.id),
                pre_snapshot_id: None,
            };
            return plan.preview(self);
        }
        if original.undo_of.is_some() || saved.state != "completed" {
            return Err(NoRecovery);
        }
        let mut plan = self.rename_plan(session, browser, cursor, current_id, &original.source)?;
        if plan.scope != original.scope
            || plan.parents != original.parents
            || plan.source != original.target
            || plan.proof != original.proof
        {
            return Err(IdentityChanged);
        }
        plan.undo_of = Some(original.id);
        plan.preview(self)
    }
    #[cfg(test)]
    pub fn rename_execute(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
        token: &str,
    ) -> Result<Operation> {
        self.rename_execute_after_snapshot(session, browser, cursor, token, None, None, None)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn rename_execute_after_snapshot(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
        token: &str,
        pre_snapshot_id: Option<String>,
        pre_snapshot_revision: Option<&str>,
        post_snapshot_revision: Option<&str>,
    ) -> Result<Operation> {
        if !EXECUTION_SUPPORTED {
            return Err(ReadOnly);
        }
        let access = Access::open(self, session, browser, cursor)?;
        access.check()?;
        if Uuid::try_parse(token).is_err() {
            return Err(StorageChanged);
        }
        if let Some(saved) = journal::get(&self.db, &access.scope, token)? {
            let (_, rules) = browser
                .review_rules(self, session)
                .map_err(|_| StorageChanged)?;
            if !saved.plan.visible(|path| rules.visible(path, Some(false))) {
                return Err(ReadOnly);
            }
            return Ok(saved.plan.operation(&saved.state, !saved.undone));
        }
        let mut plan = journal::take(&self.db, token)?;
        if access.scope != plan.scope {
            return Err(StorageChanged);
        }
        #[cfg(not(test))]
        if plan.undo_of.is_none() && pre_snapshot_id.is_none() {
            return Err(ReadOnly);
        }
        if let Some(snapshot_id) = pre_snapshot_id {
            if pre_snapshot_revision != Some(plan.revision.as_str())
                || post_snapshot_revision != Some(access.revision.as_str())
            {
                return Err(StorageChanged);
            }
            let catalog = access.snapshots.as_ref().ok_or(StorageChanged)?;
            let matched_record = catalog.records.iter().any(|rec| {
                rec.id == snapshot_id
                    && rec.protected
                    && rec.record_id == plan.record
                    && plan.proof.matches_snapshot(&rec.sha256, rec.size)
            });
            let matched_receipt = catalog
                .operations
                .iter()
                .any(|op| op.id == plan.id && op.snapshot_id == snapshot_id);
            if !matched_record || !matched_receipt {
                return Err(StorageChanged);
            }
            let (current_catalog, _) = access.rows(self)?;
            plan.revision = access.revision.clone();
            plan.catalog = current_catalog;
            plan.pre_snapshot_id = Some(snapshot_id);
        } else if access.revision != plan.revision {
            return Err(StorageChanged);
        }
        let lease = disk::Lease::acquire(&access)?;
        let action = Action {
            session,
            browser,
            cursor,
            lease,
            plan: &plan,
        };
        let (_, original) = action.verify(self, &plan.source)?;
        original.file.try_lock().map_err(|_| StorageChanged)?;
        journal::begin(&mut self.db, &plan)?;
        #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
        fault::fire("before-first", &access)?;
        let (_, source) = action.verify(self, &plan.source)?;
        #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
        fault::fire("before-move", &access)?;
        if let Some(middle) = &plan.middle {
            action.move_checked(self, &source, &plan.source, middle)?;
            #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
            fault::fire("after-first", &access)?;
            action.verify(self, middle)?;
            journal::mark_middle(&self.db, &plan)?;
            let (_, staged) = action.verify(self, middle)?;
            action.move_checked(self, &staged, middle, &plan.target)?;
        } else {
            action.move_checked(self, &source, &plan.source, &plan.target)?;
        }
        #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
        fault::fire("after-final", &access)?;
        action.verify(self, &plan.target)?;
        journal::finish(&mut self.db, &plan, "completed")?;
        Ok(plan.operation("completed", true))
    }

    #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
    fn rename_history(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
    ) -> Result<History> {
        self.rename_history_checked(session, browser, cursor, true)
    }

    pub fn rename_history_checked(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
        writable: bool,
    ) -> Result<History> {
        let mut access = Access::open(self, session, browser, cursor)?;
        access.writable &= writable;
        let (_, rules) = browser
            .review_rules(self, session)
            .map_err(|_| StorageChanged)?;
        let mut operations = Vec::new();
        // 逆操作排在原操作之前。刚补记的结果也必须在本轮撤销原操作的可用性。
        let mut undone = std::collections::HashSet::new();
        for mut saved in journal::list(&self.db, &access.scope)? {
            if saved.plan.visible(|path| rules.visible(path, Some(false))) {
                saved.undone |= undone.contains(&saved.plan.id);
                if EXECUTION_SUPPORTED
                    && access.writable
                    && !saved.undone
                    && matches!(saved.state.as_str(), "pending" | "intermediate")
                {
                    saved.state = saved.reconcile(self, &access)?.to_owned();
                }
                if saved.state == "completed" {
                    if let Some(id) = &saved.plan.undo_of {
                        undone.insert(id.clone());
                    }
                }
                operations.push(saved.plan.operation(
                    &saved.state,
                    EXECUTION_SUPPORTED && access.writable && !saved.undone,
                ));
            }
        }
        let history = History {
            version: 1,
            can_rename: access.writable,
            operations,
        };
        if !crate::browser::catalog::review_fits(&history) {
            return Err(CatalogLimit);
        }
        Ok(history)
    }
}

impl Plan {
    fn visible(&self, visible: impl Fn(&[String]) -> bool) -> bool {
        visible(&self.path(self.rollback_target.as_ref().unwrap_or(&self.source)))
            && visible(&self.path(&self.target))
    }

    fn operation(&self, state: &str, enabled: bool) -> Operation {
        Operation {
            version: 1,
            id: self.id.clone(),
            from: self.path(&self.source),
            to: self.path(&self.target),
            undo_of: self.undo_of.clone(),
            state: if state == "stopped" { "pending" } else { state }.to_owned(),
            can_undo: enabled
                && ((self.undo_of.is_none() && state == "completed") || state == "intermediate"),
            intermediate: self.middle.clone(),
            pre_snapshot_id: self.pre_snapshot_id.clone(),
        }
    }
}

impl Plan {
    fn verify_file(
        &self,
        access: &Access,
        rows: &[Record],
        at: &str,
    ) -> Result<(disk::Parent, disk::Inspected)> {
        let row = selection(
            rows,
            receipt_record(rows, &self.record)?,
            self.rollback_target.is_some() || self.middle.as_deref() == Some(at),
        )?;
        self.check_positions(
            rows,
            row,
            self.rollback_target.is_some() || self.middle.as_deref() == Some(at),
        )?;
        let expected = if self.rollback_target.is_some() {
            &self.target
        } else {
            &self.source
        };
        if row.entry.path != self.path(expected) && row.entry.path != self.path(at) {
            return Err(IdentityChanged);
        }
        let parent = disk::Parent::open(&access.root, &self.parents, Some(rows))?;
        let (proof, file) = parent.inspect(at, row)?;
        if proof != self.proof {
            return Err(IdentityChanged);
        }
        for name in [&self.source, &self.target]
            .into_iter()
            .chain(&self.middle)
            .chain(&self.rollback_target)
        {
            if name != at {
                parent.free(name, disk::case_only(name, at).then_some(&proof))?;
            }
        }
        Ok((parent, file))
    }
}

impl journal::Saved {
    fn reconcile(&self, store: &mut WorkspaceStore, access: &Access) -> Result<&'static str> {
        let lease = disk::Lease::acquire(access)?;
        let (_, rows) = access.rows(store)?;
        let plan = &self.plan;
        let state = if plan
            .middle
            .as_ref()
            .is_some_and(|name| plan.verify_file(access, &rows, name).is_ok())
        {
            "intermediate"
        } else if plan.verify_file(access, &rows, &plan.target).is_ok() {
            "completed"
        } else if plan.verify_file(access, &rows, &plan.source).is_ok() {
            "stopped"
        } else {
            "conflict"
        };
        lease.check(access)?;
        // 对中间项而言，权限暂失和位置争用都可能解除。只报告这次复核的冲突，
        // 保留原有步骤供下次显式复核，绝不因同名占位消耗原件的退回机会。
        let recoverable = plan.middle.is_some() || plan.rollback_target.is_some();
        if self.state != state && !(state == "conflict" && recoverable) {
            journal::finish(&mut store.db, plan, state)?;
        }
        Ok(state)
    }
}

struct Action<'a> {
    session: &'a str,
    browser: &'a Browser,
    cursor: &'a str,
    lease: disk::Lease,
    plan: &'a Plan,
}

impl Action<'_> {
    fn move_checked(
        &self,
        store: &mut WorkspaceStore,
        opened: &disk::Inspected,
        from: &str,
        to: &str,
    ) -> Result<()> {
        let access = self.live(store)?;
        self.lease.check(&access)?;
        let parent = disk::Parent::at_commit(&access.root, self.plan, from, opened)?;
        #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
        fault::fire("after-commit-check", &access)?;
        disk::move_one(&access.root, &parent.dir, self.plan, opened, from, to)
    }

    fn live(&self, store: &mut WorkspaceStore) -> Result<Access> {
        let plan = self.plan;
        let access = Access::open(store, self.session, self.browser, self.cursor)?;
        access.check()?;
        let (rules, visible) = self
            .browser
            .review_rules(store, self.session)
            .map_err(|_| StorageChanged)?;
        if access.scope != plan.scope
            || access.revision != plan.revision
            || rules != plan.rules
            || !plan.visible(|path| visible.visible(path, Some(false)))
        {
            return Err(StorageChanged);
        }
        Ok(access)
    }

    fn verify(
        &self,
        store: &mut WorkspaceStore,
        at: &str,
    ) -> Result<(disk::Parent, disk::Inspected)> {
        let plan = self.plan;
        let access = self.live(store)?;
        let (catalog, rows) = access.rows(store)?;
        if catalog != plan.catalog {
            return Err(StorageChanged);
        }
        let (parent, file) = plan.verify_file(&access, &rows, at)?;
        self.lease.check(&access)?;
        Ok((parent, file))
    }
}

#[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
mod tests;

#[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
mod fault {
    use super::*;
    type Action = Box<dyn FnOnce(&Access) -> Result<()>>;
    thread_local! { static NEXT: std::cell::RefCell<Option<(&'static str, Action)>> = const { std::cell::RefCell::new(None) }; }
    pub fn arm(label: &'static str, action: impl FnOnce(&Access) -> Result<()> + 'static) {
        NEXT.with(|slot| slot.replace(Some((label, Box::new(action)))));
    }
    pub fn fire(label: &str, access: &Access) -> Result<()> {
        NEXT.with(|slot| {
            if slot
                .borrow()
                .as_ref()
                .is_some_and(|(name, _)| *name == label)
            {
                let (_, action) = slot.take().unwrap();
                action(access)?;
            }
            Ok(())
        })
    }
}
