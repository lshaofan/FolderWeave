//! 项目的读写操作通过同一窗口和会话协调器执行。
use super::*;

impl Desktop {
    pub fn change_for(
        &self,
        session: &str,
        cursor: &str,
        kind: &'static str,
        global: bool,
    ) -> Result<Change> {
        Ok(self
            .active(session)?
            .tab(&self.label, cursor)?
            .page
            .change(kind, global))
    }
    pub fn migration_preview(&self, session: &str, cursor: &str) -> Result<MigrationPreview> {
        self.with_tab(session, cursor, true, |inner, browser, page| {
            page.require_bound()?;
            inner
                .store()?
                .project_scope(session)?
                .migration_preview(browser, cursor)
                .map_err(Error::Project)
        })
    }
    pub fn migration_apply(&self, session: &str, cursor: &str, token: &str) -> Result<ProjectView> {
        self.with_tab(session, cursor, true, |inner, browser, page| {
            page.require_bound()?;
            inner
                .tab(&self.label, cursor)?
                .sharing
                .ensure_local(browser)?;
            let saved = inner
                .store()?
                .project_scope(session)?
                .migration_apply(browser, cursor, token)
                .map_err(Error::Project)?;
            inner.invalidate(&page.change("project", false));
            Ok(saved)
        })
    }
    pub fn ignore_current(&self, session: &str, cursor: &str) -> Result<IgnoreView> {
        self.with_tab(session, cursor, false, |inner, browser, _| {
            let mut view = browser.ignore_current(inner.store()?, session, cursor)?;
            let epoch = inner.tab(&self.label, cursor)?.rule_epoch;
            view.revision = format!("{epoch}:{}", view.revision);
            Ok(view)
        })
    }
    pub fn ignore_save(&self, session: &str, cursor: &str, mut edit: IgnoreEdit) -> Result<Page> {
        // 规则面板可独立重读。用与游标、项目、存储和两级日志绑定的修订做
        // 二次比对，拒绝旧编辑，允许重读后的编辑，写成后会重载目录。
        self.with_tab(session, cursor, false, |inner, browser, page| {
            page.require_bound()?;
            let epoch = inner.tab(&self.label, cursor)?.rule_epoch;
            edit.revision = edit
                .revision
                .strip_prefix(&format!("{epoch}:"))
                .ok_or(IgnoreError::RulesChanged)?
                .to_owned();
            if !edit.is_global() {
                inner
                    .tab(&self.label, cursor)?
                    .sharing
                    .ensure_local(browser)?;
            }
            let change = page.change("rules", edit.is_global());
            let data = browser.ignore_save(inner.store()?, session, cursor, edit)?;
            inner.invalidate(&change);
            let tab = inner.tab(&self.label, cursor)?;
            tab.set_page(data);
            tab.stale = false;
            Ok(tab.page.clone())
        })
    }
}
