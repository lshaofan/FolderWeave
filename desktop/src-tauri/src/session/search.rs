//! 搜索的监听与编辑面板分开，关面板不会取消另一方的扫描。窗口销毁立即取消所有请求。
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use weave_app::{
    browser::{
        catalog::{Catalog, CatalogError},
        search::TextGrant,
    },
    metadata::Scope,
    search::{check, query::Query, Attributes, Edit, Index, SearchView, Target},
};

pub(super) struct State {
    pub(super) budget: weave_app::search::IndexBudget,
    revision: Uuid,
    paused: bool,
    cleared: bool,
    active: Option<(String, Arc<AtomicBool>)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            budget: Default::default(),
            revision: Uuid::new_v4(),
            active: None,
            paused: false,
            cleared: false,
        }
    }
}

impl Drop for State {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl State {
    pub(super) fn unavailable(&self) -> bool {
        self.paused || self.cleared
    }
    fn cancel(&mut self) {
        if let Some((_, token)) = self.active.take() {
            token.store(true, Ordering::Release);
        }
    }
    pub(super) fn reset(&mut self) {
        self.cancel();
        self.revision = Uuid::new_v4();
    }
}

#[derive(Default)]
pub(super) struct Root {
    metadata_only: bool,
    catalog: Catalog,
    grant: Option<TextGrant>,
    index: Option<Arc<Ready>>,
}

impl Root {
    pub(super) fn invalidated(&self, kind: &str, was_stale: bool) -> Self {
        // 仅 B04 更改不会改变根授权。规则、项目和迁移造成的过期必须继续阻断。
        Self {
            metadata_only: kind == "metadata" && (!was_stale || self.metadata_only),
            ..Self::default()
        }
    }
}

impl Tab {
    fn searchable(&self) -> bool {
        self.page.identity.is_none()
            && (!self.stale || (self.search.metadata_only && self.search.grant.is_none()))
    }
}

impl Window {
    pub(super) fn unified_index(&self, b: &Browser, revision: &str) -> Option<Arc<Ready>> {
        self.tabs
            .iter()
            .filter(|t| {
                t.searchable()
                    && !t.search.catalog.dirty()
                    && t.search
                        .grant
                        .as_ref()
                        .is_some_and(|g| g.live(b).unwrap_or(false))
            })
            .filter_map(|t| t.search.index.as_ref())
            .find(|i| i.index.revision == revision)
            .cloned()
    }
}

pub(super) struct Ready {
    pub(super) index: Index,
    revisions: Vec<String>,
    pub(super) proof: [u8; 32],
}
type Signal = Arc<dyn Fn() + Send + Sync>;

impl Desktop {
    pub fn search_settings(&self, s: &str) -> Result<SearchView> {
        let (revision, grants) = {
            let mut inner = self.active(s)?;
            let window = inner.window(&self.label)?;
            let grants = window
                .tabs
                .iter()
                .filter(|tab| !tab.stale)
                .filter_map(|tab| Some((tab.page.cursor.clone(), tab.search.grant.clone()?)))
                .collect::<Vec<_>>();
            (window.search.revision, grants)
        };
        let mut expired = vec![];
        for (cursor, grant) in grants {
            let root = self.with_tab(s, &cursor, true, |inner, browser, _| {
                Ok(browser.search_context(inner.store()?, s)?.0)
            });
            if !root.is_ok_and(|root| grant.live(&root).unwrap_or(false)) {
                expired.push(cursor);
            }
        }
        let mut inner = self.active(s)?;
        let workspace_paused = inner.workspace_paused;
        let window = inner.window(&self.label)?;
        if window.search.revision != revision {
            return Err(WorkspaceError::StaleRevision.into());
        }
        for cursor in expired {
            if let Some(tab) = window.tabs.iter_mut().find(|tab| tab.page.cursor == cursor) {
                tab.search = Root::default();
                window.search.reset();
                window.unified.clear();
            } else {
                return Err(WorkspaceError::StaleRevision.into());
            }
        }
        let scopes = window
            .tabs
            .iter()
            .filter(|tab| !tab.stale)
            .filter_map(|tab| {
                tab.search
                    .grant
                    .as_ref()
                    .map(|grant| grant.scope(&tab.page.tab_id))
            })
            .collect();
        Ok(SearchView {
            revision: window.search.revision.to_string(),
            paused: window.search.paused,
            workspace_paused,
            cleared: window.search.cleared,
            scopes,
            ..Default::default()
        })
    }

    #[cfg(test)]
    pub fn search_read(&self, s: &str, request: &str, query: &str) -> Result<SearchView> {
        self.begin_search(s, request)?.run(query, None)
    }

    pub fn begin_search(&self, s: &str, request: &str) -> Result<SearchTask> {
        if request.is_empty() || request.len() > 128 {
            return Err(BrowseError::AccessDenied.into());
        }
        let token = Arc::new(AtomicBool::new(false));
        let mut view = SearchView::default();
        let pages = {
            let mut inner = self.active(s)?;
            view.workspace_paused = inner.workspace_paused;
            let window = inner.window(&self.label)?;
            window.stop_search();
            view.paused = window.search.paused;
            view.cleared = window.search.cleared;

            view.revision = window.search.revision.to_string();

            window.search.active = Some((request.to_owned(), token.clone()));
            window
                .tabs
                .iter()
                .filter(|tab| tab.searchable())
                .map(|tab| (tab.page.cursor.clone(), tab.rule_epoch))
                .collect::<Vec<_>>()
        };
        Ok(SearchTask {
            host: self.clone(),
            session: s.to_owned(),
            pages,
            token,
            view,
        })
    }
}

pub struct SearchTask {
    host: Desktop,
    session: String,
    pages: Vec<(String, Uuid)>,
    token: Arc<AtomicBool>,
    view: SearchView,
}

impl SearchTask {
    pub fn run(self, query: &str, signal: Option<Signal>) -> Result<SearchView> {
        check(&self.token)?;
        if self.view.workspace_paused {
            return self.host.search_settings(&self.session);
        }
        if query.len() > Query::MAX_BYTES {
            return Err(Error::Query {
                code: "INVALID_QUERY",
            });
        }
        let query = if query.trim().is_empty() {
            None
        } else {
            Some(Query::parse(query).map_err(|code| Error::Query { code })?)
        };
        for attempt in 0..3 {
            match self.attempt(query.as_ref(), signal.clone()) {
                Err(Error::Catalog(CatalogError::RescanRequired)) if attempt < 2 => continue,
                result => return result,
            }
        }
        unreachable!()
    }
    // 不解除标签的写入限制。搜索每次扫描和发布都重验宿主会话、根身份及变更代次。
    fn with_root<T>(
        &self,
        cursor: &str,
        epoch: Uuid,
        op: impl FnOnce(&mut Inner, &mut Browser, &Page) -> Result<T>,
    ) -> Result<T> {
        self.host
            .with_tab(&self.session, cursor, false, |inner, browser, page| {
                check(&self.token)?;
                let tab = inner.tab(&self.host.label, cursor)?;
                if !tab.searchable() || tab.rule_epoch != epoch {
                    return Err(WorkspaceError::StaleRevision.into());
                }
                op(inner, browser, page)
            })
    }

    fn attempt(&self, query: Option<&Query>, signal: Option<Signal>) -> Result<SearchView> {
        let Self {
            host,
            session,
            pages,
            token,
            ..
        } = self;
        let mut view = SearchView {
            revision: self.view.revision.clone(),
            paused: self.view.paused,
            cleared: self.view.cleared,
            ..Default::default()
        };
        let s = session;
        check(token)?;
        if view.paused || view.cleared {
            return host.search_settings(s);
        }
        let mut ready = vec![];
        for (cursor, epoch) in pages {
            let (item, expired) = self.load(cursor, *epoch, &signal)?;
            item.index.append(&mut view, query, token)?;
            ready.push((item, expired));
        }
        for ((cursor, epoch), (item, _)) in pages.iter().zip(&ready) {
            check(token)?;
            let (root, revisions) = self.with_root(cursor, *epoch, |inner, browser, _| {
                let store = inner.store()?;
                let (root, revisions, _) = snapshot(browser, store, s)?;
                store.validate_catalog_revision(s, &root.root_key()?, &item.index.revision)?;
                Ok((root, revisions))
            })?;
            if revisions != item.revisions || item.index.proof(&root, token)? != item.proof {
                return Err(CatalogError::RescanRequired.into());
            }
        }
        let mut inner = host.active(s)?;
        check(token)?;
        for ((cursor, epoch), (index, expired)) in pages.iter().zip(ready) {
            let tab = inner.tab(&host.label, cursor)?;
            if !tab.searchable() || tab.rule_epoch != *epoch {
                return Err(WorkspaceError::StaleRevision.into());
            }
            if tab.search.catalog.dirty() {
                return Err(CatalogError::RescanRequired.into());
            }
            if expired {
                tab.search.grant = None;
            }
            if let Some(grant) = &tab.search.grant {
                view.scopes.push(grant.scope(&tab.page.tab_id));
            }
            tab.search.index = Some(index);
        }
        inner.window(&host.label)?.search.active = None;
        Ok(view)
    }

    fn load(
        &self,
        cursor: &str,
        epoch: Uuid,
        signal: &Option<Signal>,
    ) -> Result<(Arc<Ready>, bool)> {
        let Self {
            host,
            session: s,
            token,
            ..
        } = self;
        let cached = self.with_root(cursor, epoch, |inner, browser, _| {
            let (tab, store) = inner.catalog_parts(&host.label, cursor)?;
            if !tab.search.catalog.dirty() {
                if let Some(item) = tab.search.index.clone() {
                    let (root, revisions, _) = snapshot(browser, store, s)?;
                    if revisions == item.revisions
                        && store
                            .validate_catalog_revision(s, &root.root_key()?, &item.index.revision)
                            .is_ok()
                    {
                        return Ok(Some((item, root)));
                    }
                }
            }
            Ok(None)
        })?;
        if let Some((item, root)) = cached {
            if item
                .index
                .proof(&root, token)
                .is_ok_and(|proof| proof == item.proof)
            {
                return Ok((item, false));
            }
        }
        let (mut scan, tab_id, label) = self.with_root(cursor, epoch, |inner, browser, page| {
            let (tab, store) = inner.catalog_parts(&host.label, cursor)?;
            tab.search.index = None;
            let scan = tab.search.catalog.begin(browser, store, s)?;
            Ok((scan, page.tab_id.clone(), page.breadcrumbs[0].clone()))
        })?;
        if let Some(wake) = signal.clone() {
            scan.on_change(move || wake());
        }
        let scanned = scan.run()?;
        let (catalog, reader, (root, revisions, metadata), budget) =
            self.with_root(cursor, epoch, |inner, browser, _| {
                let (tab, store) = inner.catalog_parts(&host.label, cursor)?;
                let catalog = tab.search.catalog.commit(scanned, browser, store, s)?;
                let reader = tab
                    .search
                    .grant
                    .clone()
                    .map(|grant| {
                        browser
                            .search_reader(store, s, &catalog.revision)
                            .map(|r| (grant, r))
                    })
                    .transpose()?;
                let state = snapshot(browser, store, s)?;
                let budget = inner.window(&host.label)?.search.budget.clone();
                Ok((catalog, reader, state, budget))
            })?;
        let text = match &reader {
            Some((grant, reader)) if grant.valid(reader)? => Some((grant, reader)),
            _ => None,
        };
        let expired = reader.is_some() && text.is_none();
        let index = budget.build(tab_id, label, catalog, metadata, text, token)?;
        let proof = index.proof(&root, token)?;
        Ok((
            Arc::new(Ready {
                index,
                revisions,
                proof,
            }),
            expired,
        ))
    }
}

impl Window {
    fn stop_search(&mut self) {
        if self.search.active.is_some() {
            self.search.cancel();
            for tab in &mut self.tabs {
                tab.search.catalog.cancel();
            }
        }
    }
}

impl Desktop {
    pub fn search_cancel(&self, s: &str, request: &str) -> Result<()> {
        let mut inner = self.active(s)?;
        let window = inner.window(&self.label)?;
        if window
            .search
            .active
            .as_ref()
            .is_some_and(|(id, _)| id == request)
        {
            window.stop_search();
        }
        Ok(())
    }
    pub fn search_control(&self, s: &str, edit: Edit) -> Result<()> {
        let prepared = if let Edit::Text {
            cursor,
            scope,
            types,
            ..
        } = &edit
        {
            if types.is_empty() {
                None
            } else {
                if self.active(s)?.workspace_paused {
                    return Err(BrowseError::AccessDenied.into());
                }
                Some(self.with_tab(s, cursor, true, |_, browser, page| {
                    page.require_bound()?;
                    Ok(browser.text_grant(matches!(scope, Target::Current), types.clone())?)
                })?)
            }
        } else {
            None
        };
        let mut inner = self.active(s)?;
        let workspace_paused = inner.workspace_paused;
        let window = inner.window(&self.label)?;
        if window.search.revision.to_string() != edit.revision() {
            return Err(WorkspaceError::StaleRevision.into());
        }
        if workspace_paused && (prepared.is_some() || matches!(edit, Edit::Rebuild { .. })) {
            return Err(BrowseError::AccessDenied.into());
        }
        match edit {
            Edit::Workspace { paused, .. } => {
                inner.workspace_paused = paused;
                // 空间重启后只恢复默认索引，不恢复先前授予任何窗口的正文读取权。
                inner.invalidate_search();
                if paused {
                    for tab in inner
                        .windows
                        .values_mut()
                        .flat_map(|window| &mut window.tabs)
                    {
                        tab.search.grant = None;
                    }
                }
                return Ok(());
            }
            Edit::Text { cursor, .. } => {
                let tab = window
                    .tabs
                    .iter_mut()
                    .find(|tab| tab.page.cursor == cursor)
                    .ok_or(BrowseError::StalePage)?;
                tab.page.require_bound()?;
                if tab.stale && prepared.is_some() {
                    return Err(WorkspaceError::StaleRevision.into());
                }
                tab.search.grant = prepared;
            }
            Edit::Pause { .. } => window.search.paused = true,
            Edit::Resume { .. } => window.search.paused = false,
            Edit::Clear { .. } => window.search.cleared = true,
            Edit::Rebuild { .. } => {
                window.search.paused = false;
                window.search.cleared = false;
            }
        }
        window.search.reset();
        window.unified.clear();
        for tab in &mut window.tabs {
            tab.search.catalog.cancel();
            tab.search.index = None;
        }
        Ok(())
    }
}

fn snapshot(
    browser: &Browser,
    store: &mut WorkspaceStore,
    s: &str,
) -> Result<(Browser, Vec<String>, Attributes)> {
    let (root, rules) = browser.search_context(store, s)?;
    let mut revisions = vec![rules];
    let project = match store.metadata_current(s, &root, root.cursor(), Scope::Project) {
        Ok(project) => project,
        Err(ProjectError::InvalidProject) => return Ok((root, revisions, Attributes::default())),
        Err(e) => return Err(e.into()),
    };
    // 仅排除有重连歧义的空间属性。修订标记使上次成功的属性索引立即失效。
    let space = match store.metadata_current(s, &root, root.cursor(), Scope::Space) {
        Ok(space) => Some(space),
        Err(ProjectError::ReconnectConflict) => None,
        Err(error) => return Err(error.into()),
    };
    let scope = store.project_scope(s)?;
    let owner = scope.organization_current(root.cursor(), &[(&root, root.cursor(), "")])?;
    let current = scope
        .current(&root.project_root(root.cursor())?)?
        .project
        .ok_or(ProjectError::IdentityChanged)?;
    if space
        .as_ref()
        .is_some_and(|value| project.project_id != value.project_id)
        || owner.project_id.as_ref() != Some(&project.project_id)
        || current.id != project.project_id
    {
        return Err(ProjectError::IdentityChanged.into());
    }
    let status =
        serde_json::to_value(owner.details.status).map_err(|_| WorkspaceError::StorageError)?;
    let mut filters = vec![(
        "status",
        status
            .as_str()
            .ok_or(WorkspaceError::StorageError)?
            .to_owned(),
    )];
    if owner.details.name != current.topic {
        filters.push(("project", owner.details.name));
    }
    filters.push(("project", current.topic));
    revisions.extend([
        project.revision.clone(),
        space.as_ref().map_or_else(
            || "space:conflict".to_owned(),
            |value| value.revision.clone(),
        ),
        owner.owner_revision,
    ]);
    revisions.extend(filters.iter().map(|(_, value)| value.clone()));
    Ok((
        root,
        revisions,
        Attributes {
            metadata: std::iter::once(project).chain(space).collect(),
            project: filters,
        },
    ))
}

impl Inner {
    pub(super) fn invalidate_search(&mut self) {
        for window in self.windows.values_mut() {
            window.search.reset();
            window.unified.clear();
            for tab in &mut window.tabs {
                tab.search.catalog.cancel();
                tab.search.index = None;
            }
        }
    }
}

impl Drop for SearchTask {
    fn drop(&mut self) {
        if let Ok(mut inner) = self.host.lock() {
            if let Some(window) = inner.windows.get_mut(&self.host.label) {
                if window
                    .search
                    .active
                    .as_ref()
                    .is_some_and(|(_, token)| Arc::ptr_eq(token, &self.token))
                {
                    window.search.active = None;
                }
            }
        }
    }
}
