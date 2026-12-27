//! 本机项目在同一工作台修订上更新，进度来源独立于生命周期、阶段和手填值。
use super::*;
mod tree;
pub(super) use tree::Incoming;
pub use tree::Relation;
pub(super) fn location(input: &str) -> Result<String> {
    if input.chars().count() > 512 || input.chars().any(char::is_control) {
        return Err(invalid());
    }
    Ok(input.trim().into())
}

use weave_app::work::schedule::{
    compute_progress_from_tasks, LifecycleStatus, ProgressMode, TaskProgress,
};
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Details {
    #[serde(
        default,
        deserialize_with = "project_template::deserialize_plan",
        skip_serializing_if = "Option::is_none"
    )]
    pub(super) template_plan: Option<project_template::Plan>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) template_bindings: Option<project_template::Bindings>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) parent_id: Option<String>,
    pub(super) location: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) public_materials: Vec<targets::versions::public::Material>,
    // 缺省时继续采用旧成员的 owner 角色，显式 null 才表示已清空。
    #[serde(
        default,
        deserialize_with = "deserialize_some_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub(super) owner_contact_id: Option<Option<String>>,
    color: Option<String>,
    lifecycle_status: Option<LifecycleStatus>,
    previous_lifecycle_status: Option<LifecycleStatus>,
    progress_mode: Option<ProgressMode>,
    manual_percent: Option<u8>,
    #[serde(skip_deserializing, skip_serializing_if = "String::is_empty")]
    progress_basis: String,
}
pub(super) fn invalid() -> Error {
    Error::Query {
        code: "INVALID_INPUT",
    }
}
fn parse<T: serde::de::DeserializeOwned>(value: &str) -> Result<T> {
    serde_json::from_value(serde_json::Value::String(value.into())).map_err(|_| invalid())
}
impl HubProject {
    pub(super) fn strip_private_for_exchange(&mut self) {
        // 只移除本机联系人编号。保留显式空值，避免导入后重新启用旧成员的 owner 角色。
        if let Some(owner) = &mut self.details.owner_contact_id {
            *owner = None;
        }
        self.details.template_bindings = None;
        self.details.public_materials.clear();
        self.inbox_items.clear();
        if self.canvas_meta.restricts_sources() {
            self.folders.clear();
        }
        self.canvas_meta.strip_private_items();
    }
}

impl Details {
    pub(super) fn owner(&self) -> Option<&str> {
        self.owner_contact_id.as_ref().and_then(Option::as_deref)
    }

    pub(super) fn new(mode: Option<&str>, progress: u8) -> Result<Self> {
        let mode = mode.map(parse).transpose()?.unwrap_or(ProgressMode::Manual);
        if progress > 100 {
            return Err(invalid());
        }
        Ok(Self {
            lifecycle_status: Some(LifecycleStatus::NotStarted),
            manual_percent: Some(progress),
            progress_mode: Some(mode),
            ..Default::default()
        })
    }
}
impl HubState {
    pub(super) fn refresh_progress(&mut self) -> Result<()> {
        let mut tasks: BTreeMap<&str, Vec<TaskProgress>> = BTreeMap::new();
        for t in &self.todos {
            if let Some(project) = t.project_id.as_deref().filter(|_| t.kind == "task") {
                tasks.entry(project).or_default().push(TaskProgress {
                    completed: t.completed,
                    progress: if !t.completed && t.progress == 100 {
                        0
                    } else {
                        t.progress
                    },
                    weight: t.weight,
                });
            }
        }
        let order = self.project_order()?;
        let mut inputs: BTreeMap<String, Vec<weave_app::work::schedule::SubprojectProgress>> =
            BTreeMap::new();
        for index in order {
            let p = &mut self.projects[index];
            let d = &mut p.details;
            // 旧界面按百分比、完成阶段或末阶段显示完成。仅首次迁移需要此推断。
            let status = *d.lifecycle_status.get_or_insert_with(|| {
                if p.progress >= 100
                    || self
                        .prefs
                        .stages
                        .iter()
                        .any(|s| s.id == p.stage_id && s.is_done == Some(true))
                    || self.prefs.stages.last().is_some_and(|s| s.id == p.stage_id)
                {
                    LifecycleStatus::Completed
                } else if p.progress > 0 {
                    LifecycleStatus::InProgress
                } else {
                    LifecycleStatus::NotStarted
                }
            });
            // 旧版没有来源证明时，只有百分比与阶段预设一致才沿用自动联动。
            let stage = self.prefs.stages.iter().find(|s| s.id == p.stage_id);
            let mode = *d.progress_mode.get_or_insert(
                if p.manual_progress
                    || !self.prefs.auto_stage_progress
                    || !stage.is_some_and(|s| s.default_progress == p.progress)
                {
                    ProgressMode::Manual
                } else {
                    ProgressMode::ByStage
                },
            );
            let manual = *d.manual_percent.get_or_insert(p.progress);
            p.manual_progress = mode == ProgressMode::Manual;
            if mode == ProgressMode::ByStage {
                if let Some(stage) = stage {
                    p.progress = stage.default_progress;
                    d.progress_basis = format!("按阶段计算：{} {}%", stage.name, p.progress);
                } else {
                    d.progress_basis = "原阶段已移除，保留上次进度".into();
                }
            } else {
                let items = tasks
                    .get(p.id.as_str())
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                let summary = compute_progress_from_tasks(
                    mode,
                    status,
                    manual,
                    items.iter().copied(),
                    &[],
                    inputs.get(&p.id).map(Vec::as_slice).unwrap_or_default(),
                )
                .map_err(|_| invalid())?;
                p.progress = summary.percent;
                d.progress_basis = summary.basis;
            }
            if let Some(parent) = &d.parent_id {
                inputs.entry(parent.clone()).or_default().push(
                    weave_app::work::schedule::SubprojectProgress {
                        id: p.id.clone(),
                        name: p.name.clone(),
                        percent: p.progress,
                        weight: 1,
                    },
                );
            }
        }
        Ok(())
    }
}

impl Desktop {
    #[cfg(test)]
    pub fn hub_project_update(
        &self,
        session: &str,
        project_id: &str,
        input: HubProjectUpdateInput,
    ) -> Result<HubState> {
        let state = self.hub_state_read(session)?;
        self.project_update(session, project_id, input, tests_guard(&state))
    }
    pub fn project_update(
        &self,
        session: &str,
        project_id: &str,
        input: HubProjectUpdateInput,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        self.guarded_hub_write(
            session,
            guard,
            "project.update",
            (project_id, input),
            |_, _| Ok(vec![]),
            |state, (project_id, input), pending| {
                if let Some(Some(id)) = &input.owner_contact_id {
                    state.contact(id)?;
                }
                let project =
                    unique_target(state.projects.iter_mut().filter(|p| p.id == project_id))?;
                let now = now_ms();
                if let Some(name) = input.name {
                    let trimmed = name.trim().to_owned();
                    if trimmed.is_empty() {
                        return Err(Error::Query {
                            code: "INVALID_INPUT",
                        });
                    }
                    project.name = trimmed;
                }
                if let Some(notes) = input.notes {
                    project.notes = notes;
                }
                if let Some(value) = input.location {
                    project.details.location = location(&value)?;
                }
                if let Some(department) = input.department {
                    project.department = department.trim().to_owned();
                }
                if let Some(code) = input.code {
                    project.code = code.trim().to_owned();
                }
                if let Some(project_type) = input.project_type {
                    let trimmed = project_type.trim().to_owned();
                    if !trimmed.is_empty() {
                        project.project_type = trimmed;
                    }
                }

                let old_stage = project.stage_id.clone();
                let mut reason = "project.updated";
                if let Some(id) = input.stage_id {
                    unique_target(state.prefs.stages.iter().filter(|s| s.id == id))
                        .map_err(|_| invalid())?;
                    if project.stage_id != id {
                        reason = "project.stageChanged";
                    }
                    project.stage_id = id;
                }
                let d = &mut project.details;
                if let Some(owner) = input.owner_contact_id {
                    d.owner_contact_id = Some(owner);
                }
                if let Some(color) = input.color {
                    if color.as_deref().is_some_and(|v| !removal::valid_color(v)) {
                        return Err(invalid());
                    }
                    d.color = color;
                }
                if let Some(status) = input.lifecycle_status {
                    let next = parse(&status)?;
                    if Some(next) != d.lifecycle_status {
                        let prior = d.lifecycle_status.ok_or_else(invalid)?;
                        pending.lifecycle_change = Some(activity::LifecycleChange {
                            from: prior,
                            to: next,
                        });
                        d.previous_lifecycle_status = Some(prior);
                        d.lifecycle_status = Some(next);
                        reason = "project.lifecycleChanged";
                    }
                }
                let mode: Option<ProgressMode> =
                    input.progress_mode.as_deref().map(parse).transpose()?;
                if let Some(m) = mode {
                    if input
                        .manual_progress
                        .is_some_and(|v| v != (m == ProgressMode::Manual))
                    {
                        return Err(invalid());
                    }
                    d.progress_mode = Some(m);
                } else if let Some(manual) = input.manual_progress {
                    d.progress_mode = Some(if manual {
                        ProgressMode::Manual
                    } else {
                        ProgressMode::ByStage
                    });
                } else if input.progress.is_some() {
                    d.progress_mode = Some(ProgressMode::Manual);
                }
                if let Some(value) = input.progress {
                    if value > 100 || d.progress_mode != Some(ProgressMode::Manual) {
                        return Err(invalid());
                    }
                    d.manual_percent = Some(value);
                }
                if let Some(start_date) = input.start_date {
                    project.start_date = start_date;
                }
                if let Some(due_date) = input.due_date {
                    project.due_date = due_date;
                }
                if let Some(members) = input.members {
                    project.members = normalize_members(members);
                }
                if let Some(inbox_items) = input.inbox_items {
                    project.inbox_items = normalize_inbox_items(inbox_items, now);
                }
                if let Some(pinned) = input.pinned {
                    project.pinned = pinned;
                }
                project.updated_at = now;

                todo_details::check_dates(
                    project.start_date.as_deref(),
                    project.due_date.as_deref(),
                )?;
                if old_stage != project.stage_id || pending.lifecycle_change.is_some() {
                    let stage = state
                        .prefs
                        .stages
                        .iter()
                        .find(|v| v.id == project.stage_id)
                        .map_or("未归类", |stage| stage.name.as_str());
                    state.timeline.push(activity::Snapshot::stage(
                        project,
                        state.revision + 1,
                        reason,
                        stage,
                        pending.lifecycle_change.as_ref(),
                    ));
                }
                Ok(Some(activity::Change {
                    object_kind: "project",
                    object_id: project_id.into(),
                    project_id: Some(project_id.into()),
                    reason,
                }))
            },
        )
    }
}
#[cfg(test)]
fn tests_guard(state: &HubState) -> HubWriteGuard {
    super::tests::write_guard(state, &Uuid::new_v4().to_string())
}
mod removal;
pub(super) use removal::*;
#[cfg(test)]
mod tests;
