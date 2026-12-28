//! 成功提交时留下名称快照。它和原始回执一起留在本机，交换、备份与项目列表不传递。
use super::*;
use targets::{Selection, TodoTarget};
use weave_app::library::{local_date_ms, standard_day, standards_today};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Project,
    Stage,
    Version,
    File,
    Completion,
    Review,
    Delivery,
    Manual,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub id: String,
    pub kind: Kind,
    pub action: String,
    pub at: u64,
    pub date: String,
    pub title: String,
    pub reason: String,
    pub object_kind: String,
    pub object_id: String,
    pub revision: Option<u64>,
    pub available: bool,
    pub attachments: Vec<TodoTarget>,
    pub version_id: Option<String>,
    pub related_event_id: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::session::workbench_hub) struct Snapshot {
    project_id: String,
    project_created_at: u64,
    object_created_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(in crate::session::workbench_hub) sources: Vec<TodoTarget>,
    pub(in crate::session::workbench_hub) roots: Vec<String>,
    pub(in crate::session::workbench_hub) event: Event,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    pub space_id: String,
    pub expected_revision: u64,
    pub project_id: String,
    pub from: Option<String>,
    pub to: Option<String>,
    #[serde(default)]
    pub kinds: Vec<Kind>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Input {
    project_id: String,
    title: String,
    #[serde(default)]
    reason: String,
    date: Option<String>,
    related_event_id: Option<String>,
    #[serde(default)]
    attachments: Vec<Selection>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Today {
    pub today: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub events: Vec<Event>,
    pub today: String,
}
fn invalid() -> Error {
    Error::Query {
        code: "INVALID_INPUT",
    }
}
fn bad_date() -> Error {
    Error::Query {
        code: "DATE_UNAVAILABLE",
    }
}
pub(in crate::session::workbench_hub) fn matches_project(p: &HubProject, s: &Snapshot) -> bool {
    s.project_id == p.id && s.project_created_at == p.created_at
}

impl Snapshot {
    pub(in crate::session::workbench_hub) fn new(
        p: &HubProject,
        revision: u64,
        kind: Kind,
        action: &str,
        object_kind: &str,
        id: &str,
        title: &str,
    ) -> Self {
        Self {
            project_id: p.id.clone(),
            project_created_at: p.created_at,
            object_created_at: None,
            sources: vec![],
            roots: vec![],
            event: Event {
                id: Uuid::new_v4().to_string(),
                kind,
                action: action.into(),
                at: now_ms(),
                date: String::new(),
                title: title.into(),
                reason: String::new(),
                object_kind: object_kind.into(),
                object_id: id.into(),
                revision: Some(revision),
                available: true,
                attachments: vec![],
                version_id: None,
                related_event_id: None,
            },
        }
    }
    pub(in crate::session::workbench_hub) fn created(p: &HubProject, r: u64) -> Self {
        let mut s = Self::new(
            p,
            r,
            Kind::Project,
            "project.created",
            "project",
            &p.id,
            &p.name,
        );
        s.event.at = p.created_at;
        s
    }
    pub(in crate::session::workbench_hub) fn completed(
        p: &HubProject,
        t: &HubTodo,
        r: u64,
    ) -> Self {
        let mut s = Self::new(
            p,
            r,
            Kind::Completion,
            "todo.completed",
            "todo",
            &t.id,
            &t.title,
        );
        s.object_created_at = Some(t.created_at);
        s.event.at = t.completed_at.unwrap_or(s.event.at);
        s
    }
    pub(in crate::session::workbench_hub) fn stage(
        p: &HubProject,
        r: u64,
        action: &str,
        stage: &str,
        status: Option<&LifecycleChange>,
    ) -> Self {
        let label = match status.map(|c| c.to) {
            Some(LifecycleStatus::NotStarted) => "未开始",
            Some(LifecycleStatus::InProgress) => "进行中",
            Some(LifecycleStatus::Paused) => "已暂停",
            Some(LifecycleStatus::Completed) => "已完成",
            Some(LifecycleStatus::Cancelled) => "已取消",
            Some(LifecycleStatus::Archived) => "已归档",
            None => "",
        };
        let mut s = Self::new(p, r, Kind::Stage, action, "project", &p.id, &p.name);
        s.event.reason = if label.is_empty() {
            stage.into()
        } else {
            format!("{stage} · {label}")
        };
        s
    }
}

impl Query {
    pub(super) fn state(&self, h: &Desktop, i: &mut Inner) -> Result<HubState> {
        if i.store()?.current()?.active_id != self.space_id {
            return Err(WorkspaceError::StaleSession.into());
        }
        let st = h.load_hub_state_raw(&self.space_id)?;
        if st.revision != self.expected_revision {
            return Err(WorkspaceError::StaleRevision.into());
        }
        unique_target(st.projects.iter().filter(|p| p.id == self.project_id))?;
        if self.kinds.len() > 8
            || [&self.from, &self.to]
                .into_iter()
                .flatten()
                .any(|d| standard_day(d).is_none())
            || self
                .from
                .as_ref()
                .zip(self.to.as_ref())
                .is_some_and(|(a, b)| a > b)
        {
            return Err(invalid());
        }
        Ok(st)
    }
    fn accepts(&self, e: &Event) -> bool {
        (self.kinds.is_empty() || self.kinds.contains(&e.kind))
            && self.from.as_ref().is_none_or(|d| d <= &e.date)
            && self.to.as_ref().is_none_or(|d| d >= &e.date)
    }
}
impl Desktop {
    pub fn hub_activity_add(
        &self,
        s: &str,
        input: Input,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        self.guarded_hub_write(
            s,
            guard,
            "activity.add",
            input,
            |st, input| {
                unique_target(st.projects.iter().filter(|p| p.id == input.project_id))?;
                let mut ids = BTreeSet::new();
                if input.attachments.len() > 16
                    || input.attachments.iter().any(|x| {
                        let t = &x.target;
                        t.space_id != st.space_id
                            || t.project_id != input.project_id
                            || t.kind != targets::TargetKind::File
                            || !ids.insert(&t.stable_id)
                    })
                {
                    return Err(invalid());
                }
                Ok(input.attachments.clone())
            },
            |st, input, pending| {
                for proof in &pending.proofs {
                    proof.check_activity_files(st)?;
                }
                let p = unique_target(st.projects.iter().filter(|p| p.id == input.project_id))?;
                let title = input.title.trim();
                let reason = input.reason.trim();
                if title.is_empty()
                    || title.chars().count() > 256
                    || title.chars().any(char::is_control)
                    || reason.chars().count() > 4096
                    || reason
                        .chars()
                        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                {
                    return Err(invalid());
                }
                let mut snap = Snapshot::new(
                    p,
                    st.revision + 1,
                    Kind::Manual,
                    "manual.added",
                    "manual",
                    "",
                    title,
                );
                let e = &mut snap.event;
                e.object_id = e.id.clone();
                if let Some(d) = input.date {
                    if standard_day(&d).is_none() || d > standards_today().ok_or_else(bad_date)? {
                        return Err(invalid());
                    }
                    e.date = d;
                }
                if let Some(id) = input.related_event_id {
                    if !st
                        .timeline
                        .iter()
                        .any(|x| matches_project(p, x) && x.event.id == id)
                        && !self
                            .review_events(st, p)?
                            .iter()
                            .any(|(event, _)| event.id == id)
                    {
                        return Err(invalid());
                    }
                    e.related_event_id = Some(id);
                }
                e.attachments = input.attachments.into_iter().map(|a| a.target).collect();
                e.reason = reason.into();
                let id = e.id.clone();
                st.timeline.push(snap);
                Ok(Some(Change {
                    object_kind: "manual",
                    object_id: id,
                    project_id: Some(input.project_id),
                    reason: "manual.added",
                }))
            },
        )
    }

    pub fn hub_activity_today(&self, s: &str, q: Query) -> Result<Today> {
        let mut inner = self.active(s)?;
        q.state(self, &mut inner)?;
        Ok(Today {
            today: standards_today().ok_or_else(bad_date)?,
        })
    }

    pub fn hub_activity_read(&self, s: &str, q: Query) -> Result<View> {
        let mut inner = self.active(s)?;
        let st = q.state(self, &mut inner)?;
        self.activity_view(&st, &q, s, &mut inner)
    }

    pub(super) fn activity_view(
        &self,
        st: &HubState,
        q: &Query,
        s: &str,
        inner: &mut Inner,
    ) -> Result<View> {
        let p = unique_target(st.projects.iter().filter(|p| p.id == q.project_id))?;
        let mut access = targets::activity_access::Access::new(self, st, p, s, inner)?;
        let mut selected = vec![];
        for snapshot in st.timeline.iter().filter(|x| matches_project(p, x)) {
            let mut e = snapshot.event.clone();
            if e.date.is_empty() {
                e.date = local_date_ms(e.at).ok_or_else(bad_date)?
            }
            if !q.accepts(&e) {
                continue;
            }
            for t in snapshot.sources.iter().chain(&e.attachments) {
                access.request(t);
            }
            if e.kind == Kind::Delivery {
                if let Some(record) = st.deliveries.get(&e.object_id) {
                    record.request_activity(&mut access);
                }
            }
            selected.push((snapshot, e));
        }
        let mut events = vec![];
        for (snapshot, mut e) in selected {
            if e.object_kind == "todo" {
                e.available = st.todos.iter().any(|t| {
                    t.project_id.as_ref() == Some(&p.id)
                        && t.id == e.object_id
                        && Some(t.created_at) == snapshot.object_created_at
                });
            }
            let visible = match e.kind {
                Kind::Delivery => st
                    .deliveries
                    .get(&e.object_id)
                    .is_some_and(|record| record.visible_in_activity(&mut access)),
                Kind::File => st.transfers.get(&e.object_id).is_some_and(|batch| {
                    batch.visible_in_activity(&mut access, &p.id, &e.title, &snapshot.roots)
                }),
                _ => true,
            } && snapshot.roots.iter().all(|folder| access.root(folder))
                && snapshot
                    .sources
                    .iter()
                    .all(|target| access.target(target).is_some());
            if !visible {
                e.available = false;
                e.title = "资料不可见".into();
                e.object_id.clear();
                e.reason.clear();
                e.version_id = None;
            }
            match e.kind {
                Kind::Version => {
                    e.available &= e.action != "versions.removed"
                        && st.version_index.get(&p.id).is_some_and(|idx| {
                            idx.contains_event_target(&e.object_id, e.version_id.as_deref())
                        })
                }
                Kind::Delivery => e.available &= st.deliveries.contains_key(&e.object_id),
                Kind::File => e.available &= st.transfers.contains_key(&e.object_id),
                _ => {}
            }
            e.attachments.retain(|t| access.target(t).is_some());
            events.push(e);
        }
        if q.kinds.is_empty() || q.kinds.contains(&Kind::Review) {
            events.extend(
                self.review_events(st, p)?
                    .into_iter()
                    .map(|(e, _)| e)
                    .filter(|e| q.accepts(e)),
            );
        }
        events.sort_by(|a, b| {
            (&b.date, b.at, b.revision, &b.id).cmp(&(&a.date, a.at, a.revision, &a.id))
        });
        Ok(View {
            events,
            today: standards_today().ok_or_else(bad_date)?,
        })
    }
}
