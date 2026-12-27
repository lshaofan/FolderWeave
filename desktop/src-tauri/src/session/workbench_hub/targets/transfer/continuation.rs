//! 续写仍是一次排他复制。只有副本和基准均已核实，才在同一工作台提交中增加成员和回执。
use super::*;
use weave_app::first_save::{rename, versions::Action as VersionAction};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Input {
    group_id: String,
    base_id: String,
    reason: String,
    #[serde(default)]
    feedback_source: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Draft {
    input: Input,
    name: String,
    registered: Option<Registration>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Registration {
    record_id: String,
    at_ms: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Record {
    base_id: String,
    record_id: String,
    reason: String,
    feedback_source: String,
    at_ms: u64,
}

impl Record {
    fn belongs_to(&self, group: &weave_app::first_save::versions::Group) -> bool {
        group.members.contains(&self.base_id) && group.members.contains(&self.record_id)
    }
    pub(in crate::session::workbench_hub::targets) fn visible_in(
        &self,
        group: &weave_app::first_save::versions::Group,
        visible: &std::collections::HashSet<&String>,
    ) -> bool {
        self.belongs_to(group)
            && visible.contains(&self.base_id)
            && visible.contains(&self.record_id)
    }
}
fn conflict() -> Error {
    fault("VERSION_CONFLICT")
}

impl Draft {
    pub(super) fn new(input: Input, name: String) -> Self {
        Self {
            input,
            name,
            registered: None,
        }
    }
}
impl Step {
    pub(super) fn output_name(&self) -> Result<&str> {
        let original = self.source.name()?;
        let Some(draft) = &self.continuation else {
            return Ok(original);
        };
        let extension = |s: &str| Path::new(s).extension().map(|v| v.to_ascii_lowercase());
        if !rename::valid_file_name(&draft.name) || extension(original) != extension(&draft.name) {
            return Err(invalid());
        }
        originals::check_name(&draft.name)?;
        Ok(&draft.name)
    }
}
impl Batch {
    pub(in crate::session::workbench_hub::targets) fn process_edge(
        &self,
        project: &str,
        group: &str,
    ) -> Option<ProcessEdge<'_>> {
        if self.status != Status::Completed || self.destination.project_id != project {
            return None;
        }
        let draft = self.continuation().filter(|d| d.input.group_id == group)?;
        let registered = draft.registered.as_ref()?;
        let step = self.steps.first()?;
        Some(ProcessEdge {
            base: &draft.input.base_id,
            end: &registered.record_id,
            reason: &draft.input.reason,
            source: &draft.input.feedback_source,
            at: registered.at_ms,
            original: &step.original,
            copy: &step.copy.as_ref()?.stamp,
        })
    }

    // 只给两端仍授权、父级仍是原目录的待续做批次展示改名提示，未确认的重授不写回。
    pub(super) fn visible_continuation(
        &self,
        host: &Desktop,
        state: &HubState,
        inner: &mut Inner,
        s: &str,
        roots: &mut single::HistoryRoots,
    ) -> Option<Route> {
        if self.status != Status::Pending {
            return None;
        }
        let draft = self.continuation()?;
        let mut current = self.clone();
        current.authorize_history(state, Action::Resume).ok()?;
        let step = &current.steps[0];
        let out = Route::from_place(&current.destination, Some(&draft.name));
        let source = Route::from_place(&step.source, None);
        for (item, parent) in [(&source, &step.source_parent), (&out, &current.dest_parent)] {
            let read = current.history_route(host, state, inner, s, roots, item)?;
            if TransferDir::open(
                &read.root,
                &read.observed_key,
                item.rel_path.split_last()?.1,
            )
            .ok()?
            .key()
                != parent
            {
                return None;
            }
        }
        Some(out)
    }
    // 文件历史不会随工作台备份回退。原组显式移出的成员不强制恢复。
    pub(super) fn check_continuation_restore(
        &self,
        current: &HubState,
        next: &HubState,
    ) -> Result<()> {
        let Some(draft) = self.continuation() else {
            return Ok(());
        };
        let project = &self.destination.project_id;
        let group = |state: &HubState| {
            state
                .version_index
                .get(project)
                .and_then(|i| i.groups.iter().find(|g| g.id == draft.input.group_id))
                .cloned()
        };
        let (before, after) = (group(current), group(next));
        let loses_member = |id: &String| {
            before.as_ref().is_some_and(|g| g.members.contains(id))
                && !after.as_ref().is_some_and(|g| g.members.contains(id))
        };
        if (self.status == Status::Pending && before != after)
            || draft
                .registered
                .as_ref()
                .is_some_and(|r| loses_member(&r.record_id) || loses_member(&draft.input.base_id))
        {
            return Err(fault("TRANSFER_RESTORE_CONFLICT"));
        }
        Ok(())
    }
    // 仅续写的正向待恢复副本可以改名。未写入创建凭据的恢复位永不认领，
    // 仅从预演副本摘除引用，重新确认时再排他分配。普通复制的旧日志仍执行原保护。
    pub(super) fn prepare_continuation_resume(&mut self, name: Option<String>) -> Result<()> {
        if self.status != Status::Pending
            || self.reverse
            || self.action != FileOpKind::Copy
            || self.steps.len() != 1
        {
            return Err(invalid());
        }
        let step = &mut self.steps[0];
        let draft = step.continuation.as_mut().ok_or_else(invalid)?;
        if let Some(name) = name {
            draft.name = name;
        }
        if step.copy.is_none()
            && step.staging.as_ref().is_some_and(|s| s.created.is_none())
            && step.dest_vault.is_some()
            && step.source_vault.is_none()
        {
            step.staging = None;
            step.dest_vault = None;
        }
        Ok(())
    }
    pub(super) fn check_resume_budget(&self, state: &HubState) -> Result<()> {
        if let Some(d) = self.continuation() {
            d.input.check_budget(state, &self.destination.project_id)?;
        }
        Ok(())
    }
    pub(super) fn continuation(&self) -> Option<&Draft> {
        self.steps.first()?.continuation.as_ref()
    }
}
impl Input {
    pub(super) fn check_budget(&self, state: &HubState, project: &str) -> Result<()> {
        if self.reason.trim().is_empty()
            || self.reason.chars().count() > 512
            || self.feedback_source.chars().count() > 256
            || self
                .reason
                .chars()
                .chain(self.feedback_source.chars())
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        {
            return Err(invalid());
        }
        let mut group = state
            .version_index
            .get(project)
            .and_then(|idx| idx.groups.iter().find(|g| g.id == self.group_id))
            .ok_or_else(conflict)?
            .clone();
        if !group.members.contains(&self.base_id) || group.members.len() >= 256 {
            return Err(conflict());
        }
        let mut records = state.continuation_history(project, &group);
        // 只在序列化预算中按真实稳定编号长度占位，不预分配原件身份。
        let record_id = "x".repeat(64);
        group.members.push(record_id.clone());
        records.push(Record {
            base_id: self.base_id.clone(),
            record_id,
            reason: self.reason.clone(),
            feedback_source: self.feedback_source.clone(),
            at_ms: u64::MAX,
        });
        versions::check_group_budget(group, records)
    }
}
impl HubState {
    pub(in crate::session::workbench_hub::targets) fn continuation_history(
        &self,
        project: &str,
        group: &weave_app::first_save::versions::Group,
    ) -> Vec<Record> {
        let mut records = self
            .continuations(project, Some(&group.id))
            .remove(&group.id)
            .unwrap_or_default();
        records.retain(|r| r.belongs_to(group));
        records
    }
    fn pending_continuations<'a>(
        &'a self,
        project: &'a str,
    ) -> impl Iterator<Item = (&'a Batch, &'a Draft)> {
        self.transfers
            .values()
            .filter(move |b| b.status == Status::Pending && b.destination.project_id == project)
            .filter_map(|b| Some((b, b.continuation()?)))
    }
    pub(in crate::session::workbench_hub::targets) fn check_continuation_edit(
        &self,
        project: &str,
        action: &VersionAction,
        proofs: &[BatchProof],
    ) -> Result<()> {
        for (b, d) in self.pending_continuations(project) {
            let changing = match action {
                VersionAction::Create { .. } => false,
                VersionAction::Add { group_id, .. }
                | VersionAction::Remove { group_id, .. }
                | VersionAction::SetFinal { group_id, .. } => group_id == &d.input.group_id,
            };
            let path = Route::from_place(&b.destination, Some(&d.name)).rel_path;
            let root = b.roots.get(&b.destination.folder_id).ok_or_else(changed)?;
            if let Some(copy) = &b.steps[0].copy {
                for proof in proofs {
                    if proof.includes_transfer_file(&copy.stamp)? {
                        return Err(fault("TRANSFER_PENDING"));
                    }
                }
            }
            if changing || proofs.iter().any(|proof| proof.includes_file(root, &path)) {
                return Err(fault("TRANSFER_PENDING"));
            }
        }
        Ok(())
    }
    pub(in crate::session::workbench_hub::targets) fn continuations(
        &self,
        project: &str,
        group: Option<&str>,
    ) -> BTreeMap<String, Vec<Record>> {
        let mut groups = BTreeMap::<String, Vec<Record>>::new();
        for batch in self
            .transfers
            .values()
            .filter(|b| b.status == Status::Completed && b.destination.project_id == project)
        {
            let Some(draft) = batch.continuation() else {
                continue;
            };
            if group.is_some_and(|id| id != draft.input.group_id) {
                continue;
            }
            if let Some(r) = &draft.registered {
                groups
                    .entry(draft.input.group_id.clone())
                    .or_default()
                    .push(Record {
                        base_id: draft.input.base_id.clone(),
                        record_id: r.record_id.clone(),
                        reason: draft.input.reason.clone(),
                        feedback_source: draft.input.feedback_source.clone(),
                        at_ms: r.at_ms,
                    });
            }
        }
        for rows in groups.values_mut() {
            rows.sort_by_key(|r| r.at_ms);
        }
        groups
    }
}

impl plan::Scans {
    pub(super) fn check_continuation(
        &self,
        inner: &mut Inner,
        s: &str,
        batch: &Batch,
        state: &HubState,
        paths: &BTreeMap<String, PathBuf>,
    ) -> Result<()> {
        let Some(draft) = batch.continuation() else {
            return Ok(());
        };
        let step = &batch.steps[0];
        let project = &batch.destination.project_id;
        let input = &draft.input;
        if batch.reverse
            || batch.action != FileOpKind::Copy
            || batch.steps.len() != 1
            || draft.registered.is_some()
            || step.source.inbox_id.is_some()
            || step.source.project_id != *project
        {
            return Err(invalid());
        }
        if state
            .pending_continuations(project)
            .any(|(b, d)| b.id != batch.id && d.input.group_id == input.group_id)
        {
            return Err(fault("TRANSFER_PENDING"));
        }
        let index = state.version_index.get(project).ok_or_else(conflict)?;
        let group = index
            .groups
            .iter()
            .find(|g| g.id == input.group_id)
            .ok_or_else(conflict)?;
        input.check_budget(state, project)?;
        let target = index.targets.get(&input.base_id).ok_or_else(conflict)?;
        let src = self.0.get(&step.source.folder_id).ok_or_else(stale)?;
        let mut file = src.q.clone();
        file.kind = TargetKind::File;
        file.selector = Selector::Entry {
            rel_path: step.source.rel_path.clone(),
        };
        let row = file.select(&src.scan.view.records, |_| String::new())?;
        if target.folder_id != step.source.folder_id {
            // 续做只接受原批次经同一物理根重新授权的路由，不替已失联的旧成员改绑。
            if !state.transfers.get(&batch.id).is_some_and(|b| {
                b.status == Status::Pending
                    && b.continuation()
                        .is_some_and(|prev| prev.input == draft.input)
            }) {
                return Err(changed());
            }
            file.folder_id.clone_from(&target.folder_id);
        }
        let id = src.scan.stable_id(
            &file.scope(&src.scan.root.1)?,
            &row.id,
            &Selector::Record {
                stable_id: input.base_id.clone(),
            },
        );
        if id != input.base_id {
            return Err(changed());
        }
        let dest = self.0.get(&batch.destination.folder_id).ok_or_else(stale)?;
        let path = Route::from_place(&batch.destination, Some(step.output_name()?)).rel_path;
        if !dest
            .scan
            .browser
            .file_operation_visible(inner.store()?, s, &path)?
        {
            return Err(BrowseError::AccessDenied.into());
        }
        let unpublished = if step.copy.is_none() {
            true
        } else {
            let dir = batch.destination.open(state, paths, true, self.permit())?;
            step.staged_copy_in(&dir)?
        };
        if unpublished {
            if dest
                .scan
                .view
                .records
                .iter()
                .any(|r| r.path == path && r.state != "present")
            {
                return Err(fault("VERSION_NAME_CONFLICT"));
            }
            dest.scan.browser.check_transfer_copy_capacity(
                &dest.scan.catalog,
                inner.store()?,
                s,
                &path,
            )?;
        } else if state
            .transfers
            .get(&batch.id)
            .and_then(Batch::continuation)
            .is_some_and(|old| old.name != draft.name)
        {
            return Err(changed());
        }
        let mut occupied: BTreeSet<_> = group.members.iter().cloned().collect();
        occupied.insert(record_identity(&file.scope(&src.scan.root.1)?, &row.id));
        // 同一原件重授后独立工程使用当前授权作用域；历史成员仍持原编号。
        file.folder_id.clone_from(&step.source.folder_id);
        occupied.insert(record_identity(&file.scope(&src.scan.root.1)?, &row.id));
        // 暂存完成不等于已发布。此时目标位置的同名件独立于续写，交由普通占位检查。
        if !unpublished {
            let mut to = dest.q.clone();
            to.kind = TargetKind::File;
            let scope = to.scope(&dest.scan.root.1)?;
            for r in dest
                .scan
                .view
                .records
                .iter()
                .filter(|r| r.path == path && r.state == "present")
            {
                occupied.insert(record_identity(&scope, &r.id));
            }
        }
        for source in self.0.values() {
            let mut q = source.q.clone();
            q.kind = TargetKind::File;
            let scope = q.scope(&source.scan.root.1)?;
            let native = versions::native_groups(inner, s, &source.scan.browser, &scope)?;
            if native
                .iter()
                .flat_map(|g| &g.members)
                .any(|m| occupied.contains(m))
            {
                return Err(conflict());
            }
        }
        // 组中其他授权目录的 C03 修改不推进工作台修订。只核实根与已有元数据，不扫描其文件。
        let folders: BTreeSet<_> = group
            .members
            .iter()
            .filter_map(|id| index.targets.get(id))
            .map(|t| &t.folder_id)
            .collect();
        for folder in folders {
            if self.0.contains_key(folder) {
                continue;
            }
            let Some(binding) = state.root_bindings.get(folder) else {
                continue;
            };
            let path = state.checked_folder_path(paths, project, folder, true)?;
            let browser = Browser::scan_verified(&path, &binding.root_key)?;
            file.folder_id.clone_from(folder);
            let scope = file.scope(&binding.root_key)?;
            let native = versions::native_groups(inner, s, &browser, &scope)?;
            if native
                .iter()
                .flat_map(|g| &g.members)
                .any(|m| occupied.contains(m))
            {
                return Err(conflict());
            }
        }
        Ok(())
    }
    pub(super) fn register_continuation(
        &self,
        inner: &mut Inner,
        s: &str,
        batch: &mut Batch,
        state: &mut HubState,
        paths: &BTreeMap<String, PathBuf>,
    ) -> Result<()> {
        self.check_continuation(inner, s, batch, state, paths)?;
        let dest = self.0.get(&batch.destination.folder_id).ok_or_else(stale)?;
        let step = &mut batch.steps[0];
        let path = Route::from_place(&batch.destination, Some(step.output_name()?)).rel_path;
        let stamp = &step.copy.as_ref().ok_or_else(changed)?.stamp;
        let raw = dest
            .scan
            .browser
            .register_transfer_copy(inner.store()?, s, &path, stamp)?;
        let mut q = dest.q.clone();
        q.kind = TargetKind::File;
        let id = record_identity(&q.scope(&dest.scan.root.1)?, &raw);
        let draft = step.continuation.as_mut().ok_or_else(invalid)?;
        let input = &draft.input;
        let index = state
            .version_index
            .get_mut(&q.project_id)
            .ok_or_else(conflict)?;
        if index.targets.contains_key(&id) {
            return Err(conflict());
        }
        VersionAction::Add {
            group_id: input.group_id.clone(),
            members: vec![id.clone()],
        }
        .apply(&mut index.groups)?;
        index.targets.insert(
            id.clone(),
            TodoTarget {
                space_id: q.space_id,
                project_id: q.project_id,
                folder_id: q.folder_id,
                kind: TargetKind::File,
                stable_id: id.clone(),
            },
        );
        state.validate_versions()?;
        draft.registered = Some(Registration {
            record_id: id,
            at_ms: now_ms(),
        });
        Ok(())
    }
}

impl Draft {
    pub(super) fn record_activity(&self, state: &mut HubState, batch: &Batch) -> Result<()> {
        let p = unique_target(
            state
                .projects
                .iter()
                .filter(|p| p.id == batch.destination.project_id),
        )?;
        let registered = self.registered.as_ref().ok_or_else(conflict)?;
        let mut snapshot = activity::Snapshot::new(
            p,
            state.revision + 1,
            activity::Kind::Version,
            "versions.continued",
            "versionGroup",
            &self.input.group_id,
            &self.name,
        );
        let index = state.version_index.get(&p.id).ok_or_else(conflict)?;
        snapshot.sources = [&self.input.base_id, &registered.record_id]
            .into_iter()
            .filter_map(|id| index.targets.get(id).cloned())
            .collect();
        snapshot.event.version_id = Some(registered.record_id.clone());
        snapshot.roots = batch.places().map(|x| x.folder_id.clone()).collect();
        state.timeline.push(snapshot);
        Ok(())
    }
}
