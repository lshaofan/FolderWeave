use super::*;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Rebinding {
    project_id: String,
    previous_folder_id: String,
    folder_id: String,
}

impl Batch {
    // 仅在历史预演副本上改路由。撤权后不凭旧相对路径寻找新根。
    pub(super) fn authorize_history(
        &mut self,
        state: &HubState,
        action: Action,
    ) -> Result<Vec<Rebinding>> {
        let mut changes = Vec::new();
        let restore = action == Action::Undo
            && self.action == FileOpKind::Trash
            && self.status == Status::Completed;
        // 旧批次仅能使用原根本身的目录凭据，或本批次独占的收件来源凭据。
        if self.destination.rel_path.is_empty() {
            self.roots
                .entry(self.destination.folder_id.clone())
                .or_insert_with(|| self.dest_parent.clone());
        }
        for step in &self.steps {
            if step.source.rel_path.len() == 1 {
                self.roots
                    .entry(step.source.folder_id.clone())
                    .or_insert_with(|| step.source_parent.clone());
            } else if action == Action::Resume && !self.roots.contains_key(&step.source.folder_id) {
                if let Some(id) = &step.source.inbox_id {
                    let root = state.transfer_inbox_root(
                        id,
                        &step.source.project_id,
                        &step.source.folder_id,
                    )?;
                    self.roots
                        .insert(step.source.folder_id.clone(), root.into());
                }
            }
        }
        for place in std::iter::once(&mut self.destination)
            .chain(self.steps.iter_mut().map(|s| &mut s.source))
        {
            let project =
                unique_target(state.projects.iter().filter(|p| p.id == place.project_id))?;
            let proof = self.roots.get(&place.folder_id);
            if let Some(binding) = state.root_bindings.get(&place.folder_id) {
                if binding.project_id != place.project_id
                    || proof.is_some_and(|key| key != &binding.root_key)
                {
                    return Err(changed());
                }
                continue;
            }
            if action != Action::Resume && !restore {
                return Err(fault("UNBOUND"));
            }
            let root = proof.ok_or_else(|| fault("UNBOUND"))?;
            let current = unique_target(project.folders.iter().filter(|f| {
                state
                    .root_bindings
                    .get(&f.id)
                    .is_some_and(|g| g.project_id == project.id && &g.root_key == root)
            }))?;
            if !changes
                .iter()
                .any(|r: &Rebinding| r.previous_folder_id == place.folder_id)
            {
                changes.push(Rebinding {
                    project_id: project.id.clone(),
                    previous_folder_id: place.folder_id.clone(),
                    folder_id: current.id.clone(),
                });
            }
            self.roots.insert(current.id.clone(), root.clone());
            place.folder_id.clone_from(&current.id);
        }
        Ok(changes)
    }

    // 只转移原批次已独占的收件行。先在预演副本验证，确认后与批次路由同一次落盘。
    pub(super) fn update_inbox_grants(&self, state: &mut HubState) -> Result<()> {
        for (index, step) in self.steps.iter().enumerate() {
            let Some(id) = &step.source.inbox_id else {
                continue;
            };
            let Some(old) = state.transfers.get(&self.id) else {
                continue;
            };
            let prior = &old.steps.get(index).ok_or_else(changed)?.source;
            if prior.folder_id == step.source.folder_id {
                continue;
            }
            if old.status != Status::Pending
                || prior.inbox_id.as_ref() != Some(id)
                || prior.project_id != step.source.project_id
            {
                return Err(changed());
            }
            let previous = prior.folder_id.clone();
            state.rebind_transfer_source(
                id,
                &step.source.project_id,
                &previous,
                &step.source.folder_id,
            )?;
        }
        Ok(())
    }
}
