//! 只在本窗缓存已脱敏的 E06 模板和最终确认参数。生成项目只提交一次工作台修订。
use super::*;
use projects::invalid;
use weave_app::templates::{
    project_template as e06,
    visibility::{CanvasEdge, CanvasNode},
};
mod build;
mod package;
mod reuse;
mod structure;
pub(super) use reuse::Bindings;
mod validation;
pub(super) use validation::deserialize_plan;
#[cfg(test)]
mod tests;

fn fault(code: &'static str) -> Error {
    Error::Query { code }
}
fn stale() -> Error {
    WorkspaceError::StaleRevision.into()
}
fn id() -> String {
    Uuid::new_v4().to_string()
}

#[derive(Clone, Default, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub(super) struct Plan {
    directories: Vec<String>,
    stages: Vec<String>,
    reviews: Vec<String>,
    rules: Vec<String>,
    roles: Vec<String>,
    references: Vec<String>,
    fields: Vec<String>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Slot {
    id: String,
    label: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Task {
    id: String,
    title: String,
    kind: String,
    priority: String,
    weight: u32,
    start_offset: Option<i64>,
    due_offset: Option<i64>,
    dependencies: Vec<String>,
    milestone: bool,
    role_id: Option<String>,
    subtasks: Vec<String>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Extension {
    version: u32,
    project_type: String,
    duration: Option<i64>,
    tasks: Vec<Task>,
    roles: Vec<Slot>,
    owner_role: Option<String>,
    references: Vec<Slot>,
}
#[derive(Serialize)]
struct Package {
    #[serde(flatten)]
    base: e06::TemplatePackage,
    workbench: Extension,
}
#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Source {
    Project { project_id: String, name: String },
    Package { text: String },
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Prepare {
    space_id: String,
    expected_revision: u64,
    source: Source,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    template_id: Uuid,
    name: String,
    project_type: String,
    owner_role: Option<String>,
    additional_texts: Vec<String>,
    version: u32,
    roles: Vec<Slot>,
    references: Vec<Slot>,
    directories: Vec<String>,
    stages: Vec<String>,
    canvas_titles: Vec<String>,
    reviews: Vec<String>,
    rules: Vec<String>,
    fields: Vec<String>,
    tasks: Vec<Task>,
    warnings: Vec<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    template_id: Uuid,
    space_id: String,
    expected_revision: u64,
    name: String,
    start_date: String,
    #[serde(default)]
    code: String,
    #[serde(default)]
    role_mappings: BTreeMap<String, String>,
    #[serde(default)]
    reference_mappings: BTreeMap<String, String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    preview_id: Uuid,
    start_date: String,
    due_date: Option<String>,
    tasks: Vec<Dated>,
    conflicts: Vec<String>,
    warnings: Vec<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Dated {
    id: String,
    title: String,
    start_date: Option<String>,
    due_date: Option<String>,
    dependencies: Vec<String>,
    milestone: bool,
    role_id: Option<String>,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Input {
    preview_id: Uuid,
}
#[derive(Default)]
pub(in crate::session) struct Cache {
    preparing: Option<Uuid>,
    receipts: std::collections::VecDeque<Receipt>,
    loaded: Option<Arc<Loaded>>,
    pub(super) prepared: Option<Arc<Prepared>>,
}
struct Receipt {
    guard: HubWriteGuard,
    session: String,
    template_id: Uuid,
    reply: Reply,
}
struct Loaded {
    grants: Vec<read_grant::FolderRead>,
    template_id: Uuid,
    space: String,
    revision: u64,
    session: String,
    package: Package,
}
pub(super) struct Prepared {
    preview_id: Uuid,
    loaded: Arc<Loaded>,
    query: Query,
}
impl Desktop {
    fn template_snapshot(&self, inner: &mut Inner, space: &str, revision: u64) -> Result<HubState> {
        if inner.store()?.current()?.active_id != space {
            return Err(WorkspaceError::StaleSession.into());
        }
        let state = self.load_hub_state_raw(space)?;
        if state.revision != revision {
            return Err(stale());
        }
        Ok(state)
    }
    pub fn hub_project_template_prepare(&self, s: &str, q: Prepare) -> Result<Summary> {
        let mut inner = self.active(s)?;
        let mut state = self.template_snapshot(&mut inner, &q.space_id, q.expected_revision)?;
        let template_id = Uuid::new_v4();
        let cache = &mut inner.window(&self.label)?.project_template;
        cache.preparing = Some(template_id);
        cache.loaded = None;
        cache.prepared = None;
        drop(inner);
        let mut grants = vec![];
        let imported = matches!(q.source, Source::Package { .. });
        let package = match q.source {
            Source::Project { project_id, name } => {
                unique_target(state.projects.iter_mut().filter(|p| p.id == project_id))?
                    .canvas_meta
                    .prepare_share_visibility();
                let p = unique_target(state.projects.iter().filter(|p| p.id == project_id))?;
                self.extract_template(s, &state, p, name, &mut grants)?
            }
            Source::Package { text } => Package::parse(&text)?,
        };
        package.validate()?;
        package.check_keys(&state)?;
        let summary = package.summary(template_id);
        if imported {
            summary.check_contacts(&state)?;
        }
        let loaded = Arc::new(Loaded {
            grants,
            template_id,
            space: q.space_id,
            revision: q.expected_revision,
            session: s.into(),
            package,
        });
        let mut inner = self.active(s)?;
        self.template_snapshot(&mut inner, &loaded.space, loaded.revision)?;
        loaded.check_grants(self, &mut inner)?;
        let cache = &mut inner.window(&self.label)?.project_template;
        if cache.preparing != Some(template_id) {
            return Err(stale());
        }
        cache.preparing = None;
        cache.loaded = Some(loaded);
        cache.prepared = None;
        Ok(summary)
    }
    pub fn hub_project_template_preview(&self, s: &str, q: Query) -> Result<Preview> {
        let mut inner = self.active(s)?;
        let state = self.template_snapshot(&mut inner, &q.space_id, q.expected_revision)?;
        let cache = &mut inner.window(&self.label)?.project_template;
        let loaded = cache
            .loaded
            .clone()
            .filter(|v| v.matches(s, &state, q.template_id))
            .ok_or_else(stale)?;
        cache.prepared = None;
        loaded.check_grants(self, &mut inner)?;
        let plan = Prepared {
            preview_id: Uuid::new_v4(),
            query: q,
            loaded,
        };
        let view = plan.review(&state)?;
        if view.conflicts.is_empty() {
            inner.window(&self.label)?.project_template.prepared = Some(Arc::new(plan));
        }
        Ok(view)
    }
    pub fn hub_project_template_apply(
        &self,
        s: &str,
        input: Input,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        let operation = guard.operation_id.clone();
        let mut state = self.guarded_hub_write(
            s,
            guard,
            "project.template",
            input,
            |_, _| Ok(vec![]),
            |state, input, pending| {
                let plan = pending
                    .project_template
                    .as_ref()
                    .filter(|p| {
                        p.preview_id == input.preview_id
                            && p.loaded.matches(s, state, p.query.template_id)
                    })
                    .ok_or_else(stale)?;
                let review = plan.review(state)?;
                if !review.conflicts.is_empty() {
                    return Err(fault("TEMPLATE_CONFLICT"));
                }
                let id = plan.publish(state, review)?;
                Ok(Some(activity::Change {
                    object_kind: "project",
                    object_id: id.clone(),
                    project_id: Some(id),
                    reason: "project.relation.template",
                }))
            },
        )?;
        state.related_project_id = state
            .activities
            .get(&operation)
            .and_then(|a| a.related_project())
            .map(str::to_owned);
        Ok(state)
    }
}
impl Prepared {
    pub(super) fn check_grants(&self, h: &Desktop, inner: &mut Inner) -> Result<()> {
        self.loaded.check_grants(h, inner)
    }
}
impl Loaded {
    fn check_grants(&self, h: &Desktop, inner: &mut Inner) -> Result<()> {
        for grant in &self.grants {
            grant.check(h, inner)?;
        }
        Ok(())
    }

    fn matches(&self, s: &str, state: &HubState, id: Uuid) -> bool {
        self.template_id == id
            && self.revision == state.revision
            && self.space == state.space_id
            && self.session == s
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Export {
    template_id: Uuid,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    saved: bool,
    file_name: String,
}
impl Desktop {
    fn check_template_export(
        &self,
        inner: &mut Inner,
        s: &str,
        input: &Export,
        g: &HubWriteGuard,
    ) -> Result<Option<Reply>> {
        let state = self.template_snapshot(inner, &g.space_id, g.expected_revision)?;
        if g.operation_id.is_empty()
            || g.operation_id.len() > 128
            || !g
                .operation_id
                .bytes()
                .all(|v| v.is_ascii_alphanumeric() || b"-_:.".contains(&v))
        {
            return Err(invalid());
        }
        let cache = &inner.window(&self.label)?.project_template;
        if let Some(receipt) = cache.receipts.iter().find(|r| {
            r.guard.operation_id == g.operation_id
                && r.guard.space_id == g.space_id
                && r.session == s
        }) {
            return if receipt.template_id == input.template_id
                && receipt.guard.expected_revision == g.expected_revision
            {
                Ok(Some(receipt.reply.clone()))
            } else {
                Err(fault("OPERATION_CONFLICT"))
            };
        }
        if state.operations.contains_key(&g.operation_id) {
            return Err(fault("OPERATION_CONFLICT"));
        }
        let loaded = cache
            .loaded
            .clone()
            .filter(|data| data.matches(s, &state, input.template_id))
            .ok_or_else(stale)?;
        loaded.check_grants(self, inner)?;
        Ok(None)
    }
    pub fn hub_project_template_check(
        &self,
        s: &str,
        input: &Export,
        g: &HubWriteGuard,
    ) -> Result<Option<Reply>> {
        let (mut inner, _) = self.active_space_for_write(s)?;
        self.check_template_export(&mut inner, s, input, g)
    }
    pub fn hub_project_template_export_to(
        &self,
        s: &str,
        input: &Export,
        g: &HubWriteGuard,
        dest: &Path,
    ) -> Result<Reply> {
        use weave_app::browser::{ContactOutput, OutputFailure};
        let (mut inner, _) = self.active_space_for_write(s)?;
        if let Some(reply) = self.check_template_export(&mut inner, s, input, g)? {
            return Ok(reply);
        }
        let name = dest
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(invalid)?;
        originals::check_name(name)?;
        if name.starts_with('.')
            || name.chars().any(char::is_control)
            || !dest
                .extension()
                .is_some_and(|v| v.eq_ignore_ascii_case("fwtemplate"))
        {
            return Err(invalid());
        }
        let cache = &mut inner.window(&self.label)?.project_template;
        let bytes = cache.loaded.as_ref().ok_or_else(stale)?.package.bytes()?;
        ContactOutput::select(dest, &self.root)
            .and_then(|o| o.save(&bytes))
            .map_err(|e| match e {
                OutputFailure::Occupied => fault("TARGET_EXISTS"),
                OutputFailure::Incomplete => fault("TEMPLATE_EXPORT_INCOMPLETE"),
                OutputFailure::Folder(e) => Error::Folder(e),
            })?;
        let reply = Reply {
            saved: true,
            file_name: name.into(),
        };
        if cache.receipts.len() >= 64 {
            cache.receipts.pop_front();
        }
        cache.receipts.push_back(Receipt {
            guard: g.clone(),
            session: s.into(),
            template_id: input.template_id,
            reply: reply.clone(),
        });
        Ok(reply)
    }
}
