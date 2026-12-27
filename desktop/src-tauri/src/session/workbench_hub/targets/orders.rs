//! 分支顺序仅保存同一父目录下的稳定身份。移动到其他目录或被替换的同名件不得继承旧说明。
use super::*;
use canvas::Endpoint;

pub(super) const LIMIT: usize = 2000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    #[default]
    Manual,
    Timeline,
    Name,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Reason {
    pub(super) from: String,
    pub(super) to: String,
    pub(super) reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Order {
    pub root: Endpoint,
    #[serde(default)]
    pub(super) mode: Mode,
    pub members: Vec<Endpoint>,
    #[serde(default)]
    pub(super) numbered: bool,
    #[serde(default)]
    pub(super) reasons: Vec<Reason>,
}

fn invalid() -> Error {
    Error::Query {
        code: "INVALID_INPUT",
    }
}

impl Order {
    fn previous<'a>(&self, prior: &'a HubProjectCanvasMeta) -> Option<&'a Self> {
        prior
            .orders
            .iter()
            .find(|o| o.root.target == self.root.target)
    }
}

// 只接受同一记录在当前作用域唯一命中的既有编号。规则投影与分支页面必须共享这一选择。
pub(super) fn selected_id<'a>(
    ids: impl IntoIterator<Item = &'a String>,
    scope: &str,
    saved: &BTreeSet<&String>,
) -> Option<(String, Option<String>)> {
    let mut values = ids.into_iter().map(|id| record_identity(scope, id));
    let primary = values.next()?;
    let mut matched = values.filter(|id| saved.contains(id));
    match matched.next() {
        None => Some((primary, None)),
        Some(alias) if !saved.contains(&primary) && matched.next().is_none() => {
            Some((alias, Some(primary)))
        }
        _ => None,
    }
}

impl HubProjectCanvasMeta {
    pub(super) fn branch_order(
        &self,
        folder: &str,
        scope: &str,
        ids: Option<&[String]>,
    ) -> (Option<String>, Option<&Order>) {
        let mut orders = self
            .orders
            .iter()
            .filter(|o| o.root.target.folder_id == folder);
        let root = match ids {
            None => Some(record_identity(scope, "root")),
            Some(ids) => {
                let roots = orders.clone().map(|o| &o.root.target.stable_id).collect();
                selected_id(ids, scope, &roots).map(|(id, _)| id)
            }
        };
        let order = orders.find(|o| Some(&o.root.target.stable_id) == root.as_ref());
        (root, order)
    }

    pub(in super::super) fn forget_orders(&mut self, folder: &str) {
        self.orders.retain(|o| o.root.target.folder_id != folder);
    }
    // 目录恢复在线后，仍以该窗口上一次收到的省略标记为准。标记只会保留已有设置。
    pub(in super::super) fn preserve_orders(
        &mut self,
        host: &Desktop,
        state: &HubState,
        id: &str,
    ) -> Result<()> {
        let prior = &unique_target(state.projects.iter().filter(|p| p.id == id))?.canvas_meta;
        let mut omitted = std::mem::take(&mut self.omitted_order_folders);
        if prior.orders.is_empty() {
            return Ok(());
        }
        let mut paths = None;
        for (i, o) in prior.orders.iter().enumerate() {
            let f = &o.root.target.folder_id;
            if self
                .orders
                .iter()
                .any(|item| item.root.target == o.root.target)
            {
                continue;
            }
            if !omitted.contains(f) {
                if paths.is_none() {
                    paths = Some(host.load_private_paths(&state.space_id)?);
                }
                if state
                    .checked_folder_path(paths.as_ref().unwrap(), id, f, true)
                    .is_ok()
                {
                    continue;
                }
                omitted.insert(f.clone());
            }
            self.orders.insert(i.min(self.orders.len()), o.clone());
        }
        Ok(())
    }

    pub(in super::super) fn needs_order_history(&self, prior: &Self) -> bool {
        self.orders
            .iter()
            .any(|o| o.previous(prior) != Some(o) && o.root.catalog_revision.is_none())
    }
    pub(in super::super) fn select_orders(
        &self,
        state: &HubState,
        project: &HubProject,
        selected: &mut Vec<Selection>,
    ) -> Result<()> {
        let mut roots = BTreeSet::new();
        if self.orders.len() > 256
            || self.orders.iter().map(|o| o.members.len()).sum::<usize>() > 10000
        {
            return Err(invalid());
        }
        for o in &self.orders {
            let root = &o.root.target;
            if !roots.insert(&root.stable_id) {
                return Err(invalid());
            }
            if o.previous(&project.canvas_meta) == Some(o) {
                continue;
            }
            if root.kind != TargetKind::Folder
                || root.space_id != state.space_id
                || root.project_id != project.id
                || o.members.len() > LIMIT
                || o.reasons.len() > LIMIT
                || o.root.catalog_revision.as_deref() == Some("")
            {
                return Err(invalid());
            }
            let mut ids = BTreeSet::new();
            for e in std::iter::once(&o.root).chain(&o.members) {
                let t = &e.target;
                if t.space_id != root.space_id
                    || t.project_id != root.project_id
                    || t.folder_id != root.folder_id
                    || e.catalog_revision != o.root.catalog_revision
                    || !ids.insert(&t.stable_id)
                {
                    return Err(invalid());
                }
                selected.push(Selection {
                    target: t.clone(),
                    catalog_revision: e.catalog_revision.clone().unwrap_or_default(),
                    version_preview: false,
                    confirmed_reference: false,
                });
            }
            let mut pairs = BTreeSet::new();
            for r in &o.reasons {
                if r.from == r.to
                    || !pairs.insert((&r.from, &r.to))
                    || !ids.contains(&r.from)
                    || !ids.contains(&r.to)
                    || r.from == root.stable_id
                    || r.to == root.stable_id
                    || r.reason.trim().is_empty()
                    || r.reason.chars().count() > 512
                    || r.reason.chars().any(char::is_control)
                {
                    return Err(invalid());
                }
            }
        }
        // 只清除显示设置仍需核实当前授权和分支身份。
        for old in &project.canvas_meta.orders {
            if !roots.contains(&old.root.target.stable_id) {
                selected.push(Selection {
                    target: old.root.target.clone(),
                    catalog_revision: String::new(),
                    version_preview: false,
                    confirmed_reference: false,
                });
            }
        }
        Ok(())
    }

    pub(in super::super) fn check_orders(
        &self,
        state: &HubState,
        id: &str,
        proofs: &[BatchProof],
    ) -> Result<()> {
        let prior = &unique_target(state.projects.iter().filter(|p| p.id == id))?.canvas_meta;
        for o in &prior.orders {
            if !self.orders.iter().any(|n| n.root.target == o.root.target)
                && !proofs
                    .iter()
                    .filter_map(|p| p.order_inputs(&o.root.target.folder_id))
                    .any(|(_, rows)| rows.iter().any(|e| e.stable_id == o.root.target.stable_id))
            {
                return Err(WorkspaceError::StaleRevision.into());
            }
        }
        for o in &self.orders {
            let old = o.previous(prior);
            if old == Some(o) {
                continue;
            }
            let folder = &o.root.target.folder_id;
            let (scan, rows) = proofs
                .iter()
                .find_map(|p| p.order_inputs(folder))
                .ok_or_else(invalid)?;
            let selected: HashMap<_, _> =
                rows.iter().map(|e| (&e.stable_id, &e.rel_path)).collect();
            let parent = *selected.get(&o.root.target.stable_id).ok_or_else(invalid)?;
            let visible = |path: &[String], is_folder: bool| {
                path.iter().enumerate().all(|(i, n)| {
                    let d = is_folder || i + 1 < path.len();
                    !should_hide_entry(n, d, &state.prefs.file_display)
                        && pages::canvas_visible(folder, self, &path[..i], n, d)
                })
            };
            if !visible(parent, true)
                || self
                    .node_styles
                    .get(&format!("{folder}::"))
                    .is_some_and(|s| s.hidden)
            {
                return Err(invalid());
            }
            let mut names = HashMap::new();
            for e in &o.members {
                let t = &e.target;
                let path = *selected.get(&t.stable_id).ok_or_else(invalid)?;
                let (name, origin) = path.split_last().ok_or_else(invalid)?;
                if origin != parent
                    || !visible(path, t.kind == TargetKind::Folder)
                    || names.insert(name, &t.stable_id).is_some()
                {
                    return Err(invalid());
                }
            }
            if o.root.catalog_revision.is_none() {
                continue;
            }
            let mut ordered = Vec::new();
            for r in &scan.view.records {
                let Some((name, origin)) = r.path.split_last() else {
                    continue;
                };
                if origin != parent || r.state != "present" || !visible(&r.path, r.kind == "folder")
                {
                    continue;
                }
                let stable = *names.get(name).ok_or_else(invalid)?;
                ordered.push((stable, r));
            }
            if ordered.len() != names.len() {
                return Err(invalid());
            }
            let ids: Vec<_> = if o.mode == Mode::Manual {
                o.members.iter().map(|e| &e.target.stable_id).collect()
            } else {
                ordered.sort_by_cached_key(|(_, r)| {
                    pages::sort_key(
                        self,
                        folder,
                        parent,
                        r.path.last().unwrap(),
                        r.kind == "folder",
                        r.modified_ms
                            .and_then(|ms| u64::try_from(ms).ok())
                            .map(|ms| ms / 1000),
                        o.mode == Mode::Timeline,
                    )
                });
                ordered.into_iter().map(|(id, _)| id).collect()
            };
            let adjacent: BTreeSet<_> = ids.windows(2).map(|p| (p[0], p[1])).collect();
            if o.reasons.iter().any(|r| {
                !adjacent.contains(&(&r.from, &r.to)) && !old.is_some_and(|v| v.reasons.contains(r))
            }) {
                return Err(invalid());
            }
        }
        Ok(())
    }
}
