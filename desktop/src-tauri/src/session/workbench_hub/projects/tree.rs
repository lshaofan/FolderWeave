//! 业务树只记录直属父项目。目录、授权、任务和画布从不随组织关系移动。
use super::*;

#[derive(Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Inherit {
    department: bool,
    location: bool,
    members: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "op",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Relation {
    Create {
        parent_id: String,
        name: String,
        #[serde(default)]
        inherit: Inherit,
    },
    Attach {
        parent_id: String,
        project_id: String,
        #[serde(default)]
        inherit: Inherit,
    },
    Detach {
        parent_id: String,
        project_id: String,
    },
    Share(targets::versions::public::Share),
    Unshare {
        parent_id: String,
        project_id: String,
        id: String,
    },
}
// 交换时区分旧包未记录、根项目明确拆出、父项目暂时停放三种情况。
// 停放关系不进入交换包，防止泄露回收记录，导回本机时也不视为拆出。
#[derive(Serialize)]
pub(in crate::session::workbench_hub) struct Outgoing {
    #[serde(flatten)]
    project: HubProject,
    #[serde(rename = "parentId", skip_serializing_if = "Option::is_none")]
    detached: Option<()>,
    #[serde(
        rename = "templatePlanSchemaComplete",
        skip_serializing_if = "Option::is_none"
    )]
    schema_complete: Option<bool>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::session::workbench_hub) struct Incoming {
    #[serde(default, deserialize_with = "deserialize_some_nullable")]
    parent_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "present_location")]
    location: Option<String>,
    #[serde(default, deserialize_with = "present_plan")]
    template_plan: Option<Option<project_template::Plan>>,
    #[serde(default)]
    template_plan_schema_complete: bool,
    #[serde(flatten)]
    project: HubProject,
}
fn present_plan<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<project_template::Plan>>, D::Error> {
    project_template::deserialize_plan(d).map(Some)
}
fn present_location<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

fn cycle() -> Error {
    Error::Query {
        code: "PROJECT_CYCLE",
    }
}

impl HubState {
    // 包含暂时移除的项目一起验环，避免恢复时出现无法解除的环；汇总只处理可见项目。
    pub(super) fn project_order(&self) -> Result<Vec<usize>> {
        let active = self.projects.len();
        let nodes: Vec<_> = self
            .projects
            .iter()
            .chain(self.removals.values().map(|r| &r.project))
            .collect();
        for p in &nodes {
            targets::versions::public::check_materials(p)?;
        }
        Self::checked_order(nodes, active)
    }
    pub(in crate::session::workbench_hub) fn exchange_projects(&mut self) -> Vec<Outgoing> {
        std::mem::take(&mut self.projects)
            .into_iter()
            .map(|mut project| {
                let detached = project.details.parent_id.is_none().then_some(());
                if project
                    .details
                    .parent_id
                    .as_ref()
                    .is_some_and(|id| self.removals.contains_key(id))
                {
                    project.details.parent_id = None;
                }
                // 对外投影已经过滤过隐藏内容，完整性必须在剥离本机结构凭据前核对。
                let schema_complete = project.details.template_plan.as_ref().map(|plan| {
                    plan.has_complete_schema(project.details.template_bindings.as_ref())
                });
                project.strip_private_for_exchange();
                Outgoing {
                    project,
                    detached,
                    schema_complete,
                }
            })
            .collect()
    }
    pub(in crate::session::workbench_hub) fn prepare_project_import(
        &self,
        documents: Vec<Incoming>,
    ) -> Result<Vec<HubProject>> {
        let mut unknown = BTreeSet::new();
        let mut incoming = Vec::with_capacity(documents.len());
        for doc in documents {
            let mut p = doc.project;
            if doc.parent_id.is_none() {
                unknown.insert(p.id.clone());
            }
            p.details.parent_id = doc.parent_id.flatten();
            let local = self
                .projects
                .iter()
                .find(|old| old.id == p.id && old.created_at == p.created_at);
            p.details.location = doc.location.unwrap_or_else(|| {
                local
                    .map(|old| old.details.location.clone())
                    .unwrap_or_default()
            });
            p.details.template_plan = project_template::Plan::from_exchange(
                doc.template_plan,
                local,
                doc.template_plan_schema_complete,
            );
            incoming.push(p);
        }
        // 先查包本身的显式关系，再补齐本机旧字段，后续验环与落盘使用同一批对象。
        Self::checked_order(incoming.iter().collect(), incoming.len())?;
        for p in &mut incoming {
            if unknown.contains(&p.id) {
                if let Some(old) = self.projects.iter().find(|old| old.id == p.id) {
                    p.details.parent_id.clone_from(&old.details.parent_id);
                }
            }
        }
        let mut merged: BTreeMap<_, _> = self.projects.iter().map(|p| (&p.id, p)).collect();
        for p in &incoming {
            if merged
                .get(&p.id)
                .is_none_or(|old| old.updated_at < p.updated_at)
            {
                merged.insert(&p.id, p);
            }
        }
        let active = merged.len();
        let nodes = merged
            .into_values()
            .chain(self.removals.values().map(|r| &r.project))
            .collect();
        Self::checked_order(nodes, active)?;
        Ok(incoming)
    }
    fn checked_order(nodes: Vec<&HubProject>, active: usize) -> Result<Vec<usize>> {
        let index: BTreeMap<_, _> = nodes
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id.as_str(), i))
            .collect();
        if index.len() != nodes.len() {
            return Err(invalid());
        }
        let mut counts = vec![0usize; nodes.len()];
        let mut parent = vec![None; nodes.len()];
        for (i, p) in nodes.iter().enumerate() {
            if let Some(id) = p.details.parent_id.as_deref() {
                let n = *index.get(id).ok_or_else(invalid)?;
                counts[n] += 1;
                parent[i] = Some(n);
            }
        }
        let mut order: Vec<_> = (0..nodes.len()).filter(|&i| counts[i] == 0).collect();
        let mut i = 0;
        while i < order.len() {
            if let Some(n) = parent[order[i]] {
                counts[n] -= 1;
                if counts[n] == 0 {
                    order.push(n);
                }
            }
            i += 1;
        }
        if order.len() != nodes.len() {
            return Err(cycle());
        }
        order.retain(|&i| i < active);
        Ok(order)
    }
    pub(in crate::session::workbench_hub) fn project_tree_for_view(&mut self) {
        for p in &mut self.projects {
            p.details.public_materials.clear();
            if p.details
                .parent_id
                .as_ref()
                .is_some_and(|id| self.removals.contains_key(id))
            {
                p.details.parent_id = None;
            }
        }
    }

    // 业务备份不会回滚当前回收记录。仍在回收中的父项目可以显式恢复；
    // 若已不在两者中，留下独立子项目，不能凭同号在将来重新获得引用。
    pub(in crate::session::workbench_hub) fn reconcile_restored_tree(&mut self) {
        let known: BTreeSet<_> = self
            .projects
            .iter()
            .map(|p| p.id.clone())
            .chain(self.removals.keys().cloned())
            .collect();
        for p in self
            .projects
            .iter_mut()
            .chain(self.removals.values_mut().map(|r| &mut r.project))
        {
            if p.details
                .parent_id
                .as_ref()
                .is_some_and(|id| !known.contains(id))
            {
                p.details.parent_id = None;
                p.details.public_materials.clear();
            }
        }
    }

    fn link_child(&mut self, parent: &str, id: &str, inherit: Inherit) -> Result<()> {
        let source = unique_target(self.projects.iter().filter(|p| p.id == parent))?;
        if parent == id {
            return Err(cycle());
        }
        let (department, location, members, owner) = (
            source.department.clone(),
            source.details.location.clone(),
            source.members.clone(),
            source.details.owner_contact_id.clone(),
        );
        let child = unique_target(self.projects.iter_mut().filter(|p| p.id == id))?;
        if child
            .details
            .parent_id
            .as_ref()
            .is_some_and(|old| !self.removals.contains_key(old))
        {
            return Err(Error::Query {
                code: "PROJECT_ALREADY_LINKED",
            });
        }
        child.details.public_materials.clear();
        child.details.parent_id = Some(parent.into());
        if inherit.department {
            child.department = department;
        }
        if inherit.location {
            child.details.location = location;
        }
        if inherit.members {
            // 负责人只从本次选中的父项目继承。旧负责人仍是成员，但不再由旧角色回填。
            let legacy = owner.is_none() && members.iter().any(|m| m.role == "owner");
            child.details.owner_contact_id = if legacy { None } else { Some(owner.flatten()) };
            if legacy {
                for m in &mut child.members {
                    if m.role == "owner" {
                        m.role = "participant".into();
                    }
                }
            }
            for mut m in members {
                if child
                    .members
                    .iter()
                    .any(|old| old.id == m.id && (old.name != m.name || old.note != m.note))
                {
                    // 旧成员号只在原项目内唯一。拆出再关联时沿用同一重映射，避免重复人员。
                    let bytes = serde_json::to_vec(&(parent, &m.id, &m.name, &m.note))
                        .map_err(|_| invalid())?;
                    m.id = weave_app::sha256_hex(&bytes);
                }
                if let Some(old) = child.members.iter_mut().find(|old| old.id == m.id) {
                    if old.name != m.name || old.note != m.note {
                        return Err(invalid());
                    }
                    old.role = m.role;
                } else {
                    child.members.push(m);
                }
            }
            let roles: Vec<_> = self
                .contact_assignments
                .iter()
                .filter(|a| a.project_id == parent && a.kind == contacts::AssignmentKind::Project)
                .cloned()
                .collect();
            for mut role in roles {
                if !self.contact_assignments.iter().any(|a| {
                    a.project_id == id
                        && a.role == role.role
                        && a.contact_id == role.contact_id
                        && a.kind == role.kind
                }) {
                    role.id = Uuid::new_v4().to_string();
                    role.project_id = id.into();
                    self.contact_assignments.push(role);
                }
            }
        }
        child.updated_at = now_ms();
        self.project_order()?;
        Ok(())
    }
}

impl Desktop {
    pub fn hub_project_relation(
        &self,
        s: &str,
        input: Relation,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        let operation = guard.operation_id.clone();
        let mut state = self.guarded_hub_write(
            s,
            guard,
            "project.relation",
            input,
            |state, input| match input {
                Relation::Share(share) => share.selections(state),
                _ => Ok(vec![]),
            },
            |state, input, pending| {
                let (id, reason) = match input {
                    Relation::Create {
                        parent_id,
                        name,
                        inherit,
                    } => {
                        let project = Self::new_project(
                            state,
                            HubProjectCreateInput {
                                name,
                                ..Default::default()
                            },
                        )?;
                        let id = project.id.clone();
                        state
                            .timeline
                            .push(activity::Snapshot::created(&project, state.revision + 1));
                        state.projects.push(project);
                        state.link_child(&parent_id, &id, inherit)?;
                        (id, "project.relation.created")
                    }
                    Relation::Attach {
                        parent_id,
                        project_id,
                        inherit,
                    } => {
                        state.link_child(&parent_id, &project_id, inherit)?;
                        (project_id, "project.relation.attached")
                    }
                    Relation::Share(share) => (
                        share.apply(state, &pending.proofs)?,
                        "project.relation.shared",
                    ),
                    Relation::Unshare {
                        parent_id,
                        project_id,
                        id,
                    } => {
                        state.unshare(&parent_id, &project_id, &id)?;
                        (project_id, "project.relation.unshared")
                    }
                    Relation::Detach {
                        parent_id,
                        project_id,
                    } => {
                        unique_target(state.projects.iter().filter(|p| p.id == parent_id))?;
                        let child = unique_target(
                            state.projects.iter_mut().filter(|p| p.id == project_id),
                        )?;
                        if child.details.parent_id.as_ref() != Some(&parent_id) {
                            return Err(invalid());
                        }
                        child.details.parent_id = None;
                        child.details.public_materials.clear();
                        child.updated_at = now_ms();
                        (project_id, "project.relation.detached")
                    }
                };
                Ok(Some(activity::Change {
                    object_kind: "project",
                    object_id: id.clone(),
                    project_id: Some(id),
                    reason,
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
