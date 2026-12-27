use super::*;
use read_grant::FolderRead;
use std::collections::HashSet;

pub(super) struct Scans(pub(super) BTreeMap<String, Source>);
pub(super) struct Source {
    read: FolderRead,
    pub(super) scan: TargetScan,
    pub(super) files: GraphFiles,
    pub(super) q: HubTargetQuery,
    ids: HashSet<String>,
}
impl Scans {
    pub(super) fn permit(&self) -> Permit {
        let leases: Vec<_> = self
            .0
            .values()
            .map(|src| src.scan.permission.clone())
            .collect();
        Arc::new(move || leases.iter().all(|p| p.strong_count() > 0))
    }
    pub(super) fn validate(&self, host: &Desktop, s: &str, inner: &mut Inner) -> Result<()> {
        for src in self.0.values() {
            src.scan.validate(host, s, inner, &src.q)?;
            if !src.files.current(&src.scan.browser, inner.store()?, s)
                || src.files.verified_record_ids(&src.ids) != src.ids
            {
                return Err(changed());
            }
        }
        Ok(())
    }
    pub(super) fn open(
        &mut self,
        host: &Desktop,
        s: &str,
        state: &HubState,
        p: &Place,
        folder: bool,
        first: bool,
    ) -> Result<TransferDir> {
        let mut q = HubTargetQuery {
            space_id: state.space_id.clone(),
            expected_revision: state.revision,
            project_id: p.project_id.clone(),
            folder_id: p.folder_id.clone(),
            kind: if folder {
                TargetKind::Folder
            } else {
                TargetKind::File
            },
            selector: Selector::Entry {
                rel_path: p.rel_path.clone(),
            },
        };
        q.validate()?;
        let prior = self.permit();
        check(&prior)?;
        if !self.0.contains_key(&p.folder_id) {
            // 同一临界区同时取得路径与窗口授权，不能在取路径后另领新的代次。
            let (read, permission) = {
                let mut inner = host.active(s)?;
                check(&prior)?;
                let read = FolderRead::capture(
                    host,
                    &mut inner,
                    &host.label,
                    s,
                    &p.project_id,
                    &p.folder_id,
                )?;
                let permission = Arc::downgrade(
                    inner
                        .window(&host.label)?
                        .folder_reads
                        .entry(p.folder_id.clone())
                        .or_default(),
                );
                (read, permission)
            };
            let allowed: Permit = Arc::new(move || permission.strong_count() > 0 && prior());
            let private = host.root.canonicalize().map_err(BrowseError::from)?;
            check(&allowed)?;
            let root = read.root.canonicalize().map_err(BrowseError::from)?;
            if private.starts_with(&root) || root.starts_with(&private) {
                return Err(BrowseError::AccessDenied.into());
            }
            let (scan, graph) = host.scan_root_while(s, &q, || allowed())?;
            if scan.root.1 != read.observed_key {
                return Err(stale());
            }
            self.0.insert(
                p.folder_id.clone(),
                Source {
                    read,
                    scan,
                    files: graph.resolve(None)?,
                    q: q.clone(),
                    ids: HashSet::new(),
                },
            );
        }
        let permit = self.permit();
        check(&permit)?;
        let src = self.0.get_mut(&p.folder_id).ok_or_else(changed)?;
        if src.q.project_id != p.project_id
            || (first && src.scan.view.revision != p.catalog_revision)
        {
            return Err(stale());
        }
        let meta =
            &unique_target(state.projects.iter().filter(|a| a.id == p.project_id))?.canvas_meta;
        if meta
            .node_styles
            .get(&format!("{}::", p.folder_id))
            .is_some_and(|x| x.hidden)
            || !p.rel_path.iter().enumerate().all(|(i, n)| {
                pages::visible(
                    &src.read,
                    meta,
                    false,
                    &p.rel_path[..i],
                    n,
                    folder || i + 1 < p.rel_path.len(),
                )
            })
        {
            return Err(BrowseError::AccessDenied.into());
        }
        let parent = p.parent_path(folder)?;
        if first && !folder {
            let row = q.select(&src.scan.view.records, |_| String::new())?;
            src.ids.insert(row.id.clone());
            if let Some(id) = &p.inbox_id {
                let t = state.transfer_source(id)?;
                if t.project_id != p.project_id
                    || t.folder_id != p.folder_id
                    || src.scan.stable_id(
                        &q.scope(&src.scan.root.1)?,
                        &row.id,
                        &Selector::Record {
                            stable_id: t.stable_id.clone(),
                        },
                    ) != t.stable_id
                {
                    return Err(changed());
                }
            }
        }
        if !parent.is_empty() {
            q.kind = TargetKind::Folder;
            q.selector = Selector::Entry {
                rel_path: parent.to_vec(),
            };
            src.ids.insert(
                q.select(&src.scan.view.records, |_| String::new())?
                    .id
                    .clone(),
            );
        }
        p.open(
            state,
            &host.load_private_paths(&state.space_id)?,
            folder,
            permit,
        )
    }
}
impl Desktop {
    pub fn hub_transfer_preview(&self, s: &str, q: Query) -> Result<Preview> {
        let state = {
            let (mut inner, space) = self.active_space_for_original_write(s)?;
            if q.space_id != space {
                return Err(WorkspaceError::StaleSession.into());
            }
            inner.window(&self.label)?.transfer_preview = None;
            self.load_hub_state_raw(&space)?
        };
        if state.revision != q.expected_revision {
            return Err(stale());
        }
        let mut scans = Scans(BTreeMap::new());
        let mut rebindings = Vec::new();
        let mut redirect_restore = false;
        if q.new_names.is_some() != (q.action == Action::BatchRename)
            || q.rule_proofs.is_some() && q.action != Action::BatchRename
            || q.retention_days.is_some() && q.action != Action::Trash
            || q.new_name.is_some()
                && !matches!(
                    q.action,
                    Action::Undo | Action::Rename | Action::Resume | Action::Copy
                )
            || q.action == Action::Rename && q.new_name.is_none()
            || q.continuation.is_some() && (q.action != Action::Copy || q.sources.len() != 1)
            || q.action == Action::Copy && q.new_name.is_some() != q.continuation.is_some()
        {
            return Err(invalid());
        }
        if let Some(input) = &q.continuation {
            input.check_budget(
                &state,
                &q.destination.as_ref().ok_or_else(invalid)?.project_id,
            )?;
        }
        let mut batch = match q.action {
            Action::BatchRename => {
                if q.batch_id.is_some() || q.create.is_some() || q.destination.is_some() {
                    return Err(invalid());
                }
                scans.plan_renames(
                    self,
                    s,
                    &state,
                    q.sources,
                    q.new_names.ok_or_else(invalid)?,
                    q.rule_proofs,
                )?
            }
            Action::Trash | Action::Rename => {
                if q.sources.len() != 1
                    || q.batch_id.is_some()
                    || q.create.is_some()
                    || q.destination.is_some()
                {
                    return Err(invalid());
                }
                let source = &q.sources[0];
                if source.inbox_id.is_some() {
                    return Err(invalid());
                }
                let parent = scans.open(self, s, &state, source, false, true)?;
                let src = &scans.0[&source.folder_id];
                let mut file = src.q.clone();
                file.kind = TargetKind::File;
                file.selector = Selector::Entry {
                    rel_path: source.rel_path.clone(),
                };
                let row = file.select(&src.scan.view.records, |_| String::new())?;
                let stable = record_identity(&file.scope(&src.scan.root.1)?, &row.id);
                Batch::for_single(source, &parent, stable, q.retention_days, q.new_name)?
            }
            Action::Copy | Action::Move | Action::Create => {
                let creation = match (q.action, q.create) {
                    (Action::Create, Some(input)) if q.sources.is_empty() => Some(input.prepare()?),
                    (Action::Copy | Action::Move, None) if (1..=100).contains(&q.sources.len()) => {
                        None
                    }
                    _ => return Err(invalid()),
                };
                if q.batch_id.is_some() {
                    return Err(invalid());
                }
                let destination = q.destination.ok_or_else(invalid)?;
                if destination.inbox_id.is_some() {
                    return Err(invalid());
                }
                let dst = scans.open(self, s, &state, &destination, true, true)?;
                let mut continuation = q
                    .continuation
                    .zip(q.new_name)
                    .map(|(input, name)| continuation::Draft::new(input, name));
                let mut steps = Vec::new();
                for source in q.sources {
                    let parent = scans.open(self, s, &state, &source, false, true)?;
                    #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
                    tests::OPENS.set(tests::OPENS.get() + 1);
                    let original = parent.inspect(source.name()?)?;
                    #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
                    if let Some(f) = tests::AFTER_SOURCE.take() {
                        f();
                    }
                    steps.push(Step {
                        continuation: continuation.take(),
                        staging: None,
                        source,
                        source_parent: parent.key().to_owned(),
                        original,
                        cross_volume: parent.volume() != dst.volume(),
                        source_vault: None,
                        dest_vault: None,
                        copy: None,
                    });
                }
                Batch {
                    id: uuid(),
                    creation,
                    single: None,
                    rename_batch: None,
                    action: if q.action == Action::Create {
                        FileOpKind::Create
                    } else if q.action == Action::Copy {
                        FileOpKind::Copy
                    } else {
                        FileOpKind::Move
                    },
                    created_at: now_ms(),
                    last_success_revision: 0,
                    status: Status::Pending,
                    reverse: false,
                    destination,
                    dest_parent: dst.key().to_owned(),
                    roots: BTreeMap::new(),
                    steps,
                    requests: BTreeMap::new(),
                }
            }
            _ => {
                if q.create.is_some() || !q.sources.is_empty() {
                    return Err(invalid());
                }
                let id = q.batch_id.ok_or_else(invalid)?;
                let mut prior = state.transfers.get(&id).cloned().ok_or_else(invalid)?;
                if prior.continuation().is_some() && q.action != Action::Resume {
                    return Err(fault("VERSION_CONFLICT"));
                }
                if prior.id != id
                    || !matches!(
                        (q.action, prior.status),
                        (Action::Resume, Status::Pending)
                            | (Action::Undo, Status::Completed)
                            | (Action::Redo, Status::Undone)
                    )
                {
                    return Err(invalid());
                }
                if q.action != Action::Resume {
                    prior.reverse = q.action == Action::Undo;
                } else if prior.action == FileOpKind::Create && !prior.reverse {
                    if let Some(c) = &mut prior.creation {
                        c.forget_unproven_stage();
                    }
                }
                prior.check_resume_budget(&state)?;
                rebindings = prior.authorize_history(&state, q.action)?;
                if prior.action == FileOpKind::Trash && q.action == Action::Redo {
                    prior.prepare_retrash()?;
                }
                if prior.action == FileOpKind::Rename && q.action == Action::Redo {
                    for f in prior.singles_mut() {
                        f.snapshot_id = None;
                    }
                }
                if prior.continuation().is_some() {
                    if q.destination.is_some() {
                        return Err(invalid());
                    }
                    prior.prepare_continuation_resume(q.new_name)?;
                } else if q.new_name.is_some() || q.destination.is_some() {
                    if !prior.reverse || prior.action != FileOpKind::Trash {
                        return Err(invalid());
                    }
                    redirect_restore = true;
                    let f = prior.single.as_mut().ok_or_else(invalid)?;
                    if let Some(name) = q.new_name {
                        f.name = name;
                    }
                    if let Some(dest) = q.destination {
                        if dest.inbox_id.is_some()
                            || dest.project_id != prior.destination.project_id
                            || dest.folder_id != prior.destination.folder_id
                        {
                            return Err(invalid());
                        }
                        let parent = scans.open(self, s, &state, &dest, true, true)?;
                        prior.dest_parent = parent.key().into();
                        prior.destination = dest;
                    }
                }
                let parent = scans.open(self, s, &state, &prior.destination, true, false);
                if prior.action == FileOpKind::Trash
                    && prior.reverse
                    && !prior.destination.rel_path.is_empty()
                    && !redirect_restore
                    && scans.0.contains_key(&prior.destination.folder_id)
                    && (matches!(
                        &parent,
                        Err(Error::Query {
                            code: "NOT_FOUND" | "AMBIGUOUS"
                        })
                    ) || parent.as_ref().is_ok_and(|d| d.key() != prior.dest_parent))
                {
                    prior.require_stored_trash(
                        &state,
                        &self.load_private_paths(&state.space_id)?,
                        scans.permit(),
                    )?;
                    let (mut inner, space) = self.active_space_for_original_write(s)?;
                    if space != state.space_id
                        || self.load_hub_state_raw(&space)?.revision != state.revision
                    {
                        return Err(stale());
                    }
                    scans.validate(self, s, &mut inner)?;
                    return Err(fault("RESTORE_PARENT_UNAVAILABLE"));
                }
                parent?;
                if redirect_restore {
                    prior.require_stored_trash(
                        &state,
                        &self.load_private_paths(&state.space_id)?,
                        scans.permit(),
                    )?;
                }
                if !rebindings.is_empty() && prior.singles().next().is_some() {
                    scans.rebind_single(&mut prior, &state)?;
                }
                for step in &prior.steps {
                    scans.open(self, s, &state, &step.source, false, false)?;
                }
                prior
            }
        };
        batch.roots = scans
            .0
            .iter()
            .map(|(id, source)| (id.clone(), source.read.observed_key.clone()))
            .collect();
        batch.check_pending_files(&state)?;
        let dest = scans
            .0
            .get(&batch.destination.folder_id)
            .ok_or_else(changed)?;
        let meta = &unique_target(
            state
                .projects
                .iter()
                .filter(|p| p.id == batch.destination.project_id),
        )?
        .canvas_meta;
        if let Some(c) = &batch.creation {
            if !pages::visible(
                &dest.read,
                meta,
                false,
                &batch.destination.rel_path,
                &c.input.name,
                c.input.kind == create::Kind::Folder,
            ) {
                return Err(BrowseError::AccessDenied.into());
            }
        }
        for step in &batch.steps {
            if !pages::visible(
                &dest.read,
                meta,
                false,
                &batch.destination.rel_path,
                step.output_name()?,
                false,
            ) {
                return Err(BrowseError::AccessDenied.into());
            }
        }
        let paths = self.load_private_paths(&state.space_id)?;
        let items = batch.inspect(&state, &paths, scans.permit())?;
        let can_apply = items.iter().all(|i| i.conflict.is_none());
        let mut preview = Preview {
            batch_rename: batch.rename_batch.is_some(),
            operation: batch.action,
            continuation: batch.continuation().is_some(),
            reverse: batch.reverse,
            preview_id: uuid(),
            batch_id: batch.id.clone(),
            action: q.action,
            rebindings,
            items,
            can_apply,
            requires_apfs_ack: batch.action == FileOpKind::Rename,
            requires_snapshot: batch.action == FileOpKind::Rename && !batch.reverse,
            initialize_private_project: false,
            impact: None,
            trash: None,
        };
        let (mut inner, space) = self.active_space_for_original_write(s)?;
        if space != state.space_id || self.load_hub_state_raw(&space)?.revision != state.revision {
            return Err(stale());
        }
        scans.validate(self, s, &mut inner)?;
        scans.check_continuation(&mut inner, s, &batch, &state, &paths)?;
        let mut snapshot = None;
        if batch.singles().next().is_some() {
            preview.impact = scans.single_impact(&mut inner, s, &batch, &state)?;
            if can_apply && preview.requires_snapshot {
                let plan = scans.snapshot_plan(&mut inner, s, &batch)?;
                preview.initialize_private_project = plan.initialize();
                snapshot = Some(plan);
            }
            preview.trash =
                batch.visible_trash(self, &state, &mut inner, s, &mut Default::default());
        }
        if can_apply {
            scans.rename_records(&mut inner, s, &batch, false)?;
            let mut projected = state.clone();
            batch.update_inbox_grants(&mut projected)?;
            batch.set_collection(&mut projected)?;
            inner.window(&self.label)?.transfer_preview = Some(Issued {
                redirect_restore,
                id: preview.preview_id.clone(),
                session: s.into(),
                space,
                revision: state.revision,
                scans,
                snapshot,
                impact: preview.impact.clone(),
                batch,
            });
        }
        Ok(preview)
    }
}

#[derive(PartialEq, Eq)]
pub(super) struct SnapshotPlan {
    revision: Option<String>,
    record_ids: Vec<Option<String>>,
}
impl SnapshotPlan {
    pub(super) fn initialize(&self) -> bool {
        self.revision.is_none()
    }
}

impl Scans {
    // 只换本批次的作用域。旧编号必须仍能唯一指向刚核实的同根目录记录，
    // 后续 inspect / hold 会独立复查原件（或托管槽）身份、摘要与权限。
    fn rebind_single(&self, batch: &mut Batch, state: &HubState) -> Result<()> {
        let src = self.0.get(&batch.destination.folder_id).ok_or_else(stale)?;
        let old = state.transfers.get(&batch.id).ok_or_else(stale)?;
        if old.roots.get(&old.destination.folder_id) != Some(&src.scan.root.1) {
            return Err(changed());
        }
        let mut q = src.q.clone();
        q.kind = TargetKind::File;
        let scope = q.scope(&src.scan.root.1)?;
        q.folder_id.clone_from(&old.destination.folder_id);
        let previous = q.scope(&src.scan.root.1)?;
        for f in batch.singles_mut() {
            let selector = Selector::Record {
                stable_id: f.stable_id.clone(),
            };
            let record = unique_target(src.scan.view.records.iter().filter(|r| {
                r.kind == "file" && src.scan.stable_id(&previous, &r.id, &selector) == f.stable_id
            }))?;
            f.stable_id = record_identity(&scope, &record.id);
        }
        Ok(())
    }
    // C03 的独立项目元数据可能被另一窗口更新，不一定推进工作台修订。
    pub(super) fn single_impact(
        &self,
        inner: &mut Inner,
        s: &str,
        batch: &Batch,
        state: &HubState,
    ) -> Result<Option<single::Impact>> {
        if batch.singles().next().is_none() {
            return Ok(None);
        };
        let dest = self.0.get(&batch.destination.folder_id).ok_or_else(stale)?;
        let meta = &unique_target(
            state
                .projects
                .iter()
                .filter(|p| p.id == batch.destination.project_id),
        )?
        .canvas_meta;
        for n in batch
            .singles()
            .flat_map(|f| std::iter::once(&f.name).chain(f.rename_to.iter()))
        {
            let route = Route::from_place(&batch.destination, Some(n));
            if !pages::visible(
                &dest.read,
                meta,
                false,
                &batch.destination.rel_path,
                n,
                false,
            ) || !dest
                .scan
                .browser
                .file_operation_visible(inner.store()?, s, &route.rel_path)?
            {
                return Err(BrowseError::AccessDenied.into());
            }
        }
        let mut file = dest.q.clone();
        file.kind = TargetKind::File;
        let scope = file.scope(&dest.scan.root.1)?;
        let groups = versions::native_groups(inner, s, &dest.scan.browser, &scope)?;
        // 只在同一条已核实的目录记录内合并编号。一个关系即使两端都命中也只计一次。
        let selected: BTreeSet<_> = batch.singles().map(|f| f.stable_id.clone()).collect();
        let mut ids = selected.clone();
        for (current, aliases) in &dest.scan.aliases {
            let candidates = std::iter::once(current)
                .chain(aliases)
                .map(|id| record_identity(&scope, id));
            if candidates.clone().any(|id| selected.contains(&id)) {
                ids.extend(candidates);
            }
        }
        let mut impact = batch.impact(state, &ids).ok_or_else(stale)?;
        impact.version_groups += groups
            .iter()
            .filter(|g| g.members.iter().any(|m| ids.contains(m)))
            .count();
        Ok(Some(impact))
    }

    pub(super) fn snapshot_plan(
        &self,
        inner: &mut Inner,
        s: &str,
        batch: &Batch,
    ) -> Result<SnapshotPlan> {
        let src = self.0.get(&batch.destination.folder_id).ok_or_else(stale)?;
        let browser = &src.scan.browser;
        let cursor = browser.cursor();
        let store = inner.store()?;
        let root = browser.project_root(cursor)?;
        let project = store.project_scope(s)?.current(&root)?;
        let revision = if project.project.is_some() {
            Some(store.snapshots_read(s, browser, cursor)?.revision)
        } else {
            if !project.can_save || batch.singles().any(|f| f.snapshot_id.is_some()) {
                return Err(fault("SNAPSHOT_REQUIRED"));
            }
            None
        };
        let mut record_ids = Vec::new();
        for f in batch.singles() {
            let record_id = if f.snapshot_id.is_none() {
                let mut file = src.q.clone();
                file.kind = TargetKind::File;
                file.selector = Selector::Entry {
                    rel_path: f.original.clone(),
                };
                let record = file.select(&src.scan.view.records, |_| String::new())?;
                let stable = src.scan.stable_id(
                    &file.scope(&src.scan.root.1)?,
                    &record.id,
                    &Selector::Record {
                        stable_id: f.stable_id.clone(),
                    },
                );
                if stable != f.stable_id {
                    return Err(changed());
                }
                Some(record.id.clone())
            } else {
                None
            };
            record_ids.push(record_id);
        }
        Ok(SnapshotPlan {
            revision,
            record_ids,
        })
    }

    // 必须在受控改名前拿到 C04 可验证的受保护记录。新根只允许经用户明确确认的本机私有首存。
    pub(super) fn protect(
        &self,
        inner: &mut Inner,
        s: &str,
        batch: &mut Batch,
        plan: &SnapshotPlan,
        op: &str,
    ) -> Result<()> {
        use weave_app::{browser::StorageHint, first_save::snapshots::CaptureRequest};
        if self.snapshot_plan(inner, s, batch)? != *plan {
            return Err(stale());
        }
        let src = self.0.get(&batch.destination.folder_id).ok_or_else(stale)?;
        let browser = &src.scan.browser;
        let cursor = browser.cursor();
        let store = inner.store()?;
        if plan.initialize() {
            store.project_scope(s)?.save(
                browser,
                cursor,
                "工作台原件快照",
                StorageHint::Project,
                true,
            )?;
        }
        for (index, f) in batch.singles_mut().enumerate() {
            let view = store.snapshots_read(s, browser, cursor)?;
            let snapshot = if let Some(id) = &f.snapshot_id {
                view.snapshots
                    .into_iter()
                    .find(|v| v.id == *id)
                    .ok_or_else(changed)?
            } else {
                let record_id = plan
                    .record_ids
                    .get(index)
                    .cloned()
                    .flatten()
                    .ok_or_else(changed)?;
                let result = store.capture_snapshot(
                    s,
                    browser,
                    cursor,
                    CaptureRequest {
                        version: 1,
                        operation_id: if index == 0 { op.into() } else { uuid() },
                        revision: view.revision,
                        record_id,
                        note: Some("C06 改名前留底".into()),
                    },
                )?;
                result.snapshot
            };
            if !snapshot.protected
                || snapshot.path != f.original
                || !f.proof.matches_snapshot(&snapshot.sha256, snapshot.size)
            {
                return Err(changed());
            }
            let v = store.verify_snapshot(s, browser, cursor, &snapshot.id)?;
            if !v.verified || !f.proof.matches_snapshot(&v.sha256, v.size) {
                return Err(changed());
            }
            f.snapshot_id = Some(snapshot.id);
            #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
            if tests::STOP_DURING_PROTECTION.take() {
                return Err(fault("SNAPSHOT_REQUIRED"));
            }
        }
        Ok(())
    }
}
