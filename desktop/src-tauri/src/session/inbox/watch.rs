//! 独立订阅只属于本窗口本次打开的标签。唤醒信号不含路径，关闭时丢弃订阅并取消在途扫描。
use super::*;
use std::{collections::HashSet, sync::mpsc};
use weave_app::browser::catalog::{Catalog, CatalogError};

pub(in crate::session) struct Watch {
    id: Uuid,
    catalog: Catalog,
    wake: mpsc::SyncSender<()>,
    baseline: Option<HashSet<String>>,
}
impl Window {
    pub(super) fn watching(&self) -> Vec<String> {
        self.tabs
            .iter()
            .filter(|tab| {
                tab.inbox_watch
                    .as_ref()
                    .is_some_and(|w| w.baseline.is_some())
            })
            .map(|t| t.page.tab_id.clone())
            .collect()
    }
    fn stop_inbox(&mut self, id: Uuid) -> bool {
        for tab in &mut self.tabs {
            if tab.inbox_watch.as_ref().is_some_and(|w| w.id == id) {
                tab.inbox_watch = None;
                return true;
            }
        }
        false
    }
}
impl Tab {
    fn watch(&mut self, id: Uuid) -> Result<&mut Watch> {
        self.inbox_watch
            .as_mut()
            .filter(|w| w.id == id)
            .ok_or(CatalogError::Cancelled.into())
    }
}

impl Desktop {
    pub(super) fn inbox_watch(
        &self,
        s: &str,
        revision: &str,
        tab_id: &str,
        enabled: bool,
        signal: Signal,
    ) -> Result<()> {
        let (tx, rx) = mpsc::sync_channel(1);
        let id = Uuid::new_v4();
        {
            let mut inner = self.active(s)?;
            let cursor = inner
                .window(&self.label)?
                .tabs
                .iter()
                .find(|t| t.page.tab_id == tab_id && t.page.identity.is_none())
                .ok_or(BrowseError::StalePage)?
                .page
                .cursor
                .clone();
            let (tab, store) = inner.catalog_parts(&self.label, &cursor)?;
            // 撤权优先，不被其他窗口的新增或已过期的列表修订阻止。
            if !enabled {
                tab.inbox_watch = None;
                return Ok(());
            }
            let inbox = store.inbox(s)?;
            inbox.check(revision)?;
            if tab.stale || tab.inbox_watch.is_some() {
                return Err(WorkspaceError::StaleRevision.into());
            }
            // 消耗这次授权请求的修订，旧的启用请求不会在撤权后重放。
            inbox.save(store, s)?;
            tab.inbox_watch = Some(Watch {
                id,
                catalog: Catalog::default(),
                wake: tx,
                baseline: None,
            });
        }
        let start = || -> Result<()> {
            self.inbox_rescan(s, tab_id, id)?;
            let weak = Arc::downgrade(&self.inner);
            let root = self.root.clone();
            let label = self.label.clone();
            let session = s.to_owned();
            let tab_id = tab_id.to_owned();
            std::thread::Builder::new()
                .name("inbox".into())
                .spawn(move || {
                    while rx.recv().is_ok() {
                        let Some(inner) = weak.upgrade() else { break };
                        let host = Desktop {
                            root: root.clone(),
                            label: label.clone(),
                            inner,
                        };
                        let result = host.inbox_rescan(&session, &tab_id, id);
                        if matches!(result, Ok(false)) {
                            continue;
                        }
                        // 与撤权在同一临界区决定是否入队。signal 只入队，不能调用窗口或重入宿主。
                        let Ok(mut inner) = host.active(&session) else {
                            break;
                        };
                        let Ok(window) = inner.window(&label) else {
                            break;
                        };
                        if result.is_err() {
                            if window.stop_inbox(id) {
                                signal();
                            }
                            break;
                        }
                        if !window
                            .tabs
                            .iter()
                            .any(|t| t.inbox_watch.as_ref().is_some_and(|w| w.id == id))
                        {
                            break;
                        }
                        signal();
                    }
                })
                .map_err(|_| CatalogError::WatchFailed)?;
            Ok(())
        };
        let result = start();
        if result.is_err() {
            self.active(s)?.window(&self.label)?.stop_inbox(id);
        }
        result
    }

    fn inbox_rescan(&self, s: &str, tab_id: &str, id: Uuid) -> Result<bool> {
        for _ in 0..3 {
            let cursor = self.inbox_cursor(s, tab_id)?;
            let scan = self.with_tab(s, &cursor, true, |inner, b, _| {
                let (tab, store) = inner.catalog_parts(&self.label, &cursor)?;
                let watch = tab.watch(id)?;
                let wake = watch.wake.clone();
                let mut scan = watch.catalog.begin(b, store, s)?;
                scan.on_change(move || {
                    let _ = wake.try_send(());
                });
                Ok(scan)
            })?;
            let scanned = match scan.run() {
                Err(CatalogError::Browse(BrowseError::StalePage)) => continue,
                result => result?,
            };
            let result = self.with_tab(s, &cursor, true, |inner, b, _| {
                let (tab, store) = inner.catalog_parts(&self.label, &cursor)?;
                let watch = tab.watch(id)?;
                let view = watch.catalog.commit(scanned, b, store, s)?;
                let files = b.graph_catalog(store, s, &view.revision)?.resolve(None)?;
                let mut changed = false;
                if let Some(seen) = &watch.baseline {
                    let mut inbox = store.inbox(s)?;
                    changed = inbox.accumulate(&files, seen)?;
                    if changed {
                        if watch.catalog.dirty() {
                            return Err(CatalogError::RescanRequired.into());
                        }
                        inbox.save(store, s)?;
                    }
                }
                watch.baseline = Some(files.inbox_baseline());
                Ok(changed)
            });
            match result {
                Err(
                    Error::Workspace(WorkspaceError::StaleRevision)
                    | Error::Catalog(
                        CatalogError::RescanRequired
                        | CatalogError::Workspace(WorkspaceError::StaleRevision),
                    )
                    | Error::Folder(BrowseError::StalePage),
                ) => continue,
                _ => return result,
            }
        }
        Err(CatalogError::RescanRequired.into())
    }
}
