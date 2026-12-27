//! 工作台待办和任务共用一条记录。附件只保存授权目标，不保存路径或目录修订。
use super::*;

pub(super) fn default_weight() -> u32 {
    1
}
fn invalid() -> Error {
    Error::Query {
        code: "INVALID_INPUT",
    }
}

pub(super) fn check_dates(start: Option<&str>, due: Option<&str>) -> Result<()> {
    weave_app::work::tasks::validate_date_range(start, due).map_err(|_| invalid())
}

fn valid_priority(value: &str) -> bool {
    matches!(value, "low" | "medium" | "high" | "urgent")
}

fn valid_kind(value: &str) -> bool {
    matches!(value, "todo" | "task")
}

const WEIGHT_RANGE: std::ops::RangeInclusive<u32> = 1..=10000;

// 包校验和或本地备份只说明文档可读。旧版完成标志与进度可能不一致，恢复时分别保留。
pub(super) fn validate_documents(todos: &mut [HubTodo]) -> Result<()> {
    let mut ids = BTreeSet::new();
    for todo in todos {
        // 先兼容旧档空号、重号，再按勾选子项时的写入规则核验整组。
        todo.normalize_subtask_ids();
        todo.subtasks = subtasks(std::mem::take(&mut todo.subtasks))?;
        if todo.id.trim().is_empty()
            || !ids.insert(&todo.id)
            || todo.title.trim().is_empty()
            || !valid_kind(&todo.kind)
            || !valid_priority(&todo.priority)
            || (todo.weight_excluded && (todo.weight != 0 || todo.kind != "task"))
            || (!todo.weight_excluded && !WEIGHT_RANGE.contains(&todo.weight))
            || todo.progress > 100
        {
            return Err(invalid());
        }
        check_dates(todo.start_date.as_deref(), todo.due_date.as_deref())?;
    }
    Ok(())
}

fn subtasks(mut items: Vec<HubSubtask>) -> Result<Vec<HubSubtask>> {
    let mut seen = BTreeSet::new();
    for item in &mut items {
        if item.id.is_empty() {
            item.id = Uuid::new_v4().to_string();
        }
        item.title = item.title.trim().into();
        if item.id.trim() != item.id
            || item.id.len() > 160
            || item
                .id
                .chars()
                .any(|c| c.is_control() || matches!(c, '/' | '\\'))
            || !seen.insert(item.id.clone())
            || item.title.is_empty()
            || item.title.chars().any(char::is_control)
        {
            return Err(invalid());
        }
    }
    Ok(items)
}

const MAX_ATTACHMENTS: usize = 32;

// 仅核查本机备份的静态归属。解除关联后可保留失联附件，恢复不能借旧编号重新授权。
pub(super) fn validate_backup_attachments(state: &HubState) -> Result<()> {
    let projects: BTreeSet<_> = state.projects.iter().map(|p| &p.id).collect();
    let folders: BTreeMap<_, _> = state
        .projects
        .iter()
        .flat_map(|p| p.folders.iter().map(|f| (&f.id, &p.id)))
        .collect();
    for todo in &state.todos {
        if todo.attachments.len() > MAX_ATTACHMENTS {
            return Err(invalid());
        }
        let mut ids = BTreeSet::new();
        for target in &todo.attachments {
            if target.kind != targets::TargetKind::File
                || target.space_id != state.space_id
                || Some(&target.project_id) != todo.project_id.as_ref()
                || !projects.contains(&target.project_id)
                || target.folder_id.trim().is_empty()
                || folders
                    .get(&target.folder_id)
                    .is_some_and(|owner| **owner != target.project_id)
                || target.stable_id.len() != 64
                || !target
                    .stable_id
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
                || !ids.insert(&target.stable_id)
            {
                return Err(invalid());
            }
        }
    }
    Ok(())
}

impl HubTodoUpsertInput {
    pub(super) fn todo_selections(&self, state: &HubState) -> Result<Vec<targets::Selection>> {
        self.validate_target(state)?;
        let old = self
            .id
            .as_ref()
            .and_then(|id| state.todos.iter().find(|t| &t.id == id));
        let prior = old.and_then(|t| t.project_id.as_ref());
        let intended = self
            .project_id
            .as_ref()
            .map(Option::as_ref)
            .unwrap_or(prior);
        let mut result: Vec<_> = self.target.clone().into_iter().collect();
        if let Some(items) = &self.attachments {
            if items.len() > MAX_ATTACHMENTS {
                return Err(invalid());
            }
            let mut ids = BTreeSet::new();
            for e in items {
                let t = &e.target;
                if t.kind != targets::TargetKind::File
                    || t.space_id != state.space_id
                    || Some(&t.project_id) != intended
                    || prior.is_some_and(|id| id != &t.project_id)
                    || !ids.insert(&t.stable_id)
                {
                    return Err(invalid());
                }
                if e.catalog_revision.is_none() && old.is_some_and(|o| o.attachments.contains(t)) {
                    continue;
                }
                result.push(targets::Selection {
                    confirmed_reference: false,
                    version_preview: false,
                    target: t.clone(),
                    catalog_revision: e.catalog_revision.clone().ok_or_else(invalid)?,
                });
            }
        } else if old.is_some_and(|o| !o.attachments.is_empty()) && prior != intended {
            return Err(invalid());
        }
        Ok(result)
    }
}

impl HubTodo {
    pub(super) fn new(now: u64) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            title: String::new(),
            kind: default_todo_kind(),
            target: None,
            completed: false,
            due_date: None,
            start_date: None,
            project_id: None,
            assignee_contact_id: None,
            priority: default_priority(),
            weight: default_weight(),
            dependencies: Vec::new(),
            milestone: false,
            weight_excluded: false,
            progress: 0,
            tags: Vec::new(),
            subtasks: Vec::new(),
            attachments: Vec::new(),
            source_note_id: None,
            completed_at: None,
            created_at: now,
            updated_at: now,
        }
    }

    fn set_progress(
        &mut self,
        completed: Option<bool>,
        progress: Option<u8>,
        now: u64,
    ) -> Result<()> {
        if progress.is_some_and(|p| p > 100)
            || completed
                .zip(progress)
                .is_some_and(|(c, p)| c != (p == 100))
        {
            return Err(invalid());
        }
        let was_done = self.completed;
        if let Some(p) = progress {
            self.progress = p;
        }
        if let Some(done) =
            completed.or_else(|| progress.map(|p| p == 100).filter(|_| self.kind == "task"))
        {
            self.completed = done;
        }
        if self.completed {
            self.progress = 100;
            self.completed_at.get_or_insert(now);
        } else {
            self.completed_at = None;
            if (was_done && progress.is_none()) || (self.kind == "task" && self.progress == 100) {
                self.progress = 0;
            }
        }
        Ok(())
    }
}

impl Desktop {
    pub(super) fn apply_todo(
        state: &mut HubState,
        input: HubTodoUpsertInput,
        pending: &mut HubPending,
    ) -> Result<Option<activity::Change>> {
        let now = now_ms();
        if let Some(Some(id)) = &input.project_id {
            unique_target(state.projects.iter().filter(|p| &p.id == id))?;
        }
        if let Some(Some(id)) = &input.source_note_id {
            let note = unique_target(state.notes.iter().filter(|n| &n.id == id))?;
            if note
                .converted_todo_id
                .as_ref()
                .is_some_and(|linked| Some(linked) != input.id.as_ref())
                || state.todos.iter().any(|t| {
                    t.source_note_id.as_ref() == Some(id) && Some(&t.id) != input.id.as_ref()
                })
            {
                return Err(invalid());
            }
        }
        if let Some(Some(id)) = &input.assignee_contact_id {
            state.contact(id)?;
        }
        input.validate_target(state)?;
        let pos = input
            .id
            .as_ref()
            .map(|id| {
                unique_target(state.todos.iter().enumerate().filter(|(_, t)| &t.id == id))
                    .map(|(i, _)| i)
            })
            .transpose()?;
        let mut todo = pos
            .map(|i| state.todos[i].clone())
            .unwrap_or_else(|| HubTodo::new(now));
        if let Some(v) = input.title {
            todo.title = v.trim().into();
        }
        if todo.title.is_empty() {
            return Err(invalid());
        }
        if let Some(v) = input.target {
            todo.target = Some(v.target);
        }
        if let Some(v) = input.attachments {
            todo.attachments = v.into_iter().map(|e| e.target).collect();
            for proof in &pending.proofs {
                proof.check_todo_attachments(&todo.attachments)?;
            }
        }
        if let Some(v) = input.source_note_id {
            if todo.source_note_id.is_some() && v != todo.source_note_id {
                return Err(invalid());
            }
            if let Some(id) = &v {
                let note = unique_target(state.notes.iter_mut().filter(|n| &n.id == id))?;
                note.converted_todo_id = Some(todo.id.clone());
                note.updated_at = now;
            }
            todo.source_note_id = v;
        }
        if let Some(v) = input.project_id {
            if todo.project_id != v
                && (!todo.dependencies.is_empty()
                    || todo.milestone
                    || state.has_successor(&todo.id))
            {
                return Err(Error::Query {
                    code: "DEPENDENCY_IN_USE",
                });
            }
            todo.project_id = v;
        }
        if let Some(v) = input.assignee_contact_id {
            todo.assignee_contact_id = v;
        }
        if let Some(v) = input.priority {
            if !valid_priority(&v) {
                return Err(invalid());
            }
            todo.priority = v;
        }
        if let Some(v) = input.tags {
            todo.tags = normalize_tags(v);
        }
        if let Some(v) = input.subtasks {
            todo.subtasks = subtasks(v)?;
        }
        if let Some(v) = input.kind {
            if !valid_kind(&v) || (todo.kind == "task" && v == "todo") {
                return Err(invalid());
            }
            todo.kind = v;
        }
        if let Some(v) = input.weight {
            // 原编辑器允许原样带回排期已明确排除的权重，不能在这里新设零值。
            if !(WEIGHT_RANGE.contains(&v) || (v == 0 && todo.weight_excluded))
                || todo.kind != "task"
            {
                return Err(invalid());
            }
            todo.weight = v;
            todo.weight_excluded = v == 0;
        }
        if input.start_date.is_some() || input.due_date.is_some() {
            if let Some(v) = input.start_date {
                todo.start_date = v;
            }
            if let Some(v) = input.due_date {
                todo.due_date = v;
            }
            check_dates(todo.start_date.as_deref(), todo.due_date.as_deref())?;
        }
        // 旧客户端升级时会原样带回旧进度。子项全勾与整条待办完成并不等价，
        // 只在显式改值时用进度推导任务完成状态。
        let upgrading = pos.is_some_and(|i| state.todos[i].kind == "todo" && todo.kind == "task");
        let progress = input
            .progress
            .filter(|p| !(upgrading && input.completed.is_none() && *p == todo.progress));
        todo.set_progress(input.completed, progress, now)?;
        if todo.completed && !pos.is_some_and(|i| state.todos[i].completed) {
            if let Some(project) = todo
                .project_id
                .as_ref()
                .and_then(|id| state.projects.iter().find(|p| p.id == *id))
            {
                state.timeline.push(activity::Snapshot::completed(
                    project,
                    &todo,
                    state.revision + 1,
                ));
            }
        }
        let reason = if let Some(i) = pos {
            let before = &state.todos[i];
            if before == &todo {
                return Ok(None);
            }
            match (before.completed, todo.completed) {
                _ if before.kind != todo.kind => "todo.upgraded",
                _ if before.target != todo.target => "todo.reconnected",
                (false, true) => "todo.completed",
                (true, false) => "todo.reopened",
                _ => "todo.updated",
            }
        } else {
            "todo.created"
        };
        pending.subtask_changes = subtask_changes(
            pos.map(|i| state.todos[i].subtasks.as_slice())
                .unwrap_or_default(),
            &todo.subtasks,
        );
        todo.updated_at = now;
        let change = activity::Change {
            object_kind: "todo",
            object_id: todo.id.clone(),
            project_id: todo.project_id.clone(),
            reason,
        };
        if let Some(i) = pos {
            state.todos[i] = todo;
        } else {
            state.todos.push(todo);
        }
        Ok(Some(change))
    }
}

// 只有 JSON null 才表示清空。空串和首尾空格仍交给业务层校验。
pub(super) fn nullable<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct SubtaskChange {
    id: String,
    action: String,
}

fn subtask_changes(old: &[HubSubtask], new: &[HubSubtask]) -> Vec<SubtaskChange> {
    let mut before: BTreeMap<_, _> = old.iter().map(|item| (&item.id, item)).collect();
    let mut changes = Vec::new();
    let mut add = |id: &str, action: &str| {
        changes.push(SubtaskChange {
            id: id.into(),
            action: action.into(),
        })
    };
    for item in new {
        if let Some(prior) = before.remove(&item.id) {
            if prior.title != item.title {
                add(&item.id, "renamed");
            }
            if prior.done != item.done {
                add(&item.id, if item.done { "completed" } else { "reopened" });
            }
        } else {
            add(&item.id, "added");
            if item.done {
                add(&item.id, "completed");
            }
        }
    }
    for id in before.keys() {
        add(id, "removed");
    }
    changes
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    space_id: String,
    expected_revision: u64,
    todo_id: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Event {
    pub revision: u64,
    pub at: u64,
    pub reason: String,
    pub subtask_changes: Vec<SubtaskChange>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    space_id: String,
    revision: u64,
    todo_id: String,
    history: Vec<Event>,
}

impl Desktop {
    pub fn hub_todo_detail(&self, s: &str, q: Query) -> Result<Detail> {
        let mut inner = self.active(s)?;
        if inner.store()?.current()?.active_id != q.space_id {
            return Err(WorkspaceError::StaleSession.into());
        }
        let state = self.load_hub_state_raw(&q.space_id)?;
        if state.revision != q.expected_revision {
            return Err(WorkspaceError::StaleRevision.into());
        }
        unique_target(state.todos.iter().filter(|t| t.id == q.todo_id))?;
        let mut history: Vec<_> = state
            .activities
            .values()
            .filter_map(|a| a.todo_event(&q.space_id, &q.todo_id))
            .collect();
        history.sort_unstable_by_key(|a| std::cmp::Reverse(a.revision));
        Ok(Detail {
            space_id: q.space_id,
            revision: state.revision,
            todo_id: q.todo_id,
            history,
        })
    }

    pub fn convert_note(
        &self,
        session: &str,
        note_id: &str,
        project: Option<&str>,
        due: Option<&str>,
        priority: Option<&str>,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        let body = HubTodoUpsertInput {
            source_note_id: Some(Some(note_id.to_owned())),
            project_id: project.map(|p| Some(p.to_owned())),
            due_date: due.map(|d| Some(d.to_owned())),
            priority: priority.map(str::to_owned),
            ..Default::default()
        };
        self.guarded_hub_write(
            session,
            guard,
            "note.convert",
            body,
            |_, _| Ok(Vec::new()),
            |state, mut input, pending| {
                check_dates(None, due)?;
                let note = unique_target(state.notes.iter().filter(|n| n.id == note_id))?;
                if let Some(id) = &note.converted_todo_id {
                    let existing = unique_target(state.todos.iter().filter(|t| t.id == *id))?;
                    if existing.source_note_id.as_deref() != Some(note_id)
                        || existing.project_id.as_deref() != project
                    {
                        return Err(invalid());
                    }
                    return Ok(None);
                }
                input.title = Some(derive_todo_title_from_note(&note.content));
                Self::apply_todo(state, input, pending)
            },
        )
    }
}

impl HubTodo {
    // 旧档的空号和重复号只作确定性内存修复，第一次正常写入时随工作台持久化。
    pub(super) fn normalize_subtask_ids(&mut self) {
        let mut used = BTreeSet::new();
        let mut missing = Vec::new();
        for (i, item) in self.subtasks.iter().enumerate() {
            if item.id.trim().is_empty() || !used.insert(item.id.clone()) {
                missing.push(i);
            }
        }
        let mut counter = 0;
        for i in missing {
            loop {
                let candidate = format!("legacy-{counter}");
                counter += 1;
                if used.insert(candidate.clone()) {
                    self.subtasks[i].id = candidate;
                    break;
                }
            }
        }
    }
}
