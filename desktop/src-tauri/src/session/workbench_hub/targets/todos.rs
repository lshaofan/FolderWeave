//! 按一个已授权目录分组回跳及未完成计数。仅核实成功的条目可以返回相对路径。
use super::*;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TodoTargetsQuery {
    pub space_id: String,
    pub project_id: String,
    pub folder_id: String,
    pub expected_revision: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TodoTargets {
    pub space_id: String,
    pub project_id: String,
    pub folder_id: String,
    pub revision: u64,
    pub catalog_revision: String,
    pub entries: Vec<TodoEntry>,
    pub unresolved: Vec<Unresolved>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TodoEntry {
    pub stable_id: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub alias_ids: Vec<String>,
    #[serde(skip)]
    current_stable_id: Option<String>,
    pub kind: TargetKind,
    pub todo_ids: Vec<String>,
    pub rel_path: Vec<String>,
    pub open_count: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Unresolved {
    pub stable_id: String,
    pub kind: TargetKind,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub todo_ids: Vec<String>,
    pub code: &'static str,
}

#[derive(Default)]
struct Group {
    confirmed_reference: bool,
    todo_ids: Vec<String>,
    open_count: usize,
    records: Vec<usize>,
}

type Groups = BTreeMap<(TargetKind, String), Group>;

pub(in super::super) struct BatchProof {
    order_rows: Vec<TodoEntry>,
    scan: TargetScan,
    query: HubTargetQuery,
    files: GraphFiles,
    wanted: std::collections::HashSet<String>,
    version_preview: bool,
    pub(super) public_groups: Option<Vec<weave_app::first_save::versions::Group>>,
}

impl BatchProof {
    pub(in super::super) fn check_activity_files(&self, st: &HubState) -> Result<()> {
        let project = unique_target(st.projects.iter().filter(|p| p.id == self.query.project_id))?;
        let meta = &project.canvas_meta;
        let folder = &self.query.folder_id;
        let mut ids = BTreeSet::new();
        if !activity_access::Scope::new(st, project, folder)
            .is_some_and(|scope| scope.accepts(&self.files, &self.scan, &self.order_rows))
            || self.order_rows.iter().any(|row| {
                !ids.insert(row.current_stable_id.as_ref().unwrap_or(&row.stable_id))
                    || row.rel_path.iter().enumerate().any(|(i, name)| {
                        let is_dir = i + 1 < row.rel_path.len();
                        should_hide_entry(name, is_dir, &st.prefs.file_display)
                            || !pages::canvas_visible(
                                folder,
                                meta,
                                &row.rel_path[..i],
                                name,
                                is_dir,
                            )
                    })
            })
        {
            return Err(BrowseError::AccessDenied.into());
        }
        Ok(())
    }
    pub(super) fn order_inputs(&self, folder: &str) -> Option<(&TargetScan, &[TodoEntry])> {
        (self.query.folder_id == folder).then_some((&self.scan, &self.order_rows))
    }
    pub(super) fn includes_file(&self, root: &str, path: &[String]) -> bool {
        self.scan.root.1 == root
            && self
                .scan
                .view
                .records
                .iter()
                .any(|row| row.kind == "file" && row.path == path && self.wanted.contains(&row.id))
    }
    pub(super) fn includes_transfer_file(
        &self,
        stamp: &weave_app::browser::TransferStamp,
    ) -> Result<bool> {
        Ok(self.files.includes_transfer_file(&self.wanted, stamp)?)
    }
    pub(super) fn catalog_dirty(&self) -> bool {
        self.scan.catalog.dirty()
    }

    pub(in super::super) fn verify(
        &self,
        host: &Desktop,
        session: &str,
        inner: &mut Inner,
    ) -> Result<()> {
        self.scan.validate(host, session, inner, &self.query)?;
        if let Some(prior) = &self.public_groups {
            let scope = self.query.scope(&self.scan.root.1)?;
            if versions::native_groups(inner, session, &self.scan.browser, &scope)? != *prior {
                return Err(WorkspaceError::StaleRevision.into());
            }
        }
        if self.version_preview
            && inner
                .store()?
                .existing_version_groups(session, &self.scan.browser)?
                .iter()
                .flat_map(|g| &g.members)
                .any(|id| self.wanted.contains(id))
        {
            return Err(Error::Query {
                code: "VERSION_CONFLICT",
            });
        }
        if !self
            .files
            .current(&self.scan.browser, inner.store()?, session)
            || self
                .files
                .verified_record_ids_with(&self.wanted, || self.scan.authorized())?
                != self.wanted
        {
            return Err(WorkspaceError::StaleRevision.into());
        }
        Ok(())
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CanvasTargets {
    pub space_id: String,
    pub project_id: String,
    pub folder_id: String,
    pub revision: u64,
    pub catalog_revision: String,
    pub entries: Vec<CanvasEntry>,
    pub unresolved: Vec<Unresolved>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CanvasEntry {
    pub stable_id: String,
    pub kind: TargetKind,
    pub rel_path: Vec<String>,
}

impl Desktop {
    pub fn hub_todo_targets(&self, session: &str, query: TodoTargetsQuery) -> Result<TodoTargets> {
        self.read_targets(session, query, false)
    }

    pub fn hub_canvas_targets(
        &self,
        session: &str,
        query: TodoTargetsQuery,
    ) -> Result<CanvasTargets> {
        let batch = self.read_targets(session, query, true)?;
        Ok(CanvasTargets {
            space_id: batch.space_id,
            project_id: batch.project_id,
            folder_id: batch.folder_id,
            revision: batch.revision,
            catalog_revision: batch.catalog_revision,
            unresolved: batch.unresolved,
            entries: batch
                .entries
                .into_iter()
                .map(|e| CanvasEntry {
                    stable_id: e.stable_id,
                    kind: e.kind,
                    rel_path: e.rel_path,
                })
                .collect(),
        })
    }

    fn read_targets(
        &self,
        session: &str,
        query: TodoTargetsQuery,
        canvas: bool,
    ) -> Result<TodoTargets> {
        let state = {
            let mut inner = self.active(session)?;
            if inner.store()?.current()?.active_id != query.space_id {
                return Err(WorkspaceError::StaleSession.into());
            }
            self.load_hub_state_raw(&query.space_id)?
        };
        if state.revision != query.expected_revision {
            return Err(WorkspaceError::StaleRevision.into());
        }
        let q = &query;
        let mut groups = Groups::new();
        if canvas {
            let project = unique_target(state.projects.iter().filter(|p| p.id == q.project_id))?;
            for t in project
                .canvas_meta
                .links
                .iter()
                .flat_map(|l| [&l.from_target, &l.to_target])
                .flatten()
                .chain(
                    project
                        .canvas_meta
                        .node_styles
                        .iter()
                        .filter_map(|(key, style)| {
                            style
                                .target
                                .as_ref()
                                .filter(|e| *key == format!("target:{}", e.target.stable_id))
                        }),
                )
                .map(|e| &e.target)
            {
                if t.space_id == q.space_id
                    && t.project_id == q.project_id
                    && t.folder_id == q.folder_id
                {
                    groups.entry((t.kind, t.stable_id.clone())).or_default();
                }
            }
            for t in project
                .canvas_meta
                .free_cards
                .iter()
                .filter_map(|c| c.reference.as_ref())
                .map(|e| &e.target)
            {
                if t.space_id == q.space_id
                    && t.project_id == q.project_id
                    && t.folder_id == q.folder_id
                {
                    groups
                        .entry((t.kind, t.stable_id.clone()))
                        .or_insert_with(|| Group {
                            confirmed_reference: true,
                            ..Group::default()
                        });
                }
            }
        } else {
            for todo in state.todos {
                let Some(t) = todo.target else {
                    continue;
                };
                if t.space_id != q.space_id
                    || t.project_id != q.project_id
                    || t.folder_id != q.folder_id
                    || todo.project_id.as_ref() != Some(&q.project_id)
                {
                    continue;
                }
                let group = groups.entry((t.kind, t.stable_id)).or_default();
                group.todo_ids.push(todo.id);
                group.open_count += usize::from(!todo.completed);
            }
        }
        let (mut rows, proof) = self.resolve_groups(session, query, groups, None, true, None)?;
        if !canvas {
            rows.merge_todo_aliases();
        }
        let mut inner = self.active(session)?;
        proof
            .scan
            .validate(self, session, &mut inner, &proof.query)?;
        if !proof
            .files
            .current(&proof.scan.browser, inner.store()?, session)
        {
            return Err(WorkspaceError::StaleRevision.into());
        }
        Ok(rows)
    }

    pub(in super::super) fn prepare_selections(
        &self,
        session: &str,
        guard: &HubWriteGuard,
        selections: Vec<Selection>,
        action: &str,
        watch: Option<&std::sync::Weak<()>>,
    ) -> Result<Vec<BatchProof>> {
        let version_preview = selections.iter().all(|s| s.version_preview);
        let mut by_folder = BTreeMap::new();
        for selection in selections {
            let t = selection.target;
            if t.space_id != guard.space_id {
                return Err(WorkspaceError::StaleSession.into());
            }
            let expected = (action != "canvas.meta.save" || !selection.catalog_revision.is_empty())
                .then_some(selection.catalog_revision);
            let (rev, groups) = by_folder
                .entry((t.project_id, t.folder_id))
                .or_insert_with(|| (None, Groups::new()));
            if let Some(expected) = expected {
                if rev
                    .replace(expected.clone())
                    .is_some_and(|old| old != expected)
                {
                    return Err(WorkspaceError::StaleRevision.into());
                }
            }
            groups
                .entry((t.kind, t.stable_id))
                .and_modify(|g| g.confirmed_reference &= selection.confirmed_reference)
                .or_insert_with(|| Group {
                    confirmed_reference: selection.confirmed_reference,
                    ..Group::default()
                });
        }
        let mut proofs = Vec::new();
        for ((project_id, folder_id), (revision, groups)) in by_folder {
            let query = TodoTargetsQuery {
                space_id: guard.space_id.clone(),
                project_id,
                folder_id,
                expected_revision: guard.expected_revision,
            };
            if version_preview {
                self.publish_version_preview(
                    session,
                    &query,
                    revision.as_deref().ok_or(WorkspaceError::StaleRevision)?,
                )?;
            }
            let (rows, mut proof) = self.resolve_groups(
                session,
                query,
                groups,
                revision.as_deref(),
                matches!(
                    action,
                    "inbox.edit" | "canvas.meta.save" | "todo.upsert" | "activity.add"
                ),
                watch,
            )?;
            if action == "project.relation" {
                let mut inner = self.active(session)?;
                proof
                    .scan
                    .validate(self, session, &mut inner, &proof.query)?;
                let scope = proof.query.scope(&proof.scan.root.1)?;
                proof.public_groups = Some(versions::native_groups(
                    &mut inner,
                    session,
                    &proof.scan.browser,
                    &scope,
                )?);
            } else {
                proof.version_preview = version_preview;
            }
            if let Some(err) = rows.unresolved.first() {
                return Err(Error::Query { code: err.code });
            }
            if matches!(
                action,
                "canvas.meta.save" | "project.relation" | "activity.add"
            ) {
                proof.order_rows = rows.entries;
            }
            proofs.push(proof);
        }
        Ok(proofs)
    }

    pub(super) fn saved_reference(
        &self,
        session: &str,
        q: &HubTargetQuery,
        stable_id: &str,
    ) -> Result<Option<HubTarget>> {
        {
            let mut inner = self.active(session)?;
            if inner.store()?.current()?.active_id != q.space_id {
                return Err(WorkspaceError::StaleSession.into());
            }
            let state = self.load_hub_state_raw(&q.space_id)?;
            if state.revision != q.expected_revision {
                return Err(WorkspaceError::StaleRevision.into());
            }
            let project = unique_target(state.projects.iter().filter(|p| p.id == q.project_id))?;
            if !project.canvas_meta.has_saved_reference(
                &q.space_id,
                &q.project_id,
                &q.folder_id,
                q.kind,
                stable_id,
            ) {
                return Ok(None);
            }
        }
        let query = TodoTargetsQuery {
            space_id: q.space_id.clone(),
            project_id: q.project_id.clone(),
            folder_id: q.folder_id.clone(),
            expected_revision: q.expected_revision,
        };
        let (rows, proof) = self.external_targets(
            session,
            query,
            vec![(q.kind, stable_id.to_owned(), true)],
            None,
        )?;
        let entry = unique_target(
            rows.entries
                .iter()
                .filter(|v| v.stable_id == stable_id && v.kind == q.kind),
        )?;
        proof.verify(self, session, &mut *self.active(session)?)?;
        let mut answer = q.clone().answer(
            stable_id.to_owned(),
            entry.rel_path.clone(),
            rows.catalog_revision,
        );
        answer
            .current_stable_id
            .clone_from(&entry.current_stable_id);
        Ok(Some(answer))
    }

    pub(super) fn external_targets(
        &self,
        session: &str,
        query: TodoTargetsQuery,
        wanted: Vec<(TargetKind, String, bool)>,
        expected: Option<&str>,
    ) -> Result<(TodoTargets, BatchProof)> {
        let groups = wanted
            .into_iter()
            .map(|(kind, id, confirmed_reference)| {
                (
                    (kind, id),
                    Group {
                        confirmed_reference,
                        ..Group::default()
                    },
                )
            })
            .collect();
        let (rows, proof) = self.resolve_groups(session, query, groups, expected, true, None)?;
        if let Some(err) = rows.unresolved.first() {
            return Err(Error::Query { code: err.code });
        }
        Ok((rows, proof))
    }

    fn resolve_groups(
        &self,
        session: &str,
        query: TodoTargetsQuery,
        mut groups: Groups,
        expected: Option<&str>,
        allow_aliases: bool,
        watch: Option<&std::sync::Weak<()>>,
    ) -> Result<(TodoTargets, BatchProof)> {
        let mut q = HubTargetQuery {
            space_id: query.space_id,
            project_id: query.project_id,
            folder_id: query.folder_id,
            expected_revision: query.expected_revision,
            kind: TargetKind::Folder,
            selector: Selector::Entry {
                rel_path: Vec::new(),
            },
        };
        // 一次目录扫描和一次记录解码，同时处理目录、文件和同一目标上的多条待办。
        let permitted = || watch.is_none_or(|permit| permit.strong_count() > 0);
        let (scan, graph) = self.scan_root_while(session, &q, permitted)?;

        if expected.is_some_and(|rev| rev != scan.view.revision) {
            return Err(WorkspaceError::StaleRevision.into());
        }
        let folder_scope = q.scope(&scan.root.1)?;
        let root_id = record_identity(&folder_scope, "root");
        q.kind = TargetKind::File;
        let file_scope = q.scope(&scan.root.1)?;
        let mut wanted = std::collections::HashSet::new();
        let check_review = groups.values().any(|g| g.confirmed_reference);
        let mut include_review = false;
        for (index, row) in scan.view.records.iter().enumerate() {
            let (kind, scope) = match row.kind.as_str() {
                "folder" => (TargetKind::Folder, &folder_scope),
                "file" => (TargetKind::File, &file_scope),
                _ => continue,
            };
            for id in std::iter::once(&row.id).chain(
                scan.aliases
                    .get(&row.id)
                    .filter(|_| allow_aliases)
                    .into_iter()
                    .flatten(),
            ) {
                if let Some(group) = groups.get_mut(&(kind, record_identity(scope, id))) {
                    group.records.push(index);
                    if row.state == "present" {
                        wanted.insert(row.id.clone());
                    }
                }
            }
            if check_review {
                if let Some(group) = groups
                    .get_mut(&(kind, reviewed_identity(scope, &row.id)))
                    .filter(|g| g.confirmed_reference)
                {
                    group.records.push(index);
                    wanted.insert(row.id.clone());
                    include_review = true;
                }
            }
        }
        let files = if include_review {
            graph.resolve_reference_candidates(&wanted)?
        } else {
            graph.resolve(Some(&wanted))?
        };
        let verified =
            files.verified_record_ids_with(&wanted, || scan.before_record() && permitted())?;
        let mut entries = Vec::new();
        let mut unresolved = Vec::new();
        for ((kind, stable_id), group) in groups {
            let mut current_stable_id = None;
            let path = match group.records.as_slice() {
                [] if kind == TargetKind::Folder && stable_id == root_id => Ok(Vec::new()),
                [] => Err("NOT_FOUND"),
                [index] => {
                    let record = &scan.view.records[*index];
                    match record.state.as_str() {
                        "missing" => Err("NOT_FOUND"),
                        "present" if verified.contains(&record.id) => {
                            let scope = if kind == TargetKind::File {
                                &file_scope
                            } else {
                                &folder_scope
                            };
                            let current = record_identity(scope, &record.id);
                            current_stable_id = (current != stable_id).then_some(current);
                            Ok(record.path.clone())
                        }
                        "review"
                            if group.confirmed_reference
                                && verified.contains(&record.id)
                                && stable_id
                                    == reviewed_identity(
                                        if kind == TargetKind::File {
                                            &file_scope
                                        } else {
                                            &folder_scope
                                        },
                                        &record.id,
                                    ) =>
                        {
                            Ok(record.path.clone())
                        }
                        _ => Err("AMBIGUOUS"),
                    }
                }
                _ => Err("AMBIGUOUS"),
            };
            match path {
                Ok(rel_path) => entries.push(TodoEntry {
                    stable_id,
                    alias_ids: Vec::new(),
                    current_stable_id,
                    kind,
                    rel_path,
                    todo_ids: group.todo_ids,
                    open_count: group.open_count,
                }),
                Err(code) => unresolved.push(Unresolved {
                    stable_id,
                    kind,
                    todo_ids: group.todo_ids,
                    code,
                }),
            }
        }

        let rows = TodoTargets {
            space_id: q.space_id.clone(),
            project_id: q.project_id.clone(),
            folder_id: q.folder_id.clone(),
            revision: q.expected_revision,
            catalog_revision: scan.view.revision.clone(),
            entries,
            unresolved,
        };
        Ok((
            rows,
            BatchProof {
                order_rows: vec![],
                version_preview: false,
                public_groups: None,
                scan,
                query: q,
                files,
                wanted,
            },
        ))
    }
}

// 收集箱与待办共享按根批查。仅在授权复核后的宿主内保留目录记录，不能从 IPC 指定原始编号。
impl Desktop {
    pub(super) fn collection_targets(
        &self,
        s: &str,
        q: TodoTargetsQuery,
        ids: Vec<(TargetKind, String)>,
        prefs: &HubFileDisplayPrefs,
    ) -> Result<(TodoTargets, BatchProof)> {
        let (mut rows, mut proof) = self.resolve_groups(
            s,
            q,
            ids.into_iter().map(|id| (id, Group::default())).collect(),
            None,
            true,
            None,
        )?;
        // 单条身份有歧义时仍返回其余已验证条目。只对实际返回的位置逐项复核。
        let mut errors: BTreeMap<_, _> = rows
            .unresolved
            .iter_mut()
            .map(|e| {
                e.code = "UNBOUND";
                (e.stable_id.clone(), e)
            })
            .collect();
        let mut query = proof.query.clone();
        for kind in [TargetKind::File, TargetKind::Folder] {
            query.kind = kind;
            let scope = query.scope(&proof.scan.root.1)?;
            for row in &proof.scan.view.records {
                if (row.kind == "file") != (kind == TargetKind::File)
                    || !references::visible(row, prefs)
                {
                    continue;
                }
                for id in std::iter::once(&row.id)
                    .chain(proof.scan.aliases.get(&row.id).into_iter().flatten())
                {
                    if let Some(e) = errors.get_mut(record_identity(&scope, id).as_str()) {
                        e.code = if row.state == "missing" {
                            "NOT_FOUND"
                        } else {
                            "AMBIGUOUS"
                        };
                        proof.wanted.remove(&row.id);
                    }
                }
            }
        }
        Ok((rows, proof))
    }
}

pub(super) struct CollectionRecord<'a> {
    pub(super) id: &'a str,
    pub(super) aliases: &'a [String],
}

impl BatchProof {
    #[cfg(test)]
    pub(super) fn wait_for_change(&self) {
        assert!(self
            .scan
            .catalog
            .wait_for_change(std::time::Duration::from_secs(5)));
        assert!(self.scan.catalog.dirty());
    }
    pub(super) fn collection_records(
        &self,
        prefs: &HubFileDisplayPrefs,
    ) -> Result<BTreeMap<String, CollectionRecord<'_>>> {
        let mut q = self.query.clone();
        let mut map = BTreeMap::new();
        for kind in [TargetKind::File, TargetKind::Folder] {
            q.kind = kind;
            let scope = q.scope(&self.scan.root.1)?;
            for row in &self.scan.view.records {
                if row.state == "present"
                    && self.wanted.contains(&row.id)
                    && (row.kind == "file") == (kind == TargetKind::File)
                    && references::visible(row, prefs)
                {
                    let aliases = self
                        .scan
                        .aliases
                        .get(&row.id)
                        .map(Vec::as_slice)
                        .unwrap_or_default();
                    for id in std::iter::once(&row.id).chain(aliases) {
                        map.insert(
                            record_identity(&scope, id),
                            CollectionRecord {
                                id: &row.id,
                                aliases,
                            },
                        );
                    }
                }
            }
        }
        Ok(map)
    }
}

impl HubProjectCanvasMeta {
    pub(super) fn has_saved_reference(
        &self,
        space: &str,
        project: &str,
        folder: &str,
        kind: TargetKind,
        id: &str,
    ) -> bool {
        self.free_cards.iter().any(|c| {
            c.kind == "reference"
                && c.reference.as_ref().is_some_and(|e| {
                    let t = &e.target;
                    t.kind == kind
                        && t.stable_id == id
                        && t.space_id == space
                        && t.project_id == project
                        && t.folder_id == folder
                })
        })
    }
}

// 只合并单一在位、经句柄核准的记录。失联项仍以原编号分别报告。
impl TodoTargets {
    fn merge_todo_aliases(&mut self) {
        let mut merged: BTreeMap<_, TodoEntry> = BTreeMap::new();
        for mut row in std::mem::take(&mut self.entries) {
            if let Some(primary) = row.current_stable_id.take() {
                row.alias_ids
                    .push(std::mem::replace(&mut row.stable_id, primary));
            }
            match merged.entry((row.kind, row.stable_id.clone())) {
                std::collections::btree_map::Entry::Vacant(slot) => {
                    slot.insert(row);
                }
                std::collections::btree_map::Entry::Occupied(mut slot) => {
                    let group = slot.get_mut();
                    group.todo_ids.append(&mut row.todo_ids);
                    group.alias_ids.append(&mut row.alias_ids);
                    group.open_count += row.open_count;
                }
            }
        }
        self.entries = merged.into_values().collect();
    }
}

impl BatchProof {
    // 仅用于否决重复添加。没有新选择时不要求读取失联附件，也不重新绑定旧件。
    pub(in super::super) fn check_todo_attachments(&self, items: &[TodoTarget]) -> Result<()> {
        let ids: BTreeSet<_> = items
            .iter()
            .filter(|t| t.folder_id == self.query.folder_id)
            .map(|t| &t.stable_id)
            .collect();
        if ids.len() < 2 {
            return Ok(());
        }
        let scope = self.query.scope(&self.scan.root.1)?;
        for (record, aliases) in &self.scan.aliases {
            if self.wanted.contains(record)
                && std::iter::once(record)
                    .chain(aliases)
                    .filter(|id| ids.contains(&record_identity(&scope, id)))
                    .nth(1)
                    .is_some()
            {
                return Err(Error::Query {
                    code: "INVALID_INPUT",
                });
            }
        }
        Ok(())
    }
}
