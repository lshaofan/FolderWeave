//! 移除只撤销工作台入口。恢复所需的关系随本机工作台提交，原目录从不改动。
use super::*;
use crate::session::workbench_hub::targets::{versions::Index, RootBinding, TodoTarget};
use weave_app::work::schedule::{entry_conflicts, ScheduleConflict, ScheduleEntry};

pub(in crate::session::workbench_hub) const RESERVED: &str = "\0removed:";
type Paths = BTreeMap<String, PathBuf>;
type Bindings = BTreeMap<String, RootBinding>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    id: String,
    name: String,
    removed_at: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    schedule_conflicts: Vec<ScheduleConflict>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    missing_milestone_todo_ids: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Detached {
    #[serde(default)]
    dependencies: Vec<String>,
    #[serde(default)]
    milestone: bool,
    created_at: u64,
    target: Option<TodoTarget>,
    attachments: Vec<TodoTarget>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::session::workbench_hub) struct Removal {
    pub(in crate::session::workbench_hub) project: HubProject,
    removed_at: u64,
    bindings: Bindings,
    versions: Option<Index>,
    assignments: Vec<contacts::Assignment>,
    todos: BTreeMap<String, Detached>,
    library: BTreeMap<String, u64>,
}
pub(in crate::session::workbench_hub) enum RootChange {
    Remove(Vec<String>),
    Restore(String),
}

fn conflict() -> Error {
    Error::Query {
        code: "PROJECT_RESTORE_CONFLICT",
    }
}
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.trim() == id
        && id.len() <= 160
        && !id
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\'))
}
pub(super) fn valid_color(color: &str) -> bool {
    color.len() == 7
        && color.starts_with('#')
        && color.bytes().skip(1).all(|c| c.is_ascii_hexdigit())
}
impl Detached {
    fn matches(&self, t: &HubTodo) -> bool {
        t.created_at == self.created_at
            && t.project_id.is_none()
            && t.target.is_none()
            && t.attachments.is_empty()
    }
}
impl Removal {
    // 展示与确认从当前独立任务的同一身份集合重建排期。移走或已删除的任务不再提供日期。
    fn summary(&self, todos: &BTreeMap<&str, &HubTodo>) -> Summary {
        let mut missing = Vec::new();
        let mut entries = Vec::new();
        for (id, link) in &self.todos {
            let Some(t) = todos
                .get(id.as_str())
                .filter(|t| t.kind == "task" && link.matches(t))
            else {
                continue;
            };
            if link.milestone && t.due_date.is_none() {
                missing.push(id.clone());
            }
            entries.push(ScheduleEntry {
                id,
                start_date: t.start_date.as_deref(),
                due_date: t.due_date.as_deref(),
                dependencies: &link.dependencies,
            });
        }
        Summary {
            id: self.project.id.clone(),
            name: self.project.name.clone(),
            removed_at: self.removed_at,
            schedule_conflicts: entry_conflicts(&entries),
            missing_milestone_todo_ids: missing,
        }
    }
}

impl HubState {
    // 改挂别的项目即切断旧恢复关系，不能因以后再次解除关联而把原附件接回来。
    pub(in crate::session::workbench_hub) fn prune_detached_todos(&mut self) {
        if self.removals.is_empty() {
            return;
        }
        let detached: BTreeSet<_> = self
            .todos
            .iter()
            .filter(|t| t.project_id.is_none() && t.target.is_none() && t.attachments.is_empty())
            .map(|t| (t.id.as_str(), t.created_at))
            .collect();
        for removed in self.removals.values_mut() {
            removed
                .todos
                .retain(|id, link| detached.contains(&(id.as_str(), link.created_at)));
        }
    }

    pub(in crate::session::workbench_hub) fn forget_detached_todo(&mut self, id: &str) {
        for old in self.removals.values_mut() {
            old.todos.remove(id);
        }
    }
    pub(in crate::session::workbench_hub) fn forget_detached_library(&mut self, id: &str) {
        for old in self.removals.values_mut() {
            old.library.remove(id);
        }
    }
    pub(in crate::session::workbench_hub) fn removal_summaries(&self) -> Vec<Summary> {
        if self.removals.is_empty() {
            return Vec::new();
        }
        let todos = self.todos.iter().map(|t| (t.id.as_str(), t)).collect();
        let mut summaries = self
            .removals
            .values()
            .map(|r| r.summary(&todos))
            .collect::<Vec<_>>();
        summaries.sort_by_key(|r| std::cmp::Reverse(r.removed_at));
        summaries
    }

    pub(in crate::session::workbench_hub) fn removed_uses_contact(&self, id: &str) -> bool {
        self.removals.values().any(|r| {
            r.project.details.owner() == Some(id)
                || r.assignments.iter().any(|a| a.contact_id == id)
        })
    }

    // 旧业务备份、交换包不能覆盖可撤销记录，更不能借复用的目录号接管现有授权。
    pub(in crate::session::workbench_hub) fn check_project_documents(
        &self,
        projects: &[HubProject],
    ) -> Result<()> {
        let current: BTreeMap<_, _> = self
            .projects
            .iter()
            .map(|p| (&p.id, p.created_at))
            .collect();
        let mut referenced = self.knowledge_target_ids(knowledge::Kind::Project);
        referenced.extend(
            self.library_items
                .iter()
                .flat_map(|i| i.project_ids.iter().map(String::as_str)),
        );
        for p in projects {
            let identity_conflict = match current.get(&p.id) {
                Some(created) => *created != p.created_at,
                None => referenced.contains(p.id.as_str()),
            };
            if identity_conflict {
                return Err(conflict());
            }
        }
        self.check_project_fields(projects)
    }

    // 本机移除与撤销持有项目原记录，不把仍指向它的知识引用视为交换包抢占。
    fn check_project_fields(&self, projects: &[HubProject]) -> Result<()> {
        let mut ids = BTreeSet::new();
        let mut folders = BTreeSet::new();
        let reserved: BTreeSet<_> = self
            .removals
            .values()
            .flat_map(|r| r.project.folders.iter().map(|f| &f.id))
            .collect();
        let owners: BTreeMap<_, _> = self
            .projects
            .iter()
            .flat_map(|p| p.folders.iter().map(|f| (&f.id, &p.id)))
            .collect();
        for p in projects {
            if self.removals.contains_key(&p.id) {
                return Err(conflict());
            }
            if !valid_id(&p.id)
                || !ids.insert(&p.id)
                || p.name.trim().is_empty()
                || location(&p.details.location).is_err()
                || p.progress > 100
                || p.details.manual_percent.is_some_and(|v| v > 100)
                || p.details.color.as_deref().is_some_and(|v| !valid_color(v))
            {
                return Err(invalid());
            }
            todo_details::check_dates(p.start_date.as_deref(), p.due_date.as_deref())?;
            for f in &p.folders {
                if !valid_id(&f.id)
                    || f.id.contains(':')
                    || !folders.insert(&f.id)
                    || reserved.contains(&f.id)
                    || owners.get(&f.id).is_some_and(|id| **id != p.id)
                    || (self.root_bindings.contains_key(&f.id)
                        && self.canvas_binding(&p.id, &f.id).is_none())
                {
                    return Err(conflict());
                }
            }
        }
        Ok(())
    }

    fn detach(&mut self, id: &str) -> Result<RootChange> {
        self.check_transfer_project_removal(id)?;
        let pos = unique_target(self.projects.iter().enumerate().filter(|(_, p)| p.id == id))?.0;
        self.check_project_fields(std::slice::from_ref(&self.projects[pos]))?;
        let project = self.projects.remove(pos);
        let mut removed = Removal {
            project,
            removed_at: now_ms(),
            bindings: Bindings::new(),
            versions: self.version_index.remove(id),
            assignments: Vec::new(),
            todos: BTreeMap::new(),
            library: BTreeMap::new(),
        };
        self.contact_assignments.retain(|a| {
            if a.project_id != id {
                return true;
            }
            removed.assignments.push(a.clone());
            false
        });
        let mut roots = Vec::new();
        for folder in &removed.project.folders {
            roots.push(folder.id.clone());
            if let Some(binding) = self.root_bindings.remove(&folder.id) {
                removed.bindings.insert(folder.id.clone(), binding);
            }
        }
        for t in &mut self.todos {
            if t.project_id.as_deref() == Some(id) {
                removed.todos.insert(
                    t.id.clone(),
                    Detached {
                        dependencies: std::mem::take(&mut t.dependencies),
                        milestone: std::mem::take(&mut t.milestone),
                        created_at: t.created_at,
                        target: t.target.take(),
                        attachments: std::mem::take(&mut t.attachments),
                    },
                );
                t.project_id = None;
            }
        }
        for item in &mut self.library_items {
            if item.project_ids.iter().any(|p| p == id) {
                removed.library.insert(item.id.clone(), item.created_at);
                item.project_ids.retain(|p| p != id);
            }
        }
        self.removals.insert(id.to_owned(), removed);
        Ok(RootChange::Remove(roots))
    }

    fn reattach(&mut self, id: &str) -> Result<RootChange> {
        let removed = self
            .removals
            .remove(id)
            .ok_or(Error::Query { code: "NOT_FOUND" })?;
        let summary = removed.summary(&self.todos.iter().map(|t| (t.id.as_str(), t)).collect());
        if !summary.schedule_conflicts.is_empty() || !summary.missing_milestone_todo_ids.is_empty()
        {
            return Err(Error::Query {
                code: "SCHEDULE_CONFLICT",
            });
        }
        let retained: BTreeSet<_> = self
            .todos
            .iter()
            .filter(|t| {
                t.kind == "task" && removed.todos.get(&t.id).is_some_and(|link| link.matches(t))
            })
            .map(|t| t.id.clone())
            .collect();
        let p = removed.project;
        if p.id != id
            || self.projects.iter().any(|active| active.id == id)
            || self.version_index.contains_key(id)
        {
            return Err(conflict());
        }
        self.check_project_fields(std::slice::from_ref(&p))?;
        for f in &p.folders {
            if self.root_bindings.contains_key(&f.id) {
                return Err(conflict());
            }
        }
        self.root_bindings.extend(removed.bindings);
        if let Some(index) = removed.versions {
            self.version_index.insert(id.into(), index);
        }
        self.contact_assignments.extend(removed.assignments);
        // 独立待办可继续编辑。只接回原号且尚未改挂的条目，保留新的正文、勾选、指派和日期。
        for t in &mut self.todos {
            if let Some(link) = removed.todos.get(&t.id).filter(|link| link.matches(t)) {
                t.project_id = Some(id.into());
                if retained.contains(&t.id) {
                    t.dependencies = link
                        .dependencies
                        .iter()
                        .filter(|dep| retained.contains(*dep))
                        .cloned()
                        .collect();
                    t.milestone = link.milestone;
                }
                t.target.clone_from(&link.target);
                t.attachments.clone_from(&link.attachments);
            }
        }
        for item in &mut self.library_items {
            if removed.library.get(&item.id) == Some(&item.created_at)
                && !item.project_ids.iter().any(|p| p == id)
            {
                item.project_ids.push(id.into());
            }
        }
        self.projects.push(p);
        self.validate_contacts()?;
        self.validate_versions()?;
        Ok(RootChange::Restore(id.to_owned()))
    }
}

impl Desktop {
    // 先备好私有映射，工作台写入失败绝不启用读取。临发布时再核对用户选择的物理根。
    pub(in crate::session::workbench_hub) fn reauthorize_original(
        &self,
        state: &mut HubState,
        id: &str,
        folder: &str,
        path: &Path,
        binding: &RootBinding,
    ) -> Result<()> {
        let mut all = self.all_private_paths(&state.space_id)?;
        all.remove(&format!("{RESERVED}{folder}"));
        all.insert(folder.into(), path.into());
        let private = self.hub_paths_file(&state.space_id);
        let payload = serde_json::to_vec_pretty(&all).map_err(|_| WorkspaceError::StorageError)?;
        let staged = stage_bytes(&private, &payload)?;
        if let Err(err) = self.persist_hub_state(state) {
            let _ = fs::remove_file(staged);
            return Err(err);
        }
        if RootBinding::selected(id, path).as_ref().ok() != Some(binding) {
            let _ = fs::remove_file(staged);
            return Err(Error::Query {
                code: "ROOTS_REVOKED",
            });
        }
        publish_staged(staged, &private).map_err(|_| Error::Query {
            code: "ROOTS_REVOKED",
        })
    }

    #[cfg(test)]
    pub fn hub_project_delete(&self, s: &str, id: &str) -> Result<HubState> {
        let state = self.hub_state_read(s)?;
        self.project_remove(s, id, tests_guard(&state))
    }
    pub fn project_remove(&self, s: &str, id: &str, guard: HubWriteGuard) -> Result<HubState> {
        self.project_change(s, id, guard, false)
    }
    pub fn hub_project_restore(&self, s: &str, id: &str, guard: HubWriteGuard) -> Result<HubState> {
        self.project_change(s, id, guard, true)
    }
    fn project_change(
        &self,
        s: &str,
        id: &str,
        guard: HubWriteGuard,
        restore: bool,
    ) -> Result<HubState> {
        let action = if restore {
            "project.restore"
        } else {
            "project.remove"
        };
        self.guarded_hub_write(
            s,
            guard,
            action,
            id,
            |_, _| Ok(vec![]),
            |state, id, pending| {
                pending.project_roots = Some(if restore {
                    state.reattach(id)?
                } else {
                    state.detach(id)?
                });
                Ok(Some(activity::Change {
                    object_kind: "project",
                    object_id: id.into(),
                    project_id: Some(id.into()),
                    reason: if restore {
                        "project.restored"
                    } else {
                        "project.removed"
                    },
                }))
            },
        )
    }

    pub(in crate::session::workbench_hub) fn commit_project_roots(
        &self,
        inner: &mut Inner,
        state: &mut HubState,
        paths: &mut Paths,
        change: RootChange,
    ) -> Result<()> {
        let mut all = self.all_private_paths(&state.space_id)?;
        let prior = all.clone();
        let restoring = matches!(change, RootChange::Restore(_));
        let mut revoked = Vec::new();
        match change {
            RootChange::Remove(folders) => {
                for key in folders {
                    if let Some(path) = all.remove(&key) {
                        all.insert(format!("{RESERVED}{key}"), path);
                    }
                    paths.remove(&key);
                    revoked.push(key);
                }
            }
            RootChange::Restore(id) => {
                let project = unique_target(state.projects.iter().filter(|p| p.id == id))?;
                for folder in &project.folders {
                    let key = &folder.id;
                    let path = all
                        .remove(&format!("{RESERVED}{key}"))
                        .or_else(|| all.remove(key));
                    let Some(path) = path else { continue };
                    if state.canvas_binding(&id, key).is_some_and(|binding| {
                        RootBinding::selected(&id, &path).as_ref().ok() == Some(binding)
                    }) {
                        paths.insert(key.clone(), path.clone());
                        all.insert(key.clone(), path);
                    }
                }
            }
        }
        let invalidate = |inner: &mut Inner| {
            for folder in revoked {
                inner.stop_collection(Some(&folder));
            }
            inner.clear_folder_pages();
            inner.clear_versions();
        };
        if all == prior {
            self.persist_hub_state(state)?;
            invalidate(inner);
            return Ok(());
        }
        let path = self.hub_state_path(&state.space_id);
        let stage = stage_bytes(&path, &self.encode_next_hub_state(state)?)?;
        let private = self.hub_paths_file(&state.space_id);
        if let Err(error) = atomic_write_json(&private, &all) {
            let _ = fs::remove_file(stage);
            return Err(error);
        }
        // 私有授权已提交后即使工作台发布失败，也必须立刻失效。
        invalidate(inner);
        #[cfg(test)]
        super::super::tests::reads::after_io();
        if publish_staged(stage, &path).is_err() {
            if restoring {
                atomic_write_json(&private, &prior)?;
            }
            return Err(Error::Query {
                code: "ROOTS_REVOKED",
            });
        }
        Ok(())
    }
}
