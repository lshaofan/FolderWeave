use super::*;

impl Prepared {
    pub(super) fn review(&self, state: &HubState) -> Result<Preview> {
        let q = &self.query;
        let source = &self.loaded.package.workbench;
        todo_details::check_dates(Some(&q.start_date), None)?;
        if q.name.trim().is_empty()
            || q.name.chars().count() > 256
            || q.code.chars().count() > 128
            || q.name.chars().chain(q.code.chars()).any(char::is_control)
        {
            return Err(invalid());
        }
        let mut conflicts = Vec::new();
        let mut warnings = Vec::new();
        if state
            .projects
            .iter()
            .any(|p| p.name.trim().to_lowercase() == q.name.trim().to_lowercase())
        {
            conflicts.push("PROJECT_NAME_EXISTS".into());
        }
        if !q.code.trim().is_empty()
            && state
                .projects
                .iter()
                .any(|p| p.code.trim().eq_ignore_ascii_case(q.code.trim()))
        {
            conflicts.push("PROJECT_CODE_EXISTS".into());
        }
        let mut seen = BTreeSet::new();
        for (key, id) in &q.role_mappings {
            let slot = source
                .roles
                .iter()
                .find(|slot| &slot.id == key)
                .ok_or_else(invalid)?;
            state.contact(id)?;
            if !seen.insert((id, slot.label.trim()))
                && !conflicts.iter().any(|v| v == "DUPLICATE_ASSIGNMENT")
            {
                conflicts.push("DUPLICATE_ASSIGNMENT".into());
            }
        }
        let mut review_reference = false;
        for (key, id) in &q.reference_mappings {
            if !source.references.iter().any(|r| &r.id == key) {
                return Err(invalid());
            }
            let item = unique_target(state.library_items.iter().filter(|item| &item.id == id))?;
            review_reference |= item.validity != "effective"
                || !item.superseded_by_id.is_empty()
                || (!item.effective_date.is_empty() && item.effective_date > q.start_date)
                || (!item.expiry_date.is_empty() && item.expiry_date < q.start_date);
        }
        if review_reference {
            warnings.push("REFERENCE_REVIEW_REQUIRED".into());
        }
        if q.role_mappings.len() < source.roles.len() {
            warnings.push("UNASSIGNED_ROLES".into());
        }
        if q.reference_mappings.len() < source.references.len() {
            warnings.push("UNBOUND_REFERENCES".into());
        }
        let shift = |d: Option<i64>| {
            d.map(|offset| e06::template_date(&q.start_date, offset).map_err(|_| invalid()))
                .transpose()
        };
        let tasks: Vec<Dated> = source
            .tasks
            .iter()
            .map(|t| {
                Ok(Dated {
                    id: t.id.clone(),
                    title: t.title.clone(),
                    start_date: shift(t.start_offset)?,
                    due_date: shift(t.due_offset)?,
                    dependencies: t.dependencies.clone(),
                    milestone: t.milestone,
                    role_id: t.role_id.clone(),
                })
            })
            .collect::<Result<_>>()?;
        let entries: Vec<_> = tasks
            .iter()
            .map(|t| weave_app::work::schedule::ScheduleEntry {
                id: &t.id,
                start_date: t.start_date.as_deref(),
                due_date: t.due_date.as_deref(),
                dependencies: &t.dependencies,
            })
            .collect();
        if !weave_app::work::schedule::entry_conflicts(&entries).is_empty() {
            conflicts.push("SCHEDULE_CONFLICT".into());
        }
        Ok(Preview {
            preview_id: self.preview_id,
            start_date: q.start_date.clone(),
            due_date: shift(source.duration)?,
            tasks,
            conflicts,
            warnings,
        })
    }
    pub(super) fn publish(&self, state: &mut HubState, review: Preview) -> Result<String> {
        let pkg = &self.loaded.package;
        let q = &self.query;
        let source = &pkg.workbench;
        let summary = pkg.summary(q.template_id);
        let stage_id = summary
            .stages
            .first()
            .and_then(|name| state.prefs.stages.iter().find(|s| &s.name == name))
            .map(|s| s.id.clone());
        let mut project = Desktop::new_project(
            state,
            HubProjectCreateInput {
                name: q.name.clone(),
                code: q.code.clone(),
                start_date: Some(review.start_date),
                due_date: review.due_date,
                progress: Some(0),
                project_type: Some(source.project_type.clone()),
                stage_id,
                ..Default::default()
            },
        )?;
        let pid = project.id.clone();
        project.details.owner_contact_id = Some(
            source
                .owner_role
                .as_ref()
                .and_then(|r| q.role_mappings.get(r))
                .cloned(),
        );
        let plan = Plan {
            directories: summary.directories,
            stages: summary.stages,
            reviews: summary.reviews,
            rules: summary.rules,
            fields: summary.fields,
            roles: source.roles.iter().map(|r| r.label.clone()).collect(),
            references: source.references.iter().map(|r| r.label.clone()).collect(),
        };
        plan.validate()?;
        project.details.template_plan = Some(plan);
        let mut bindings = Bindings {
            rules: pkg.base.rule_structures.clone(),
            fields: pkg.base.field_definitions.clone(),
            ..Default::default()
        };
        for (index, slot) in source.roles.iter().enumerate() {
            let Some(contact_id) = q.role_mappings.get(&slot.id) else {
                continue;
            };
            let assignment = id();
            bindings.assignments.insert(assignment.clone(), index);
            state.contact_assignments.push(contacts::Assignment {
                id: assignment,
                contact_id: contact_id.clone(),
                project_id: pid.clone(),
                role: slot.label.clone(),
                kind: contacts::AssignmentKind::Project,
                target: None,
                review_title: None,
                review_id: None,
            });
        }
        let now = now_ms();
        if let Some(c) = &pkg.base.canvas_skeleton {
            let mut keys = BTreeMap::new();
            for node in &c.nodes {
                let card = id();
                keys.insert(&node.id, format!("card:{card}"));
                project.canvas_meta.free_cards.push(HubCanvasFreeCard {
                    id: card,
                    kind: "topic".into(),
                    title: node.title.clone(),
                    x: node.x,
                    y: node.y,
                    created_at: now,
                    ..Default::default()
                });
            }
            for link in &c.edges {
                project.canvas_meta.links.push(HubCanvasLink {
                    id: id(),
                    from_key: keys.get(&link.from_id).cloned().ok_or_else(invalid)?,
                    to_key: keys.get(&link.to_id).cloned().ok_or_else(invalid)?,
                    label: link.label.clone().unwrap_or_default(),
                    ..Default::default()
                });
            }
        }
        let ids: BTreeMap<_, _> = source.tasks.iter().map(|t| (&t.id, id())).collect();
        let mut tasks = Vec::new();
        for (t, d) in source.tasks.iter().zip(review.tasks) {
            if let Some(role) = &t.role_id {
                let index = source
                    .roles
                    .iter()
                    .position(|r| r.id == *role)
                    .ok_or_else(invalid)?;
                bindings.tasks.insert(ids[&t.id].clone(), index);
            }
            tasks.push(HubTodo {
                id: ids[&t.id].clone(),
                project_id: Some(pid.clone()),
                kind: t.kind.clone(),
                title: t.title.clone(),
                priority: t.priority.clone(),
                start_date: d.start_date,
                due_date: d.due_date,
                milestone: t.milestone,
                dependencies: t
                    .dependencies
                    .iter()
                    .map(|key| ids.get(key).cloned().ok_or_else(invalid))
                    .collect::<Result<_>>()?,
                assignee_contact_id: t
                    .role_id
                    .as_ref()
                    .and_then(|role| q.role_mappings.get(role))
                    .cloned(),
                weight: t.weight,
                weight_excluded: t.weight == 0,
                subtasks: t
                    .subtasks
                    .iter()
                    .map(|title| HubSubtask {
                        id: id(),
                        title: title.clone(),
                        done: false,
                    })
                    .collect(),
                completed: false,
                progress: 0,
                created_at: now,
                updated_at: now,
                tags: vec![],
                attachments: vec![],
                target: None,
                source_note_id: None,
                completed_at: None,
            });
        }
        todo_details::validate_documents(&mut tasks)?;
        schedule::validate(std::slice::from_ref(&project), &tasks)?;
        for item in &mut state.library_items {
            if q.reference_mappings.values().any(|id| id == &item.id) {
                bindings.references.insert(item.id.clone(), item.created_at);
                item.project_ids.push(pid.clone());
                item.updated_at = now;
            }
        }
        project.details.template_bindings = Some(bindings);
        state
            .timeline
            .push(activity::Snapshot::created(&project, state.revision + 1));
        state.projects.push(project);
        state.todos.extend(tasks);
        state.validate_contacts()?;
        Ok(pid)
    }
}
