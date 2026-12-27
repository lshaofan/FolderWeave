//! 引用读取从已保存实例出发。候选只提供当前可核对的条目，展开不接受调用方指定根。
use super::*;
use std::collections::HashSet;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CandidatesQuery {
    space_id: String,
    project_id: String,
    folder_id: String,
    card_id: String,
    expected_revision: u64,
    name: Option<String>,
    #[serde(default)]
    offset: usize,
    expected_catalog_revision: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidatesReply {
    space_id: String,
    project_id: String,
    folder_id: String,
    card_id: String,
    revision: u64,
    pub catalog_revision: String,
    kind: TargetKind,
    pub offset: usize,
    pub items: Vec<Candidate>,
    pub truncated: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub stable_id: String,
    pub rel_path: Vec<String>,
    size: Option<u64>,
    modified_ms: Option<i64>,
    pub review: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EntriesQuery {
    space_id: String,
    project_id: String,
    card_id: String,
    expected_revision: u64,
    rel_path: Vec<String>,
    #[serde(default)]
    show_hidden: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EntriesReply {
    card_id: String,
    revision: u64,
    pub catalog_revision: String,
    pub has_unverified: bool,
    #[serde(flatten)]
    pub listing: HubFolderEntriesReply,
}

// 读现有条目只核对目录记录，不应用新建目录的长度与 trim 规则。
pub(in crate::session::workbench_hub) fn valid_segment(raw: &str) -> bool {
    !matches!(raw, "" | "." | "..")
        && !raw
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':'))
}

pub(super) fn visible(row: &Entry, prefs: &HubFileDisplayPrefs) -> bool {
    row.path.iter().enumerate().all(|(i, name)| {
        !should_hide_entry(name, i + 1 < row.path.len() || row.kind == "folder", prefs)
    })
}

fn candidate_id(row: &Entry, scope: &str) -> String {
    if row.state == "review" {
        reviewed_identity(scope, &row.id)
    } else {
        record_identity(scope, &row.id)
    }
}

impl Desktop {
    fn reference_source(
        &self,
        session: &str,
        space: &str,
        project: &str,
        card: &str,
        revision: u64,
    ) -> Result<(HubTargetQuery, HubFileDisplayPrefs)> {
        let mut inner = self.active(session)?;
        if inner.store()?.current()?.active_id != space {
            return Err(WorkspaceError::StaleSession.into());
        }
        let state = self.load_hub_state_raw(space)?;
        if state.revision != revision {
            return Err(WorkspaceError::StaleRevision.into());
        }
        let entry = unique_target(state.projects.iter().filter(|p| p.id == project))?;
        let source = unique_target(entry.canvas_meta.free_cards.iter().filter(|c| c.id == card))?;
        let t = &source
            .reference
            .as_ref()
            .filter(|e| {
                source.kind == "reference"
                    && e.target.space_id == space
                    && e.target.project_id == project
            })
            .ok_or(Error::Query { code: "UNBOUND" })?
            .target;
        Ok((
            HubTargetQuery {
                space_id: t.space_id.clone(),
                project_id: t.project_id.clone(),
                folder_id: t.folder_id.clone(),
                expected_revision: revision,
                kind: t.kind,
                selector: Selector::Record {
                    stable_id: t.stable_id.clone(),
                },
            },
            state.prefs.file_display,
        ))
    }

    fn finish_reference_read(
        &self,
        session: &str,
        q: &HubTargetQuery,
        scan: &TargetScan,
        files: &GraphFiles,
    ) -> Result<()> {
        #[cfg(test)]
        super::super::tests::reads::after_io();
        let mut inner = self.active(session)?;
        scan.validate(self, session, &mut inner, q)?;
        if !files.current(&scan.browser, inner.store()?, session) {
            return Err(WorkspaceError::StaleRevision.into());
        }
        Ok(())
    }

    pub fn hub_reference_candidates(
        &self,
        session: &str,
        query: CandidatesQuery,
    ) -> Result<CandidatesReply> {
        const LIMIT: usize = 100;
        if query.offset > 0
            && query
                .expected_catalog_revision
                .as_deref()
                .is_none_or(|rev| rev.trim().is_empty())
        {
            return Err(Error::Query {
                code: "INVALID_INPUT",
            });
        }
        let name = query
            .name
            .as_deref()
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        if name.len() > 1024 || (!name.is_empty() && !name.split('/').all(valid_segment)) {
            return Err(Error::Query {
                code: "INVALID_INPUT",
            });
        }
        let (mut q, prefs) = self.reference_source(
            session,
            &query.space_id,
            &query.project_id,
            &query.card_id,
            query.expected_revision,
        )?;
        q.folder_id = query.folder_id;
        let (scan, graph) = self.scan_root(session, &q)?;
        if query
            .expected_catalog_revision
            .as_ref()
            .is_some_and(|expected| *expected != scan.view.revision)
        {
            return Err(WorkspaceError::StaleRevision.into());
        }
        let scope = q.scope(&scan.root.1)?;
        let Selector::Record { stable_id: old } = &q.selector else {
            unreachable!()
        };
        let kind = if q.kind == TargetKind::Folder {
            "folder"
        } else {
            "file"
        };
        let wanted = scan
            .view
            .records
            .iter()
            .filter(|row| {
                row.kind == kind
                    && row.state != "missing"
                    && visible(row, &prefs)
                    && (name.is_empty() || row.path.join("/").to_lowercase().contains(&name))
                    && scan.stable_id(&scope, &row.id, &q.selector) != *old
                    && reviewed_identity(&scope, &row.id) != *old
            })
            .map(|r| r.id.clone())
            .collect();
        let files = graph.resolve_reference_candidates(&wanted)?;
        let mut items = Vec::new();
        let root_id = record_identity(&scope, "root");
        let has_root = q.kind == TargetKind::Folder && name.is_empty() && root_id != *old;
        if has_root && query.offset == 0 {
            items.push(Candidate {
                stable_id: root_id,
                rel_path: vec![],
                size: None,
                modified_ms: None,
                review: false,
            });
        }
        let skip = query.offset.saturating_sub(usize::from(has_root));
        for row in
            files.verified_reference_candidates_with(skip, LIMIT + 1 - items.len(), || {
                scan.before_record()
            })?
        {
            items.push(Candidate {
                stable_id: candidate_id(&row, &scope),
                rel_path: row.path,
                size: row.size,
                modified_ms: row.modified_ms,
                review: row.state == "review",
            });
        }
        let truncated = items.len() > LIMIT;
        items.truncate(LIMIT);
        self.finish_reference_read(session, &q, &scan, &files)?;
        Ok(CandidatesReply {
            space_id: q.space_id,
            project_id: q.project_id,
            folder_id: q.folder_id,
            card_id: query.card_id,
            revision: q.expected_revision,
            catalog_revision: scan.view.revision,
            kind: q.kind,
            offset: query.offset,
            items,
            truncated,
        })
    }
}

fn listing_entry(row: &Entry) -> HubDirEntry {
    let name = row.path.last().cloned().unwrap_or_default();
    let ext = if row.kind == "folder" {
        String::new()
    } else {
        Path::new(&name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
    };
    HubDirEntry {
        rank: None,
        stable_id: None,
        current_stable_id: None,
        reason_before: None,
        name,
        kind: row.kind.clone(),
        ext,
        size_bytes: row.size,
        child_count: None,
        modified_at: row
            .modified_ms
            .and_then(|ms| u64::try_from(ms).ok())
            .map(|ms| ms / 1000),
        rel_path: row.path.clone(),
    }
}

impl Desktop {
    pub fn hub_reference_entries(
        &self,
        session: &str,
        query: EntriesQuery,
    ) -> Result<EntriesReply> {
        let (q, prefs) = self.reference_source(
            session,
            &query.space_id,
            &query.project_id,
            &query.card_id,
            query.expected_revision,
        )?;
        if q.kind != TargetKind::Folder || query.rel_path.iter().any(|seg| !valid_segment(seg)) {
            return Err(Error::Query {
                code: "INVALID_INPUT",
            });
        }
        let (scan, graph) = self.scan_root(session, &q)?;
        let scope = q.scope(&scan.root.1)?;
        let Selector::Record { stable_id } = &q.selector else {
            unreachable!()
        };
        // 先核对引用身份，再拼接其下的相对目录。旧记录、同名替换项不能成为展开根。
        let records = &scan.view.records;
        let mut required = HashSet::new();
        let mut path = if *stable_id == record_identity(&scope, "root") {
            vec![]
        } else {
            let anchor = unique_target(records.iter().filter(|r| {
                r.kind == "folder"
                    && ((r.state == "present"
                        && scan.stable_id(&scope, &r.id, &q.selector) == *stable_id)
                        || (matches!(r.state.as_str(), "present" | "review")
                            && reviewed_identity(&scope, &r.id) == *stable_id))
            }))?;
            required.insert(anchor.id.clone());
            anchor.path.clone()
        };
        if !query.rel_path.is_empty() {
            path.extend(query.rel_path);
            let directory = unique_target(records.iter().filter(|r| {
                r.kind == "folder"
                    && r.state == "present"
                    && r.path == path
                    && (query.show_hidden || visible(r, &prefs))
            }))?;
            required.insert(directory.id.clone());
        }
        let mut review_children = HashSet::new();
        let mut rows = Vec::new();
        for row in records.iter().filter(|r| {
            r.path.len() == path.len() + 1
                && r.path.starts_with(&path)
                && (query.show_hidden || visible(r, &prefs))
        }) {
            match row.state.as_str() {
                "present" => rows.push(row),
                "review" => {
                    review_children.insert(row.id.as_str());
                }
                _ => {}
            }
        }
        let wanted = required
            .iter()
            .cloned()
            .chain(rows.iter().map(|r| r.id.clone()))
            .collect();
        let (files, has_review) = graph.resolve_reference_listing(&wanted, &review_children)?;
        let verified = files.verified_record_ids_with(&wanted, || scan.before_record())?;
        if !required.is_subset(&verified) {
            return Err(Error::Query { code: "AMBIGUOUS" });
        }
        let has_unverified = has_review || rows.iter().any(|r| !verified.contains(&r.id));
        let entries = rows
            .into_iter()
            .filter(|r| verified.contains(&r.id))
            .map(listing_entry)
            .collect();
        let listing = Self::folder_page(&q.folder_id, path, entries, None);
        self.finish_reference_read(session, &q, &scan, &files)?;
        Ok(EntriesReply {
            has_unverified,
            card_id: query.card_id,
            revision: q.expected_revision,
            catalog_revision: scan.view.revision,
            listing,
        })
    }
}
