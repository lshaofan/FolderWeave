//! 动态只用已发布的私有索引核对本批身份。会话锁内先确定授权，不重新枚举目录，也不按旧名找回目标。
use super::*;
use std::collections::HashSet;

pub(in super::super) struct Access<'a> {
    state: &'a HubState,
    project: &'a HubProject,
    paths: BTreeMap<String, PathBuf>,
    session: &'a str,
    store: &'a mut WorkspaceStore,
    requested: BTreeMap<String, HashSet<String>>,
    roots: BTreeMap<String, Option<Root>>,
}
struct Root {
    browser: Browser,
    hidden: HashSet<Vec<String>>,
    visible: HashMap<String, Vec<String>>,
}

fn shown(
    meta: &HubProjectCanvasMeta,
    folder: &str,
    prefs: &HubFileDisplayPrefs,
    path: &[String],
    directory: bool,
) -> bool {
    path.iter().enumerate().all(|(i, name)| {
        let dir = directory || i + 1 < path.len();
        !should_hide_entry(name, dir, prefs)
            && pages::canvas_visible(folder, meta, &path[..i], name, dir)
    })
}

// 同一物理根的多个编号共享隐藏设置。对已撤或存在隐藏项的父子根，复用交付的物理前缀核验。
// 另一根只提供否决键，不访问其路径。批准根内位于重叠前缀之外的资料不受影响。
pub(super) struct Scope<'a> {
    keys: HashSet<&'a str>,
    hidden_ids: HashSet<&'a str>,
    hidden: HashSet<Vec<String>>,
    scopes: Vec<(bool, String, String)>,
    root_id: String,
}
impl<'a> Scope<'a> {
    pub(super) fn new(state: &'a HubState, project: &'a HubProject, folder: &str) -> Option<Self> {
        let meta = &project.canvas_meta;
        let binding = state.canvas_binding(&project.id, folder)?;
        let hidden_ids: HashSet<_> = meta
            .node_styles
            .iter()
            .filter(|(_, style)| style.hidden)
            .filter_map(|(id, _)| id.strip_prefix("target:"))
            .collect();
        let is_hidden = |key: &str| meta.node_styles.get(key).is_some_and(|v| v.hidden);
        let mut same_root = BTreeSet::new();
        let mut keys = HashSet::new();
        for (id, key, revoked) in state.project_grant_keys(&project.id) {
            if *key == binding.root_key {
                same_root.insert(id);
            } else if revoked
                || !hidden_ids.is_empty()
                || meta.node_styles.iter().any(|(k, v)| {
                    v.hidden && k.split_once("::").is_some_and(|(folder, _)| folder == id)
                })
            {
                keys.insert(key.as_str());
            }
        }
        let mut scopes = vec![];
        let mut hidden = HashSet::new();
        let mut root_id = None;
        for id in same_root {
            let prefix = format!("{id}::");
            if is_hidden(&prefix) {
                return None;
            }
            if id != folder {
                for raw in meta
                    .node_styles
                    .iter()
                    .filter(|(_, v)| v.hidden)
                    .filter_map(|(k, _)| k.strip_prefix(&prefix))
                {
                    hidden.insert(raw.split('/').map(String::from).collect::<Vec<_>>());
                }
            }
            let mut q = HubTargetQuery {
                space_id: state.space_id.clone(),
                project_id: project.id.clone(),
                folder_id: id.clone(),
                expected_revision: state.revision,
                kind: TargetKind::Folder,
                selector: Selector::Entry { rel_path: vec![] },
            };
            let dir = q.scope(&binding.root_key).ok()?;
            let root = record_identity(&dir, "root");
            if hidden_ids.contains(root.as_str()) {
                return None;
            }
            if id == folder {
                root_id = Some(root);
            }
            q.kind = TargetKind::File;
            scopes.push((id == folder, dir, q.scope(&binding.root_key).ok()?));
        }

        Some(Self {
            keys,
            hidden_ids,
            hidden,
            scopes,
            root_id: root_id?,
        })
    }
    fn apply_overlaps(&mut self, files: &GraphFiles) -> Option<()> {
        self.hidden
            .extend(files.delivery_exclusions(&self.keys).ok()?);
        (!self.hidden.contains(&Vec::new())).then_some(())
    }
    pub(super) fn accepts(
        mut self,
        files: &GraphFiles,
        scan: &TargetScan,
        selected: &[todos::TodoEntry],
    ) -> bool {
        if self.apply_overlaps(files).is_none() {
            return false;
        }
        let paths: BTreeSet<_> = selected
            .iter()
            .flat_map(|row| (1..=row.rel_path.len()).map(|i| &row.rel_path[..i]))
            .collect();
        if paths.iter().any(|p| self.hidden.contains(*p)) {
            return false;
        }
        self.hidden_ids.is_empty()
            || !scan
                .view
                .records
                .iter()
                .filter(|row| paths.contains(row.path.as_slice()))
                .any(|row| {
                    std::iter::once(&row.id)
                        .chain(scan.aliases.get(&row.id).into_iter().flatten())
                        .any(|id| {
                            self.scopes.iter().any(|(_, dir, file)| {
                                self.hidden_ids.contains(
                                    record_identity(
                                        if row.kind == "folder" { dir } else { file },
                                        id,
                                    )
                                    .as_str(),
                                )
                            })
                        })
                })
    }
}

impl<'a> Access<'a> {
    pub(in super::super) fn new(
        host: &Desktop,
        state: &'a HubState,
        project: &'a HubProject,
        session: &'a str,
        inner: &'a mut Inner,
    ) -> Result<Self> {
        Ok(Self {
            state,
            project,
            paths: host.load_private_paths(&state.space_id)?,
            session,
            store: inner.store()?,
            requested: BTreeMap::new(),
            roots: BTreeMap::new(),
        })
    }
    pub(in super::super) fn request(&mut self, target: &TodoTarget) {
        if target.project_id == self.project.id && target.space_id == self.state.space_id {
            self.requested
                .entry(target.folder_id.clone())
                .or_default()
                .insert(target.stable_id.clone());
        }
    }
    fn resolve(&mut self, folder: &str) -> Option<Root> {
        let meta = &self.project.canvas_meta;
        let binding = self.state.canvas_binding(&self.project.id, folder)?;
        let mut scope = Scope::new(self.state, self.project, folder)?;
        let mut visible = HashMap::from([(scope.root_id.clone(), vec![])]);
        let path = self
            .state
            .checked_folder_path(&self.paths, &self.project.id, folder, true)
            .ok()?;
        let browser = Browser::scan_verified(&path, &binding.root_key).ok()?;
        let requested = self.requested.get(folder);
        if !scope.keys.is_empty()
            || !scope.hidden_ids.is_empty()
            || requested.is_some_and(|ids| ids.iter().any(|id| !visible.contains_key(id)))
        {
            let files = if scope.hidden_ids.is_empty() {
                browser.activity_graph(self.store, self.session)
            } else {
                browser.activity_graph_excluding(
                    self.store,
                    self.session,
                    &mut scope.hidden,
                    |folder, id| {
                        scope.scopes.iter().any(|(_, dir, file)| {
                            let key = if folder { dir } else { file };
                            scope.hidden_ids.contains(record_identity(key, id).as_str())
                                || scope
                                    .hidden_ids
                                    .contains(reviewed_identity(key, id).as_str())
                        })
                    },
                )
            }
            .ok()?;
            scope.apply_overlaps(&files)?;
            let mut candidates = HashMap::new();
            if let Some(requested) = requested {
                for (row, ids) in files.activity_identities() {
                    for id in ids {
                        for (_, dir, file) in scope.scopes.iter().filter(|(primary, _, _)| *primary)
                        {
                            let stable =
                                record_identity(if row.kind == "folder" { dir } else { file }, id);
                            if requested.contains(&stable) {
                                candidates
                                    .entry(stable)
                                    .and_modify(|v| *v = None)
                                    .or_insert(Some(row));
                            }
                        }
                    }
                }
            }
            let allowed = |row: &&Entry| {
                !(1..=row.path.len()).any(|i| scope.hidden.contains(&row.path[..i]))
                    && shown(
                        meta,
                        folder,
                        &self.state.prefs.file_display,
                        &row.path,
                        row.kind == "folder",
                    )
            };
            let wanted: HashSet<_> = candidates
                .values()
                .flatten()
                .copied()
                .filter(allowed)
                .map(|row| row.id.clone())
                .collect();
            let verified = files.verified_record_ids(&wanted);
            for (stable, row) in candidates {
                if let Some(row) = row.filter(|r| verified.contains(&r.id)) {
                    visible.insert(stable, row.path.clone());
                }
            }
        }
        Some(Root {
            browser,
            hidden: scope.hidden,
            visible,
        })
    }
    // 工作台目录编号可在重新选择路径时复用。先比对批次记录的物理根，再验证当前授权。
    pub(super) fn batch_root(&mut self, project: &str, folder: &str, expected: &str) -> bool {
        if !self
            .state
            .canvas_binding(project, folder)
            .is_some_and(|b| b.root_key == expected)
        {
            return false;
        }
        if project == self.project.id {
            self.root(folder)
        } else {
            self.state
                .checked_folder_path(&self.paths, project, folder, true)
                .is_ok()
        }
    }
    pub(in super::super) fn root(&mut self, folder: &str) -> bool {
        if !self.roots.contains_key(folder) {
            let read = self.resolve(folder);
            self.roots.insert(folder.to_owned(), read);
        }
        self.roots[folder].is_some()
    }
    pub(in super::super) fn target(&mut self, t: &TodoTarget) -> Option<Vec<String>> {
        if t.project_id != self.project.id
            || t.space_id != self.state.space_id
            || !self.root(&t.folder_id)
        {
            return None;
        }
        self.roots[&t.folder_id]
            .as_ref()?
            .visible
            .get(&t.stable_id)
            .cloned()
    }
    pub(super) fn route(&mut self, folder: &str, path: &[String], directory: bool) -> bool {
        if !self.root(folder) {
            return false;
        }
        let Some(root) = self.roots[folder].as_ref() else {
            return false;
        };
        !(1..=path.len()).any(|i| root.hidden.contains(&path[..i]))
            && shown(
                &self.project.canvas_meta,
                folder,
                &self.state.prefs.file_display,
                path,
                directory,
            )
            && root
                .browser
                .operation_entry_visible(self.store, self.session, path, directory)
                .unwrap_or(false)
    }
    pub(super) fn hidden(&self, id: &str) -> bool {
        self.project
            .canvas_meta
            .node_styles
            .get(&format!("target:{id}"))
            .is_some_and(|v| v.hidden)
    }
}
