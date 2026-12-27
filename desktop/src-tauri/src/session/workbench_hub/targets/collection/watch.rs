//! 与 B12 相同，只有用户明确启用后才建立本次窗口的观察。唤醒信号不携带文件名。
use super::*;
use std::{collections::HashSet, sync::mpsc, time::Duration};
use weave_app::browser::catalog::CatalogError;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub project_id: String,
    pub folder_id: String,
    pub enabled: bool,
}
pub(in crate::session) struct Watch {
    id: Uuid,
    // 只由本次监听持有。关闭监听必须中止到件复核，但不撤销同根的目录预览。
    lifetime: Arc<()>,
    req: Request,
    starting: bool,
    root: (PathBuf, String),
    catalog: Catalog,
    baseline: Arc<HashSet<String>>,
    wake: mpsc::SyncSender<()>,
}
pub(in crate::session::workbench_hub) enum Change {
    Start(Box<Watch>, mpsc::Sender<()>),
    Stop(String),
    Arrived(Uuid),
}

impl Change {
    pub(in crate::session::workbench_hub) fn verify(
        &self,
        inner: &Inner,
        label: &str,
    ) -> Result<()> {
        match self {
            Self::Start(w, _) => {
                let mut active = inner
                    .windows
                    .values()
                    .flat_map(|w| w.collection_watches.values());
                if active.clone().count() >= 8 || active.any(|a| a.root.1 == w.root.1) {
                    return Err(Error::Query {
                        code: "WATCH_LIMIT",
                    });
                }
                if Browser::probe_root(&w.root.0)? != w.root.1 || w.catalog.dirty() {
                    return Err(WorkspaceError::StaleRevision.into());
                }
            }
            Self::Arrived(id) => {
                if !inner
                    .windows
                    .get(label)
                    .is_some_and(|w| w.collection_watches.contains_key(id))
                {
                    return Err(CatalogError::Cancelled.into());
                }
            }
            Self::Stop(_) => {}
        }
        Ok(())
    }
    pub(in crate::session::workbench_hub) fn commit(self, inner: &mut Inner, label: &str) {
        match self {
            Self::Start(w, go) => {
                if let Some(window) = inner.windows.get_mut(label) {
                    window.collection_watches.insert(w.id, *w);
                    let _ = go.send(());
                }
            }
            Self::Stop(folder) => inner.stop_collection_watches(Some(&folder)),
            Self::Arrived(_) => {}
        }
    }
}

impl Inner {
    pub(in crate::session::workbench_hub) fn watch_permission(
        &self,
        label: &str,
        id: Uuid,
    ) -> Result<std::sync::Weak<()>> {
        let watch = self
            .windows
            .get(label)
            .and_then(|window| window.collection_watches.get(&id))
            .ok_or(CatalogError::Cancelled)?;
        Ok(Arc::downgrade(&watch.lifetime))
    }

    pub(in crate::session) fn stop_collection(&mut self, folder: Option<&str>) {
        for w in self.windows.values_mut() {
            w.folder_reads
                .retain(|key, _| folder.is_some_and(|id| id != key));
        }
        self.stop_collection_watches(folder);
    }

    fn stop_collection_watches(&mut self, folder: Option<&str>) {
        for w in self.windows.values_mut() {
            w.collection_watches
                .retain(|_, a| folder.is_some_and(|id| a.req.folder_id != id));
        }
    }

    pub(super) fn collection_watching(&self) -> Vec<read::Watching> {
        self.windows
            .values()
            .flat_map(|w| w.collection_watches.values())
            .filter(|w| !w.starting)
            .map(|w| read::Watching {
                project_id: w.req.project_id.clone(),
                folder_id: w.req.folder_id.clone(),
            })
            .collect()
    }
}

impl Desktop {
    pub fn hub_inbox_watch(
        &self,
        s: &str,
        req: Request,
        guard: HubWriteGuard,
        signal: tasks::Signal,
    ) -> Result<HubState> {
        let operation = {
            let (inner, space) = self.active_space_for_write(s)?;
            if space != guard.space_id {
                return Err(WorkspaceError::StaleSession.into());
            }
            let state = self.load_hub_state_raw(&space)?;
            if state.operations.contains_key(&guard.operation_id) {
                false
            } else {
                if state.revision != guard.expected_revision {
                    return Err(WorkspaceError::StaleRevision.into());
                }
                let project =
                    unique_target(state.projects.iter().filter(|p| p.id == req.project_id))?;
                unique_target(project.folders.iter().filter(|f| f.id == req.folder_id))?;
                if req.enabled && state.projected_count() >= LIMIT {
                    return Err(too_many());
                }
                if req.enabled
                    && inner
                        .windows
                        .values()
                        .map(|w| w.collection_watches.len())
                        .sum::<usize>()
                        >= 8
                {
                    return Err(Error::Query {
                        code: "WATCH_LIMIT",
                    });
                }
                true
            }
        };
        let mut start = if operation && req.enabled {
            Some(self.begin_collection_watch(s, req.clone(), &guard, signal)?)
        } else {
            None
        };
        self.guarded_hub_write(
            s,
            guard,
            "inbox.watch",
            req,
            |_, _| Ok(vec![]),
            |_, req, pending| {
                pending.watch = Some(if req.enabled {
                    start.take().ok_or_else(invalid)?
                } else {
                    Change::Stop(req.folder_id.clone())
                });
                Ok(Some(activity::Change {
                    object_kind: "inboxWatch",
                    object_id: req.folder_id,
                    project_id: Some(req.project_id),
                    reason: if req.enabled {
                        "inbox.watch.started"
                    } else {
                        "inbox.watch.stopped"
                    },
                }))
            },
        )
    }

    fn begin_collection_watch(
        &self,
        s: &str,
        req: Request,
        guard: &HubWriteGuard,
        signal: tasks::Signal,
    ) -> Result<Change> {
        let (tx, rx) = mpsc::sync_channel(1);
        let (go, start) = mpsc::channel();
        let id = Uuid::new_v4();
        let q = HubTargetQuery {
            space_id: guard.space_id.clone(),
            project_id: req.project_id.clone(),
            folder_id: req.folder_id.clone(),
            kind: TargetKind::File,
            expected_revision: guard.expected_revision,
            selector: Selector::Entry { rel_path: vec![] },
        };
        let root = self.target_root(&mut *self.active(s)?, &q)?;
        let mut w = Watch {
            id,
            lifetime: Arc::new(()),
            root,
            req,
            starting: true,
            catalog: Catalog::default(),
            baseline: Arc::default(),
            wake: tx,
        };
        let tx = w.wake.clone();
        // 先登记正在启动的目录。窗口关闭或其它窗口撤权会 drop Catalog，立即取消锁外扫描。
        let (browser, mut scan) = {
            let mut inner = self.active(s)?;
            if self.target_root(&mut inner, &q)? != w.root {
                return Err(unavailable());
            }
            let active = inner
                .windows
                .values()
                .flat_map(|window| window.collection_watches.values());
            if active.clone().count() >= 8 || active.into_iter().any(|a| a.root.1 == w.root.1) {
                return Err(Error::Query {
                    code: "WATCH_LIMIT",
                });
            }
            let browser = Browser::scan_verified(&w.root.0, &w.root.1)?;
            let scan = w.catalog.begin(&browser, inner.store()?, s)?;
            inner.window(&self.label)?.collection_watches.insert(id, w);
            (browser, scan)
        };
        scan.on_change(move || {
            let _ = tx.try_send(());
        });
        #[cfg(test)]
        scan_checks::before_scan();
        let scanned = scan.run();
        let (mut w, graph) = {
            let mut inner = self.active(s)?;
            let mut w = inner
                .window(&self.label)?
                .collection_watches
                .remove(&id)
                .ok_or(CatalogError::Cancelled)?;
            w.starting = false;
            let scanned = scanned?;
            if self.target_root(&mut inner, &q)? != w.root {
                return Err(WorkspaceError::StaleRevision.into());
            }
            let view = w.catalog.commit(scanned, &browser, inner.store()?, s)?;
            (w, browser.graph_catalog(inner.store()?, s, &view.revision)?)
        };
        w.baseline = Arc::new(graph.resolve(None)?.inbox_baseline());
        let weak = Arc::downgrade(&self.inner);
        let root = self.root.clone();
        let label = self.label.clone();
        let session = s.to_owned();
        std::thread::Builder::new()
            .name("hub-inbox".into())
            .spawn(move || {
                if start.recv().is_err() {
                    return;
                }
                loop {
                    let changed = match rx.recv_timeout(Duration::from_secs(3)) {
                        Ok(()) => true,
                        Err(mpsc::RecvTimeoutError::Timeout) => false,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    };
                    let Some(inner) = weak.upgrade() else { break };
                    let host = Desktop {
                        root: root.clone(),
                        label: label.clone(),
                        inner,
                    };
                    match host.collect_changes(&session, id, changed) {
                        Ok(true) => signal(),
                        Ok(false) => {}
                        Err(_) => {
                            let removed = host.active(&session).is_ok_and(|mut inner| {
                                inner
                                    .windows
                                    .get_mut(&label)
                                    .is_some_and(|w| w.collection_watches.remove(&id).is_some())
                            });
                            if removed {
                                signal();
                            }
                            break;
                        }
                    }
                }
            })
            .map_err(|_| CatalogError::WatchFailed)?;
        Ok(Change::Start(Box::new(w), go))
    }

    fn collect_changes(&self, s: &str, id: Uuid, changed: bool) -> Result<bool> {
        for _ in 0..3 {
            match self.try_collect(s, id, changed) {
                Err(
                    Error::Workspace(WorkspaceError::StaleRevision)
                    | Error::Catalog(
                        CatalogError::RescanRequired
                        | CatalogError::Rules(weave_app::browser::IgnoreError::RulesChanged)
                        | CatalogError::Workspace(WorkspaceError::StaleRevision),
                    )
                    | Error::Folder(BrowseError::StalePage),
                ) => continue,
                result => return result,
            }
        }
        Err(CatalogError::RescanRequired.into())
    }

    fn try_collect(&self, s: &str, id: Uuid, changed: bool) -> Result<bool> {
        let (state, q, root) = {
            let (mut inner, space) = self.active_space_for_write(s)?;
            let w = inner
                .window(&self.label)?
                .collection_watches
                .get(&id)
                .ok_or(CatalogError::Cancelled)?;
            if Browser::probe_root(&w.root.0)? != w.root.1 {
                return Err(unavailable());
            }
            if !changed && !w.catalog.dirty() {
                return Ok(false);
            }
            let state = self.load_hub_state_raw(&space)?;
            let q = HubTargetQuery {
                project_id: w.req.project_id.clone(),
                folder_id: w.req.folder_id.clone(),
                space_id: space,
                expected_revision: state.revision,
                kind: TargetKind::File,
                selector: Selector::Entry { rel_path: vec![] },
            };
            let root = w.root.clone();
            if self.target_root(&mut inner, &q)? != root {
                return Err(unavailable());
            }
            (state, q, root)
        };
        let (browser, baseline, mut scan, wake) = {
            let mut inner = self.active(s)?;
            if self.target_root(&mut inner, &q)? != root {
                return Err(unavailable());
            }
            let w = inner
                .window(&self.label)?
                .collection_watches
                .get(&id)
                .ok_or(CatalogError::Cancelled)?;
            let browser = Browser::scan_verified(&root.0, &root.1)?;
            let baseline = w.baseline.clone();
            let wake = w.wake.clone();
            let mut catalog = std::mem::take(
                &mut inner
                    .window(&self.label)?
                    .collection_watches
                    .get_mut(&id)
                    .ok_or(CatalogError::Cancelled)?
                    .catalog,
            );
            let scan = catalog.begin(&browser, inner.store()?, s)?;
            inner
                .window(&self.label)?
                .collection_watches
                .get_mut(&id)
                .ok_or(CatalogError::Cancelled)?
                .catalog = catalog;
            (browser, baseline, scan, wake)
        };
        scan.on_change(move || {
            let _ = wake.try_send(());
        });
        let mut scanned = scan.run()?;
        let aliases = scanned.take_source_aliases();
        let (view, graph) = {
            let mut inner = self.active(s)?;
            if self.target_root(&mut inner, &q)? != root {
                return Err(unavailable());
            }
            let mut catalog = std::mem::take(
                &mut inner
                    .window(&self.label)?
                    .collection_watches
                    .get_mut(&id)
                    .ok_or(CatalogError::Cancelled)?
                    .catalog,
            );
            let view = catalog.commit(scanned, &browser, inner.store()?, s)?;
            inner
                .window(&self.label)?
                .collection_watches
                .get_mut(&id)
                .ok_or(CatalogError::Cancelled)?
                .catalog = catalog;
            let graph = browser.graph_catalog(inner.store()?, s, &view.revision)?;
            (view, graph)
        };
        let files = graph.resolve(None)?;
        let next = files.inbox_baseline();
        let mut selections = Vec::new();
        let collected: HashSet<_> = state
            .collection
            .iter()
            .filter_map(|i| match &i.body {
                Body::Source {
                    root: r, record, ..
                } if r == &root.1 => Some(record),
                _ => None,
            })
            .collect();
        for row in &view.records {
            if row.kind != "file"
                || row.state != "present"
                || std::iter::once(&row.id)
                    .chain(aliases.get(&row.id).into_iter().flatten())
                    .any(|id| baseline.contains(id) || collected.contains(id))
                || !next.contains(&row.id)
                || !references::visible(row, &state.prefs.file_display)
            {
                continue;
            }

            selections.push(Selection {
                target: target_for(
                    &q.space_id,
                    &q.project_id,
                    &q.folder_id,
                    TargetKind::File,
                    &root.1,
                    &row.id,
                )?,
                catalog_revision: view.revision.clone(),
                confirmed_reference: false,
                version_preview: false,
            });
            if selections.len() == BATCH {
                break;
            }
        }
        let any = !selections.is_empty();
        let full = selections.len() == BATCH;
        if any {
            let guard = HubWriteGuard {
                space_id: q.space_id,
                expected_revision: state.revision,
                operation_id: format!("watch-{id}-{}", state.revision),
            };
            self.collection_edit(s, Input::Source { selections }, guard, Some(id))?;
        }
        let mut inner = self.active(s)?;
        let w = inner
            .window(&self.label)?
            .collection_watches
            .get_mut(&id)
            .ok_or(CatalogError::Cancelled)?;
        if full {
            let _ = w.wake.try_send(());
        } else {
            w.baseline = Arc::new(next);
        }
        Ok(any)
    }
}
