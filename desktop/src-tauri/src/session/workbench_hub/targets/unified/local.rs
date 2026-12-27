use super::*;
use weave_app::work::review::ReviewSession;
type Fields = Vec<(&'static str, String)>;

fn review_stamp(reviews: &[ReviewSession]) -> Result<String> {
    Ok(weave_app::sha256_hex(
        &serde_json::to_vec(reviews).map_err(|_| WorkspaceError::StorageError)?,
    ))
}
impl Desktop {
    pub(super) fn check_search_reviews(&self, space: &str, expected: &str) -> Result<()> {
        if !expected.is_empty() && review_stamp(&self.saved_contact_reviews(space)?)? != expected {
            return Err(stale());
        }
        Ok(())
    }
}

pub(super) struct Matcher<'a> {
    expression: &'a Expression,
    token: &'a AtomicBool,
    kind: Option<Kind>,
    view: &'a mut View,
    charged: &'a mut usize,
}
impl Matcher<'_> {
    pub(super) fn add(
        &mut self,
        kind: Kind,
        id: &str,
        title: &str,
        project: Option<&HubProject>,
        modified: u64,
        mut fields: Fields,
    ) -> Result<()> {
        check(self.token)?;
        if self.kind.is_some_and(|k| k != kind) || id.is_empty() {
            return Ok(());
        }
        let title: String = title.chars().take(256).collect();
        if let Some(p) = project {
            fields.push(("project", p.name.clone()));
            fields.push(("project", p.code.clone()));
        }
        fields.insert(0, ("name", title.clone()));
        *self.charged += fields.iter().map(|(_, v)| v.len()).sum::<usize>();
        if *self.charged > weave_app::search::MAX_INDEX_BYTES {
            return Err(CatalogError::CatalogLimit.into());
        }
        let entry = Entry {
            id: id.to_owned(),
            kind: "object".into(),
            state: String::new(),
            path: vec![title.clone()],
            size: None,
            modified_ms: i64::try_from(modified).ok().filter(|v| *v > 0),
        };
        if let Some(found) = self.expression.matches(&entry, "", &fields, self.token)? {
            self.view.push(Hit {
                hit_id: Uuid::new_v4().to_string(),
                kind,
                id: id.to_owned(),
                title,
                project_id: project.map(|p| p.id.clone()),
                folder_id: None,
                rel_path: None,
                catalog_revision: None,
                source: found.source,
                excerpt: found.excerpt,
                ranges: found.ranges,
                rank: found.rank,
            });
        }
        Ok(())
    }
}
impl Search<'_> {
    pub(super) fn matcher(&mut self) -> Matcher<'_> {
        Matcher {
            expression: &self.expression,
            token: &self.token,
            kind: self.kind,
            view: &mut self.view,
            charged: &mut self.charged,
        }
    }
    pub(super) fn local(&mut self) -> Result<String> {
        let reviews = self.wants(Kind::Review);
        let state = &self.state;
        let project = |id: &str| state.projects.iter().find(|p| p.id == id);
        let mut m = Matcher {
            expression: &self.expression,
            token: &self.token,
            kind: self.kind,
            view: &mut self.view,
            charged: &mut self.charged,
        };
        for p in &state.projects {
            m.add(
                Kind::Project,
                &p.id,
                &p.name,
                Some(p),
                p.updated_at,
                vec![
                    ("note", p.notes.clone()),
                    ("basic", p.code.clone()),
                    ("basic", p.department.clone()),
                    ("status", p.stage_id.clone()),
                ],
            )?;
        }
        for r in state.deliveries.values() {
            let v = &r.summary;
            if let Some(p) = project(&v.project_id) {
                m.add(
                    Kind::Delivery,
                    &v.delivery_id,
                    &v.output_name,
                    Some(p),
                    v.created_at,
                    vec![("basic", v.recipient.clone()), ("basic", v.purpose.clone())],
                )?;
            }
        }
        for t in &state.todos {
            let p = t.project_id.as_deref().and_then(project);
            let status = if t.completed {
                "completed"
            } else if t.progress > 0 {
                "inProgress"
            } else {
                "notStarted"
            };
            let mut fields = vec![("status", status.into()), ("basic", t.priority.clone())];
            fields.extend(t.tags.iter().cloned().map(|t| ("tag", t)));
            fields.extend(t.subtasks.iter().map(|x| ("note", x.title.clone())));
            m.add(Kind::Todo, &t.id, &t.title, p, t.updated_at, fields)?;
        }
        for c in state.contact_book.list_for_workspace(&state.space_id) {
            let redacted = c.redacted();
            if redacted.name == "已隐藏" {
                continue;
            }
            let mut fields: Fields = [redacted.title, redacted.org, redacted.group]
                .into_iter()
                .flatten()
                .map(|v| ("basic", v))
                .collect();
            for a in state
                .contact_assignments
                .iter()
                .filter(|a| a.contact_id == c.id)
            {
                if let Some(p) = project(&a.project_id) {
                    fields.push(("project", p.name.clone()));
                }
            }
            m.add(Kind::Contact, &c.id, &redacted.name, None, 0, fields)?;
        }
        for k in state
            .knowledge_pages
            .iter()
            .filter(|p| p.trashed_at.is_none())
        {
            m.add(
                Kind::Knowledge,
                &k.id,
                &k.title,
                None,
                k.updated_at,
                vec![("body", k.content.clone())],
            )?;
        }
        for i in &state.library_items {
            let mut fields = vec![
                ("note", i.notes.clone()),
                ("basic", i.source_org.clone()),
                ("basic", i.code.clone()),
                ("basic", i.subcategory.clone()),
            ];
            fields.extend(i.tags.iter().cloned().map(|t| ("tag", t)));
            fields.extend(
                i.project_ids
                    .iter()
                    .filter_map(|id| project(id))
                    .map(|p| ("project", p.name.clone())),
            );
            m.add(Kind::Library, &i.id, &i.title, None, i.updated_at, fields)?;
        }
        for n in &state.notes {
            m.add(
                Kind::Note,
                &n.id,
                n.content.lines().next().unwrap_or_default(),
                None,
                n.updated_at,
                vec![("note", n.content.clone())],
            )?;
        }
        if !reviews {
            return Ok(String::new());
        }
        let rows = self.host.saved_contact_reviews(&state.space_id)?;
        for r in &rows {
            if let Some(p) = r.project_id.as_deref().and_then(project) {
                if rows
                    .iter()
                    .filter(|o| o.id == r.id && o.project_id == r.project_id)
                    .count()
                    == 1
                {
                    m.add(
                        Kind::Review,
                        &r.id,
                        &r.title,
                        Some(p),
                        0,
                        vec![("basic", r.stage.clone())],
                    )?;
                }
            }
        }
        review_stamp(&rows)
    }
}
