//! 只读投影。客户端组合模板后仍须用同序凭据走批量改名的预演、保护和确认。
use super::*;
use weave_app::file_ops::batch_rename::{RuleError, StemRule};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    space_id: String,
    expected_revision: u64,
    sources: Vec<Place>,
    pattern: Option<String>,
    replacement: Option<String>,
    capture_date: bool,
}

#[derive(Debug, Serialize)]
pub struct Reply {
    items: Vec<Item>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    stem: String,
    captured_on: Option<String>,
    stable_id: String,
    rule_proof: String,
}

fn error(e: RuleError) -> Error {
    match e {
        RuleError::InvalidRegex => fault("INVALID_REGEX"),
        RuleError::InvalidName => invalid(),
        RuleError::Limit => fault("RULE_LIMIT"),
    }
}
impl plan::Scans {
    pub(super) fn rename_source(
        &mut self,
        host: &Desktop,
        s: &str,
        state: &HubState,
        first: &Place,
        p: &Place,
    ) -> Result<(TransferDir, String, String)> {
        if p.project_id != first.project_id
            || p.folder_id != first.folder_id
            || p.parent_path(false)? != first.parent_path(false)?
            || p.inbox_id.is_some()
        {
            return Err(invalid());
        }
        let dir = self.open(host, s, state, p, false, true)?;
        let src = &self.0[&p.folder_id];
        let mut file = src.q.clone();
        file.kind = TargetKind::File;
        file.selector = Selector::Entry {
            rel_path: p.rel_path.clone(),
        };
        let row = file.select(&src.scan.view.records, |_| String::new())?;
        let stable = record_identity(&file.scope(&src.scan.root.1)?, &row.id);
        Ok((dir, stable, row.id.clone()))
    }
}

impl plan::Source {
    fn saved_members<'a>(
        &self,
        state: &'a HubState,
        first: &Place,
    ) -> Result<BTreeSet<&'a String>> {
        let meta =
            &unique_target(state.projects.iter().filter(|p| p.id == first.project_id))?.canvas_meta;
        let parent = first.parent_path(false)?;
        let mut q = self.q.clone();
        q.kind = TargetKind::Folder;
        let ids = if parent.is_empty() {
            None
        } else {
            q.selector = Selector::Entry {
                rel_path: parent.to_vec(),
            };
            let r = q.select(&self.scan.view.records, |_| String::new())?;
            Some(
                std::iter::once(&r.id)
                    .chain(self.scan.aliases.get(&r.id).into_iter().flatten())
                    .cloned()
                    .collect::<Vec<_>>(),
            )
        };
        let (root, order) = meta.branch_order(
            &first.folder_id,
            &q.scope(&self.scan.root.1)?,
            ids.as_deref(),
        );
        root.ok_or_else(|| fault("AMBIGUOUS"))?;
        Ok(order
            .into_iter()
            .flat_map(|o| &o.members)
            .map(|e| &e.target.stable_id)
            .collect())
    }

    pub(super) fn rule_input(
        &self,
        s: &str,
        p: &Place,
        dir: &TransferDir,
        stable: &str,
        row: &str,
        header: bool,
    ) -> Result<(String, Vec<u8>)> {
        let (stamp, bytes) = dir.rename_rule_input(p.name()?, header, |stamp| {
            self.files
                .includes_transfer_file(&[row.to_owned()].into(), stamp)
                .unwrap_or(false)
        })?;
        let input = serde_json::to_vec(&(
            s,
            &self.q.space_id,
            self.q.expected_revision,
            p,
            dir.key(),
            stable,
            stamp,
        ))
        .map_err(|_| invalid())?;
        Ok((weave_app::sha256_hex(&input), bytes))
    }
}

impl Desktop {
    pub fn hub_batch_rename_rules(&self, s: &str, q: Query) -> Result<Reply> {
        if !(1..=100).contains(&q.sources.len()) {
            return Err(invalid());
        }
        let state = {
            let (_inner, space) = self.active_space_for_original_write(s)?;
            if q.space_id != space {
                return Err(WorkspaceError::StaleSession.into());
            }
            self.load_hub_state_raw(&space)?
        };
        if state.revision != q.expected_revision {
            return Err(stale());
        }
        let rule = match (q.pattern.as_deref(), q.replacement.as_deref()) {
            (Some(pattern), Some(replacement)) => {
                Some(StemRule::new(pattern, replacement).map_err(error)?)
            }
            (None, None) => None,
            _ => return Err(invalid()),
        };
        let mut scans = plan::Scans(BTreeMap::new());
        let mut selected = Vec::new();
        let mut seen = BTreeSet::new();
        for p in &q.sources {
            let (dir, id, row) = scans.rename_source(self, s, &state, &q.sources[0], p)?;
            if !seen.insert(id.clone()) {
                return Err(invalid());
            }
            selected.push((p, dir, id, row));
        }
        let validate = || -> Result<()> {
            let (mut inner, space) = self.active_space_for_original_write(s)?;
            if space != state.space_id
                || self.load_hub_state_raw(&space)?.revision != state.revision
            {
                return Err(stale());
            }
            scans.validate(self, s, &mut inner)
        };
        validate()?;
        let src = &scans.0[&q.sources[0].folder_id];
        let saved = src.saved_members(&state, &q.sources[0])?;
        let scope = src.q.scope(&src.scan.root.1)?;
        let mut items = Vec::new();
        let mut displayed = BTreeSet::new();
        for (p, dir, primary, row) in selected {
            let ids = std::iter::once(&row).chain(src.scan.aliases.get(&row).into_iter().flatten());
            let (stable_id, _) = orders::selected_id(ids, &scope, &saved)
                .filter(|(id, _)| displayed.insert(id.clone()))
                .ok_or_else(|| fault("AMBIGUOUS"))?;

            let name = p.name()?;
            let path = Path::new(name);
            let stem = match &rule {
                Some(r) => r.apply(name).map_err(error)?,
                None => path
                    .file_stem()
                    .and_then(|v| v.to_str())
                    .ok_or_else(invalid)?
                    .into(),
            };
            let header = q.capture_date
                && path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                    matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "jpe")
                });
            let (rule_proof, bytes) = src.rule_input(s, p, &dir, &primary, &row, header)?;
            let captured_on = weave_preview::media::jpeg_original_date(&bytes);
            items.push(Item {
                stem,
                captured_on,
                stable_id,
                rule_proof,
            });
        }
        validate()?;
        Ok(Reply { items })
    }
}
