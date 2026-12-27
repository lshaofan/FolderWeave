//! 版本建议只保留窗口内的未提交扫描。已保存根的 C03 组是只读投影，不复制到工作台。
use super::*;
use std::collections::HashSet;
use weave_app::{
    browser::catalog::Scanned,
    first_save::versions::{self, Action, Group, Proposal},
};

mod edit;
mod jobs;
pub mod public;
pub use jobs::Progress;
pub(in crate::session) use jobs::Run;
use weave_app::browser::catalog::CatalogError;
#[cfg(test)]
mod tests;
pub use edit::Input;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Index {
    pub(super) groups: Vec<Group>,
    pub(super) targets: BTreeMap<String, TodoTarget>,
}

impl HubState {
    pub(in crate::session::workbench_hub) fn validate_versions(&self) -> Result<()> {
        let err = WorkspaceError::StorageError;
        let mut group_ids = HashSet::new();
        for (project, index) in &self.version_index {
            if self.projects.iter().filter(|p| &p.id == project).count() != 1 {
                return Err(err.into());
            }
            let mut members = HashSet::new();
            let mut records = HashSet::new();
            for group in &index.groups {
                if !group.valid()
                    || Uuid::parse_str(&group.id).is_err()
                    || !group_ids.insert(&group.id)
                    || weave_app::project::validate_topic(&group.name).ok()
                        != Some(group.name.as_str())
                    || !group.members.iter().all(|id| members.insert(id))
                {
                    return Err(err.into());
                }
                records.extend(group.records());
            }
            if records.len() != index.targets.len() {
                return Err(err.into());
            }
            for (id, t) in &index.targets {
                // 撤销授权后历史应保留；仍有归属的目录则不能属于别的项目。
                if !records.contains(id)
                    || id != &t.stable_id
                    || id.len() != 64
                    || !id
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                    || t.space_id != self.space_id
                    || &t.project_id != project
                    || t.kind != TargetKind::File
                    || Uuid::parse_str(&t.folder_id).is_err()
                    || self
                        .root_bindings
                        .get(&t.folder_id)
                        .is_some_and(|b| &b.project_id != project)
                    || self
                        .projects
                        .iter()
                        .any(|p| &p.id != project && p.folders.iter().any(|f| f.id == t.folder_id))
                {
                    return Err(err.into());
                }
            }
        }
        Ok(())
    }
}

impl Inner {
    pub(in crate::session) fn clear_versions(&mut self) {
        for window in self.windows.values_mut() {
            window.clear_versions();
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    space_id: String,
    project_id: String,
    expected_revision: u64,
    job_id: String,
    #[serde(default)]
    offset: usize,
    generation: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct File {
    folder_id: String,
    stable_id: String,
    rel_path: Vec<String>,
    catalog_revision: String,
    modified_ms: Option<i64>,
    size: Option<u64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Unavailable {
    folder_id: String,
    code: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupView {
    #[serde(flatten)]
    group: Group,
    continuations: Vec<transfer::Record>,
    source: &'static str,
    timeline: Vec<String>,
    member_status: BTreeMap<String, &'static str>,
    conflict: bool,
    final_available: bool,
    delivery_id: Option<String>,
}

// 分页不拆单个组。预演按所有成员重新可见及状态字段的上界核算，不能在发布副本后才发现超限。
pub(super) fn check_group_budget(group: Group, continuations: Vec<transfer::Record>) -> Result<()> {
    if continuations.is_empty() {
        return Ok(());
    }
    let view = GroupView {
        source: "hub",
        timeline: group.members.clone(),
        member_status: group
            .members
            .iter()
            .map(|id| (id.clone(), "missing"))
            .collect(),
        delivery_id: group.final_id.clone(),
        conflict: false,
        final_available: false,
        group,
        continuations,
    };
    if serde_json::to_vec(&view).map_err(|_| invalid())?.len() + 1 > jobs::PAGE_BYTES {
        return Err(CatalogError::CatalogLimit.into());
    }
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    job_id: String,
    generation: String,
    offset: usize,
    next_offset: Option<usize>,
    space_id: String,
    project_id: String,
    revision: u64,
    files: Vec<File>,
    groups: Vec<GroupView>,
    suggestions: Vec<Proposal>,
    unavailable: Vec<Unavailable>,
}

pub(in crate::session) struct Preview {
    q: HubTargetQuery,
    root: (PathBuf, String),
    browser: Browser,
    catalog: Catalog,
    scanned: Scanned,
    native: Vec<Group>,
}

fn conflict() -> Error {
    Error::Query {
        code: "VERSION_CONFLICT",
    }
}
fn invalid() -> Error {
    Error::Query {
        code: "INVALID_INPUT",
    }
}

pub(super) fn native_groups(
    inner: &mut Inner,
    s: &str,
    browser: &Browser,
    scope: &str,
) -> Result<Vec<Group>> {
    let mut groups = inner.store()?.existing_version_groups(s, browser)?;
    for group in &mut groups {
        group.id = format!("project:{}", record_identity(scope, &group.id));
        for id in group
            .members
            .iter_mut()
            .chain(group.final_id.iter_mut())
            .chain(
                group
                    .history
                    .iter_mut()
                    .flat_map(|c| c.from.iter_mut().chain(c.to.iter_mut())),
            )
        {
            *id = record_identity(scope, id);
        }
    }
    Ok(groups)
}

impl Preview {
    fn check(&self, host: &Desktop, session: &str, inner: &mut Inner) -> Result<()> {
        if host.target_root(inner, &self.q)? != self.root {
            return Err(WorkspaceError::StaleRevision.into());
        }
        self.scanned
            .check_preview(&self.browser, inner.store()?, session)?;
        if native_groups(inner, session, &self.browser, &self.q.scope(&self.root.1)?)?
            != self.native
        {
            return Err(WorkspaceError::StaleRevision.into());
        }
        Ok(())
    }
}

impl Desktop {
    fn preview_version_root(
        &self,
        s: &str,
        q: HubTargetQuery,
        prefs: &HubFileDisplayPrefs,
        mut proceed: impl FnMut(usize) -> bool,
    ) -> Result<(Preview, Vec<File>)> {
        let root = self.target_root(&mut *self.active(s)?, &q)?;
        let (browser, _) = Browser::open_verified(&root.0, &root.1)?;
        let scope = q.scope(&root.1)?;
        let mut catalog = Catalog::default();
        let scan = {
            let mut inner = self.active(s)?;
            if self.target_root(&mut inner, &q)? != root {
                return Err(WorkspaceError::StaleRevision.into());
            }
            catalog.begin_preview(&browser, inner.store()?, s)?
        };
        let mut count = 0;
        let scanned = scan.run_with(|p| {
            count = p.scanned;
            proceed(count)
        })?;
        let (graph, native) = {
            let mut inner = self.active(s)?;
            if self.target_root(&mut inner, &q)? != root {
                return Err(WorkspaceError::StaleRevision.into());
            }
            (
                scanned.preview_graph(inner.store()?, s)?,
                native_groups(&mut inner, s, &browser, &scope)?,
            )
        };
        let view = scanned.view();
        let rows: Vec<_> = view
            .records
            .iter()
            .filter(|r| r.kind == "file" && r.state == "present" && references::visible(r, prefs))
            .collect();
        let wanted: HashSet<_> = rows.iter().map(|r| r.id.clone()).collect();
        let verified = graph
            .resolve(Some(&wanted))?
            .verified_record_ids_with(&wanted, || proceed(count))?;
        let files = rows
            .into_iter()
            .filter(|r| verified.contains(&r.id))
            .map(|r| File {
                folder_id: q.folder_id.clone(),
                stable_id: record_identity(&scope, &r.id),
                rel_path: r.path.clone(),
                catalog_revision: view.revision.clone(),
                modified_ms: r.modified_ms,
                size: r.size,
            })
            .collect();
        Ok((
            Preview {
                q,
                root,
                browser,
                catalog,
                scanned,
                native,
            },
            files,
        ))
    }

    fn scan_versions(
        &self,
        s: &str,
        query: Query,
        state: &HubState,
        mut proceed: impl FnMut(usize) -> bool,
    ) -> Result<(View, BTreeMap<String, Preview>)> {
        let project = unique_target(state.projects.iter().filter(|p| p.id == query.project_id))?;
        let mut files = vec![];
        let mut unavailable = vec![];
        let mut pending = BTreeMap::new();
        let mut groups = state
            .version_index
            .get(&project.id)
            .map(|idx| idx.groups.clone())
            .unwrap_or_default();
        let local_count = groups.len();
        let mut statuses = BTreeMap::new();
        let mut members: HashSet<_> = groups
            .iter()
            .flat_map(|g| g.members.iter().cloned())
            .collect();
        if project.folders.len() > 32 {
            return Err(CatalogError::CatalogLimit.into());
        }
        let mut retained = 0usize;
        let mut scanned = 0usize;
        for folder in &project.folders {
            if !proceed(scanned) {
                return Err(CatalogError::Cancelled.into());
            }
            let q = HubTargetQuery {
                space_id: state.space_id.clone(),
                project_id: project.id.clone(),
                folder_id: folder.id.clone(),
                expected_revision: state.revision,
                kind: TargetKind::File,
                selector: Selector::Entry { rel_path: vec![] },
            };
            let mut current = 0;
            let result = self.preview_version_root(s, q, &state.prefs.file_display, |n| {
                current = current.max(n);
                proceed(scanned + current)
            });
            scanned += current;
            match result {
                Ok((preview, rows)) => {
                    retained += preview.scanned.preview_storage()
                        + serde_json::to_vec(&preview.native)
                            .map_err(|_| invalid())?
                            .len();
                    if retained > 64 * 1024 * 1024 || files.len() + rows.len() > 100_000 {
                        return Err(CatalogError::CatalogLimit.into());
                    }
                    members.extend(
                        preview
                            .native
                            .iter()
                            .flat_map(|g| g.members.iter().cloned()),
                    );
                    let scope = preview.q.scope(&preview.root.1)?;
                    for row in &preview.scanned.view().records {
                        let status = match row.state.as_str() {
                            "missing" => "missing",
                            "review" => "review",
                            _ => continue,
                        };
                        if row.kind == "file" && references::visible(row, &state.prefs.file_display)
                        {
                            let id = record_identity(&scope, &row.id);
                            if members.contains(&id) {
                                statuses.insert(id, status);
                            }
                        }
                    }
                    groups.extend(preview.native.iter().cloned());
                    files.extend(rows);
                    pending.insert(folder.id.clone(), preview);
                }
                Err(err) => {
                    let code = match err {
                        Error::Workspace(_)
                        | Error::Catalog(CatalogError::Cancelled | CatalogError::CatalogLimit) => {
                            return Err(err)
                        }
                        Error::Query { code } => code,
                        Error::Folder(BrowseError::VolumeOffline) => "VOLUME_OFFLINE",
                        Error::Folder(BrowseError::StalePage) => "IDENTITY_CHANGED",
                        Error::Folder(BrowseError::AccessDenied) => "ACCESS_DENIED",
                        _ => "READ_FAILED",
                    };
                    unavailable.push(Unavailable {
                        folder_id: folder.id.clone(),
                        code,
                    });
                }
            }
        }
        if !proceed(scanned) {
            return Err(CatalogError::Cancelled.into());
        }
        if let Some(index) = state.version_index.get(&project.id) {
            for f in &files {
                if index
                    .targets
                    .get(&f.stable_id)
                    .is_some_and(|t| t.folder_id != f.folder_id)
                {
                    return Err(WorkspaceError::StorageError.into());
                }
            }
        }
        let mut view = make_view(query, files, groups, local_count, unavailable, statuses);
        let mut history = state.continuations(&view.project_id, None);
        if !history.is_empty() {
            let meta = &project.canvas_meta;
            let visible: HashSet<_> = view
                .files
                .iter()
                .filter(|f| {
                    !meta
                        .node_styles
                        .get(&format!("{}::", f.folder_id))
                        .is_some_and(|m| m.hidden)
                        && f.rel_path.iter().enumerate().all(|(i, name)| {
                            pages::canvas_visible(
                                &f.folder_id,
                                meta,
                                &f.rel_path[..i],
                                name,
                                i + 1 < f.rel_path.len(),
                            )
                        })
                })
                .map(|f| &f.stable_id)
                .collect();
            for row in &mut view.groups {
                if row.source == "hub" && !row.conflict {
                    row.continuations = history.remove(&row.group.id).unwrap_or_default();
                    row.continuations
                        .retain(|r| r.visible_in(&row.group, &visible));
                }
            }
        }
        Ok((view, pending))
    }
}

fn make_view(
    query: Query,
    mut files: Vec<File>,
    groups: Vec<Group>,
    local_count: usize,
    unavailable: Vec<Unavailable>,
    statuses: BTreeMap<String, &'static str>,
) -> View {
    files.sort_by_key(|f| f.modified_ms.unwrap_or(i64::MAX));
    let order: BTreeMap<_, _> = files
        .iter()
        .enumerate()
        .map(|(i, f)| (f.stable_id.as_str(), i))
        .collect();
    let candidates: Vec<_> = files
        .iter()
        .map(|f| versions::File {
            id: f.stable_id.clone(),
            path: f.rel_path.clone(),
            available: true,
        })
        .collect();
    let suggestions = versions::proposals(&candidates, &groups);
    let mut counts = BTreeMap::<String, usize>::new();
    for id in groups.iter().flat_map(|g| &g.members) {
        *counts.entry(id.clone()).or_default() += 1;
    }
    let groups = groups
        .into_iter()
        .enumerate()
        .map(|(i, group)| {
            let conflict = group.members.iter().any(|id| counts[id] > 1);
            let mut timeline = group.members.clone();
            timeline.sort_by_key(|id| order.get(id.as_str()).copied().unwrap_or(usize::MAX));
            let final_available = group
                .final_id
                .as_deref()
                .is_some_and(|id| order.contains_key(id));
            let delivery_id = group
                .final_id
                .clone()
                .filter(|_| final_available && !conflict);
            let member_status = group
                .members
                .iter()
                .filter_map(|id| statuses.get(id).map(|status| (id.clone(), *status)))
                .collect();
            GroupView {
                continuations: Vec::new(),
                member_status,
                group,
                source: if i < local_count { "hub" } else { "project" },
                timeline,
                conflict,
                final_available,
                delivery_id,
            }
        })
        .collect();
    View {
        job_id: query.job_id,
        generation: String::new(),
        offset: 0,
        next_offset: None,
        space_id: query.space_id,
        project_id: query.project_id,
        revision: query.expected_revision,
        files,
        groups,
        suggestions,
        unavailable,
    }
}
