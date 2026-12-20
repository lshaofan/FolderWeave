//! 同 ID 不等于同一授权。副本选择只对签发预览的当前标签、游标与实际根生效。
use super::*;
use weave_app::overview::{Overview, OverviewAction, OverviewEdit, OverviewMode};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum CopyState {
    Pending,
    ReadOnly,
}

impl Page {
    pub(super) fn require_bound(&self) -> Result<()> {
        if self.identity.is_some() {
            return Err(ProjectError::ReadOnly.into());
        }
        Ok(())
    }
}
impl Tab {
    pub(super) fn set_page(&mut self, data: FolderPage) {
        if self.page.cursor != data.cursor {
            self.scan_tasks.invalidate();
        }
        self.page.data = data;
    }

    pub(super) fn check_copy(&mut self, temporary: bool) {
        if self.page.identity.is_some() == temporary {
            return;
        }
        self.page.identity = temporary.then_some(CopyState::Pending);
        self.temporary_view = Default::default();
        self.search = Default::default();
        self.inbox_watch = None;
        self.graph_watch = None;
        self.graph_picker = None;
        self.scan_tasks.invalidate();
        self.catalog.cancel();
        self.catalog_revision = None;
        self.rule_epoch = Uuid::new_v4();
        self.sharing.invalidate();
    }
}
impl Inner {
    pub(super) fn check_identity(&mut self, s: &str, browser: &Browser) -> Result<bool> {
        match self.store()?.project_scope(s)?.is_temporary(browser) {
            // 无法解码的项目仍允许浏览普通文件，项目读取和写入沿用各自的格式检查。
            // 双位置可能是迁移中断。保留浏览入口，由迁移日志决定能否回滚。
            Err(
                ProjectError::InvalidProject
                | ProjectError::NewerFormat
                | ProjectError::StorageChanged,
            ) => Ok(false),
            Err(ProjectError::IdentityChanged) => Ok(true),
            result => Ok(result?),
        }
    }
}

#[derive(Default)]
pub(super) struct TemporaryView {
    revision: Uuid,
    mode: Option<OverviewMode>,
    canvas: Option<String>,
}

impl TemporaryView {
    pub(super) fn apply(&mut self, view: &mut Overview, edit: Option<OverviewEdit>) -> Result<()> {
        let revision = |stamp: Uuid| format!("{}:{stamp}", view.revision);
        if let Some(edit) = edit {
            if edit.version != 1 || edit.revision != revision(self.revision) {
                return Err(ProjectError::StorageChanged.into());
            }
            match edit.action {
                OverviewAction::Default { .. } => return Err(ProjectError::ReadOnly.into()),
                OverviewAction::Canvas { id } => {
                    if !view.canvases.iter().any(|c| c.id == id) {
                        return Err(ProjectError::StorageChanged.into());
                    }
                    self.canvas = Some(id);
                }
                OverviewAction::Select { view } => {
                    self.mode = Some(view);
                    self.canvas = None;
                }
                OverviewAction::Reset {} => *self = Self::default(),
            }
            self.revision = Uuid::new_v4();
        }
        view.can_create = false;
        view.remembered = self.mode;
        view.canvas_id = self
            .canvas
            .clone()
            .filter(|id| view.canvases.iter().any(|c| &c.id == id));
        view.revision = revision(self.revision);
        Ok(())
    }
}

use weave_app::first_save::{IdentityAction, IdentityPreview};

impl Desktop {
    pub fn identity_preview(&self, s: &str, cursor: &str) -> Result<IdentityPreview> {
        self.with_tab(s, cursor, false, |inner, browser, page| {
            if page.identity != Some(CopyState::Pending) {
                return Err(ProjectError::StorageChanged.into());
            }
            let mut preview = inner
                .store()?
                .project_scope(s)?
                .identity_preview(browser, cursor)?
                .ok_or(ProjectError::StorageChanged)?;
            inner.limit_resolution(s, page, &mut preview)?;
            Ok(preview)
        })
    }

    pub fn identity_apply(
        &self,
        s: &str,
        cursor: &str,
        token: &str,
        action: IdentityAction,
    ) -> Result<Page> {
        self.with_tab(s, cursor, false, |inner, browser, page| {
            if page.identity != Some(CopyState::Pending) {
                return Err(ProjectError::StorageChanged.into());
            }
            let scope = inner.store()?.project_scope(s)?;
            if action != IdentityAction::ReadOnly {
                let mut preview = scope
                    .identity_preview(browser, cursor)?
                    .ok_or(ProjectError::StorageChanged)?;
                if preview.token != token {
                    return Err(ProjectError::StorageChanged.into());
                }
                inner.limit_resolution(s, page, &mut preview)?;
                if (action == IdentityAction::Fork && !preview.can_fork)
                    || (action == IdentityAction::Relocate && !preview.can_relocate)
                {
                    return Err(ProjectError::ReadOnly.into());
                }
                inner
                    .tab(&self.label, cursor)?
                    .sharing
                    .ensure_local(browser)?;
            }
            scope.identity_apply(browser, cursor, token, action)?;
            let data = browser.load_rules(inner.store()?, s)?;
            if action != IdentityAction::ReadOnly {
                inner.invalidate(&page.change("project", false));
            }
            let tab = inner.tab(&self.label, cursor)?;
            tab.check_copy(action == IdentityAction::ReadOnly);
            tab.page.identity = (action == IdentityAction::ReadOnly).then_some(CopyState::ReadOnly);
            tab.set_page(data);
            tab.stale = false;
            Ok(tab.page.clone())
        })
    }
}

impl Inner {
    // 其他窗口在使用同一根时不能替它换身份。迁址不能抢占仍然有效的原项目。
    fn limit_resolution(
        &mut self,
        s: &str,
        page: &Page,
        preview: &mut IdentityPreview,
    ) -> Result<()> {
        let scope = self.store()?.project_scope(s)?;
        for other in self.windows.values().flat_map(|w| &w.tabs) {
            if other.page.tab_id == page.tab_id {
                continue;
            }
            if other.page.layout_key == page.layout_key {
                preview.can_fork = false;
                preview.can_relocate = false;
                break;
            }
            if !preview.can_relocate || other.page.identity.is_some() {
                continue;
            }
            let Ok(b) = other.browser.try_lock() else {
                preview.can_relocate = false;
                continue;
            };
            if other.page.verify_root(&b).is_err() {
                continue;
            }
            let Ok((copy, root)) = b.fork_root() else {
                preview.can_relocate = false;
                continue;
            };
            let Ok(root) = copy.project_root(&root.cursor) else {
                preview.can_relocate = false;
                continue;
            };
            match scope.current(&root) {
                Ok(view)
                    if view
                        .project
                        .as_ref()
                        .is_none_or(|p| p.id != preview.project.id) => {}
                _ => preview.can_relocate = false,
            }
        }
        Ok(())
    }
}
