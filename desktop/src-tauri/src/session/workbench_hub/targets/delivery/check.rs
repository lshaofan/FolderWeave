use super::*;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct List {
    space_id: String,
    project_id: String,
    expected_revision: u64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Check {
    space_id: String,
    project_id: String,
    expected_revision: u64,
    delivery_id: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    record: Summary,
    pub(super) package_status: &'static str,
    pub(super) items: Vec<Compared>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Compared {
    stable_id: String,
    folder_id: String,
    output_name: String,
    size: u64,
    sha256: String,
    group_id: Option<String>,
    final_id: Option<String>,
    pub(super) status: &'static str,
    pub(super) target: Option<HubTarget>,
    final_changed: Option<bool>,
}
impl Desktop {
    pub fn hub_delivery_history(&self, s: &str, q: List) -> Result<Vec<Summary>> {
        let state = self.delivery_state(s, &q.space_id, &q.project_id, q.expected_revision)?;
        let mut list: Vec<_> = state
            .deliveries
            .into_values()
            .map(|r| r.summary)
            .filter(|r| r.project_id == q.project_id)
            .collect();
        list.sort_by_key(|r| std::cmp::Reverse(r.created_at));
        Ok(list)
    }
    pub fn hub_delivery_check(&self, s: &str, q: Check) -> Result<Report> {
        let state = self.delivery_state(s, &q.space_id, &q.project_id, q.expected_revision)?;
        let record = state
            .deliveries
            .get(&q.delivery_id)
            .filter(|r| r.summary.project_id == q.project_id)
            .ok_or_else(|| fault("NOT_FOUND"))?;
        let mut roots = BTreeMap::new();
        for t in record
            .items
            .iter()
            .map(|x| &x.target)
            .chain([&record.destination])
        {
            if t.space_id != q.space_id || t.project_id != q.project_id {
                return Err(WorkspaceError::StorageError.into());
            }
            if !roots.contains_key(&t.folder_id) {
                roots.insert(
                    t.folder_id.clone(),
                    source::Root::open(self, s, &state, t).ok(),
                );
            }
        }
        let mut items = vec![];
        for x in &record.items {
            let t = &x.target;
            let mut compared = Compared {
                stable_id: t.stable_id.clone(),
                folder_id: t.folder_id.clone(),
                output_name: x.output_name.clone(),
                size: x.size,
                sha256: x.sha256.clone(),
                group_id: x.group_id.clone(),
                final_id: x.final_id.clone(),
                status: "unavailable",
                target: None,
                final_changed: None,
            };
            if let Some(root) = &roots[&t.folder_id] {
                if let Ok(Some(row)) = root.resolve(t) {
                    if root.visible(&state, t, &row.path) {
                        if let Ok(version) = root.version(&state, row) {
                            compared.final_changed = Some(
                                version.map(|(g, _)| &g.id) != x.group_id.as_ref()
                                    || version.and_then(|(g, _)| g.final_id.as_ref())
                                        != x.final_id.as_ref(),
                            );
                            compared.target = Some(root.target(t, row));
                            if let Ok((_, bytes)) = root.read(&state, row) {
                                compared.status = if sha256_hex(&bytes) == x.sha256 {
                                    "unchanged"
                                } else {
                                    "changed"
                                };
                            }
                        }
                    }
                }
            }
            items.push(compared);
        }
        let package_status = roots[&record.destination.folder_id]
            .as_ref()
            .and_then(|root| {
                let path = root.folder(&state, &record.destination).ok()?;
                if !root.package_visible(&state, record, &path) {
                    return None;
                }
                let dir = root.dir(&path).ok()?;
                if dir.key() != record.destination_key {
                    return None;
                }
                Some(
                    if dir
                        .verify_delivery(&record.summary.output_name, &record.package)
                        .is_ok()
                    {
                        "verified"
                    } else {
                        "changed"
                    },
                )
            })
            .unwrap_or("unavailable");
        let mut inner = self.active(s)?;
        if inner.store()?.current()?.active_id != q.space_id
            || self.load_hub_state_raw(&q.space_id)?.revision != q.expected_revision
        {
            return Err(stale());
        }
        for root in roots.values().flatten() {
            root.validate(self, s, &mut inner)?;
        }
        Ok(Report {
            record: record.summary.clone(),
            package_status,
            items,
        })
    }
}

pub(super) fn package_paths<'a>(
    parent: &[String],
    name: &str,
    mode: OutputMode,
    files: impl Iterator<Item = &'a str>,
) -> Vec<Vec<String>> {
    let mut package = parent.to_vec();
    package.push(name.into());
    if mode == OutputMode::Zip {
        return vec![package];
    }
    files
        .chain(source::EXTRA)
        .map(|name| {
            let mut child = package.clone();
            child.push(name.into());
            child
        })
        .collect()
}
impl source::Root {
    pub(super) fn permits_package(
        &self,
        state: &HubState,
        destination: &TodoTarget,
        paths: &[Vec<String>],
    ) -> bool {
        let target = TodoTarget {
            kind: TargetKind::File,
            ..destination.clone()
        };
        paths.iter().all(|p| self.visible(state, &target, p))
    }
    fn package_visible(&self, state: &HubState, r: &Record, parent: &[String]) -> bool {
        let paths = package_paths(
            parent,
            &r.summary.output_name,
            r.summary.mode,
            r.items.iter().map(|x| x.output_name.as_str()),
        );
        self.permits_package(state, &r.destination, &paths)
            && paths.iter().all(|p| {
                self.scan
                    .view
                    .records
                    .iter()
                    .any(|row| row.state == "present" && row.path == *p)
            })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Pair {
    space_id: String,
    project_id: String,
    expected_revision: u64,
    before_id: String,
    after_id: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Difference {
    folder_id: String,
    stable_id: String,
    name: String,
    change: &'static str,
}
fn difference(before: &[Sent], after: &[Sent]) -> Result<Vec<Difference>> {
    let index = |rows: &[Sent]| {
        let mut ids = BTreeMap::new();
        for (n, r) in rows.iter().enumerate() {
            if ids
                .insert((r.target.folder_id.clone(), r.target.stable_id.clone()), n)
                .is_some()
            {
                return Err(invalid());
            }
        }
        Ok(ids)
    };
    let mut old = index(before)?;
    index(after)?;
    let row = |x: &Sent, change| Difference {
        folder_id: x.target.folder_id.clone(),
        stable_id: x.target.stable_id.clone(),
        name: x.output_name.clone(),
        change,
    };
    let mut result = Vec::new();
    for x in after {
        let change = match old
            .remove(&(x.target.folder_id.clone(), x.target.stable_id.clone()))
            .map(|n| &before[n])
        {
            None => "added",
            Some(y) if y.sha256 != x.sha256 || y.size != x.size => "content",
            Some(y)
                if y.group_id != x.group_id
                    || y.final_id != x.final_id
                    || y.output_name != x.output_name =>
            {
                "metadata"
            }
            _ => "same",
        };
        result.push(row(x, change));
    }
    result.extend(old.values().map(|n| row(&before[*n], "removed")));
    Ok(result)
}
impl Desktop {
    pub fn hub_delivery_compare(&self, s: &str, q: Pair) -> Result<Vec<Difference>> {
        if q.before_id == q.after_id {
            return Err(invalid());
        }
        let state = self.delivery_state(s, &q.space_id, &q.project_id, q.expected_revision)?;
        let lookup = |id: &str| {
            state
                .deliveries
                .get(id)
                .filter(|r| {
                    r.summary.project_id == q.project_id
                        && r.items.iter().all(|x| {
                            x.target.project_id == q.project_id && x.target.space_id == q.space_id
                        })
                })
                .ok_or_else(|| fault("NOT_FOUND"))
        };
        difference(&lookup(&q.before_id)?.items, &lookup(&q.after_id)?.items)
    }
}
