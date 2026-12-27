//! 公共引用仅提供父项目的已核实版本。持久记录不保存路径或授权，查询不修改版本组。
use super::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Follow,
    Fixed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Material {
    parent_id: String,
    project_id: String,
    id: String,
    group_id: String,
    folder_id: String,
    fixed: Option<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Share {
    project_id: String,
    parent_id: String,
    group_id: String,
    mode: Mode,
    folder_id: String,
    stable_id: String,
    catalog_revision: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Read {
    space_id: String,
    expected_revision: u64,
    project_id: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    items: Vec<Item>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    id: String,
    mode: Mode,
    group_id: String,
    group_name: Option<String>,
    status: &'static str,
    target: Option<HubTarget>,
}

pub(in crate::session::workbench_hub) fn check_materials(project: &HubProject) -> Result<()> {
    let items = &project.details.public_materials;
    let mut ids = HashSet::new();
    let mut selections = HashSet::new();
    let hash = |s: &str| {
        s.len() == 64
            && s.bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    };
    if items.len() > 256
        || items.iter().any(|m| {
            m.project_id != project.id
                || project.details.parent_id.as_ref() != Some(&m.parent_id)
                || Uuid::parse_str(&m.folder_id).is_err()
                || Uuid::parse_str(&m.id).is_err()
                || !ids.insert(&m.id)
                || !selections.insert((&m.group_id, &m.fixed))
                || m.fixed.as_deref().is_some_and(|id| !hash(id))
                || !(Uuid::parse_str(&m.group_id).is_ok()
                    || m.group_id.strip_prefix("project:").is_some_and(hash))
        })
    {
        return Err(invalid());
    }
    Ok(())
}
fn visible(
    state: &HubState,
    project: &HubProject,
    folder: &str,
    stable: &str,
    path: &[String],
) -> bool {
    let meta = &project.canvas_meta;
    !meta
        .node_styles
        .get(&format!("{folder}::"))
        .is_some_and(|v| v.hidden)
        && !meta
            .node_styles
            .get(&format!("target:{stable}"))
            .is_some_and(|v| v.hidden)
        && path.iter().enumerate().all(|(i, n)| {
            let dir = i + 1 < path.len();
            !should_hide_entry(n, dir, &state.prefs.file_display)
                && pages::canvas_visible(folder, meta, &path[..i], n, dir)
        })
}
impl HubState {
    fn child_index(&self, parent: &str, child: &str) -> Result<usize> {
        unique_target(self.projects.iter().filter(|p| p.id == parent))?;
        Ok(unique_target(
            self.projects
                .iter()
                .enumerate()
                .filter(|(_, p)| p.id == child && p.details.parent_id.as_deref() == Some(parent)),
        )?
        .0)
    }
    pub(in crate::session::workbench_hub) fn unshare(
        &mut self,
        parent: &str,
        child: &str,
        id: &str,
    ) -> Result<()> {
        let i = self.child_index(parent, child)?;
        let p = &mut self.projects[i];
        let index = unique_target(
            p.details
                .public_materials
                .iter()
                .enumerate()
                .filter(|(_, item)| item.id == id),
        )?
        .0;
        p.details.public_materials.remove(index);
        p.updated_at = now_ms();
        Ok(())
    }
}
impl Share {
    pub(in crate::session::workbench_hub) fn selections(
        &self,
        state: &HubState,
    ) -> Result<Vec<Selection>> {
        state.child_index(&self.parent_id, &self.project_id)?;
        let target = TodoTarget {
            space_id: state.space_id.clone(),
            project_id: self.parent_id.clone(),
            folder_id: self.folder_id.clone(),
            stable_id: self.stable_id.clone(),
            kind: TargetKind::File,
        };
        Ok(vec![Selection {
            target,
            catalog_revision: self.catalog_revision.clone(),
            confirmed_reference: false,
            version_preview: true,
        }])
    }

    pub(in crate::session::workbench_hub) fn apply(
        self,
        state: &mut HubState,
        proofs: &[BatchProof],
    ) -> Result<String> {
        let i = state.child_index(&self.parent_id, &self.project_id)?;
        let parent = unique_target(state.projects.iter().filter(|p| p.id == self.parent_id))?;
        let [proof] = proofs else {
            return Err(invalid());
        };
        let (_, rows) = proof.order_inputs(&self.folder_id).ok_or_else(invalid)?;
        let entry = unique_target(rows.iter().filter(|r| r.stable_id == self.stable_id))?;
        if !visible(
            state,
            parent,
            &self.folder_id,
            &self.stable_id,
            &entry.rel_path,
        ) {
            return Err(BrowseError::AccessDenied.into());
        }
        let native = proof.public_groups.as_ref().ok_or_else(invalid)?;
        let groups = state
            .version_index
            .get(&parent.id)
            .into_iter()
            .flat_map(|i| &i.groups)
            .chain(native);
        let selected = unique_target(groups.clone().filter(|g| g.id == self.group_id))?;
        if !selected.members.contains(&self.stable_id)
            || self.mode == Mode::Follow && selected.final_id.as_ref() != Some(&self.stable_id)
            || groups
                .filter(|g| g.id != self.group_id)
                .any(|g| g.members.iter().any(|id| selected.members.contains(id)))
        {
            return Err(conflict());
        }
        let child = &mut state.projects[i];
        let items = &mut child.details.public_materials;
        let fixed = (self.mode == Mode::Fixed).then_some(self.stable_id);
        if items.len() >= 256 {
            return Err(CatalogError::CatalogLimit.into());
        }
        if items
            .iter()
            .any(|m| m.group_id == self.group_id && m.fixed == fixed)
        {
            return Err(Error::Query {
                code: "DUPLICATE_REFERENCE",
            });
        }
        items.push(Material {
            parent_id: self.parent_id,
            project_id: self.project_id.clone(),
            id: Uuid::new_v4().to_string(),
            group_id: self.group_id,
            folder_id: self.folder_id,
            fixed,
        });
        child.updated_at = now_ms();
        Ok(self.project_id)
    }
}

impl Desktop {
    pub fn hub_project_public(&self, s: &str, q: Read) -> Result<Reply> {
        let (mut state, permissions) = {
            let mut inner = self.active(s)?;
            if inner.store()?.current()?.active_id != q.space_id {
                return Err(WorkspaceError::StaleSession.into());
            }
            let state = self.load_hub_state_raw(&q.space_id)?;
            if state.revision != q.expected_revision {
                return Err(WorkspaceError::StaleRevision.into());
            }
            let child = unique_target(state.projects.iter().filter(|p| p.id == q.project_id))?;
            if child.details.public_materials.is_empty()
                || child
                    .details
                    .parent_id
                    .as_ref()
                    .is_some_and(|id| state.removals.contains_key(id))
            {
                return Ok(Reply { items: vec![] });
            }
            let pid = child.details.parent_id.as_ref().ok_or_else(invalid)?;
            let parent = unique_target(state.projects.iter().filter(|p| p.id == *pid))?;
            let window = inner.window(&self.label)?;
            let permissions = parent
                .folders
                .iter()
                .map(|f| Arc::downgrade(window.folder_reads.entry(f.id.clone()).or_default()))
                .collect::<Vec<_>>();
            (state, permissions)
        };
        let child = unique_target(state.projects.iter().filter(|p| p.id == q.project_id))?;
        let materials = child.details.public_materials.clone();
        let parent_id = child.details.parent_id.clone().ok_or_else(invalid)?;
        let index = state.version_index.get(&parent_id);
        let mut folders = BTreeSet::new();
        for m in &materials {
            if let Some((i, g)) =
                index.and_then(|i| i.groups.iter().find(|g| g.id == m.group_id).map(|g| (i, g)))
            {
                folders.extend(
                    g.members
                        .iter()
                        .filter_map(|id| i.targets.get(id))
                        .map(|t| t.folder_id.clone()),
                );
            } else if m.group_id.starts_with("project:") {
                folders.insert(m.folder_id.clone());
            }
        }
        let parent = unique_target(state.projects.iter_mut().filter(|p| p.id == parent_id))?;
        parent.folders.retain(|f| folders.contains(&f.id));
        let query = Query {
            space_id: q.space_id.clone(),
            expected_revision: q.expected_revision,
            project_id: parent_id.clone(),
            job_id: Uuid::new_v4().to_string(),
            offset: 0,
            generation: None,
        };
        let (view, previews) = self.scan_versions(s, query, &state, |_| {
            permissions.iter().all(|p| p.strong_count() > 0)
        })?;
        let parent = unique_target(state.projects.iter().filter(|p| p.id == parent_id))?;
        let mut items = Vec::new();
        for m in materials {
            let mut item = Item {
                id: m.id,
                mode: if m.fixed.is_some() {
                    Mode::Fixed
                } else {
                    Mode::Follow
                },
                group_id: m.group_id,
                group_name: None,
                status: "unavailable",
                target: None,
            };
            if let Some(g) = view.groups.iter().find(|g| g.group.id == item.group_id) {
                if g.conflict {
                    item.status = "conflict";
                } else if let Some(id) = m.fixed.as_ref().or(g.group.final_id.as_ref()) {
                    if let Some(f) = view.files.iter().find(|f| {
                        f.stable_id == *id
                            && g.group.members.contains(id)
                            && visible(&state, parent, &f.folder_id, id, &f.rel_path)
                    }) {
                        item.group_name = Some(g.group.name.clone());
                        item.status = "available";
                        item.target = Some(HubTarget {
                            space_id: q.space_id.clone(),
                            revision: q.expected_revision,
                            project_id: parent_id.clone(),
                            folder_id: f.folder_id.clone(),
                            stable_id: id.clone(),
                            current_stable_id: None,
                            kind: TargetKind::File,
                            rel_path: f.rel_path.clone(),
                            catalog_revision: f.catalog_revision.clone(),
                        });
                    }
                } else {
                    item.status = "noFinal";
                }
            }
            items.push(item);
        }
        let mut inner = self.active(s)?;
        if inner.store()?.current()?.active_id != q.space_id
            || self.load_hub_state_raw(&q.space_id)?.revision != q.expected_revision
        {
            return Err(WorkspaceError::StaleRevision.into());
        }
        for preview in previews.values() {
            preview.check(self, s, &mut inner)?;
        }
        Ok(Reply { items })
    }
}
