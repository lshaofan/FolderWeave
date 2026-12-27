//! 工作台目标查询复用核心目录记录。相对位置只用于首次选择，回跳仅凭已核实身份。
use super::*;
use weave_app::browser::{
    catalog::{Catalog, CatalogView, Entry},
    graph::{GraphCatalog, GraphFiles},
};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum TargetKind {
    File,
    Folder,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(
    tag = "by",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Selector {
    Entry { rel_path: Vec<String> },
    Record { stable_id: String },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubTargetQuery {
    pub space_id: String,
    pub project_id: String,
    pub folder_id: String,
    pub expected_revision: u64,
    pub kind: TargetKind,
    pub selector: Selector,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HubTarget {
    pub space_id: String,
    pub project_id: String,
    pub folder_id: String,
    pub revision: u64,
    pub kind: TargetKind,
    pub stable_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_stable_id: Option<String>,
    pub rel_path: Vec<String>,
    pub catalog_revision: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RootBinding {
    pub(super) project_id: String,
    pub(super) root_key: String,
}

impl RootBinding {
    pub(super) fn selected(project_id: &str, path: &Path) -> Result<Self> {
        Ok(Self {
            project_id: project_id.to_owned(),
            root_key: Browser::probe_root(path)?,
        })
    }
}

impl HubState {
    // 其他授权与已撤授权在这里均只提供否决证据，不能据此打开它们的目录。
    fn project_grant_keys<'a>(
        &'a self,
        project: &'a str,
    ) -> impl Iterator<Item = (&'a String, &'a String, bool)> {
        self.root_bindings
            .iter()
            .filter(move |(_, b)| b.project_id == project)
            .map(|(id, b)| (id, &b.root_key, false))
            .chain(
                self.delivery_denials
                    .get(project)
                    .into_iter()
                    .flatten()
                    .map(|(id, key)| (id, key, true)),
            )
    }
    pub(super) fn canvas_binding(&self, project: &str, folder: &str) -> Option<&RootBinding> {
        self.root_bindings
            .get(folder)
            .filter(|b| b.project_id == project)
    }

    pub(super) fn canvas_root_target(&self, project: &str, folder: &str) -> Result<TodoTarget> {
        let binding = self
            .canvas_binding(project, folder)
            .ok_or(Error::Query { code: "UNBOUND" })?;
        let q = HubTargetQuery {
            space_id: self.space_id.clone(),
            project_id: project.into(),
            folder_id: folder.into(),
            expected_revision: self.revision,
            kind: TargetKind::Folder,
            selector: Selector::Entry { rel_path: vec![] },
        };
        let stable_id = record_identity(&q.scope(&binding.root_key)?, "root");
        Ok(TodoTarget {
            space_id: q.space_id,
            project_id: q.project_id,
            folder_id: q.folder_id,
            kind: q.kind,
            stable_id,
        })
    }

    /// 原有目录浏览仍能使用旧选择。真实文件写入与新目标绑定要求经系统面板确认的根身份。
    pub(super) fn checked_folder_path(
        &self,
        paths: &BTreeMap<String, PathBuf>,
        project_id: &str,
        folder_id: &str,
        write: bool,
    ) -> Result<PathBuf> {
        let project = unique_target(self.projects.iter().filter(|p| p.id == project_id))?;
        unique_target(project.folders.iter().filter(|f| f.id == folder_id))?;
        let path = paths.get(folder_id).ok_or(BrowseError::VolumeOffline)?;
        if let Some(binding) = self.root_bindings.get(folder_id) {
            if binding.project_id != project_id
                || *binding != RootBinding::selected(project_id, path)?
            {
                return Err(Error::Query {
                    code: "IDENTITY_CHANGED",
                });
            }
        } else if write {
            return Err(Error::Query { code: "UNBOUND" });
        }
        Ok(path.clone())
    }
}

fn reviewed_identity(scope: &str, record: &str) -> String {
    record_identity(scope, &format!("confirmed-reference:{record}"))
}

fn record_identity(scope: &str, record: &str) -> String {
    weave_app::sha256_hex(format!("{scope}:{record}").as_bytes())
}

impl HubTargetQuery {
    fn select<'a>(
        &self,
        records: &'a [Entry],
        identity: impl Fn(&str) -> String,
    ) -> Result<&'a Entry> {
        let kind = if self.kind == TargetKind::Folder {
            "folder"
        } else {
            "file"
        };
        // 原件唯一且可靠地回到原位后，曾占位的非当前候选仍保留为 review。
        // 只有首次按位置选择才可取唯一 present，随后还须用 GraphFiles 核实身份及链接数。
        // 按原编号查询始终保留其自身的失联、待确认状态。
        let mut review = false;
        let row = unique_target(records.iter().filter(|row| {
            row.kind == kind
                && match &self.selector {
                    Selector::Entry { rel_path } if row.path == *rel_path => {
                        review |= row.state == "review";
                        row.state != "review" && row.state != "missing"
                    }
                    Selector::Entry { .. } => false,
                    Selector::Record { stable_id } => identity(&row.id) == *stable_id,
                }
        }))
        .map_err(|e| {
            if review {
                Error::Query { code: "AMBIGUOUS" }
            } else {
                e
            }
        })?;
        match row.state.as_str() {
            "present" => (),
            "missing" => return Err(Error::Query { code: "NOT_FOUND" }),
            _ => return Err(Error::Query { code: "AMBIGUOUS" }),
        }
        Ok(row)
    }

    fn validate(&self) -> Result<()> {
        let valid = match &self.selector {
            Selector::Record { stable_id } => {
                stable_id.len() == 64 && stable_id.bytes().all(|b| b.is_ascii_hexdigit())
            }
            Selector::Entry { rel_path } => {
                (self.kind == TargetKind::Folder || !rel_path.is_empty())
                    && rel_path.iter().all(|name| {
                        !name.is_empty()
                            && !matches!(name.as_str(), "." | "..")
                            && !name.contains(['/', '\\', '\0', ':'])
                    })
            }
        };
        if !valid {
            return Err(Error::Query {
                code: "INVALID_INPUT",
            });
        }
        Ok(())
    }

    fn scope(&self, root: &str) -> Result<String> {
        let bytes = serde_json::to_vec(&(
            &self.space_id,
            &self.project_id,
            &self.folder_id,
            root,
            self.kind,
        ))
        .map_err(|_| WorkspaceError::StorageError)?;
        Ok(weave_app::sha256_hex(&bytes))
    }

    fn answer(
        self,
        stable_id: String,
        rel_path: Vec<String>,
        catalog_revision: String,
    ) -> HubTarget {
        HubTarget {
            space_id: self.space_id,
            project_id: self.project_id,
            folder_id: self.folder_id,
            revision: self.expected_revision,
            kind: self.kind,
            stable_id,
            current_stable_id: None,
            rel_path,
            catalog_revision,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TodoTarget {
    pub space_id: String,
    pub project_id: String,
    pub folder_id: String,
    pub kind: TargetKind,
    pub stable_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Selection {
    // 只由宿主核对原卡和原目标后设置，不接收 IPC 的放行标志。
    #[serde(skip)]
    pub(super) confirmed_reference: bool,
    #[serde(skip)]
    pub(super) version_preview: bool,
    #[serde(flatten)]
    pub target: TodoTarget,
    pub catalog_revision: String,
}

#[cfg(test)]
mod scan_checks {
    use std::cell::RefCell;
    thread_local! {
        pub(super) static SCANNED: std::cell::Cell<usize> = const {std::cell::Cell::new(0)};
        pub(super) static BEFORE_SCAN: RefCell<Option<Box<dyn FnOnce()>>> = const {RefCell::new(None)};
        pub(super) static BEFORE_RECORD: RefCell<Option<Box<dyn FnMut()>>> = const {RefCell::new(None)};
    }
    pub(super) fn before_scan() {
        if let Some(check) = BEFORE_SCAN.take() {
            check();
        }
    }
    pub(super) fn before_record() {
        BEFORE_RECORD.with_borrow_mut(|hook| {
            if let Some(check) = hook {
                check();
            }
        });
    }
}

struct TargetScan {
    permission: std::sync::Weak<()>,
    root: (PathBuf, String),
    browser: Browser,
    catalog: Catalog,
    view: CatalogView,
    aliases: HashMap<String, Vec<String>>,
}

impl TargetScan {
    fn authorized(&self) -> bool {
        self.permission.strong_count() > 0
    }

    fn before_record(&self) -> bool {
        #[cfg(test)]
        scan_checks::before_record();
        self.authorized()
    }

    // 仅保留本次已核实的同根、同类型旧编号。新选择仍使用目录当前的编号。
    fn stable_id(&self, scope: &str, record: &str, selector: &Selector) -> String {
        if let Selector::Record { stable_id } = selector {
            if self.aliases.get(record).is_some_and(|aliases| {
                aliases
                    .iter()
                    .any(|alias| record_identity(scope, alias) == *stable_id)
            }) {
                return stable_id.clone();
            }
        }
        record_identity(scope, record)
    }

    fn validate(
        &self,
        host: &Desktop,
        session: &str,
        inner: &mut Inner,
        query: &HubTargetQuery,
    ) -> Result<()> {
        if !self.authorized() {
            return Err(weave_app::browser::catalog::CatalogError::Cancelled.into());
        }
        if host.target_root(inner, query)? != self.root
            || self.catalog.dirty()
            || self.browser.root_key()? != self.root.1
        {
            return Err(WorkspaceError::StaleRevision.into());
        }
        inner
            .store()?
            .validate_catalog_revision(session, &self.root.1, &self.view.revision)?;
        Ok(())
    }
}

pub(super) struct PreparedTarget {
    scan: TargetScan,
    query: HubTargetQuery,
    evidence: Option<(String, GraphFiles)>,
    target: HubTarget,
}

impl PreparedTarget {
    pub(super) fn verify(
        self,
        host: &Desktop,
        session: &str,
        inner: &mut Inner,
    ) -> Result<HubTarget> {
        self.scan.validate(host, session, inner, &self.query)?;
        if let Some((id, files)) = self.evidence {
            if !files.current(&self.scan.browser, inner.store()?, session) {
                return Err(WorkspaceError::StaleRevision.into());
            }
            if !files.verifies_record(&id) {
                return Err(Error::Query { code: "AMBIGUOUS" });
            }
        }
        Ok(self.target)
    }
}

impl Desktop {
    fn target_root(&self, inner: &mut Inner, q: &HubTargetQuery) -> Result<(PathBuf, String)> {
        let space = inner.store()?.current()?.active_id;
        if q.space_id != space {
            return Err(WorkspaceError::StaleSession.into());
        }
        let state = self.load_hub_state_raw(&space)?;
        if state.revision != q.expected_revision {
            return Err(WorkspaceError::StaleRevision.into());
        }
        let project = unique_target(state.projects.iter().filter(|p| p.id == q.project_id))?;
        unique_target(project.folders.iter().filter(|f| f.id == q.folder_id))?;
        let binding = state
            .root_bindings
            .get(&q.folder_id)
            .filter(|b| b.project_id == q.project_id)
            .ok_or(Error::Query { code: "UNBOUND" })?;
        let path = self
            .load_private_paths(&space)?
            .remove(&q.folder_id)
            .ok_or(BrowseError::AccessDenied)?;
        Ok((path, binding.root_key.clone()))
    }

    fn scan_root(
        &self,
        session: &str,
        query: &HubTargetQuery,
    ) -> Result<(TargetScan, GraphCatalog)> {
        self.scan_root_while(session, query, || true)
    }
    fn scan_root_while(
        &self,
        session: &str,
        query: &HubTargetQuery,
        permitted: impl Fn() -> bool,
    ) -> Result<(TargetScan, GraphCatalog)> {
        let mut catalog = Catalog::default();
        let (root, browser, scan, permission) = {
            let mut inner = self.active(session)?;
            if !permitted() {
                return Err(weave_app::browser::catalog::CatalogError::Cancelled.into());
            }
            let root = self.target_root(&mut inner, query)?;
            let browser = Browser::scan_verified(&root.0, &root.1).map_err(|err| match err {
                BrowseError::StalePage => Error::Query {
                    code: "IDENTITY_CHANGED",
                },
                other => other.into(),
            })?;
            // 只在原窗口持有强引用。关闭、切空间或撤销这一个根都会让在途扫描失效。
            let permission = Arc::downgrade(
                inner
                    .window(&self.label)?
                    .folder_reads
                    .entry(query.folder_id.clone())
                    .or_default(),
            );
            let scan = catalog.begin(&browser, inner.store()?, session)?;
            (root, browser, scan, permission)
        };
        // 在锁外扫描；结果只能提交到原会话、原空间的应用私有目录索引。
        #[cfg(test)]
        scan_checks::before_scan();
        let mut scanned = scan.run_with(|_progress| {
            #[cfg(test)]
            scan_checks::SCANNED.set(_progress.scanned);
            permission.strong_count() > 0 && permitted()
        })?;
        let aliases = scanned.take_source_aliases();
        let (view, graph) = {
            let mut inner = self.active(session)?;
            if permission.strong_count() == 0 || !permitted() {
                return Err(weave_app::browser::catalog::CatalogError::Cancelled.into());
            }
            if self.target_root(&mut inner, query)? != root {
                return Err(WorkspaceError::StaleRevision.into());
            }
            let view = catalog.commit(scanned, &browser, inner.store()?, session)?;
            let graph = browser.graph_catalog(inner.store()?, session, &view.revision)?;
            (view, graph)
        };
        Ok((
            TargetScan {
                permission,
                root,
                browser,
                catalog,
                view,
                aliases,
            },
            graph,
        ))
    }

    pub fn hub_target_resolve(&self, session: &str, query: HubTargetQuery) -> Result<HubTarget> {
        // 只读回跳可沿用仍在本项目中的人工确认。首次按位置选择与各写入口保持原核验。
        if let Selector::Record { stable_id } = &query.selector {
            query.validate()?;
            if let Some(target) = self.saved_reference(session, &query, stable_id)? {
                return Ok(target);
            }
        }
        let prepared = self.prepare_target(session, query)?;
        prepared.verify(self, session, &mut *self.active(session)?)
    }

    fn prepare_target(&self, session: &str, query: HubTargetQuery) -> Result<PreparedTarget> {
        query.validate()?;
        let (scan, graph) = self.scan_root(session, &query)?;
        let scope = query.scope(&scan.root.1)?;
        let identity = |record: &str| scan.stable_id(&scope, record, &query.selector);
        let is_root = query.kind == TargetKind::Folder
            && match &query.selector {
                Selector::Entry { rel_path } => rel_path.is_empty(),
                Selector::Record { stable_id } => *stable_id == identity("root"),
            };
        let (stable_id, rel_path, evidence) = if is_root {
            (identity("root"), Vec::new(), None)
        } else {
            let row = query.select(&scan.view.records, identity)?;
            (
                identity(&row.id),
                row.path.clone(),
                Some((row.id.clone(), graph.resolve_record(&row.id)?)),
            )
        };
        let mut target = query
            .clone()
            .answer(stable_id, rel_path, scan.view.revision.clone());
        if let Some((record, _)) = &evidence {
            let current = record_identity(&scope, record);
            target.current_stable_id = (target.stable_id != current).then_some(current);
        }
        Ok(PreparedTarget {
            scan,
            query,
            evidence,
            target,
        })
    }
}

pub mod references;
mod todos;
pub(super) use todos::BatchProof;
pub mod collection;
pub use todos::{CanvasTargets, TodoTargets, TodoTargetsQuery};

impl HubTodoUpsertInput {
    pub(super) fn validate_target(&self, state: &HubState) -> Result<()> {
        let old = self
            .id
            .as_ref()
            .map(|id| unique_target(state.todos.iter().filter(|t| &t.id == id)))
            .transpose()?;
        let prior = old.and_then(|t| t.target.as_ref());
        let selected = self.target.as_ref().map(|s| &s.target);
        let project = old.and_then(|todo| todo.project_id.as_ref());
        let intended = self
            .project_id
            .as_ref()
            .map(Option::as_ref)
            .unwrap_or(project);
        // 缺省不改绑定。重连必须指明用户当前看到的旧身份，不能借编辑同时迁移项目。
        if let Some(target) = selected.or(prior) {
            if state.space_id != target.space_id
                || intended != Some(&target.project_id)
                || project.is_some_and(|p| p != &target.project_id)
                || prior.is_some_and(|p| p.kind != target.kind)
            {
                return Err(Error::Query {
                    code: "INVALID_INPUT",
                });
            }
        }
        if self.reconnect_from.is_some()
            && (selected.is_none() || self.reconnect_from.as_ref() != prior)
            || selected.is_some()
                && prior.is_some()
                && selected != prior
                && self.reconnect_from.is_none()
        {
            return Err(Error::Query {
                code: "INVALID_INPUT",
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;

pub mod versions;

pub mod orders;
pub mod pages;
pub mod unified;

pub mod transfer;

pub mod external;

pub mod delivery;

pub mod excerpt;

pub(super) mod activity_access;
pub(super) mod share;
