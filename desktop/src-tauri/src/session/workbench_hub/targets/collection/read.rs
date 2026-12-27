use super::*;
use weave_app::browser::catalog::CatalogError;
use weave_app::file_ops::rules::{
    plan_rules, LocalRule, RuleAction, RuleCondition, RuleEngineConfig, RuleTargetItem,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    space_id: String,
    expected_revision: u64,
    #[serde(default)]
    offset: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    space_id: String,
    revision: u64,
    total: usize,
    pub(super) items: Vec<Item>,
    pub(super) watching: Vec<Watching>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Watching {
    pub(super) project_id: String,
    pub(super) folder_id: String,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub(super) project_id: String,
    reasons: Vec<&'static str>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub(super) id: String,
    pub(super) state: State,
    format: CaptureFormat,
    pub(super) label: String,
    added_at: u64,
    source_project_id: Option<String>,
    pub(super) source_folder_id: Option<String>,
    pub(super) rel_path: Option<Vec<String>>,
    pub(super) catalog_revision: Option<String>,
    pub(super) unavailable: Option<&'static str>,
    pub(super) suggestions: Vec<Suggestion>,
    eligible_project_ids: Vec<String>,
    pub(super) placed: Option<Placement>,
}

fn local_rules(state: &HubState) -> Vec<LocalRule> {
    state
        .projects
        .iter()
        .flat_map(|p| {
            [
                ("projectCode", &p.code, 30),
                ("projectName", &p.name, 20),
                ("department", &p.department, 10),
            ]
            .into_iter()
            .filter(|(_, v, _)| !v.trim().is_empty())
            .map(|(name, value, priority)| LocalRule {
                id: p.id.clone(),
                name: name.into(),
                priority,
                enabled: true,
                match_all: true,
                conditions: vec![RuleCondition::NameContains(value.clone())],
                actions: vec![RuleAction::AddToCanvas(p.id.clone())],
            })
        })
        .collect()
}

fn suggestions(label: &str, source: Option<&str>, rules: &[LocalRule]) -> Vec<Suggestion> {
    let target = RuleTargetItem {
        record_id: String::new(),
        name: label.to_owned(),
        size: 0,
        tags: vec![],
    };
    let mut result: Vec<Suggestion> = Vec::new();
    let mut add = |id: &str, reason| {
        if let Some(s) = result.iter_mut().find(|s| s.project_id == id) {
            s.reasons.push(reason);
        } else {
            result.push(Suggestion {
                project_id: id.to_owned(),
                reasons: vec![reason],
            });
        }
    };
    for entry in plan_rules(&RuleEngineConfig::default(), rules, &[target]).entries {
        add(
            &entry.rule_id,
            match entry.rule_name.as_str() {
                "projectCode" => "projectCode",
                "projectName" => "projectName",
                _ => "department",
            },
        );
    }
    if let Some(source) = source {
        add(source, "sourceProject");
    }
    result.truncate(12);
    result
}

impl Desktop {
    pub fn hub_inbox_read(&self, s: &str, q: Query) -> Result<View> {
        // 文件系统事件可能晚于枚举送达。只重试同一工作台修订；撤权取消直接退出。
        for _ in 0..2 {
            match self.read_collection_page(s, &q) {
                Err(
                    Error::Workspace(WorkspaceError::StaleRevision)
                    | Error::Catalog(
                        CatalogError::RescanRequired
                        | CatalogError::Workspace(WorkspaceError::StaleRevision),
                    ),
                ) => continue,
                other => return other,
            }
        }
        self.read_collection_page(s, &q)
    }

    fn read_collection_page(&self, s: &str, q: &Query) -> Result<View> {
        let mut state = {
            let mut inner = self.active(s)?;
            if inner.store()?.current()?.active_id != q.space_id {
                return Err(WorkspaceError::StaleSession.into());
            }
            self.load_hub_state_raw(&q.space_id)?
        };
        if state.revision != q.expected_revision {
            return Err(WorkspaceError::StaleRevision.into());
        }
        state.project_collection(None);
        let total = state.collection.len();
        state
            .collection
            .sort_by_key(|r| std::cmp::Reverse(r.added_at));
        state.collection = state
            .collection
            .into_iter()
            .skip(q.offset)
            .take(LIMIT)
            .collect();
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for row in &state.collection {
            if let Body::Source { target, .. } = &row.body {
                groups
                    .entry((target.project_id.clone(), target.folder_id.clone()))
                    .or_default()
                    .push((target.kind, target.stable_id.clone()));
            }
        }
        let mut found = BTreeMap::new();
        let mut errors = BTreeMap::new();
        let mut proofs = Vec::new();
        for ((project_id, folder_id), ids) in groups {
            let req = TodoTargetsQuery {
                space_id: q.space_id.clone(),
                project_id,
                folder_id,
                expected_revision: state.revision,
            };
            match self.collection_targets(s, req, ids, &state.prefs.file_display) {
                Ok((rows, proof)) => {
                    let visible = proof.collection_records(&state.prefs.file_display)?;
                    for e in rows.entries {
                        if visible.contains_key(&e.stable_id) {
                            found.insert(e.stable_id, (e.rel_path, rows.catalog_revision.clone()));
                        }
                    }
                    for row in rows.unresolved {
                        errors.insert(row.stable_id, row.code);
                    }
                    proofs.push(proof);
                }
                Err(Error::Workspace(error)) => return Err(error.into()),
                Err(
                    err @ Error::Catalog(
                        CatalogError::Cancelled
                        | CatalogError::RescanRequired
                        | CatalogError::Workspace(WorkspaceError::StaleRevision),
                    ),
                ) => return Err(err),
                Err(_) => {}
            }
        }
        let rules = local_rules(&state);
        let mut items = Vec::new();
        for row in &state.collection {
            let mut item = Item {
                id: row.id.clone(),
                state: row.state,
                format: CaptureFormat::Text,
                label: String::new(),
                added_at: row.added_at,
                source_project_id: row.legacy_project.clone(),
                source_folder_id: None,
                rel_path: None,
                catalog_revision: None,
                unavailable: None,
                suggestions: Vec::new(),
                eligible_project_ids: vec![],
                placed: row.placed.clone(),
            };
            match &row.body {
                Body::Capture { format, content } => {
                    item.format = *format;
                    item.label = content
                        .trim()
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .chars()
                        .take(100)
                        .collect();
                }
                Body::Image { format, .. } => {
                    item.format = *format;
                    item.label = if *format == CaptureFormat::Png {
                        "PNG"
                    } else {
                        "JPEG"
                    }
                    .into();
                }
                Body::Source { target, .. } => {
                    item.source_project_id = Some(target.project_id.clone());
                    item.source_folder_id = Some(target.folder_id.clone());
                    item.format = if target.kind == TargetKind::File {
                        CaptureFormat::File
                    } else {
                        CaptureFormat::Folder
                    };
                    if let Some((path, revision)) = found.remove(&target.stable_id) {
                        item.label = path.last().cloned().ok_or_else(invalid)?;
                        item.rel_path = Some(path);
                        item.catalog_revision = Some(revision);
                    } else {
                        item.unavailable =
                            Some(errors.remove(&target.stable_id).unwrap_or("UNBOUND"));
                    }
                }
            }
            if item.unavailable.is_none() {
                item.suggestions =
                    suggestions(&item.label, item.source_project_id.as_deref(), &rules);
                item.eligible_project_ids = state
                    .projects
                    .iter()
                    .filter(|p| row.body.destination(&state, p).is_ok())
                    .map(|p| p.id.clone())
                    .collect();
            }
            items.push(item);
        }
        #[cfg(test)]
        super::super::super::tests::reads::after_io();
        let mut inner = self.active(s)?;
        if inner.store()?.current()?.active_id != q.space_id
            || self.load_hub_state_raw(&q.space_id)?.revision != state.revision
        {
            return Err(WorkspaceError::StaleRevision.into());
        }
        for proof in proofs {
            proof.verify(self, s, &mut inner)?;
        }
        Ok(View {
            space_id: q.space_id.clone(),
            revision: state.revision,
            items,
            total,
            watching: inner.collection_watching(),
        })
    }
}
