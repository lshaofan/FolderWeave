//! 原生窗口标签由宿主签发。目录句柄、空间会话和窗口必须同时匹配。
mod actions;
pub mod catalog;
mod documents;
pub use documents::RenamePreview;
mod file_review;
pub mod graph;
mod graph_search;
mod identity;
mod inbox;
pub mod knowledge_hub;
mod organization;
pub mod overview;
mod preview;
pub use preview::{CopyTargetReply, UpgradeApplyReply, WirePreviewPrefs};
pub mod pro_preview;
mod safety;
pub use safety::{WireOutputGuardPolicy, WireTrashSummary};
mod search;
mod smart;
pub mod space;
pub mod suite_prefs;
pub mod tasks;
mod windows;
pub mod work_suite;
pub mod workbench_hub;
use serde::Serialize;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};
use uuid::Uuid;
use weave_app::{
    browser::{BrowseError, Browser, FolderPage, IgnoreEdit, IgnoreError, IgnoreView, StorageHint},
    first_save::{MigrationPreview, ProjectView},
    project::ProjectError,
    workspace::{
        layout::{Layout, LayoutView, Revision},
        WorkspaceError, WorkspaceStore, WorkspaceView,
    },
};
pub use windows::{FileTab, InitialPage};

#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum Error {
    Host(weave_app::HostError),
    Query { code: &'static str },
    Workspace(WorkspaceError),
    Folder(BrowseError),
    Catalog(weave_app::browser::catalog::CatalogError),
    Project(ProjectError),
    Ignore(IgnoreError),
}

impl From<ProjectError> for Error {
    fn from(e: ProjectError) -> Self {
        Self::Project(e)
    }
}

impl From<WorkspaceError> for Error {
    fn from(error: WorkspaceError) -> Self {
        Self::Workspace(error)
    }
}
impl From<BrowseError> for Error {
    fn from(error: BrowseError) -> Self {
        Self::Folder(error)
    }
}
impl From<IgnoreError> for Error {
    fn from(error: IgnoreError) -> Self {
        Self::Ignore(error)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone)]
pub struct Desktop {
    root: PathBuf,
    label: String,
    inner: Arc<Mutex<Inner>>,
}

#[derive(Default)]
struct Inner {
    external_ids: std::collections::HashSet<Uuid>,
    tasks: tasks::Scheduler,
    workspace_paused: bool,
    store: Option<WorkspaceStore>,
    windows: HashMap<String, Window>,
    parent_picks: HashMap<String, (PathBuf, String)>,
    preview_tokens: Vec<workbench_hub::PreviewToken>,
}

#[derive(Default)]
struct Window {
    markdown_directory: Option<workbench_hub::knowledge::external::Directory>,
    project_template: workbench_hub::project_template::Cache,
    word_template: workbench_hub::word_template::Cache,
    activity_report: workbench_hub::activity::Cache,
    handoff: Option<Arc<workbench_hub::handoff::Ticket>>,
    annual_ledger: workbench_hub::reports::ledger::Cache,
    process_report: workbench_hub::targets::delivery::process::Cache,
    canvas_share: workbench_hub::canvas_share::Cache,
    library_picks: workbench_hub::library_import::Picks,
    standards: Option<Arc<workbench_hub::standards::Preview>>,
    delivery_preview: Option<workbench_hub::targets::delivery::Issued>,
    transfer_preview: Option<workbench_hub::targets::transfer::Issued>,
    canvas_history: workbench_hub::CanvasHistory,
    unified: workbench_hub::targets::unified::Searches,
    folder_epoch: workbench_hub::targets::pages::Epoch,
    folder_pages: std::collections::VecDeque<workbench_hub::targets::pages::Snapshot>,
    collection_watches: HashMap<Uuid, workbench_hub::targets::collection::Watch>,
    folder_reads: HashMap<String, Arc<()>>,
    version_recent: std::collections::VecDeque<Uuid>,
    version_run: Option<workbench_hub::targets::versions::Run>,
    version_previews: std::collections::BTreeMap<String, workbench_hub::targets::versions::Preview>,
    contact_import_nonce: Option<Uuid>,
    schedule_nonce: Option<Uuid>,
    graph_searches: HashMap<Uuid, graph_search::Observation>,
    graph_active: Option<graph::Subscription>,
    search: search::State,
    document: Option<space::Document>,
    overrides: HashMap<String, Option<Layout>>,
    dirty: bool,
    quit_token: Option<Uuid>,
    picker: Option<Arc<()>>,
    tabs: Vec<Tab>,
    initial: Option<InitialPage>,
}

struct Tab {
    scan_tasks: tasks::TabTasks,
    temporary_view: identity::TemporaryView,
    inbox_watch: Option<inbox::Watch>,
    search: search::Root,
    catalog: weave_app::browser::catalog::Catalog,
    catalog_revision: Option<String>,
    graph_watch: Option<weave_app::browser::catalog::GraphWatch>,
    graph_picker: Option<weave_app::browser::catalog::GraphWatch>,
    sharing: weave_app::sharing::Sharing,
    page: Page,
    browser: Arc<Mutex<Browser>>,
    stale: bool,
    rule_epoch: Uuid,
    rename_plan: Option<documents::IssuedRenamePlan>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub tab_id: String,
    pub layout_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    identity: Option<identity::CopyState>,
    #[serde(flatten)]
    pub data: FolderPage,
}

impl std::ops::Deref for Page {
    type Target = FolderPage;
    fn deref(&self) -> &Self::Target {
        &self.data
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub kind: &'static str,
    pub layout_key: String,
    pub tab_id: String,
}

impl Tab {
    fn verify(&mut self, browser: &Browser) -> Result<()> {
        self.page
            .verify_root(browser)
            .inspect_err(|_| self.sharing.invalidate())
    }
}

impl Page {
    fn verify_root(&self, browser: &Browser) -> Result<()> {
        let key = browser.root_key()?;
        if self.layout_key.rsplit_once('-').map(|(_, root)| root) != Some(key.as_str()) {
            return Err(Error::Project(ProjectError::IdentityChanged));
        }
        Ok(())
    }
    fn change(&self, kind: &'static str, global: bool) -> Change {
        Change {
            kind,
            layout_key: if global {
                String::new()
            } else {
                self.layout_key.clone()
            },
            tab_id: self.tab_id.clone(),
        }
    }
}

impl Inner {
    fn store(&mut self) -> Result<&mut WorkspaceStore> {
        self.store
            .as_mut()
            .ok_or(WorkspaceError::StaleSession.into())
    }
    fn window(&mut self, label: &str) -> Result<&mut Window> {
        self.windows
            .get_mut(label)
            .ok_or(BrowseError::AccessDenied.into())
    }
    fn tab(&mut self, label: &str, cursor: &str) -> Result<&mut Tab> {
        self.window(label)?
            .tabs
            .iter_mut()
            .find(|tab| tab.page.cursor == cursor)
            .ok_or(BrowseError::StalePage.into())
    }
    fn clear_folder_pages(&mut self) {
        for w in self.windows.values_mut() {
            w.transfer_preview = None;
            w.delivery_preview = None;
            w.unified.clear();
            w.folder_epoch = Default::default();
            w.folder_pages.clear();
        }
    }
    fn invalidate(&mut self, change: &Change) {
        self.invalidate_search();
        for window in self.windows.values_mut() {
            window.invalidate_graph_searches();
            if change.kind == "rules" {
                window.clear_versions();
                window.collection_watches.clear();
                window.folder_reads.clear();
                window.folder_epoch = Default::default();
                window.folder_pages.clear();
            }
        }
        for tab in self.windows.values_mut().flat_map(|w| &mut w.tabs) {
            if change.layout_key.is_empty() || tab.page.layout_key == change.layout_key {
                // 即使项目迁出又迁回，旧编辑也必须先重读；原始日志可能完全相同。
                tab.rule_epoch = Uuid::new_v4();
                tab.scan_tasks.invalidate();
                if change.kind == "rules" {
                    tab.inbox_watch = None;
                    tab.catalog.cancel();
                    tab.catalog_revision = None;
                    tab.graph_watch = None;
                    tab.graph_picker = None;
                }
                if tab.page.tab_id != change.tab_id {
                    // 刷新只能恢复目录浏览，已失效页的正文授权必须重新显式授予。
                    tab.search = tab.search.invalidated(change.kind, tab.stale);
                    tab.inbox_watch = None;
                    tab.stale = true;
                }
            }
        }
    }
}

impl Window {
    fn take_ticket(&mut self, ticket: &Arc<()>) -> Result<()> {
        if !self.picker.as_ref().is_some_and(|p| Arc::ptr_eq(p, ticket)) {
            return Err(WorkspaceError::StaleSession.into());
        }
        self.picker = None;
        Ok(())
    }
    fn insert(&mut self, layout_key: String, browser: Browser, data: FolderPage) -> Result<Page> {
        if let Some(tab) = self.tabs.iter().find(|t| t.page.layout_key == layout_key) {
            return Ok(tab.page.clone());
        }
        if self.tabs.len() >= 64 {
            return Err(BrowseError::AccessDenied.into());
        }
        let page = Page {
            tab_id: Uuid::new_v4().to_string(),
            layout_key,
            identity: None,
            data,
        };
        self.search.reset();
        self.invalidate_graph_searches();
        self.tabs.push(Tab {
            scan_tasks: Default::default(),
            temporary_view: Default::default(),
            inbox_watch: None,
            search: Default::default(),
            catalog: Default::default(),
            catalog_revision: None,
            graph_watch: None,
            graph_picker: None,
            sharing: Default::default(),
            page: page.clone(),
            browser: Arc::new(Mutex::new(browser)),
            stale: false,
            rule_epoch: Uuid::new_v4(),
            rename_plan: None,
        });
        Ok(page)
    }
}

fn format_preview_protocol_url(token: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        format!("http://fwpreview.localhost/{token}")
    }
    #[cfg(not(target_os = "windows"))]
    {
        format!("fwpreview://localhost/{token}")
    }
}

impl Desktop {
    pub fn new(root: PathBuf) -> Self {
        let label = "main".to_owned();
        let mut inner = Inner::default();
        inner.windows.insert(label.clone(), Window::default());
        Self {
            root,
            label,
            inner: Arc::new(Mutex::new(inner)),
        }
    }

    fn lock(&self) -> Result<MutexGuard<'_, Inner>> {
        self.inner
            .lock()
            .map_err(|_| WorkspaceError::StorageError.into())
    }
    fn active(&self, session: &str) -> Result<MutexGuard<'_, Inner>> {
        let mut inner = self.lock()?;
        inner.window(&self.label)?;
        inner.store()?.validate(session)?;
        Ok(inner)
    }
    pub fn current(&self) -> Result<WorkspaceView> {
        let mut inner = self.lock()?;
        inner.window(&self.label)?;
        if inner.store.is_none() {
            inner.store = Some(WorkspaceStore::open(&self.root)?);
        }
        Ok(inner.store()?.current()?)
    }
    pub fn change(
        &self,
        op: impl FnOnce(&mut WorkspaceStore) -> std::result::Result<WorkspaceView, WorkspaceError>,
    ) -> Result<WorkspaceView> {
        let mut inner = self.lock()?;
        inner.window(&self.label)?;
        if inner.windows.values().any(|window| window.dirty) {
            return Err(WorkspaceError::DraftPending.into());
        }
        let active = inner.store()?.current()?.active_id;
        let next = op(inner.store()?)?;
        if active != next.active_id {
            inner.workspace_paused = false;
        }
        inner.parent_picks.clear();
        for window in inner.windows.values_mut() {
            *window = Window::default();
        }
        Ok(next)
    }
    pub fn set_dirty(&self, session: &str, dirty: bool) -> Result<()> {
        self.active(session)?.window(&self.label)?.dirty = dirty;
        Ok(())
    }
    pub fn is_dirty(&self, label: &str) -> bool {
        self.lock()
            .is_ok_and(|inner| inner.windows.get(label).is_some_and(|w| w.dirty))
    }
    pub fn begin(&self, session: &str) -> Result<Arc<()>> {
        let mut inner = self.active(session)?;
        let window = inner.window(&self.label)?;
        if window.picker.is_some() {
            return Err(WorkspaceError::StaleSession.into());
        }
        let ticket = Arc::new(());
        window.picker = Some(ticket.clone());
        Ok(ticket)
    }
    pub fn selected(
        &self,
        session: &str,
        ticket: Arc<()>,
        path: Option<&Path>,
    ) -> Result<Option<Page>> {
        self.selected_with_root(session, ticket, path, None)
    }

    fn selected_with_root(
        &self,
        session: &str,
        ticket: Arc<()>,
        path: Option<&Path>,
        expected: Option<&str>,
    ) -> Result<Option<Page>> {
        if !self
            .active(session)?
            .window(&self.label)?
            .picker
            .as_ref()
            .is_some_and(|p| Arc::ptr_eq(p, &ticket))
        {
            return Err(WorkspaceError::StaleSession.into());
        }
        // 保留选择凭据直到慢盘返回。等待期间关闭或切换必须使旧选择失效。
        let opened = path
            .map(|path| match expected {
                Some(key) => Browser::open_verified(path, key),
                None => Browser::open(path),
            })
            .transpose();
        let mut inner = self.active(session)?;
        inner.window(&self.label)?.take_ticket(&ticket)?;
        let Some((mut browser, page)) = opened? else {
            return Ok(None);
        };
        let key = browser.project_root(&page.cursor)?.key;
        let store = inner.store()?;
        let layout_key = format!("{}-{key}", store.current()?.active_id);
        let page = browser.load_rules(store, session)?;
        let temporary = inner.check_identity(session, &browser)?;
        let window = inner.window(&self.label)?;
        if temporary {
            if let Some(tab) = window
                .tabs
                .iter_mut()
                .find(|t| t.page.layout_key == layout_key && t.page.identity.is_none())
            {
                // 旧标签可能还在子目录，重新选择须以刚授权的根签发确认页。
                tab.check_copy(true);
                tab.browser = Arc::new(Mutex::new(browser));
                tab.set_page(page);
                tab.stale = false;
                return Ok(Some(tab.page.clone()));
            }
        }
        let page = window.insert(layout_key, browser, page)?;
        let tab = inner.tab(&self.label, &page.cursor)?;
        if tab.page.identity.is_some() && !temporary {
            return Err(ProjectError::ReadOnly.into());
        }
        tab.check_copy(temporary);
        Ok(Some(tab.page.clone()))
    }
    pub fn authorize_worktree(
        &self,
        session: &str,
        ticket: Arc<()>,
        cursor: &str,
        path: Option<&Path>,
    ) -> Result<Option<Page>> {
        self.active(session)?
            .window(&self.label)?
            .take_ticket(&ticket)?;
        path.map(|primary| {
            self.read_page(session, cursor, |browser| {
                browser.authorize_worktree(cursor, primary)
            })
        })
        .transpose()
    }
    fn handle(&self, session: &str, cursor: &str) -> Result<Arc<Mutex<Browser>>> {
        Ok(self
            .active(session)?
            .tab(&self.label, cursor)?
            .browser
            .clone())
    }
    // 等待目录锁时不得持有全局锁。取得后重新检查标签归属、页游标和授权。
    fn with_tab<T>(
        &self,
        session: &str,
        cursor: &str,
        require_current: bool,
        op: impl FnOnce(&mut Inner, &mut Browser, &Page) -> Result<T>,
    ) -> Result<T> {
        self.access_tab(session, cursor, require_current, |inner, browser, page| {
            if inner.check_identity(session, browser)? != page.identity.is_some() {
                return Err(ProjectError::ReadOnly.into());
            }
            op(inner, browser, page)
        })
    }

    // 只有显式刷新可以接纳新出现的副本；恢复写权必须通过身份确认或重新打开。
    fn access_tab<T>(
        &self,
        session: &str,
        cursor: &str,
        require_current: bool,
        op: impl FnOnce(&mut Inner, &mut Browser, &Page) -> Result<T>,
    ) -> Result<T> {
        let handle = self.handle(session, cursor)?;
        let mut browser = handle.lock().map_err(|_| WorkspaceError::StorageError)?;
        let mut inner = self.active(session)?;
        let tab = inner.tab(&self.label, cursor)?;
        if browser.cursor() != cursor || !Arc::ptr_eq(&handle, &tab.browser) {
            return Err(BrowseError::StalePage.into());
        }
        tab.verify(&browser)?;
        if require_current && tab.stale {
            return Err(WorkspaceError::StaleRevision.into());
        }
        let page = tab.page.clone();
        op(&mut inner, &mut browser, &page)
    }
    fn read_page(
        &self,
        session: &str,
        cursor: &str,
        read: impl FnOnce(&mut Browser) -> std::result::Result<FolderPage, BrowseError>,
    ) -> Result<Page> {
        let handle = self.handle(session, cursor)?;
        let mut browser = handle.lock().map_err(|_| WorkspaceError::StorageError)?;
        self.active(session)?
            .tab(&self.label, cursor)?
            .verify(&browser)?;
        let result = read(&mut browser);
        let mut inner = self.active(session)?;
        let tab = inner.tab(&self.label, cursor)?;
        let data = result.inspect_err(|_| tab.sharing.invalidate())?;
        tab.set_page(data);
        Ok(tab.page.clone())
    }
    pub fn navigate(
        &self,
        session: &str,
        cursor: &str,
        action: &str,
        entry: Option<&str>,
    ) -> Result<Page> {
        if action == "refresh" && entry.is_none() {
            return self.access_tab(session, cursor, false, |inner, browser, page| {
                let temporary = inner.check_identity(session, browser)?;
                if page.identity.is_some() && !temporary {
                    return Err(ProjectError::ReadOnly.into());
                }
                let data = if temporary && page.identity.is_none() {
                    let (mut root, _) = browser.fork_root()?;
                    let data = root.load_rules(inner.store()?, session)?;
                    *browser = root;
                    data
                } else {
                    browser.load_rules(inner.store()?, session)?
                };
                let tab = inner.tab(&self.label, cursor)?;
                tab.check_copy(temporary);
                tab.set_page(data);
                tab.stale = false;
                Ok(tab.page.clone())
            });
        }
        self.read_page(session, cursor, |browser| {
            browser.navigate(cursor, action, entry)
        })
    }
    pub fn close_tab(&self, session: &str, cursor: Option<&str>) -> Result<()> {
        let mut inner = self.active(session)?;
        let w = inner.window(&self.label)?;
        if let Some(cursor) = cursor {
            let i = w
                .tabs
                .iter()
                .position(|t| t.page.cursor == cursor)
                .ok_or(BrowseError::StalePage)?;
            w.search.reset();
            w.transfer_preview = None;
            w.delivery_preview = None;
            w.unified.clear();
            w.invalidate_graph_searches();
            let tab = w.tabs.remove(i);
            if w.graph_active
                .as_ref()
                .is_some_and(|sub| sub.owner == tab.page.tab_id)
            {
                w.graph_active = None;
                for source in &mut w.tabs {
                    source.graph_watch = None;
                    source.graph_picker = None;
                }
            }
            w.overrides.remove(&tab.page.tab_id);
        } else if w.tabs.len() <= 1 {
            w.search.reset();
            w.transfer_preview = None;
            w.delivery_preview = None;
            w.unified.clear();
            w.invalidate_graph_searches();
            w.tabs.clear();
            w.graph_active = None;
            w.overrides.clear();
        } else {
            return Err(BrowseError::StalePage.into());
        }
        w.picker = None;
        w.initial = None;
        Ok(())
    }
    #[cfg(test)]
    pub fn close(&self, session: &str) -> Result<()> {
        self.close_tab(session, None)
    }

    pub fn project_current(&self, session: &str, cursor: &str) -> Result<ProjectView> {
        let handle = self.handle(session, cursor)?;
        let browser = handle.lock().map_err(|_| WorkspaceError::StorageError)?;
        let scope = {
            let mut inner = self.active(session)?;
            inner.tab(&self.label, cursor)?.verify(&browser)?;
            inner.store()?.project_scope(session)?
        };
        let root = browser.project_root(cursor)?;
        let view = scope.current(&root).map_err(Error::Project);
        self.active(session)?.tab(&self.label, cursor)?;
        view
    }

    #[cfg(test)]
    pub fn project_save(
        &self,
        session: &str,
        cursor: &str,
        topic: &str,
        storage: StorageHint,
        private_only: bool,
    ) -> Result<ProjectView> {
        self.save_topic(session, cursor, topic, storage, private_only, None)
    }

    pub fn save_topic(
        &self,
        session: &str,
        cursor: &str,
        topic: &str,
        storage: StorageHint,
        private_only: bool,
        generation: Option<&str>,
    ) -> Result<ProjectView> {
        self.with_tab(session, cursor, true, |inner, browser, page| {
            page.require_bound()?;
            let scope = inner.store()?.project_scope(session)?;
            let saved = inner
                .tab(&self.label, cursor)?
                .sharing
                .save(
                    &scope,
                    browser,
                    cursor,
                    topic,
                    storage,
                    private_only,
                    generation,
                )
                .map_err(Error::Project)?;
            inner.invalidate(&page.change("project", false));
            Ok(saved)
        })
        .map_err(|e| match e {
            Error::Folder(BrowseError::StalePage) => {
                Error::Project(ProjectError::Root(BrowseError::StalePage))
            }
            other => other,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use weave_app::workspace::AccessMode;

    #[test]
    fn worktree_picker_must_match_the_session_page_and_live_request() {
        let app = tempfile::tempdir().unwrap();
        let source = tempfile::tempdir().unwrap();
        let desktop = Desktop::new(app.path().to_owned());
        let s = desktop.current().unwrap().session;
        let page = desktop
            .selected(&s, desktop.begin(&s).unwrap(), Some(source.path()))
            .unwrap()
            .unwrap();
        let ticket = desktop.begin(&s).unwrap();
        assert!(desktop
            .authorize_worktree(&s, ticket.clone(), &page.cursor, None)
            .unwrap()
            .is_none());
        assert!(desktop
            .authorize_worktree(&s, ticket, &page.cursor, Some(source.path()))
            .is_err());
        let next = desktop.navigate(&s, &page.cursor, "refresh", None).unwrap();
        let ticket = desktop.begin(&s).unwrap();
        assert!(matches!(
            desktop.authorize_worktree(&s, ticket, &page.cursor, Some(source.path())),
            Err(Error::Folder(BrowseError::StalePage))
        ));
        let pending = desktop.begin(&s).unwrap();
        desktop.change(|store| store.create(&s, "设计")).unwrap();
        assert!(matches!(
            desktop.authorize_worktree(&s, pending, &next.cursor, Some(source.path())),
            Err(Error::Workspace(WorkspaceError::StaleSession))
        ));
    }

    #[test]
    fn cancellation_switch_mode_and_restart_revoke_handles() {
        let app = tempfile::tempdir().unwrap();
        let source = tempfile::tempdir().unwrap();
        let desktop = Desktop::new(app.path().to_owned());
        let s = desktop.current().unwrap().session;
        let ticket = desktop.begin(&s).unwrap();
        assert!(desktop.selected(&s, ticket, None).unwrap().is_none());
        let pending = desktop.begin(&s).unwrap();
        let new = desktop.change(|store| store.create(&s, "法务")).unwrap();
        assert!(matches!(
            desktop.selected(&s, pending, Some(source.path())),
            Err(Error::Workspace(WorkspaceError::StaleSession))
        ));
        let ticket = desktop.begin(&new.session).unwrap();
        let page = desktop
            .selected(&new.session, ticket, Some(source.path()))
            .unwrap()
            .unwrap();
        let next = desktop
            .change(|store| store.set_mode(&new.session, AccessMode::ReadOnly))
            .unwrap();
        for session in [&new.session, &next.session] {
            assert!(desktop
                .navigate(session, &page.cursor, "refresh", None)
                .is_err());
        }
        let ticket = desktop.begin(&next.session).unwrap();
        desktop
            .selected(&next.session, ticket, Some(source.path()))
            .unwrap();
        desktop.close(&next.session).unwrap();
        assert!(desktop.lock().unwrap().windows["main"].tabs.is_empty());
        drop(desktop);
        let reopened = Desktop::new(app.path().to_owned());
        assert_eq!(reopened.current().unwrap().mode, AccessMode::ReadOnly);
        assert!(reopened.begin(&next.session).is_err());
        assert_eq!(source.path().read_dir().unwrap().count(), 0);
    }
}

#[cfg(test)]
#[cfg(any(target_os = "macos", windows))]
mod first_save_tests;

#[cfg(all(test, any(target_os = "macos", windows)))]
mod batch_tests;

#[cfg(all(test, any(target_os = "macos", windows)))]
mod organization_tests;

#[cfg(test)]
mod space_tests;

#[cfg(all(test, any(target_os = "macos", windows)))]
mod first_use_tests;

#[cfg(all(test, any(target_os = "macos", windows)))]
mod catalog_tests;

#[cfg(test)]
mod search_tests;

#[cfg(all(test, any(target_os = "macos", windows)))]
mod overview_tests;

#[cfg(test)]
mod graph_tests;

#[cfg(test)]
mod smart_tests;

#[cfg(test)]
mod inbox_tests;

#[cfg(test)]
mod graph_search_tests;

#[cfg(test)]
mod document_tests;
#[cfg(test)]
mod file_review_tests;
#[cfg(test)]
mod identity_tests;
