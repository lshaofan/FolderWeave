use super::*;

struct Prepared {
    permit: std::sync::Weak<()>,
    issue: Issued,
    dest: Option<Grant>,
    rows: Vec<(Choice, Source)>,
}

impl Desktop {
    fn prepare_import(
        &self,
        s: &str,
        guard: &HubWriteGuard,
        input: &Input,
    ) -> Result<Option<Prepared>> {
        let (mut inner, space) = self.active_space_for_write(s)?;
        if space != guard.space_id {
            return Err(WorkspaceError::StaleSession.into());
        }
        let st = self.load_hub_state_raw(&space)?;
        if st.operations.contains_key(&guard.operation_id) {
            return Ok(None);
        }
        check(&st, &guard.space_id, guard.expected_revision)?;
        let picks = &inner.window(&self.label)?.library_picks;
        let permit = Arc::downgrade(&picks.epoch);
        let issue = picks
            .issued
            .as_ref()
            .filter(|v| v.id == input.preview_id)
            .ok_or_else(stale)?
            .clone();
        issue.root.validate(&issue.root.id, &st)?;
        let dest = if let Some(id) = &input.managed_pick_id {
            let d = picks.managed.as_ref().ok_or_else(|| fault("UNBOUND"))?;
            d.validate(id, &st)?;
            if d.path.starts_with(&issue.root.path) || issue.root.path.starts_with(&d.path) {
                return Err(fault("DIRECTORY_OVERLAP"));
            }
            Some(d.clone())
        } else {
            None
        };
        drop(inner);
        if input.items.is_empty() || input.items.len() > 100 || input.project_ids.len() > 100 {
            return Err(invalid());
        }
        if input
            .project_ids
            .iter()
            .any(|id| !st.projects.iter().any(|p| p.id == *id))
        {
            return Err(fault("NOT_FOUND"));
        }
        let types = categories(&st);
        let mut rows = Vec::new();
        let mut selected = BTreeSet::new();
        let mut modes = BTreeMap::new();
        for c in &input.items {
            if !selected.insert(c.row_id.clone())
                || c.title.trim().is_empty()
                || c.title.len() > 1024
                || c.code.len() > 256
                || c.title.contains(char::is_control)
                || c.code.contains(char::is_control)
                || !types.iter().any(|t| t.id == c.type_id)
                || !matches!(c.storage_mode.as_str(), "managed_copy" | "reference")
            {
                return Err(invalid());
            }
            let file = issue.files.get(&c.row_id).ok_or_else(invalid)?;
            if modes
                .insert(file.digest.clone(), c.storage_mode.clone())
                .is_some_and(|prior| prior != c.storage_mode)
            {
                return Err(fault("STORAGE_MODE_CONFLICT"));
            }
            rows.push((c.clone(), file.clone()));
        }
        // 取消勾选重复项只跳过新建，不丢掉已选择内容的另一来源。
        for (id, file) in &issue.files {
            if !selected.contains(id) && modes.contains_key(&file.digest) {
                let mut c = rows
                    .iter()
                    .find(|(_, f)| f.digest == file.digest)
                    .unwrap()
                    .0
                    .clone();
                c.row_id = id.clone();
                rows.push((c, file.clone()));
            }
        }
        if rows.iter().map(|(_, f)| f.size).sum::<u64>() > 128 * 1024 * 1024 {
            return Err(fault("LIBRARY_LIMIT"));
        }
        for (_, f) in &rows {
            f.verify(&issue.root.path, &issue.root.key, || {
                permit.strong_count() > 0
            })
            .map_err(|_| fault("SOURCE_CHANGED"))?;
        }
        Ok(Some(Prepared {
            permit,
            issue,
            dest,
            rows,
        }))
    }
    pub fn hub_library_import_apply(
        &self,
        s: &str,
        input: Input,
        guard: HubWriteGuard,
    ) -> Result<Reply> {
        let op = guard.operation_id.clone();
        let prepared = self.prepare_import(s, &guard, &input)?;
        #[cfg(test)]
        crate::session::workbench_hub::tests::reads::after_io();
        let mut published = false;
        let state = self
            .guarded_hub_write(
                s,
                guard,
                "library_import",
                input,
                |_, _| Ok(vec![]),
                |st, input, _| {
                    let Prepared {
                        permit,
                        issue,
                        dest,
                        rows,
                    } = prepared.ok_or_else(stale)?;
                    if permit.strong_count() == 0 {
                        return Err(stale());
                    }
                    for (_, file) in &rows {
                        file.recheck(&issue.root.path, &issue.root.key)
                            .map_err(|_| fault("SOURCE_CHANGED"))?;
                    }
                    let mut paths = self.all_private_paths(&st.space_id)?;
                    st.library_import.scope_grants(&mut paths);
                    let mut ids: BTreeMap<_, _> = st
                        .library_import
                        .records
                        .iter()
                        .map(|(id, r)| (r.digest.clone(), id.clone()))
                        .collect();
                    let mut receipts = Vec::new();
                    let mut todo = BTreeMap::<String, Vec<Source>>::new();
                    let now = now_ms();
                    st.library_types = categories(st);
                    let mut checked = BTreeSet::new();
                    for (choice, file) in rows {
                        let mut status = "unchanged";
                        let id = ids
                            .entry(file.digest.clone())
                            .or_insert_with(|| {
                                let id = Uuid::new_v4().to_string();
                                st.library_items.push(HubLibraryItem {
                                    id: id.clone(),
                                    title: choice.title.trim().into(),
                                    type_id: choice.type_id.clone(),
                                    code: choice.code.trim().into(),
                                    subcategory: String::new(),
                                    effective_date: String::new(),
                                    expiry_date: String::new(),
                                    superseded_by_id: String::new(),
                                    date: String::new(),
                                    source_org: String::new(),
                                    region: String::new(),
                                    validity: default_validity(),
                                    tags: vec![],
                                    notes: String::new(),
                                    storage_mode: default_storage_mode(),
                                    attached_file_name: file.parts.last().cloned(),
                                    project_ids: vec![],
                                    created_at: now,
                                    updated_at: now,
                                });
                                st.library_import.records.insert(
                                    id.clone(),
                                    Record {
                                        created_at: now,
                                        digest: file.digest.clone(),
                                        sources: vec![],
                                        managed: None,
                                    },
                                );
                                status = "created";
                                id
                            })
                            .clone();
                        let item = st
                            .library_items
                            .iter_mut()
                            .find(|v| v.id == id)
                            .ok_or_else(stale)?;
                        let record = st.library_import.records.get_mut(&id).ok_or_else(stale)?;
                        let mut linked = false;
                        for project in &input.project_ids {
                            if !item.project_ids.contains(project) {
                                item.project_ids.push(project.clone());
                                linked = true
                            }
                        }
                        if !record.sources.iter().any(|src| {
                            src.key == issue.root.key
                                && src.file == file
                                && paths.get(&src.path_id) == Some(&issue.root.path)
                        }) {
                            if record.sources.len() >= 2000 {
                                return Err(fault("LIBRARY_LIMIT"));
                            }
                            record.sources.push(Origin {
                                path_id: issue.root.entry(&id),
                                name: issue.root.name.clone(),
                                key: issue.root.key.clone(),
                                file: file.clone(),
                            });
                            paths.insert(issue.root.entry(&id), issue.root.path.clone());
                            linked = true;
                        }
                        if let Some(copy) = &record.managed {
                            if choice.storage_mode == "managed_copy" && checked.insert(id.clone()) {
                                if dest.as_ref().is_some_and(|d| d.key != copy.key) {
                                    return Err(fault("STORAGE_MODE_CONFLICT"));
                                }
                                let proof = st
                                    .library_import
                                    .proofs
                                    .get(&copy.proof_id)
                                    .ok_or_else(stale)?;
                                copy.verify(&paths, proof, Arc::new(|| true))
                                    .map_err(|_| fault("MANAGED_COPY_CHANGED"))?;
                            }
                        }
                        if choice.storage_mode == "managed_copy" && record.managed.is_none() {
                            let group = todo.entry(id.clone()).or_default();
                            linked |= group.is_empty();
                            group.push(file);
                        }
                        if linked {
                            item.updated_at = now;
                            if status == "unchanged" {
                                status = "linked"
                            }
                        }
                        receipts.push(Receipt {
                            row_id: choice.row_id,
                            item_id: id,
                            status: status.into(),
                        });
                    }
                    if !todo.is_empty() {
                        self.publish_managed(
                            st,
                            &mut paths,
                            &issue.root,
                            dest.as_ref().ok_or_else(|| fault("UNBOUND"))?,
                            todo,
                        )?;
                        published = true;
                        #[cfg(test)]
                        crate::session::workbench_hub::tests::reads::after_io();
                    }
                    // 不能仅凭时间戳和大小认领内容。混合批次还须覆盖托管期间
                    // 发生的变化，包括只保留来源而未重复创建的原件。
                    for receipt in &receipts {
                        let source = issue.files.get(&receipt.row_id).ok_or_else(stale)?;
                        source
                            .verify(&issue.root.path, &issue.root.key, || {
                                permit.strong_count() > 0
                            })
                            .map_err(|_| fault("SOURCE_CHANGED"))?;
                    }
                    let used = st.library_import.path_ids();
                    paths.retain(|id, _| !id.starts_with(RESERVED) || used.contains(id));
                    atomic_write_json(&self.hub_paths_file(&st.space_id), &paths)?;
                    st.library_import.receipts.insert(op.clone(), receipts);
                    Ok(Some(activity::Change {
                        object_kind: "library",
                        object_id: input.preview_id,
                        project_id: None,
                        reason: "import",
                    }))
                },
            )
            .map_err(|e| {
                if published {
                    fault("LIBRARY_OUTPUT_UNRECORDED")
                } else {
                    e
                }
            })?;
        let items = state
            .library_import
            .receipts
            .get(&op)
            .cloned()
            .ok_or_else(stale)?;
        Ok(Reply { state, items })
    }
    pub fn hub_library_sources(&self, s: &str, q: SourcesQuery) -> Result<Sources> {
        let mut inner = self.active(s)?;
        let permit = Arc::downgrade(&inner.window(&self.label)?.library_picks.reads);
        let space = inner.store()?.current()?.active_id;
        let mut st = self.load_hub_state_raw(&space)?;
        check(&st, &q.space_id, q.expected_revision)?;
        if !st.library_items.iter().any(|v| v.id == q.item_id) {
            return Err(fault("NOT_FOUND"));
        }
        let Some(record) = st.library_import.records.get_mut(&q.item_id) else {
            return Ok(Sources::default());
        };
        let mut paths = self.all_private_paths(&st.space_id)?;
        drop(inner);
        record.scope_grants(&q.item_id, &mut paths);
        let mut reply = Sources::default();
        let status = |r: std::result::Result<(), BrowseError>| match r {
            Ok(()) => "current",
            Err(BrowseError::VolumeOffline) => "missing",
            Err(_) => "changed",
        };
        for src in &record.sources {
            let result = paths
                .get(&src.path_id)
                .ok_or(BrowseError::VolumeOffline)
                .and_then(|path| {
                    src.file
                        .verify(path, &src.key, || permit.strong_count() > 0)
                });
            reply.sources.push(Location {
                root_name: src.name.clone(),
                rel_path: src.file.parts.clone(),
                status: status(result),
            });
        }
        if let Some(dest) = &record.managed {
            let proof = st
                .library_import
                .proofs
                .get(&dest.proof_id)
                .ok_or_else(stale)?;
            let result = dest.verify(&paths, proof, Arc::new(move || permit.strong_count() > 0));
            reply.managed = Some(Location {
                root_name: dest.name.clone(),
                rel_path: vec![dest.batch.clone(), dest.entry.clone()],
                status: status(result),
            });
        }
        check(&self.hub_state_read(s)?, &q.space_id, q.expected_revision)?;
        Ok(reply)
    }
}
