use super::*;

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Input {
    project_id: String,
    action: Action,
    #[serde(default)]
    selections: Vec<Choice>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Choice {
    folder_id: String,
    stable_id: String,
    catalog_revision: String,
}

impl Input {
    fn validate(&self, state: &HubState) -> Result<Vec<Selection>> {
        unique_target(state.projects.iter().filter(|p| p.id == self.project_id))?;
        let index = state.version_index.get(&self.project_id);
        let groups = index.map(|idx| idx.groups.as_slice()).unwrap_or_default();
        let ids = match &self.action {
            Action::Create { members, .. } | Action::Add { members, .. } => {
                if groups
                    .iter()
                    .flat_map(|g| &g.members)
                    .any(|m| members.contains(m))
                {
                    return Err(conflict());
                }
                members.as_slice()
            }
            Action::SetFinal { record_id, .. } => record_id.as_slice(),
            Action::Remove { .. } => &[],
        };
        if ids.len() > 256 || ids.len() != self.selections.len() {
            return Err(invalid());
        }
        let mut expected: BTreeSet<_> = ids.iter().collect();
        let mut requested = Vec::new();
        for choice in &self.selections {
            if !expected.remove(&choice.stable_id)
                || choice.stable_id.len() != 64
                || !choice.stable_id.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(invalid());
            }
            let t = TodoTarget {
                space_id: state.space_id.clone(),
                project_id: self.project_id.clone(),
                folder_id: choice.folder_id.clone(),
                kind: TargetKind::File,
                stable_id: choice.stable_id.clone(),
            };
            if index
                .and_then(|i| i.targets.get(&choice.stable_id))
                .is_some_and(|old| old != &t)
            {
                return Err(invalid());
            }
            requested.push(Selection {
                version_preview: true,
                confirmed_reference: false,
                target: t,
                catalog_revision: choice.catalog_revision.clone(),
            });
        }
        Ok(requested)
    }
}

impl Desktop {
    pub fn hub_versions_edit(
        &self,
        session: &str,
        input: Input,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        self.guarded_hub_write(
            session,
            guard,
            "versions.edit",
            input,
            |state, input| input.validate(state),
            |state, input, pending| {
                state.check_continuation_edit(&input.project_id, &input.action, &pending.proofs)?;
                let selections = input.validate(state)?;
                let index = state
                    .version_index
                    .entry(input.project_id.clone())
                    .or_default();
                let (id, reason) = match &input.action {
                    Action::Create { .. } => (None, "versions.created"),
                    Action::Add { group_id, .. } => (Some(group_id.clone()), "versions.added"),
                    Action::Remove { group_id, .. } => (Some(group_id.clone()), "versions.removed"),
                    Action::SetFinal { group_id, .. } => {
                        (Some(group_id.clone()), "versions.final.changed")
                    }
                };
                // 先保存这次变更的对象。移出后可能已经不在索引中，不能借用当前定稿。
                let member = match &input.action {
                    Action::Create { .. } => None,
                    Action::Add { members, .. } => match members.as_slice() {
                        [one] => Some(one.clone()),
                        _ => None,
                    },
                    Action::SetFinal { record_id, .. } => record_id.clone(),
                    Action::Remove { record_id, .. } => Some(record_id.clone()),
                };
                let prior_target = member
                    .as_ref()
                    .and_then(|id| index.targets.get(id))
                    .cloned();
                let grows = matches!(input.action, Action::Add { .. } | Action::SetFinal { .. });
                input.action.apply(&mut index.groups)?;
                for selection in selections {
                    index
                        .targets
                        .insert(selection.target.stable_id.clone(), selection.target);
                }
                let used: BTreeSet<_> = index.groups.iter().flat_map(Group::records).collect();
                index.targets.retain(|key, _| used.contains(key));
                let object_id = id
                    .or_else(|| index.groups.last().map(|g| g.id.clone()))
                    .ok_or_else(invalid)?;
                if grows {
                    let group = index
                        .groups
                        .iter()
                        .find(|g| g.id == object_id)
                        .ok_or_else(invalid)?
                        .clone();
                    let records = state.continuation_history(&input.project_id, &group);
                    check_group_budget(group, records)?;
                }
                let index = &state.version_index[&input.project_id];
                let group = unique_target(index.groups.iter().filter(|g| g.id == object_id))?;
                let p = unique_target(state.projects.iter().filter(|p| p.id == input.project_id))?;
                let mut snapshot = activity::Snapshot::new(
                    p,
                    state.revision + 1,
                    activity::Kind::Version,
                    reason,
                    "versionGroup",
                    &object_id,
                    &group.name,
                );
                snapshot.sources = group
                    .members
                    .iter()
                    .filter_map(|id| index.targets.get(id))
                    .cloned()
                    .collect();
                if reason == "versions.removed" {
                    snapshot.sources.extend(prior_target.clone());
                }
                snapshot.event.version_id = member;
                snapshot.roots = group
                    .members
                    .iter()
                    .filter_map(|id| index.targets.get(id).map(|t| t.folder_id.clone()))
                    .chain(prior_target.map(|t| t.folder_id))
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                state.timeline.push(snapshot);
                Ok(Some(activity::Change {
                    object_kind: "versionGroup",
                    object_id,
                    project_id: Some(input.project_id),
                    reason,
                }))
            },
        )
    }

    // 只有新操作会进入这里。发布预览中的目录记录后，仍由普通批查再次扫描并在写锁内核实。
    pub(in super::super) fn publish_version_preview(
        &self,
        s: &str,
        q: &TodoTargetsQuery,
        revision: &str,
    ) -> Result<()> {
        let mut inner = self.active(s)?;
        if inner.window(&self.label)?.versions_pending() {
            return Err(WorkspaceError::StaleRevision.into());
        }
        let Some(mut pending) = inner
            .window(&self.label)?
            .version_previews
            .remove(&q.folder_id)
        else {
            return Ok(());
        };
        if pending.q.space_id != q.space_id
            || pending.q.project_id != q.project_id
            || pending.q.expected_revision != q.expected_revision
            || pending.scanned.view().revision != revision
        {
            return Err(WorkspaceError::StaleRevision.into());
        }
        pending.check(self, s, &mut inner)?;
        pending
            .catalog
            .commit(pending.scanned, &pending.browser, inner.store()?, s)?;
        Ok(())
    }
}

impl Index {
    pub(in crate::session::workbench_hub) fn contains_event_target(
        &self,
        id: &str,
        member: Option<&str>,
    ) -> bool {
        self.groups
            .iter()
            .any(|g| g.id == id && member.is_none_or(|m| g.members.iter().any(|id| id == m)))
    }
}
