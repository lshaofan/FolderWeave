use super::*;
use canvas::Endpoint;
use orders::{Mode as Sort, Order};

#[derive(Serialize)]
pub(super) struct Proof {
    root: Endpoint,
    members: Vec<Endpoint>,
}

pub(super) struct Projection {
    pub root_id: String,
    revision: String,
    ids: HashMap<String, String>,
    pub(super) current_ids: HashMap<String, String>,
    pub reasons: HashMap<String, String>,
}

impl Query {
    fn branch(&self) -> HubTargetQuery {
        HubTargetQuery {
            space_id: self.space_id.clone(),
            project_id: self.project_id.clone(),
            folder_id: self.folder_id.clone(),
            expected_revision: self.expected_revision,
            kind: TargetKind::Folder,
            selector: Selector::Entry {
                rel_path: self.rel_path.clone(),
            },
        }
    }
    pub(super) fn order_revision(
        &self,
        host: &Desktop,
        s: &str,
        permit: &Permit,
    ) -> Result<Option<String>> {
        if !self.include_order {
            return Ok(None);
        }
        let (scan, _) = host.scan_root_while(s, &self.branch(), || permit.active())?;
        scan.validate(host, s, &mut *host.active(s)?, &self.branch())?;
        Ok(Some(scan.view.revision))
    }
}

pub(in super::super) fn sort_key(
    meta: &HubProjectCanvasMeta,
    folder: &str,
    parent: &[String],
    name: &str,
    is_folder: bool,
    modified: Option<u64>,
    timeline: bool,
) -> (bool, std::cmp::Reverse<Option<u64>>, bool, Vec<u8>) {
    let pin = !meta.node_styles.is_empty()
        && meta
            .node_styles
            .get(&node(folder, parent, name))
            .is_some_and(|m| m.pinned);
    (
        !pin,
        std::cmp::Reverse(if timeline { modified } else { None }),
        !is_folder,
        natural_name_key(name),
    )
}

fn ambiguous() -> Error {
    Error::Query { code: "AMBIGUOUS" }
}

impl Projection {
    pub(super) fn id(&self, name: &str) -> Option<&String> {
        self.ids.get(name)
    }
    fn endpoint(&self, q: &Query, folder: bool, id: &str) -> Endpoint {
        Endpoint {
            target: TodoTarget {
                space_id: q.space_id.clone(),
                project_id: q.project_id.clone(),
                folder_id: q.folder_id.clone(),
                kind: if folder {
                    TargetKind::Folder
                } else {
                    TargetKind::File
                },
                stable_id: id.into(),
            },
            catalog_revision: Some(self.revision.clone()),
        }
    }
    pub(super) fn proof(&self, q: &Query, rows: &ListingPage) -> Result<Proof> {
        if !rows.complete || rows.entries.len() > orders::LIMIT {
            return Err(Error::Query {
                code: "ORDER_LIMIT",
            });
        }
        let mut seen = BTreeSet::new();
        let members = rows
            .entries
            .iter()
            .map(|r| {
                let id = self
                    .ids
                    .get(&r.name)
                    .filter(|id| seen.insert(*id))
                    .ok_or_else(ambiguous)?;
                Ok(self.endpoint(q, r.folder, id))
            })
            .collect::<Result<_>>()?;
        Ok(Proof {
            root: self.endpoint(q, true, &self.root_id),
            members,
        })
    }
    pub(super) fn arrange(
        q: &Query,
        read: &FolderRead,
        meta: &HubProjectCanvasMeta,
        rows: &mut ListingPage,
        mut records: HashMap<String, Vec<String>>,
        revision: Option<String>,
    ) -> Result<Option<Self>> {
        let mut query = q.branch();
        let folder_scope = query.scope(&read.observed_key)?;
        query.kind = TargetKind::File;
        let file_scope = query.scope(&read.observed_key)?;
        let branch_ids = (!q.rel_path.is_empty()).then(|| records.remove("").unwrap_or_default());
        let (root, order) = meta.branch_order(&q.folder_id, &folder_scope, branch_ids.as_deref());
        let order = order.filter(|_| revision.is_some());
        let mut projection = None;
        if q.include_order || order.is_some() {
            let mut branch = Self {
                root_id: root.ok_or_else(ambiguous)?,
                revision: revision.ok_or_else(stale)?,
                ids: HashMap::new(),
                current_ids: HashMap::new(),
                reasons: HashMap::new(),
            };
            let saved = order
                .into_iter()
                .flat_map(|o| &o.members)
                .map(|e| &e.target.stable_id)
                .collect();
            for row in &rows.entries {
                if q.show_hidden && !visible(read, meta, false, &q.rel_path, &row.name, row.folder)
                {
                    continue;
                }
                let scope = if row.folder {
                    &folder_scope
                } else {
                    &file_scope
                };
                if let Some((id, current)) = records
                    .get(&row.name)
                    .and_then(|ids| orders::selected_id(ids, scope, &saved))
                {
                    if let Some(primary) = current {
                        branch.current_ids.insert(row.name.clone(), primary);
                    }
                    branch.ids.insert(row.name.clone(), id);
                }
            }
            projection = Some(branch);
        }
        let timeline = order.map_or_else(
            || {
                meta.node_styles
                    .get(&format!("{}::{}", q.folder_id, q.rel_path.join("/")))
                    .and_then(|m| m.sort_mode.as_deref())
                    == Some("timeline")
            },
            |o| o.mode == Sort::Timeline,
        );
        let manual: HashMap<_, _> = order
            .filter(|o| o.mode == Sort::Manual)
            .into_iter()
            .flat_map(|o| &o.members)
            .enumerate()
            .map(|(i, e)| (&e.target.stable_id, i))
            .collect();
        rows.entries.sort_by_cached_key(|row| {
            let pos = projection
                .as_ref()
                .and_then(|p| p.id(&row.name))
                .and_then(|id| manual.get(id))
                .copied()
                .unwrap_or(usize::MAX);
            (
                pos,
                sort_key(
                    meta,
                    &q.folder_id,
                    &q.rel_path,
                    &row.name,
                    row.folder,
                    row.modified,
                    timeline,
                ),
            )
        });
        if let Some(p) = projection.as_mut() {
            p.annotate(order, &rows.entries);
        }
        Ok(projection)
    }
    fn annotate(&mut self, order: Option<&Order>, rows: &[Child]) {
        let pairs: HashMap<_, _> = order
            .into_iter()
            .flat_map(|o| &o.reasons)
            .map(|r| ((&r.from, &r.to), &r.reason))
            .collect();
        let mut previous = None;
        for row in rows {
            let current = self.ids.get(&row.name);
            if let Some(reason) = previous.zip(current).and_then(|p| pairs.get(&p)) {
                self.reasons.insert(row.name.clone(), (*reason).clone());
            }
            previous = current;
        }
    }
}
