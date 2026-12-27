use super::*;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    space_id: String,
    expected_revision: u64,
    tasks: Vec<Task>,
    #[serde(default)]
    project_ids: Vec<String>,
    #[serde(default)]
    library_ids: Vec<String>,
    #[serde(default)]
    knowledge_ids: Vec<String>,
    base_package_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Task {
    todo_id: String,
    role: Option<String>,
    #[serde(default, deserialize_with = "todo_details::nullable")]
    due_date: Option<Option<String>>,
    #[serde(default)]
    attachment_ids: Vec<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReceiptQuery {
    space_id: String,
    expected_revision: u64,
    package_id: String,
}
pub(super) enum Selection {
    Send(Query),
    Receipt(ReceiptQuery),
}
pub(super) struct Prepared {
    pub env: Envelope,
    pub preview: Preview,
    pub links: BTreeMap<String, Link>,
    pub files: files::Files,
}
fn row_key(st: &HubState, kind: Kind, id: &str, created: u64) -> Result<String> {
    digest(("handoff-v1", &st.space_id, kind, id, created))
}
fn missing() -> Error {
    fault("NOT_FOUND")
}
fn task(
    h: &Desktop,
    s: &str,
    st: &HubState,
    files: &mut files::Files,
    public: &dyn Fn(&str) -> String,
    t: &HubTodo,
    q: &Task,
) -> Result<Body> {
    let mut attachments = vec![];
    if q.attachment_ids.len() > 32 {
        return Err(limit());
    }
    let key = row_key(st, Kind::Task, &t.id, t.created_at)?;
    for id in &q.attachment_ids {
        let target = t
            .attachments
            .iter()
            .chain(t.target.iter())
            .find(|a| &a.stable_id == id)
            .ok_or_else(restricted)?;
        if Some(&target.project_id) != t.project_id.as_ref() {
            return Err(restricted());
        }
        let (name, bytes) = files.fetch(h, s, st, target, public)?;
        let info = Attachment {
            id: digest((&key, id))?,
            name,
            size: bytes.len(),
            sha256: sha256_hex(&bytes),
        };
        attachments.push(File {
            info,
            data: BASE64_STANDARD.encode(bytes),
        });
    }
    attachments.sort_by(|a, b| a.info.id.cmp(&b.info.id));
    Ok(task_details(
        t,
        q.role.clone(),
        q.due_date.clone().unwrap_or_else(|| t.due_date.clone()),
        None,
        attachments,
    ))
}
pub(super) fn task_details(
    t: &HubTodo,
    role: Option<String>,
    due_date: Option<String>,
    project_key: Option<String>,
    attachments: Vec<File>,
) -> Body {
    Body::Task {
        task_kind: t.kind.clone(),
        priority: t.priority.clone(),
        completed: t.completed,
        progress: t.progress,
        start_date: t.start_date.clone(),
        due_date,
        role,
        project_key,
        subtasks: t
            .subtasks
            .iter()
            .map(|s| Step {
                title: s.title.clone(),
                done: s.done,
            })
            .collect(),
        attachments,
    }
}
impl Selection {
    pub(super) fn build(
        &self,
        h: &Desktop,
        s: &str,
        st: &HubState,
        id: String,
    ) -> Result<Prepared> {
        let mut files = files::Files::default();
        let mut links = BTreeMap::new();
        let mut package = Package {
            package_id: id,
            kind: Mode::Full,
            base_package_id: None,
            base_checksum: None,
            receipt_for: None,
            receipt_checksum: None,
            rows: vec![],
            removed: vec![],
        };
        let mut base = None;
        match self {
            Self::Receipt(q) => {
                let r = st
                    .handoff
                    .records
                    .get(&q.package_id)
                    .filter(|r| !r.sent && r.kind != Mode::Receipt)
                    .ok_or_else(base_err)?;
                package.kind = Mode::Receipt;
                package.receipt_for = Some(q.package_id.clone());
                package.receipt_checksum = Some(r.checksum.clone());
            }
            Self::Send(q) => {
                if q.tasks.len() + q.project_ids.len() + q.knowledge_ids.len() + q.library_ids.len()
                    > ITEM_LIMIT
                {
                    return Err(limit());
                }
                if let Some(id) = &q.base_package_id {
                    let r = st.handoff.baseline(id, true)?;
                    package.kind = Mode::Delta;
                    package.base_package_id = Some(id.clone());
                    package.base_checksum = Some(r.checksum.clone());
                    base = Some(r);
                } else if q.tasks.is_empty() {
                    return Err(invalid());
                }
                let projects = st.projects.iter().collect::<Vec<_>>();
                let selected = projects.iter().map(|p| p.id.as_str()).collect();
                let secrets = reports::hidden_member_values(st, &selected)?;
                let (_, check) = reports::scope_checker(st, &projects, secrets, "");
                let public = |v: &str| check(v, reports::Exposure::Text);
                let mut total = 0;
                let mut push = |id: &str, created: u64, title: &str, body: Body| -> Result<()> {
                    let mut row = Row {
                        key: String::new(),
                        title: title.to_owned(),
                        body,
                    };
                    row.key = row_key(st, row.kind(), id, created)?;
                    let encoded = serde_json::to_vec(&row).map_err(|_| invalid())?;
                    total += encoded.len();
                    if total > PACKAGE_LIMIT {
                        return Err(limit());
                    }
                    let hash = sha256_hex(&encoded);
                    let changed = base
                        .and_then(|r| r.links.get(&row.key))
                        .is_none_or(|v| v.source_hash != hash);
                    let link = Link {
                        mapping: None,
                        kind: row.kind(),
                        id: id.to_owned(),
                        created_at: created,
                        source_hash: hash,
                        local_hash: String::new(),
                        files: vec![],
                    };
                    if links.insert(row.key.clone(), link).is_some() {
                        return Err(invalid());
                    }
                    if changed {
                        package.rows.push(row)
                    }
                    Ok(())
                };
                for id in &q.project_ids {
                    let p = st
                        .projects
                        .iter()
                        .find(|p| &p.id == id)
                        .ok_or_else(missing)?;
                    let visible = |k: &str| {
                        st.prefs
                            .field_labels
                            .get(k)
                            .is_none_or(|v| v.visibility != "hidden")
                    };
                    if !visible("name") {
                        return Err(restricted());
                    }
                    push(
                        id,
                        p.created_at,
                        &p.name,
                        Body::Project {
                            code: if visible("code") {
                                p.code.clone()
                            } else {
                                String::new()
                            },
                            project_type: if visible("projectType") {
                                p.project_type.clone()
                            } else {
                                String::new()
                            },
                            start_date: p.start_date.clone().filter(|_| visible("startDate")),
                            due_date: p.due_date.clone().filter(|_| visible("dueDate")),
                        },
                    )?;
                }
                for choice in &q.tasks {
                    let t = st
                        .todos
                        .iter()
                        .find(|t| t.id == choice.todo_id)
                        .ok_or_else(missing)?;
                    let mut body = task(h, s, st, &mut files, &public, t, choice)?;
                    if let Some(p) = &t.project_id {
                        let project = st
                            .projects
                            .iter()
                            .find(|a| &a.id == p)
                            .ok_or_else(missing)?;
                        if q.project_ids.contains(p) {
                            if let Body::Task { project_key, .. } = &mut body {
                                *project_key =
                                    Some(row_key(st, Kind::Project, p, project.created_at)?);
                            }
                        }
                    }
                    push(&t.id, t.created_at, &t.title, body)?;
                }
                for id in &q.knowledge_ids {
                    let p = st
                        .knowledge_pages
                        .iter()
                        .find(|p| &p.id == id && p.trashed_at.is_none())
                        .ok_or_else(missing)?;
                    push(
                        id,
                        p.created_at,
                        &p.title,
                        Body::Knowledge {
                            content: p.content.clone(),
                        },
                    )?;
                }
                for id in &q.library_ids {
                    let mut rows = st.library_items.iter().filter(|p| &p.id == id);
                    let p = rows.next().ok_or_else(missing)?;
                    if p.type_id != "type-standards" || rows.next().is_some() {
                        return Err(restricted());
                    }
                    push(
                        id,
                        p.created_at,
                        &p.title,
                        Body::Library {
                            code: p.code.clone(),
                            date: p.date.clone(),
                            source_org: p.source_org.clone(),
                        },
                    )?;
                }
                if let Some(r) = base {
                    package.removed = r
                        .links
                        .keys()
                        .filter(|k| !links.contains_key(*k))
                        .cloned()
                        .collect();
                }
                package.validate(Some(&check))?;
            }
        }
        let mut preview = package.preview();
        for row in &package.rows {
            let mut item = row.item(
                if base.is_some_and(|r| r.links.contains_key(&row.key)) {
                    "changed"
                } else {
                    "added"
                },
                None,
            );
            item.attach_local(st, &links[&row.key]);
            preview.items.push(item);
        }
        if let Some(r) = base {
            preview.add_removals(st, r, &package.removed);
            if preview.items.is_empty() {
                preview.warnings.push("NO_CHANGES");
                preview.can_apply = false;
            }
        }
        let env = Envelope {
            checksum: digest(&package)?,
            version: 1,
            package,
        };
        if serde_json::to_vec(&env).map_err(|_| invalid())?.len() > PACKAGE_LIMIT {
            return Err(limit());
        }
        Ok(Prepared {
            env,
            preview,
            links,
            files,
        })
    }
}
impl Preview {
    pub(super) fn add_removals(&mut self, st: &HubState, base: &Record, keys: &[String]) {
        if keys.is_empty() {
            return;
        }
        // 移出只传递来源键。双方预览均只从自己的有效记录取可公开的标题。
        let mut projects = st.projects.clone();
        for project in &mut projects {
            project.canvas_meta.prepare_share_visibility()
        }
        let selected = projects.iter().map(|p| p.id.as_str()).collect();
        let check = reports::hidden_member_values(st, &selected)
            .ok()
            .map(|private| {
                reports::scope_privacy(st, &projects.iter().collect::<Vec<_>>(), private, "").1
            });
        for key in keys {
            let link = &base.links[key];
            let title = link.current(st).and_then(|(text, _)| {
                let public = check.as_ref()?(&text);
                (!public.is_empty() && !super::wire::unsafe_text(&public, false)).then_some(public)
            });
            let mut item = Item::removed(key, link, title);
            if item.local_title.is_some() {
                item.attach_local(st, link);
            }
            self.items.push(item);
        }
    }
}
impl Item {
    pub(super) fn attach_local(&mut self, st: &HubState, link: &Link) {
        if link.kind != Kind::Task {
            return;
        }
        if let Some(t) = st
            .todos
            .iter()
            .find(|t| t.id == link.id && t.created_at == link.created_at)
        {
            self.local_task_id = Some(t.id.clone());
            self.local_project_id = t
                .project_id
                .clone()
                .filter(|id| st.projects.iter().any(|p| &p.id == id));
        }
    }
    pub(super) fn removed(key: &str, v: &Link, title: Option<String>) -> Self {
        Self {
            key: key.into(),
            kind: v.kind,
            title: title.clone().unwrap_or_default(),
            change: "removed",
            local_title: title,
            local_task_id: None,
            local_project_id: None,
            source_project_key: None,
            explicit_project: false,
            local_assignee_id: None,
            role: None,
            due_date: None,
            detail: String::new(),
            attachments: vec![],
        }
    }
}
pub(super) fn scrub(st: &mut HubState) {
    for p in &mut st.projects {
        p.canvas_meta.prepare_share_visibility()
    }
}
impl Desktop {
    pub fn hub_handoff_preview(&self, s: &str, q: Query) -> Result<Preview> {
        self.prepare_outgoing(s, Selection::Send(q))
    }
    pub fn hub_handoff_receipt_preview(&self, s: &str, q: ReceiptQuery) -> Result<Preview> {
        self.prepare_outgoing(s, Selection::Receipt(q))
    }
    fn prepare_outgoing(&self, s: &str, q: Selection) -> Result<Preview> {
        let (space, revision) = match &q {
            Selection::Send(x) => (x.space_id.clone(), x.expected_revision),
            Selection::Receipt(x) => (x.space_id.clone(), x.expected_revision),
        };
        let mut st = state(self, s, &space, revision)?;
        scrub(&mut st);
        let p = q.build(self, s, &st, uuid())?;
        let mut inner = self.active(s)?;
        if inner.store()?.current()?.active_id != space
            || self.load_hub_state_raw(&space)?.revision != revision
        {
            return Err(stale());
        }
        p.files.verify(self, s, &st, &mut inner)?;
        inner.window(&self.label)?.handoff = Some(Arc::new(Ticket {
            session: s.to_owned(),
            space,
            revision,
            preview: p.preview.clone(),
            checksum: digest((&p.env.checksum, p.files.stamp()?))?,
            intent: Intent::Send(q),
        }));
        Ok(p.preview)
    }
}
