//! 排期直接编辑原任务和项目，预览不改工作台；确认时再次核对工作台修订和依赖图。
use super::*;
use weave_app::work::schedule::{
    entry_conflicts, validate_schedule_entries, ScheduleConflict, ScheduleEntry,
};
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Kind {
    Project,
    Todo,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Patch {
    kind: Kind,
    id: String,
    #[serde(
        default,
        deserialize_with = "todo_details::nullable",
        skip_serializing_if = "Option::is_none"
    )]
    start_date: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "todo_details::nullable",
        skip_serializing_if = "Option::is_none"
    )]
    due_date: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dependencies: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    milestone: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    weight: Option<u32>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    space_id: String,
    expected_revision: u64,
    changes: Vec<Patch>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Input {
    preview_id: String,
    changes: Vec<Patch>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    preview_id: String,
    changes: Vec<Patch>,
    conflicts: Vec<ScheduleConflict>,
}
// 交换包中缺省表示旧版本未知；只有明确的空数组或 false 才能移除原排期。
#[derive(Deserialize)]
pub(super) struct Incoming {
    #[serde(default, deserialize_with = "present")]
    dependencies: Option<Vec<String>>,
    #[serde(default, deserialize_with = "present")]
    milestone: Option<bool>,
    #[serde(flatten)]
    todo: HubTodo,
}
fn present<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}
pub(super) struct Missing {
    dependencies: bool,
    milestone: bool,
}
impl Incoming {
    pub(super) fn unpack(mut self) -> (HubTodo, Missing) {
        let missing = Missing {
            dependencies: self.dependencies.is_none(),
            milestone: self.milestone.is_none(),
        };
        self.todo.dependencies = self.dependencies.unwrap_or_default();
        self.todo.milestone = self.milestone.unwrap_or_default();
        (self.todo, missing)
    }
}
impl Missing {
    pub(super) fn restore(self, todo: &mut HubTodo, old: &HubTodo) {
        if self.dependencies {
            todo.dependencies.clone_from(&old.dependencies);
        }
        if self.milestone {
            todo.milestone = old.milestone;
        }
    }
}
fn error(code: &'static str) -> Error {
    Error::Query { code }
}

fn invalid() -> Error {
    error("INVALID_INPUT")
}
fn proof(nonce: Uuid, session: &str, state: &HubState, changes: &[Patch]) -> Result<String> {
    let bytes = serde_json::to_vec(&(nonce, session, &state.space_id, state.revision, changes))
        .map_err(|_| invalid())?;
    Ok(weave_app::sha256_hex(&bytes))
}
pub(super) fn validate(projects: &[HubProject], todos: &[HubTodo]) -> Result<()> {
    if !conflicts(projects, todos)?.is_empty() {
        return Err(error("SCHEDULE_CONFLICT"));
    }
    Ok(())
}
fn conflicts(projects: &[HubProject], todos: &[HubTodo]) -> Result<Vec<ScheduleConflict>> {
    if !todos
        .iter()
        .any(|t| t.milestone || !t.dependencies.is_empty())
    {
        return Ok(vec![]);
    }
    let by_id: BTreeMap<_, _> = todos.iter().map(|t| (&t.id, t)).collect();
    if by_id.len() != todos.len() {
        return Err(invalid());
    }
    let projects: BTreeSet<_> = projects.iter().map(|p| &p.id).collect();
    let mut tasks = Vec::new();
    for t in todos {
        if t.milestone || !t.dependencies.is_empty() {
            if t.kind != "task"
                || !t.project_id.as_ref().is_some_and(|p| projects.contains(p))
                || (t.milestone && t.due_date.is_none())
                || t.dependencies.len() > 256
            {
                return Err(invalid());
            }
            let mut seen = BTreeSet::new();
            for id in &t.dependencies {
                let other = by_id.get(id).ok_or_else(invalid)?;
                if other.kind != "task" || other.project_id != t.project_id || !seen.insert(id) {
                    return Err(invalid());
                }
            }
        }
        if t.kind == "task" {
            tasks.push(ScheduleEntry {
                id: &t.id,
                start_date: t.start_date.as_deref(),
                due_date: t.due_date.as_deref(),
                dependencies: &t.dependencies,
            });
        }
    }
    validate_schedule_entries(&tasks).map_err(|_| error("PROJECT_CYCLE"))?;
    Ok(entry_conflicts(&tasks))
}
fn patch_dates(input: &Patch, start: &mut Option<String>, due: &mut Option<String>) -> Result<()> {
    if let Some(v) = &input.start_date {
        start.clone_from(v);
    }
    if let Some(v) = &input.due_date {
        due.clone_from(v);
    }
    todo_details::check_dates(start.as_deref(), due.as_deref())
}
impl HubState {
    // 输出的快照必须能通过恢复和导入的严格校验。这里仅使用从原始记录重算的冲突。
    pub(super) fn ensure_exportable_schedule(&self) -> Result<()> {
        if !self.schedule_conflicts.is_empty() {
            return Err(error("SCHEDULE_CONFLICT"));
        }
        Ok(())
    }
    // 旧工作台曾允许只填截止日的倒置排期。只沿用本次读取时原样的冲突；
    // 不信任外部提供的冲突清单，也不让另一项目的问题阻塞本次修复。
    pub(super) fn read_schedule_conflicts(&mut self) -> Result<()> {
        self.schedule_conflicts = conflicts(&self.projects, &self.todos)?;
        if self.schedule_conflicts.is_empty() {
            return Ok(());
        }
        let dated: BTreeSet<_> = self
            .todos
            .iter()
            .filter(|t| t.start_date.is_some())
            .map(|t| &t.id)
            .collect();
        if self
            .schedule_conflicts
            .iter()
            .any(|r| dated.contains(&r.successor_id))
        {
            return Err(error("SCHEDULE_CONFLICT"));
        }
        Ok(())
    }
    fn changed_conflict(&self) -> impl Fn(&ScheduleConflict) -> bool + '_ {
        let old: BTreeMap<_, _> = self
            .schedule_conflicts
            .iter()
            .map(|c| ((&c.predecessor_id, &c.successor_id), c))
            .collect();
        let dated: BTreeSet<_> = self
            .todos
            .iter()
            .filter(|t| t.start_date.is_some())
            .map(|t| &t.id)
            .collect();
        move |c| {
            dated.contains(&c.successor_id)
                || old.get(&(&c.predecessor_id, &c.successor_id)).copied() != Some(c)
        }
    }
    pub(super) fn check_schedule_edits(&mut self) -> Result<()> {
        let current = conflicts(&self.projects, &self.todos)?;
        if !current.is_empty() && current.iter().any(self.changed_conflict()) {
            return Err(error("SCHEDULE_CONFLICT"));
        }
        self.schedule_conflicts = current;
        Ok(())
    }
    pub(super) fn has_successor(&self, id: &str) -> bool {
        self.todos
            .iter()
            .any(|t| t.dependencies.iter().any(|d| d == id))
    }
    fn project_schedule(&mut self, changes: &[Patch]) -> Result<Vec<ScheduleConflict>> {
        if changes.is_empty() || changes.len() > 1000 {
            return Err(invalid());
        }
        let mut seen = BTreeSet::new();
        let now = now_ms();
        for change in changes {
            let task_only = change.dependencies.is_some()
                || change.milestone.is_some()
                || change.weight.is_some();
            if !seen.insert((change.kind, &change.id))
                || (!task_only && change.start_date.is_none() && change.due_date.is_none())
            {
                return Err(invalid());
            }
            match change.kind {
                Kind::Project => {
                    if task_only {
                        return Err(invalid());
                    }
                    let p = unique_target(self.projects.iter_mut().filter(|p| p.id == change.id))?;
                    patch_dates(change, &mut p.start_date, &mut p.due_date)?;
                    p.updated_at = now;
                }
                Kind::Todo => {
                    let t = unique_target(self.todos.iter_mut().filter(|t| t.id == change.id))?;
                    if task_only && t.kind != "task" {
                        return Err(invalid());
                    }
                    patch_dates(change, &mut t.start_date, &mut t.due_date)?;
                    if let Some(deps) = &change.dependencies {
                        t.dependencies.clone_from(deps);
                    }
                    if let Some(v) = change.milestone {
                        t.milestone = v;
                    }
                    if let Some(w) = change.weight {
                        if w > 10000 {
                            return Err(invalid());
                        }
                        t.weight = w;
                        t.weight_excluded = w == 0;
                    }
                    t.updated_at = now;
                }
            }
        }
        let mut current = conflicts(&self.projects, &self.todos)?;
        if !self.schedule_conflicts.is_empty() {
            current.retain(self.changed_conflict());
        }
        Ok(current)
    }
}
impl Desktop {
    pub fn hub_schedule_preview(&self, s: &str, q: Query) -> Result<Preview> {
        let mut inner = self.active(s)?;
        if inner.store()?.current()?.active_id != q.space_id {
            return Err(WorkspaceError::StaleSession.into());
        }
        let mut state = self.load_hub_state_raw(&q.space_id)?;
        if state.revision != q.expected_revision {
            return Err(WorkspaceError::StaleRevision.into());
        }
        let nonce = *inner
            .window(&self.label)?
            .schedule_nonce
            .get_or_insert_with(Uuid::new_v4);
        let conflicts = state.project_schedule(&q.changes)?;
        let preview_id = proof(nonce, s, &state, &q.changes)?;
        Ok(Preview {
            preview_id,
            changes: q.changes,
            conflicts,
        })
    }
    pub fn hub_schedule_apply(
        &self,
        s: &str,
        input: Input,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        self.guarded_hub_write(
            s,
            guard,
            "schedule.apply",
            input,
            |_, _| Ok(vec![]),
            |state, input, pending| {
                let Some(nonce) = pending.schedule_nonce else {
                    return Err(error("INVALID_PREVIEW"));
                };
                if proof(nonce, s, state, &input.changes)? != input.preview_id {
                    return Err(error("INVALID_PREVIEW"));
                }
                if !state.project_schedule(&input.changes)?.is_empty() {
                    return Err(error("SCHEDULE_CONFLICT"));
                }
                Ok(Some(activity::Change {
                    object_kind: "schedule",
                    object_id: input.preview_id,
                    project_id: None,
                    reason: "schedule.applied",
                }))
            },
        )
    }
}
