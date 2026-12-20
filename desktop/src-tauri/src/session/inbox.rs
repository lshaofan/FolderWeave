mod watch;
use super::*;
pub(super) use watch::Watch;
use weave_app::inbox::{Edit, Sources, State, View};

type Signal = Arc<dyn Fn() + Send + Sync>;
impl Desktop {
    fn inbox_cursor(&self, s: &str, id: &str) -> Result<String> {
        Ok(self
            .active(s)?
            .window(&self.label)?
            .tabs
            .iter()
            .find(|t| t.page.tab_id == id && t.page.identity.is_none())
            .ok_or(BrowseError::StalePage)?
            .page
            .cursor
            .clone())
    }
    pub fn inbox_sources(&self, s: &str, tab: &str, name: &str, kind: &str) -> Result<Sources> {
        let cursor = self.inbox_cursor(s, tab)?;
        let scan = self.graph_scan(s, &cursor, None)?;
        let sources = scan.files.inbox_sources(name, kind)?;
        self.with_tab(s, &cursor, true, |inner, b, page| {
            if page.tab_id != tab {
                return Err(BrowseError::StalePage.into());
            }
            self.check_graph_scan(inner, s, &[(b, &cursor, "")], &cursor, &scan)?;
            Ok(sources)
        })
    }
    pub fn inbox_current(&self, s: &str) -> Result<View> {
        let cursor = self
            .active(s)?
            .window(&self.label)?
            .tabs
            .iter()
            .find(|t| !t.stale && t.page.identity.is_none())
            .map(|t| t.page.cursor.clone());
        if let Some(cursor) = cursor {
            let view = self.with_roots(s, &cursor, |inner, roots, _| {
                let watching = inner.window(&self.label)?.watching();
                let store = inner.store()?;
                let mut inbox = store.inbox(s)?;
                for (b, _, _) in roots {
                    inbox.project_labels(store, s, b)
                }
                Ok(inbox.view(watching))
            });
            if let Ok(v) = view {
                return Ok(v);
            }
        }
        let mut inner = self.active(s)?;
        let watching = inner.window(&self.label)?.watching();
        Ok(inner.store()?.inbox(s)?.view(watching))
    }
    pub fn inbox_apply(&self, s: &str, revision: &str, edit: Edit, signal: Signal) -> Result<View> {
        match edit {
            Edit::Watch { tab_id, enabled } => {
                self.inbox_watch(s, revision, &tab_id, enabled, signal)?
            }
            Edit::Reference {
                ids,
                cursor,
                canvas_id,
                graph_revision,
                parent,
                generation,
            } => {
                let inbox = self.active(s)?.store()?.inbox(s)?;
                inbox.check(revision)?;
                let batch = inbox.batch(&ids)?;
                let needed = self.with_roots(s, &cursor, |_, roots, _| {
                    let mut needed = vec![];
                    for &(browser, key, _) in roots {
                        let wanted = batch.wanted(&browser.root_key()?);
                        if !wanted.is_empty() {
                            needed.push((key.to_owned(), wanted))
                        }
                    }
                    Ok(needed)
                })?;
                let mut scans = Vec::new();
                for (key, wanted) in needed {
                    scans.push((self.graph_scan(s, &key, Some(&wanted))?, key));
                }
                self.with_roots(s, &cursor, |inner, roots, index| {
                    let page = self.graph_page(inner, s, roots, index, &canvas_id)?;
                    if !page.owner.can_save
                        || (generation.is_some() && page.owner.storage == StorageHint::Private)
                    {
                        return Err(ProjectError::ReadOnly.into());
                    }
                    let mut grants = vec![];
                    for (scan, key) in &scans {
                        self.check_graph_scan(inner, s, roots, key, scan)?;
                        grants.push(weave_app::first_save::graph::Grant {
                            cursor: key,
                            tab_id: "",
                            files: Some(&scan.files),
                        });
                    }
                    let (tab, store) = inner.catalog_parts(&self.label, &cursor)?;
                    let mut next = store.inbox(s)?;
                    next.check(revision)?;
                    next.transition(&ids, State::Classified, None)?;
                    let scope = store.project_scope(s)?;
                    let pending = next.prepare(store, s)?;
                    tab.sharing.with_write(
                        roots[index].0,
                        &cursor,
                        generation.as_deref(),
                        || {
                            page.save_inbox(
                                &scope,
                                roots,
                                &cursor,
                                &graph_revision,
                                parent,
                                &batch,
                                &grants,
                            )
                        },
                    )?;
                    let change = tab.page.change("project", false);
                    let saved = pending.commit();
                    inner.invalidate(&change);
                    Ok(saved?)
                })?;
            }
            Edit::Source { tab_id, record_id } => {
                let cursor = self.inbox_cursor(s, &tab_id)?;
                let scan = self.graph_scan(s, &cursor, None)?;
                self.with_tab(s, &cursor, true, |inner, b, page| {
                    if page.tab_id != tab_id {
                        return Err(BrowseError::StalePage.into());
                    }
                    self.check_graph_scan(inner, s, &[(b, &cursor, "")], &cursor, &scan)?;
                    let store = inner.store()?;
                    let mut inbox = store.inbox(s)?;
                    inbox.check(revision)?;
                    inbox.add_source(&scan.files, &record_id)?;
                    inbox.save(store, s)?;
                    Ok(())
                })?;
            }
            edit => {
                let mut inner = self.active(s)?;
                let store = inner.store()?;
                let mut inbox = store.inbox(s)?;
                inbox.check(revision)?;
                match edit {
                    Edit::Classify { ids, category } => {
                        inbox.transition(&ids, State::Classified, Some(category))?
                    }
                    Edit::Ignore { ids } => inbox.transition(&ids, State::Ignored, None)?,
                    Edit::Restore { ids } => inbox.transition(&ids, State::Pending, None)?,
                    Edit::Capture { format, content } => inbox.capture(format, content)?,
                    _ => unreachable!(),
                }
                inbox.save(store, s)?;
            }
        }
        self.inbox_current(s)
    }
}
