//! 目录关联只能来自本窗口仍然有效的标签。锁按标签 ID 排序，等待目录锁时不占宿主锁。
use super::*;
use weave_app::{
    organization::{OrganizationEdit, OrganizationView},
    sharing::SharingView,
};
impl Desktop {
    pub fn sharing_status(&self, s: &str, cursor: &str) -> Result<SharingView> {
        self.with_tab(s, cursor, false, |inner, browser, _| {
            Ok(inner
                .tab(&self.label, cursor)?
                .sharing
                .status(browser, cursor)?)
        })
    }
    pub fn sharing_acquire(&self, s: &str, cursor: &str, editor: &str) -> Result<SharingView> {
        self.with_tab(s, cursor, true, |inner, browser, _| {
            inner.tab(&self.label, cursor)?.page.require_bound()?;
            if !inner.store()?.current()?.mode.can_organize() {
                return Err(ProjectError::ReadOnly.into());
            }
            Ok(inner
                .tab(&self.label, cursor)?
                .sharing
                .acquire(browser, cursor, editor)?)
        })
    }
    pub fn sharing_release(&self, s: &str, cursor: &str, generation: &str) -> Result<SharingView> {
        self.with_tab(s, cursor, false, |inner, browser, _| {
            Ok(inner
                .tab(&self.label, cursor)?
                .sharing
                .release(browser, cursor, generation)?)
        })
    }

    // 文件夹的显示名、根身份和游标均从宿主取得，绝不通过编辑请求打开新路径。
    pub(super) fn with_roots<T>(
        &self,
        s: &str,
        cursor: &str,
        op: impl FnOnce(&mut Inner, &[(&Browser, &str, &str)], usize) -> Result<T>,
    ) -> Result<T> {
        self.with_valid_roots(s, Some(cursor), |inner, roots| {
            let index = roots
                .iter()
                .position(|(_, c, _)| *c == cursor)
                .ok_or(BrowseError::StalePage)?;
            op(inner, roots, index)
        })
    }

    // 跨画布查询没有单一主目录。只在首次核验时跳过失联的根，指定主目录仍须有效。
    pub(super) fn with_valid_roots<T>(
        &self,
        s: &str,
        required: Option<&str>,
        op: impl FnOnce(&mut Inner, &[(&Browser, &str, &str)]) -> Result<T>,
    ) -> Result<T> {
        let check_required = |inner: &mut Inner| -> Result<()> {
            if let Some(cursor) = required {
                if inner.tab(&self.label, cursor)?.stale {
                    return Err(WorkspaceError::StaleRevision.into());
                }
            }
            Ok(())
        };
        let include = |tab: &Tab, isolated: bool| {
            !tab.stale
                && match required {
                    None => tab.page.identity.is_none(),
                    Some(cursor) if isolated => tab.page.cursor == cursor,
                    Some(_) => tab.page.identity != Some(identity::CopyState::ReadOnly),
                }
        };
        let isolated = |inner: &mut Inner| -> Result<bool> {
            Ok(match required {
                Some(c) => {
                    inner.tab(&self.label, c)?.page.identity == Some(identity::CopyState::ReadOnly)
                }
                None => false,
            })
        };
        let mut handles = {
            let mut inner = self.active(s)?;
            check_required(&mut inner)?;
            let own_only = isolated(&mut inner)?;
            inner
                .window(&self.label)?
                .tabs
                .iter()
                .filter(|t| include(t, own_only))
                .map(|t| (t.page.tab_id.clone(), t.browser.clone()))
                .collect::<Vec<_>>()
        };
        handles.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        let guards = handles
            .iter()
            .map(|(_, handle)| handle.lock().map_err(|_| WorkspaceError::StorageError))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut inner = self.active(s)?;
        check_required(&mut inner)?;
        let own_only = isolated(&mut inner)?;
        let mut roots = Vec::new();
        let mut names = Vec::new();
        for ((_, handle), browser) in handles.iter().zip(&guards) {
            let Ok(tab) = inner.tab(&self.label, browser.cursor()) else {
                continue;
            };
            if !include(tab, own_only) || !Arc::ptr_eq(&tab.browser, handle) {
                continue;
            }
            if let Err(e) = tab.verify(browser) {
                if Some(browser.cursor()) == required {
                    return Err(e);
                }
                continue;
            }
            let name = tab
                .page
                .breadcrumbs
                .first()
                .cloned()
                .ok_or(BrowseError::StalePage)?;
            let temporary = tab.page.identity.is_some();
            if inner.check_identity(s, browser)? != temporary {
                if Some(browser.cursor()) == required {
                    return Err(ProjectError::ReadOnly.into());
                }
                continue;
            }
            names.push((&**browser, name));
        }
        for (browser, name) in &names {
            roots.push((*browser, browser.cursor(), name.as_str()));
        }
        op(&mut inner, &roots)
    }
    pub fn organization_current(&self, s: &str, cursor: &str) -> Result<OrganizationView> {
        self.with_roots(s, cursor, |inner, roots, index| {
            use weave_app::sharing::SharingState;
            let status = inner
                .tab(&self.label, cursor)?
                .sharing
                .status(roots[index].0, cursor)?;
            let mut view = inner
                .store()?
                .project_scope(s)?
                .organization_current(cursor, roots)?;
            let conflicts = duplicate_projects(inner, s, &self.label, cursor, &view)?;
            if view
                .project_id
                .as_ref()
                .is_some_and(|id| conflicts.contains(id))
            {
                view.can_save = false;
            }
            for choice in &mut view.choices {
                if choice
                    .project_id
                    .as_ref()
                    .is_some_and(|id| conflicts.contains(id))
                {
                    choice.project_id = None;
                    choice.details = None;
                    choice.parent_id = None;
                }
            }
            view.can_save &= matches!(status.state, SharingState::Local | SharingState::Editing);
            Ok(view)
        })
    }
    pub fn organization_save(
        &self,
        s: &str,
        cursor: &str,
        edit: OrganizationEdit,
        generation: Option<&str>,
    ) -> Result<OrganizationView> {
        self.with_roots(s, cursor, |inner, roots, index| {
            inner.tab(&self.label, cursor)?.page.require_bound()?;
            if generation.is_some() && edit.private_only {
                return Err(ProjectError::ReadOnly.into());
            }
            let scope = inner.store()?.project_scope(s)?;
            if inner.windows.len() > 1
                || inner.window(&self.label)?.tabs.iter().any(|tab| tab.stale)
            {
                let view = scope.organization_current(cursor, roots)?;
                let conflicts = duplicate_projects(inner, s, &self.label, cursor, &view)?;
                if view
                    .project_id
                    .as_ref()
                    .is_some_and(|id| conflicts.contains(id))
                {
                    return Err(ProjectError::ReadOnly.into());
                }
                if edit.parent_id != view.parent_id {
                    let mut ancestor = edit.parent_id.as_ref();
                    for _ in 0..=view.choices.len() {
                        let Some(id) = ancestor else { break };
                        if conflicts.contains(id) {
                            return Err(ProjectError::IdentityChanged.into());
                        }
                        ancestor = view
                            .choices
                            .iter()
                            .find(|c| c.project_id.as_ref() == Some(id))
                            .and_then(|c| c.parent_id.as_ref());
                    }
                }
            }
            let tab = inner.tab(&self.label, cursor)?;
            let saved = tab
                .sharing
                .with_write(roots[index].0, cursor, generation, || {
                    scope.organization_save(cursor, roots, edit)
                })?;
            let change = tab.page.change("project", false);
            inner.invalidate(&change);
            Ok(saved)
        })
    }
}

// 只比较项目 ID 和目录身份。其他窗口的游标、名称和内容不进入候选列表。
// 当前窗口已按序持有标签锁，不能在宿主锁内阻塞等待其他窗口。
pub(super) fn duplicate_projects(
    inner: &mut Inner,
    s: &str,
    label: &str,
    cursor: &str,
    view: &OrganizationView,
) -> Result<std::collections::HashSet<String>> {
    let scope = inner.store()?.project_scope(s)?;
    let mut identities = HashMap::new();
    let mut conflicts = std::collections::HashSet::new();
    for (owner, w) in &inner.windows {
        for tab in &w.tabs {
            // with_roots 只锁住当前窗口的有效标签。规则更新导致的旧标签仍持有目录授权。
            if tab.page.identity == Some(identity::CopyState::ReadOnly)
                || (owner == label && !tab.stale)
            {
                continue;
            }
            let browser = tab
                .browser
                .try_lock()
                .map_err(|_| WorkspaceError::StaleRevision)?;
            if tab.page.verify_root(&browser).is_err() {
                continue;
            }
            let root = browser.project_root(browser.cursor()).or_else(|_| {
                let (copy, page) = browser.fork_root()?;
                copy.project_root(&page.cursor)
            });
            let Ok(root) = root else { continue };
            let Ok(view) = scope.current(&root) else {
                continue;
            };
            if let Some(project) = view.project {
                identities.insert(tab.page.layout_key.clone(), project.id);
            }
        }
    }
    if identities.is_empty() {
        return Ok(conflicts);
    }
    let visible = view
        .choices
        .iter()
        .map(|c| (c.cursor.as_str(), c.project_id.as_ref()))
        .chain(std::iter::once((cursor, view.project_id.as_ref())));
    for (token, id) in visible {
        let Some(id) = id else { continue };
        let key = &inner.tab(label, token)?.page.layout_key;
        if identities
            .iter()
            .any(|(other, candidate)| other != key && candidate == id)
        {
            conflicts.insert(id.clone());
        }
    }
    Ok(conflicts)
}
