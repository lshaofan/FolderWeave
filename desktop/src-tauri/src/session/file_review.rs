//! 复核只接受当前标签签发的记录 ID。扫描在窗口锁外进行，写入前再核验项目与目录。
use super::*;
use weave_app::first_save::file_review::{Comparison, View};

impl Desktop {
    pub(super) fn review_snapshot<T>(
        &self,
        s: &str,
        cursor: &str,
        read: impl FnOnce(&mut Inner, &Browser, bool) -> Result<T>,
    ) -> Result<T> {
        self.review_snapshot_after_scan(s, cursor, || {}, read)
    }

    pub(super) fn review_snapshot_after_scan<T>(
        &self,
        s: &str,
        cursor: &str,
        after_scan: impl Fn(),
        read: impl FnOnce(&mut Inner, &Browser, bool) -> Result<T>,
    ) -> Result<T> {
        self.with_tab(s, cursor, true, |_, _, page| page.require_bound())?;
        // 目录发布后仍可能收到上一批系统通知。仅重做只读预检，不重放用户的操作。
        let mut action = Some(read);
        for _ in 0..3 {
            let checked = self
                .catalog(s, cursor, None)?
                .ok_or(WorkspaceError::StaleRevision)?;
            after_scan();
            let current = self.with_roots(s, cursor, |inner, roots, index| {
                let browser = roots[index].0;
                let tab = inner.tab(&self.label, cursor)?;
                tab.page.require_bound()?;
                if tab.catalog_revision.as_deref() != Some(&checked.revision) {
                    return Err(WorkspaceError::StaleRevision.into());
                }
                if tab.catalog.dirty() {
                    return Ok(None);
                }
                let local = tab.sharing.ensure_local(browser).is_ok();
                let store = inner.store()?;
                store.validate_catalog_revision(s, &browser.root_key()?, &checked.revision)?;
                let owner = store
                    .project_scope(s)?
                    .organization_current(cursor, roots)?;
                let conflicts =
                    organization::duplicate_projects(inner, s, &self.label, cursor, &owner)?;
                let writable = local
                    && owner.can_save
                    && owner
                        .project_id
                        .as_ref()
                        .is_some_and(|id| !conflicts.contains(id));
                let run = action.take().ok_or(WorkspaceError::StaleRevision)?;
                run(inner, browser, writable).map(Some)
            })?;
            if let Some(value) = current {
                return Ok(value);
            }
        }
        Err(WorkspaceError::StaleRevision.into())
    }

    pub fn file_review(&self, s: &str, cursor: &str) -> Result<View> {
        self.review_snapshot(s, cursor, |inner, browser, writable| {
            let mut view = inner.store()?.file_review(s, browser, cursor)?;
            view.can_reconnect &= writable;
            Ok(view)
        })
    }

    pub fn file_compare(
        &self,
        s: &str,
        cursor: &str,
        revision: &str,
        source: &str,
        target: &str,
    ) -> Result<Comparison> {
        self.compare_with(s, cursor, revision, source, target, || {})
    }

    pub(super) fn compare_with(
        &self,
        s: &str,
        cursor: &str,
        revision: &str,
        source: &str,
        target: &str,
        before_io: impl Fn(),
    ) -> Result<Comparison> {
        let (compare, epoch, prepared, root) =
            self.review_snapshot(s, cursor, |inner, browser, _| {
                let tab = inner.tab(&self.label, cursor)?;
                let epoch = tab.rule_epoch;
                let prepared = tab
                    .catalog_revision
                    .clone()
                    .ok_or(WorkspaceError::StaleRevision)?;
                let compare = inner
                    .store()?
                    .prepare_file_compare(s, browser, cursor, revision, source, target)?;
                Ok((compare, epoch, prepared, browser.root_key()?))
            })?;
        // 文件打开前和每次分块读取前短暂核对授权，读盘时不占用会话锁。
        let result = compare(&|| {
            before_io();
            self.active(s).is_ok_and(|mut inner| {
                inner.tab(&self.label, cursor).is_ok_and(|tab| {
                    !tab.stale
                        && tab.rule_epoch == epoch
                        && !tab.catalog.dirty()
                        && tab.catalog_revision.as_ref() == Some(&prepared)
                        && tab.page.require_bound().is_ok()
                }) && inner
                    .store()
                    .is_ok_and(|store| store.validate_catalog_revision(s, &root, &prepared).is_ok())
            })
        })?;
        self.with_tab(s, cursor, true, |inner, browser, page| {
            page.require_bound()?;
            let tab = inner.tab(&self.label, cursor)?;
            if tab.rule_epoch != epoch
                || tab.catalog.dirty()
                || tab.catalog_revision.as_ref() != Some(&prepared)
            {
                return Err(WorkspaceError::StaleRevision.into());
            }
            Ok(inner
                .store()?
                .finish_file_compare(s, browser, cursor, result)?)
        })
    }

    pub fn file_reconnect(
        &self,
        s: &str,
        cursor: &str,
        revision: &str,
        source: &str,
        target: &str,
    ) -> Result<()> {
        self.review_snapshot(s, cursor, |inner, browser, writable| {
            if !writable {
                return Err(ProjectError::ReadOnly.into());
            }
            inner
                .store()?
                .file_reconnect(s, browser, cursor, revision, source, target)?;
            self.refresh_project_catalog(inner, cursor)
        })
    }

    pub(super) fn refresh_project_catalog(&self, inner: &mut Inner, cursor: &str) -> Result<()> {
        let change = inner
            .tab(&self.label, cursor)?
            .page
            .change("project", false);
        inner.invalidate(&change);
        for tab in inner.windows.values_mut().flat_map(|w| &mut w.tabs) {
            if tab.page.layout_key == change.layout_key {
                tab.catalog.cancel();
                tab.catalog_revision = None;
                tab.graph_watch = None;
                tab.graph_picker = None;
                tab.search = tab.search.invalidated("project", tab.stale);
            }
        }
        Ok(())
    }
}
