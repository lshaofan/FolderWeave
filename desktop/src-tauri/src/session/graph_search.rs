use super::*;
use weave_app::first_save::graph::search::{
    Directory, DirectoryKind, Results, SavedTopic, Search, Target,
};

type Signal = Arc<dyn Fn() + Send + Sync>;
use weave_app::browser::catalog::GraphWatch;

pub(super) struct Observation {
    generation: Uuid,
    watches: Vec<GraphWatch>,
    signal: Signal,
}
impl Window {
    pub(super) fn invalidate_graph_searches(&mut self) {
        let signals = self
            .graph_searches
            .drain()
            .map(|(_, watch)| watch.signal)
            .collect::<Vec<_>>();
        if !signals.is_empty() {
            // 原生事件可以引发新 IPC，不能持有宿主锁等待脚本响应。
            let _ = std::thread::Builder::new()
                .name("graph-change".into())
                .spawn(move || {
                    for signal in signals {
                        signal()
                    }
                });
        }
    }
    fn observation(&mut self, id: Uuid, generation: Uuid) -> Result<&mut Observation> {
        self.graph_searches
            .get_mut(&id)
            .filter(|o| o.generation == generation && !o.watches.iter().any(GraphWatch::dirty))
            .ok_or(WorkspaceError::StaleRevision.into())
    }
}
impl Desktop {
    pub fn graph_search_cancel(&self, s: &str, id: Uuid) -> Result<()> {
        self.active(s)?
            .window(&self.label)?
            .graph_searches
            .remove(&id);
        Ok(())
    }
    pub fn graph_search(
        &self,
        s: &str,
        query: &str,
        backlinks: Option<Target>,
        exact: Option<Target>,
        saved: Option<Vec<SavedTopic>>,
        subscription: Option<(Uuid, Signal)>,
    ) -> Result<Results> {
        let search = Search::new(query, backlinks, exact, saved)?;
        self.observe_search(s, search, subscription)
    }

    pub fn directory_links(
        &self,
        s: &str,
        tab_id: &str,
        record_id: &str,
        revision: &str,
        kind: DirectoryKind,
        subscription: (Uuid, Signal),
    ) -> Result<Results> {
        let search = Search::for_directory(Directory {
            tab_id: tab_id.into(),
            record_id: record_id.into(),
            revision: revision.into(),
            kind,
        })?;
        self.observe_search(s, search, Some(subscription))
    }

    fn observe_search(
        &self,
        s: &str,
        search: Search,
        subscription: Option<(Uuid, Signal)>,
    ) -> Result<Results> {
        let persistent = subscription.is_some();
        let (id, signal) = subscription.unwrap_or_else(|| (Uuid::new_v4(), Arc::new(|| {})));
        let generation = Uuid::new_v4();
        {
            let mut inner = self.active(s)?;
            let w = inner.window(&self.label)?;
            if w.graph_searches.len() >= 8 || w.graph_searches.contains_key(&id) {
                return Err(WorkspaceError::StaleRevision.into());
            }
            w.graph_searches.insert(
                id,
                Observation {
                    generation,
                    watches: vec![],
                    signal,
                },
            );
        }
        let result = self.search_graphs(s, search, id, generation);
        if !persistent || result.is_err() {
            let mut inner = self.active(s)?;
            let w = inner.window(&self.label)?;
            if w.graph_searches
                .get(&id)
                .is_some_and(|o| o.generation == generation)
            {
                w.graph_searches.remove(&id);
            }
        }
        result
    }
    fn search_graphs(
        &self,
        s: &str,
        mut search: Search,
        id: Uuid,
        generation: Uuid,
    ) -> Result<Results> {
        // 先按当前目录身份筛选，再为所有有效根（包括截断范围外的项目）安装监听。
        // 监听安装失败不能当作离线忽略，否则结果可能含有不再受监控的来源。
        let tabs = self.with_valid_roots(s, None, |inner, roots| {
            let scope = inner.store()?.project_scope(s)?;
            let window = inner.window(&self.label)?;
            let request = window.observation(id, generation)?;
            for &(b, _, _) in roots {
                request
                    .watches
                    .push(scope.graph_watch(b, &self.root, request.signal.clone())?);
            }
            let valid = roots
                .iter()
                .map(|(_, cursor, _)| *cursor)
                .collect::<std::collections::HashSet<_>>();
            Ok(window
                .tabs
                .iter()
                .filter(|t| valid.contains(t.page.cursor.as_str()))
                .map(|t| (t.page.tab_id.clone(), t.page.cursor.clone(), t.rule_epoch))
                .collect::<Vec<_>>())
        })?;
        let selected = if let Some(source) = search.directory() {
            let (_, cursor, _) = tabs
                .iter()
                .find(|(tab, _, _)| *tab == source.tab_id)
                .ok_or(BrowseError::StalePage)?;
            let catalog = self.with_tab(s, cursor, true, |inner, browser, _| {
                Ok(browser.graph_catalog(inner.store()?, s, &source.revision)?)
            })?;
            let files = catalog.resolve_record(&source.record_id)?;
            if !files.verifies_record(&source.record_id) {
                return Err(ProjectError::IdentityChanged.into());
            }
            Some((cursor, files))
        } else {
            None
        };
        let check_grants = |grants: &[weave_app::first_save::graph::Grant<'_>]| -> Result<()> {
            if grants.len() != tabs.len()
                || grants.iter().any(|g| {
                    !tabs
                        .iter()
                        .any(|(tab, cursor, _)| g.tab_id == tab && g.cursor == cursor)
                })
            {
                return Err(WorkspaceError::StaleRevision.into());
            }
            Ok(())
        };
        if let Some(t) = &search.backlinks {
            let (_, cursor, _) = tabs
                .iter()
                .find(|(id, _, _)| id == &t.tab_id)
                .ok_or(BrowseError::StalePage)?;
            self.graph_read(s, cursor, &t.canvas_id.clone(), None, |_, grants, page| {
                check_grants(grants)?;
                if !page.permits(cursor) {
                    return Err(ProjectError::IdentityChanged.into());
                }
                let (graph, locations) = page.render_search(grants);
                Ok(search.identify(page, &graph, &locations)?)
            })?;
        }
        for (tab, cursor, _) in &tabs {
            if !search.includes(tab, None) {
                continue;
            }
            let overview = self.overview_current(s, cursor)?;
            for canvas in overview.canvases {
                if !search.includes(tab, Some(&canvas.id)) {
                    continue;
                }
                self.active(s)?
                    .window(&self.label)?
                    .observation(id, generation)?;
                self.graph_read(s, cursor, &canvas.id, None, |_, grants, page| {
                    check_grants(grants)?;
                    let (graph, locations) = page.render_search(grants);
                    search.collect(page, tab, cursor, &graph, &locations);
                    Ok(())
                })?;
                if search.results.truncated {
                    break;
                }
            }
            if search.results.truncated {
                break;
            }
        }
        self.with_valid_roots(s, None, |inner, roots| {
            if roots.len() != tabs.len() {
                return Err(WorkspaceError::StaleRevision.into());
            }
            for (tab, cursor, epoch) in &tabs {
                let current = inner.tab(&self.label, cursor)?;
                if current.page.tab_id != *tab
                    || current.stale
                    || current.rule_epoch != *epoch
                    || !roots.iter().any(|(_, c, _)| c == cursor)
                {
                    return Err(WorkspaceError::StaleRevision.into());
                }
            }
            if let Some((cursor, files)) = selected {
                let (browser, _, _) = roots
                    .iter()
                    .find(|(_, key, _)| *key == cursor)
                    .ok_or(BrowseError::StalePage)?;
                if !files.current(browser, inner.store()?, s) {
                    return Err(WorkspaceError::StaleRevision.into());
                }
                if !files
                    .verifies_record(&search.directory().ok_or(BrowseError::StalePage)?.record_id)
                {
                    return Err(ProjectError::IdentityChanged.into());
                }
            }
            inner.window(&self.label)?.observation(id, generation)?;
            Ok(search.results)
        })
    }
}
