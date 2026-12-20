//! 只在当前窗口的有效根内解析引用。独立扫描在锁外进行，发布前重新检查授权。
use super::*;
use weave_app::{
    browser::{catalog::Catalog, graph::GraphFiles},
    first_save::graph::{Grant, GraphPage},
    graph::{Edit, Graph, Location, Targets},
    sharing::SharingState,
};

type Signal = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone)]
pub(super) struct Subscription {
    pub(super) owner: String,
    cursor: String,
    canvas: String,
    id: Uuid,
    generation: Uuid,
    pub(super) signal: Signal,
}
pub(super) struct Scanned {
    catalog: Catalog,
    pub(super) files: GraphFiles,
    epoch: Uuid,
}

type Tabs<'a> = &'a [(&'a Browser, &'a str, &'a str)];

impl Desktop {
    pub(super) fn graph_page(
        &self,
        inner: &mut Inner,
        s: &str,
        roots: Tabs<'_>,
        index: usize,
        id: &str,
    ) -> Result<GraphPage> {
        let (browser, cursor, _) = roots[index];
        let mut page = inner
            .store()?
            .project_scope(s)?
            .graph_page(cursor, roots, id)?;
        let conflicts =
            organization::duplicate_projects(inner, s, &self.label, cursor, &page.owner)?;
        page.restrict(conflicts);
        if inner.tab(&self.label, cursor)?.page.identity.is_none() {
            page.resolve_smart(inner.store()?, s);
        } else {
            page.owner.can_save = false;
        }
        let state = inner
            .tab(&self.label, cursor)?
            .sharing
            .status(browser, cursor)?
            .state;
        page.owner.can_save &= matches!(state, SharingState::Local | SharingState::Editing);
        Ok(page)
    }

    pub(super) fn graph_scan(
        &self,
        s: &str,
        cursor: &str,
        wanted: Option<&std::collections::HashSet<String>>,
    ) -> Result<Scanned> {
        let mut catalog = Catalog::default();
        let (scan, epoch) = self.with_tab(s, cursor, true, |inner, b, _| {
            Ok((
                catalog.begin(b, inner.store()?, s)?,
                inner.tab(&self.label, cursor)?.rule_epoch,
            ))
        })?;
        let scanned = scan.run()?;
        let data = self.with_tab(s, cursor, true, |inner, b, _| {
            if inner.tab(&self.label, cursor)?.rule_epoch != epoch {
                return Err(WorkspaceError::StaleRevision.into());
            }
            let store = inner.store()?;
            let view = catalog.commit(scanned, b, store, s)?;
            Ok(b.graph_catalog(store, s, &view.revision)?)
        })?;
        Ok(Scanned {
            catalog,
            files: data.resolve(wanted)?,
            epoch,
        })
    }

    fn graph_selected(
        &self,
        s: &str,
        cursor: &str,
        id: &str,
        tab: &str,
    ) -> Result<(String, Scanned)> {
        let key = self.with_roots(s, cursor, |inner, roots, index| {
            let page = self.graph_page(inner, s, roots, index, id)?;
            for &(_, token, _) in roots {
                if inner.tab(&self.label, token)?.page.tab_id == tab && page.permits(token) {
                    return Ok(token.to_owned());
                }
            }
            Err(BrowseError::StalePage.into())
        })?;
        let files = self.graph_scan(s, &key, None)?;
        Ok((key, files))
    }

    pub(super) fn check_graph_scan(
        &self,
        inner: &mut Inner,
        s: &str,
        roots: Tabs<'_>,
        key: &str,
        scan: &Scanned,
    ) -> Result<String> {
        let &(browser, _, _) = roots
            .iter()
            .find(|(_, token, _)| *token == key)
            .ok_or(BrowseError::StalePage)?;
        if scan.catalog.dirty()
            || inner.tab(&self.label, key)?.rule_epoch != scan.epoch
            || !scan.files.current(browser, inner.store()?, s)
        {
            return Err(WorkspaceError::StaleRevision.into());
        }
        Ok(inner.tab(&self.label, key)?.page.tab_id.clone())
    }

    #[cfg(test)]
    pub fn graph_targets(&self, s: &str, cursor: &str, id: &str, tab: &str) -> Result<Targets> {
        self.graph_options(s, cursor, id, tab, None)
    }

    pub fn graph_observe_targets(
        &self,
        s: &str,
        cursor: &str,
        id: &str,
        tab: &str,
        subscription: &str,
    ) -> Result<Targets> {
        let active = Uuid::try_parse(subscription).map_err(|_| BrowseError::StalePage)?;
        self.graph_options(s, cursor, id, tab, Some(active))
    }

    fn graph_options(
        &self,
        s: &str,
        cursor: &str,
        id: &str,
        tab: &str,
        subscription: Option<Uuid>,
    ) -> Result<Targets> {
        let picker = subscription
            .map(|active| {
                self.with_roots(s, cursor, |inner, roots, index| {
                    let sub = inner
                        .window(&self.label)?
                        .graph_active
                        .as_ref()
                        .filter(|sub| sub.id == active && sub.cursor == cursor && sub.canvas == id)
                        .ok_or(BrowseError::StalePage)?
                        .clone();
                    let page = self.graph_page(inner, s, roots, index, id)?;
                    for &(browser, key, _) in roots {
                        if inner.tab(&self.label, key)?.page.tab_id == tab && page.permits(key) {
                            let watch = inner.store()?.project_scope(s)?.graph_watch(
                                browser,
                                &self.root,
                                sub.signal.clone(),
                            )?;
                            return Ok((sub, watch));
                        }
                    }
                    Err(BrowseError::StalePage.into())
                })
            })
            .transpose()?;
        let (key, scan) = self.graph_selected(s, cursor, id, tab)?;
        self.with_roots(s, cursor, |inner, roots, index| {
            let page = self.graph_page(inner, s, roots, index, id)?;
            let token = self.check_graph_scan(inner, s, roots, &key, &scan)?;
            if token != tab {
                return Err(BrowseError::StalePage.into());
            }
            let result = page.targets(&Grant {
                cursor: &key,
                tab_id: &token,
                files: Some(&scan.files),
            })?;
            self.check_graph_scan(inner, s, roots, &key, &scan)?;
            if let Some((sub, watch)) = picker {
                let active = inner.window(&self.label)?.graph_active.as_ref();
                if watch.dirty()
                    || active.is_none_or(|now| {
                        now.id != sub.id || now.cursor != cursor || now.canvas != id
                    })
                {
                    return Err(WorkspaceError::StaleRevision.into());
                }
                inner.tab(&self.label, &key)?.graph_picker = Some(watch);
            }
            Ok(result)
        })
    }

    fn graph_render(
        &self,
        s: &str,
        cursor: &str,
        id: &str,
        subscription: Option<Subscription>,
    ) -> Result<Projection> {
        self.graph_read(s, cursor, id, subscription, |_, grants, page| {
            Ok(page.render(grants))
        })
    }
    pub(super) fn graph_read<T>(
        &self,
        s: &str,
        cursor: &str,
        id: &str,
        subscription: Option<Subscription>,
        finish: impl FnOnce(&mut Inner, &[Grant<'_>], &GraphPage) -> Result<T>,
    ) -> Result<T> {
        let mut watches = HashMap::new();
        let keys = self.with_roots(s, cursor, |inner, roots, index| {
            let page = self.graph_page(inner, s, roots, index, id)?;
            if let Some(sub) = &subscription {
                let scope = inner.store()?.project_scope(s)?;
                for &(browser, key, _) in roots {
                    if key == cursor || page.tracks(key) {
                        let watch = scope.graph_watch(browser, &self.root, sub.signal.clone())?;
                        watches.insert(key.to_owned(), watch);
                    }
                }
            }
            Ok(roots
                .iter()
                .map(|(_, key, _)| (key.to_string(), page.references(key)))
                .filter(|(_, ids)| !ids.is_empty())
                .collect::<Vec<_>>())
        })?;
        let scans = keys
            .into_iter()
            .filter_map(|(key, ids)| {
                self.graph_scan(s, &key, Some(&ids))
                    .ok()
                    .map(|scan| (key, scan))
            })
            .collect::<HashMap<_, _>>();
        self.with_roots(s, cursor, |inner, roots, index| {
            let page = self.graph_page(inner, s, roots, index, id)?;
            let mut tabs = Vec::new();
            for &(_, key, _) in roots {
                if subscription.is_some()
                    && (key == cursor || page.tracks(key))
                    && watches.get(key).is_none_or(|w| w.dirty())
                {
                    return Err(WorkspaceError::StaleRevision.into());
                }
                let tab_id = inner.tab(&self.label, key)?.page.tab_id.clone();
                let files = scans
                    .get(key)
                    .filter(|scan| self.check_graph_scan(inner, s, roots, key, scan).is_ok())
                    .map(|scan| &scan.files);
                tabs.push((key, tab_id, files));
            }
            let grants = tabs
                .iter()
                .map(|(key, tab, files)| Grant {
                    cursor: key,
                    tab_id: tab,
                    files: *files,
                })
                .collect::<Vec<_>>();
            let result = finish(inner, &grants, &page)?;
            if let Some(sub) = subscription {
                let window = inner.window(&self.label)?;
                if window
                    .graph_active
                    .as_ref()
                    .is_none_or(|active| active.generation != sub.generation)
                {
                    return Err(WorkspaceError::StaleRevision.into());
                }
                for tab in &mut window.tabs {
                    tab.graph_watch = watches.remove(&tab.page.cursor).filter(|_| !tab.stale);
                }
            }
            Ok(result)
        })
    }

    pub fn graph_observe(
        &self,
        s: &str,
        cursor: &str,
        id: &str,
        subscription: &str,
        signal: impl Fn() + Send + Sync + 'static,
    ) -> Result<Graph> {
        let subscription = {
            let mut inner = self.active(s)?;
            let sub = Subscription {
                id: Uuid::try_parse(subscription).map_err(|_| BrowseError::StalePage)?,
                generation: Uuid::new_v4(),
                owner: inner.tab(&self.label, cursor)?.page.tab_id.clone(),
                cursor: cursor.into(),
                canvas: id.into(),
                signal: Arc::new(signal),
            };
            let window = inner.window(&self.label)?;
            let same = window.graph_active.as_ref().is_some_and(|old| {
                old.id == sub.id
                    && old.owner == sub.owner
                    && old.cursor == cursor
                    && old.canvas == id
            });
            for source in &mut window.tabs {
                source.graph_watch = None;
                if !same {
                    source.graph_picker = None;
                }
            }
            window.graph_active = Some(sub.clone());
            sub
        };
        Ok(self.graph_render(s, cursor, id, Some(subscription))?.0)
    }

    pub fn graph_cancel(&self, s: &str, cursor: &str, subscription: &str) -> Result<()> {
        let mut inner = self.active(s)?;
        let w = inner.window(&self.label)?;
        // 导航或刷新会换发页游标。只释放原订阅绑定的标签，不让旧取消覆盖新请求。
        let subscription = Uuid::try_parse(subscription).map_err(|_| BrowseError::StalePage)?;
        if w.graph_active.as_ref().is_some_and(|sub| {
            sub.id == subscription
                && sub.cursor == cursor
                && w.tabs.iter().any(|tab| tab.page.tab_id == sub.owner)
        }) {
            w.graph_active = None;
            for tab in &mut w.tabs {
                tab.graph_watch = None;
                tab.graph_picker = None;
            }
        }
        Ok(())
    }

    pub fn graph_current(&self, s: &str, cursor: &str, id: &str) -> Result<Graph> {
        Ok(self.graph_render(s, cursor, id, None)?.0)
    }

    pub fn graph_thumbnail(
        &self,
        s: &str,
        cursor: &str,
        id: &str,
        node: &str,
        revision: &str,
    ) -> Result<Option<String>> {
        let (key, subject) = self.with_roots(s, cursor, |inner, roots, index| {
            Ok(self
                .graph_page(inner, s, roots, index, id)?
                .image_origin(revision, node)?)
        })?;
        let scan = self.graph_scan(s, &key, Some(&std::collections::HashSet::from([subject])))?;
        let verify = |inner: &mut Inner, roots: Tabs<'_>, index: usize| -> Result<String> {
            let page = self.graph_page(inner, s, roots, index, id)?;
            self.check_graph_scan(inner, s, roots, &key, &scan)?;
            Ok(page.image_record(revision, node, &key, &scan.files)?)
        };
        let (record, reader) = self.with_roots(s, cursor, |inner, roots, index| {
            let record = verify(inner, roots, index)?;
            Ok((record, scan.files.image_reader(inner.store()?, s)?))
        })?;
        // 在锁外读取原件，交付前重新核对请求绑定的画布、来源、规则与文件证据。
        let preview = super::catalog::raster_preview(&reader, &record)?;
        self.with_roots(s, cursor, |inner, roots, index| {
            if verify(inner, roots, index)? != record {
                return Err(ProjectError::IdentityChanged.into());
            }
            Ok(preview)
        })
    }

    #[cfg(test)]
    pub fn graph_locate(&self, s: &str, cursor: &str, id: &str, node: &str) -> Result<Location> {
        self.graph_render(s, cursor, id, None)?
            .1
            .remove(node)
            .ok_or(ProjectError::IdentityChanged.into())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn graph_apply(
        &self,
        s: &str,
        cursor: &str,
        id: &str,
        revision: &str,
        generation: Option<&str>,
        edit: Edit,
        committed: impl FnOnce(),
    ) -> Result<Option<Graph>> {
        let selected = edit
            .target_tab()
            .map(|tab| self.graph_selected(s, cursor, id, tab))
            .transpose()?;
        self.with_roots(s, cursor, |inner, roots, index| {
            let page = self.graph_page(inner, s, roots, index, id)?;
            if !page.owner.can_save
                || (generation.is_some() && page.owner.storage == StorageHint::Private)
            {
                return Err(ProjectError::ReadOnly.into());
            }
            let token;
            let grant = if let Some((key, scan)) = &selected {
                token = self.check_graph_scan(inner, s, roots, key, scan)?;
                Some(Grant {
                    cursor: key,
                    tab_id: &token,
                    files: Some(&scan.files),
                })
            } else {
                None
            };
            let scope = inner.store()?.project_scope(s)?;
            let tab = inner.tab(&self.label, cursor)?;
            tab.sharing
                .with_write(roots[index].0, cursor, generation, || {
                    page.save(&scope, roots, cursor, revision, edit, grant)
                })?;
            let change = tab.page.change("project", false);
            inner.invalidate(&change);
            Ok(())
        })?;
        committed();
        Ok(self.graph_current(s, cursor, id).ok())
    }
}

type Projection = (Graph, HashMap<String, Location>);

#[derive(Serialize)]
pub struct Located {
    #[serde(flatten)]
    pub location: Location,
    pub page: Page,
}

pub(super) struct Staged {
    revision: String,
    node: String,
    location: Location,
    origin: Page,
    browser: Browser,
    data: FolderPage,
}

impl Desktop {
    // 枚举始终使用临时浏览器。复核失败时，窗口原游标与实际目录必须继续一致。
    pub(super) fn graph_stage(
        &self,
        s: &str,
        cursor: &str,
        id: &str,
        node: &str,
    ) -> Result<Staged> {
        let (view, mut locations) = self.graph_render(s, cursor, id, None)?;
        let location = locations
            .remove(node)
            .ok_or(ProjectError::IdentityChanged)?;
        let key = self
            .active(s)?
            .window(&self.label)?
            .tabs
            .iter()
            .find(|t| t.page.tab_id == location.tab_id)
            .ok_or(BrowseError::StalePage)?
            .page
            .cursor
            .clone();
        let file = view
            .nodes
            .iter()
            .any(|n| n.id == node && n.kind.target() == Some(weave_app::graph::TargetKind::File));
        let (directory, name) = if file {
            let (last, path) = location.path.split_last().ok_or(BrowseError::StalePage)?;
            (path, Some(last))
        } else {
            (location.path.as_slice(), None)
        };
        let (origin, browser, data) = self.with_tab(s, &key, true, |inner, b, origin| {
            let (mut fresh, _) = b.fork_root()?;
            fresh.load_rules(inner.store()?, s)?;
            let (mut copy, mut data) = windows::locate(&fresh, directory)?;
            if let Some(name) = name {
                if !windows::seek_file(&mut copy, &mut data, name)? {
                    return Err(BrowseError::StalePage.into());
                }
            }
            Ok((origin.clone(), copy, data))
        })?;
        Ok(Staged {
            revision: view.revision,
            node: node.into(),
            location,
            origin,
            browser,
            data,
        })
    }

    pub(super) fn graph_finish(
        &self,
        s: &str,
        cursor: &str,
        id: &str,
        staged: Staged,
    ) -> Result<Located> {
        self.graph_read(s, cursor, id, None, |inner, grants, page| {
            let (view, locations) = page.render_search(grants);
            let Staged {
                revision,
                node,
                location,
                origin,
                browser,
                data,
            } = staged;
            if view.revision != revision || locations.get(&node) != Some(&location) {
                return Err(ProjectError::IdentityChanged.into());
            }
            let grant = grants
                .iter()
                .find(|g| g.tab_id == location.tab_id && g.cursor == origin.cursor)
                .ok_or(BrowseError::StalePage)?;
            origin.verify_root(&browser)?;
            if !location.path.is_empty()
                && !grant
                    .files
                    .is_some_and(|files| files.confirms_page(&browser, &data, &location.path))
            {
                return Err(ProjectError::IdentityChanged.into());
            }
            let tab = inner.tab(&self.label, &origin.cursor)?;
            tab.browser = Arc::new(Mutex::new(browser));
            tab.set_page(data);
            Ok(Located {
                location,
                page: tab.page.clone(),
            })
        })
    }

    pub fn graph_navigate(&self, s: &str, cursor: &str, id: &str, node: &str) -> Result<Located> {
        self.graph_finish(s, cursor, id, self.graph_stage(s, cursor, id, node)?)
    }
}
