use super::*;
#[cfg(test)]
thread_local! {pub(super) static INTERRUPT:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
impl Row {
    pub(super) fn library(&self) -> Result<HubLibraryItem> {
        let Body::Library {
            code,
            date,
            source_org,
        } = &self.body
        else {
            return Err(invalid());
        };
        if !date.is_empty() && weave_app::library::standard_day(date).is_none() {
            return Err(invalid());
        }
        serde_json::from_value(serde_json::json!({"id":uuid(),"title":self.title,"typeId":"type-standards","date":date,"code":code,"sourceOrg":source_org})).map_err(|_|invalid())
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportQuery {
    space_id: String,
    expected_revision: u64,
    text: String,
    #[serde(default)]
    role_mappings: BTreeMap<String, String>,
    project_id: Option<String>,
}
pub(super) struct Mapping {
    roles: BTreeMap<String, String>,
    project: Option<String>,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Apply {
    preview_id: String,
    keep_both: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Applied {
    pub state: HubState,
    pub package_id: String,
    pub already_imported: bool,
}

fn existing(st: &HubState, r: &Row) -> Option<String> {
    let title = r.title.trim().to_lowercase();
    let same = |v: &str| v.trim().to_lowercase() == title;
    match &r.body {
        Body::Task { .. } => st
            .todos
            .iter()
            .find(|v| same(&v.title))
            .map(|v| v.title.clone()),
        Body::Project { code, .. } => st
            .projects
            .iter()
            .find(|v| same(&v.name) || !code.is_empty() && code == &v.code)
            .map(|v| v.name.clone()),
        Body::Knowledge { .. } => st
            .knowledge_pages
            .iter()
            .find(|v| v.trashed_at.is_none() && same(&v.title))
            .map(|v| v.title.clone()),
        Body::Library { code, .. } => st
            .library_items
            .iter()
            .find(|v| same(&v.title) || !code.is_empty() && code == &v.code)
            .map(|v| v.title.clone()),
    }
}
impl Envelope {
    fn review(&self, st: &HubState, map: &Mapping) -> Result<Preview> {
        let p = &self.package;
        let mut preview = p.preview();
        if let Some(pending) = st.handoff.pending.get(&p.package_id) {
            if self.checksum != pending.record.checksum
                || !map.roles.is_empty()
                || map.project.is_some()
            {
                return Err(conflict());
            }
            preview.recover_export = true;
            return Ok(preview);
        }
        if st
            .handoff
            .suspended(&p.package_id)
            .is_some_and(|r| r.checksum != self.checksum)
        {
            return Err(conflict());
        }
        if let Some(old) = st.handoff.records.get(&p.package_id) {
            if old.sent || old.checksum != self.checksum {
                return Err(conflict());
            }
            preview.already_imported = true;
        }
        if let Some(id) = &p.receipt_for {
            if !st.handoff.records.get(id).is_some_and(|r| {
                r.sent
                    && r.kind != Mode::Receipt
                    && Some(&r.checksum) == p.receipt_checksum.as_ref()
            }) {
                return Err(base_err());
            }
        }
        let base = p
            .base_package_id
            .as_deref()
            .map(|id| {
                let r = if preview.already_imported {
                    st.handoff.records.get(id).ok_or_else(base_err)?
                } else {
                    st.handoff.baseline(id, false)?
                };
                if Some(&r.checksum) != p.base_checksum.as_ref() {
                    return Err(base_err());
                }
                Ok(r)
            })
            .transpose()?;
        if p.kind == Mode::Delta && p.rows.is_empty() && p.removed.is_empty() {
            return Err(invalid());
        }
        let projects = relationships::Projects::review(st, p, base);
        let extra = if preview.already_imported {
            vec![]
        } else {
            projects.companions(st, p)?
        };
        if let Some(id) = &map.project {
            if !st.projects.iter().any(|p| &p.id == id)
                || !p.rows.iter().chain(&extra).any(|r| r.kind() == Kind::Task)
            {
                return Err(invalid());
            }
        }
        let mut roles = BTreeSet::new();
        let mut manifest = base
            .map(|r| {
                r.links
                    .iter()
                    .map(|(k, l)| (k, l.kind))
                    .collect::<BTreeMap<_, _>>()
            })
            .unwrap_or_default();
        for k in &p.removed {
            if manifest.remove(k).is_none() {
                return Err(base_err());
            }
        }
        for row in &p.rows {
            if manifest
                .insert(&row.key, row.kind())
                .is_some_and(|k| k != row.kind())
            {
                return Err(base_err());
            }
        }
        if manifest.len() > ITEM_LIMIT {
            return Err(limit());
        }
        if p.kind == Mode::Full && !manifest.values().any(|k| *k == Kind::Task) {
            return Err(invalid());
        }
        let mut unmapped = false;
        for (index, row) in p.rows.iter().chain(&extra).enumerate() {
            if let Body::Task {
                role, project_key, ..
            } = &row.body
            {
                if let Some(role) = role {
                    roles.insert(role);
                }
                if let Some(k) = project_key {
                    if manifest.get(k) != Some(&Kind::Project) {
                        return Err(base_err());
                    }
                }
            }
            let prior = base.and_then(|r| r.links.get(&row.key));
            let (change, title) = if index >= p.rows.len() {
                (
                    "conflict",
                    prior.and_then(|link| link.current(st)).map(|v| v.0),
                )
            } else if let Some(prior) = prior {
                if prior.source_hash == digest(row)? {
                    return Err(base_err());
                }
                match prior.current(st) {
                    Some((title, hash)) if hash == prior.local_hash => ("changed", Some(title)),
                    current => ("conflict", current.map(|c| c.0)),
                }
            } else if let Some(v) = existing(st, row) {
                ("conflict", Some(v))
            } else {
                ("added", None)
            };
            let mut item = row.item(change, title);
            if let Some(link) = prior {
                item.attach_local(st, link)
            }
            if let Body::Task {
                role, project_key, ..
            } = &row.body
            {
                let old = prior.and_then(|v| v.mapping.as_ref());
                item.local_assignee_id = role
                    .as_ref()
                    .and_then(|r| map.roles.get(r))
                    .cloned()
                    .or_else(|| {
                        old.filter(|m| m.role == *role)?
                            .contact
                            .clone()
                            .filter(|id| st.contact(id).is_ok())
                    });
                projects.assign(
                    st,
                    &mut item,
                    old,
                    project_key.as_deref(),
                    map.project.as_deref(),
                    preview.already_imported,
                )?;
                if old.is_some_and(|m| {
                    m.contact != item.local_assignee_id
                        || m.project.as_ref().map(|x| &x.0) != item.local_project_id.as_ref()
                }) {
                    item.change = "conflict";
                }
                unmapped |= role.is_some() && item.local_assignee_id.is_none();
            }
            preview.items.push(item);
        }
        for (role, id) in &map.roles {
            if !roles.contains(role) {
                return Err(invalid());
            }
            st.contact(id)?;
        }
        if unmapped {
            preview.warnings.push("UNMAPPED_ROLES")
        }
        if let Some(base) = base {
            preview.add_removals(st, base, &p.removed);
        }
        Ok(preview)
    }
}

impl Row {
    fn write(
        &self,
        st: &mut HubState,
        prior: Option<&Link>,
        links: &BTreeMap<String, Link>,
        item: &Item,
    ) -> Result<Link> {
        let now = now_ms();
        let id = prior.map(|p| p.id.clone()).unwrap_or_else(uuid);
        let created_at = prior.map_or(now, |v| v.created_at);
        let mut mapping = None;
        match &self.body {
            Body::Project {
                code,
                project_type,
                start_date,
                due_date,
            } => {
                let mut p = Desktop::new_project(
                    st,
                    HubProjectCreateInput {
                        name: self.title.clone(),
                        code: code.clone(),
                        project_type: Some(project_type.clone()),
                        start_date: start_date.clone(),
                        due_date: due_date.clone(),
                        ..Default::default()
                    },
                )?;
                if let Some(v) = st.projects.iter_mut().find(|v| v.id == id) {
                    v.name = p.name;
                    v.code = p.code;
                    v.project_type = p.project_type;
                    v.start_date = p.start_date;
                    v.due_date = p.due_date;
                    v.updated_at = now;
                } else {
                    p.id = id.clone();
                    p.created_at = created_at;
                    st.timeline
                        .push(activity::Snapshot::created(&p, st.revision + 1));
                    st.projects.push(p);
                }
            }
            Body::Knowledge { content } => {
                if let Some(v) = st.knowledge_pages.iter_mut().find(|v| v.id == id) {
                    v.remember("交接更新前");
                    v.title = self.title.clone();
                    v.content = content.clone();
                    v.updated_at = now;
                } else {
                    st.knowledge_pages.push(HubKnowledgePage {
                        id: id.clone(),
                        title: self.title.clone(),
                        content: content.clone(),
                        created_at,
                        updated_at: now,
                        ..Default::default()
                    })
                }
            }
            Body::Library { .. } => {
                let mut lib = self.library()?;
                lib.id = id.clone();
                lib.created_at = created_at;
                lib.updated_at = now;
                if let Some(v) = st.library_items.iter_mut().find(|v| v.id == id) {
                    *v = lib
                } else {
                    st.library_items.push(lib)
                }
            }
            Body::Task {
                task_kind,
                priority,
                completed,
                progress,
                start_date,
                due_date,
                role,
                project_key,
                subtasks,
                ..
            } => {
                let mut t = HubTodo::new(now);
                t.id = id.clone();
                t.created_at = created_at;
                t.title = self.title.clone();
                t.kind = task_kind.clone();
                t.priority = priority.clone();
                t.completed = *completed;
                t.progress = *progress;
                t.start_date = start_date.clone();
                t.due_date = due_date.clone();
                t.assignee_contact_id = item.local_assignee_id.clone();
                t.project_id = match (&item.local_project_id, project_key) {
                    (Some(p), _) => Some(p.clone()),
                    (_, Some(k)) => Some(links.get(k).ok_or_else(base_err)?.id.clone()),
                    _ => None,
                };
                mapping = Some(LocalMapping {
                    explicit_project: Some(item.explicit_project),
                    role: role.clone(),
                    contact: t.assignee_contact_id.clone(),
                    source_project: project_key.clone(),
                    project: t
                        .project_id
                        .as_ref()
                        .map(|id| {
                            st.projects
                                .iter()
                                .find(|p| p.id == *id)
                                .map(|p| (p.id.clone(), p.created_at))
                                .ok_or_else(base_err)
                        })
                        .transpose()?,
                });
                t.subtasks = subtasks
                    .iter()
                    .map(|step| HubSubtask {
                        id: uuid(),
                        title: step.title.clone(),
                        done: step.done,
                    })
                    .collect();
                todo_details::validate_documents(std::slice::from_mut(&mut t))?;
                if let Some(v) = st.todos.iter_mut().find(|v| v.id == id) {
                    *v = t
                } else {
                    st.todos.push(t)
                }
            }
        }
        let mut l = Link {
            mapping,
            kind: self.kind(),
            id,
            created_at,
            source_hash: digest(self)?,
            local_hash: String::new(),
            files: vec![],
        };
        l.local_hash = l.current(st).ok_or_else(invalid)?.1;
        Ok(l)
    }
}
impl Desktop {
    pub fn hub_handoff_import_preview(&self, s: &str, q: ImportQuery) -> Result<Preview> {
        let st = state(self, s, &q.space_id, q.expected_revision)?;
        let env = Envelope::decode(&q.text)?;
        if st
            .handoff
            .pending
            .get(&env.package.package_id)
            .is_some_and(|p| p.bytes_hash != sha256_hex(q.text.as_bytes()))
        {
            return Err(conflict());
        }
        let mapping = Mapping {
            roles: q.role_mappings,
            project: q.project_id,
        };
        let p = env.review(&st, &mapping)?;
        let mut inner = self.active(s)?;
        if inner.store()?.current()?.active_id != q.space_id
            || self.load_hub_state_raw(&q.space_id)?.revision != q.expected_revision
        {
            return Err(stale());
        }
        inner.window(&self.label)?.handoff = Some(Arc::new(Ticket {
            session: s.into(),
            space: q.space_id,
            revision: q.expected_revision,
            preview: p.clone(),
            checksum: env.checksum.clone(),
            intent: Intent::Receive {
                package: env,
                mapping,
            },
        }));
        Ok(p)
    }
    pub fn hub_handoff_apply(&self, s: &str, input: Apply, g: HubWriteGuard) -> Result<Applied> {
        let (mut inner, space) = self.active_space_for_write(s)?;
        let mut st = self.load_hub_state_raw(&space)?;
        let (hash, prior) = operation(&st, &g, "handoff.apply", &input)?;
        let paths = self.load_private_paths(&space)?;
        if let Some(x) = prior {
            return Ok(Applied {
                state: self.hydrate_state(st, &paths),
                package_id: x.package_id,
                already_imported: true,
            });
        }
        let ticket = inner
            .window(&self.label)?
            .handoff
            .clone()
            .ok_or_else(stale)?;
        ticket.check(s, &st, &input.preview_id)?;
        let Intent::Receive {
            package: env,
            mapping,
        } = &ticket.intent
        else {
            return Err(invalid());
        };
        let mut review = env.review(&st, mapping)?;
        review.preview_id = input.preview_id;
        if ticket.preview != review {
            return Err(stale());
        }
        let p = &env.package;
        if review.recover_export {
            self.confirm_dispatch(&mut st, &p.package_id, &g, hash)?;
            inner.window(&self.label)?.handoff = None;
            return Ok(Applied {
                state: self.hydrate_state(st, &paths),
                package_id: p.package_id.clone(),
                already_imported: false,
            });
        }
        if review.already_imported {
            return Ok(Applied {
                state: self.hydrate_state(st, &paths),
                package_id: p.package_id.clone(),
                already_imported: true,
            });
        }
        if !input.keep_both && review.items.iter().any(|i| i.change == "conflict") {
            return Err(fault("HANDOFF_CONFLICT"));
        }
        let old = st.clone();
        let mut links = p
            .base_package_id
            .as_ref()
            .map(|id| st.handoff.records[id].links.clone())
            .unwrap_or_default();
        for k in &p.removed {
            links.remove(k);
        }
        let mut hold = pending::Journal::begin(self, &st, &p.package_id)?;
        let base = p
            .base_package_id
            .as_ref()
            .and_then(|id| old.handoff.records.get(id));
        let extra = relationships::Projects::review(&old, p, base).companions(&old, p)?;
        let mut rows = p
            .rows
            .iter()
            .chain(&extra)
            .zip(&review.items)
            .collect::<Vec<_>>();
        rows.sort_by_key(|(r, _)| r.kind() != Kind::Project);
        for (row, i) in rows {
            let prior = links.get(&row.key).filter(|_| i.change == "changed");
            let mut link = row.write(&mut st, prior, &links, i)?;
            if extra.iter().any(|r| r.key == row.key) {
                let retained = links.get(&row.key).ok_or_else(base_err)?;
                link.source_hash.clone_from(&retained.source_hash);
                link.files.clone_from(&retained.files);
                for file in &link.files {
                    file.verify(self, &space)?;
                }
            } else if let Body::Task { attachments, .. } = &row.body {
                for file in attachments {
                    let bytes = BASE64_STANDARD.decode(&file.data).map_err(|_| invalid())?;
                    let mut asset = Asset {
                        info: file.info.clone(),
                        package_id: p.package_id.clone(),
                        object_id: String::new(),
                    };
                    asset.object_id = if let Some(saved) = st
                        .handoff
                        .suspended(&p.package_id)
                        .and_then(|r| r.links.get(&row.key))
                        .and_then(|v| {
                            v.files
                                .iter()
                                .find(|a| a.info == asset.info && a.package_id == p.package_id)
                        }) {
                        match saved
                            .scope(self, &st.space_id)
                            .read_handoff(&saved.object_id)
                        {
                            Ok(old) if old == bytes => saved.object_id.clone(),
                            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                                hold.write(&asset, &st, &bytes)?
                            }
                            _ => return Err(fault("HANDOFF_CHECKSUM")),
                        }
                    } else {
                        hold.write(&asset, &st, &bytes)?
                    };
                    link.files.push(asset);
                }
            }
            if row.kind() == Kind::Task {
                st.handoff
                    .tasks
                    .entry(link.source_hash.clone())
                    .or_insert_with(|| {
                        let mut snapshot = row.clone();
                        if let Body::Task { attachments, .. } = &mut snapshot.body {
                            for file in attachments {
                                file.data = String::new();
                            }
                        }
                        snapshot
                    });
            }
            links.insert(row.key.clone(), link);
        }
        st.check_schedule_edits()?;
        st.refresh_progress()?;
        standards::validate(&st.library_items)?;
        for row in p.rows.iter().chain(&extra) {
            let link = links.get_mut(&row.key).ok_or_else(invalid)?;
            link.local_hash = link.current(&st).ok_or_else(invalid)?.1;
        }
        st.handoff.records.insert(
            p.package_id.clone(),
            Record {
                sent: false,
                kind: p.kind,
                base_package_id: p.base_package_id.clone(),
                receipt_for: p.receipt_for.clone(),
                checksum: env.checksum.clone(),
                created_at: now_ms(),
                links,
                changed: p.rows.iter().chain(&extra).map(|r| r.key.clone()).collect(),
            },
        );
        record(
            &mut st,
            &g,
            hash,
            Outcome {
                package_id: p.package_id.clone(),
                file_name: None,
                already_imported: false,
            },
        );
        old.handoff.register_legacy(self, &space)?;
        let (backup, hash) = self.create_backup_with_digest(&space, old, Some("交接导入前"))?;
        st.handoff.checkpoint(
            backup.id,
            hash,
            p.package_id.clone(),
            g.operation_id.clone(),
        );
        #[cfg(test)]
        if INTERRUPT.take() {
            std::mem::forget(hold);
            return Err(WorkspaceError::StorageError.into());
        }
        hold.verify()?;
        self.persist_hub_state(&mut st)?;
        hold.committed();
        inner.window(&self.label)?.handoff = None;
        Ok(Applied {
            state: self.hydrate_state(st, &paths),
            package_id: p.package_id.clone(),
            already_imported: false,
        })
    }
}
