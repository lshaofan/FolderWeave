//! 版本与原件操作共享复核入口。操作计划只能在签发它的会话、窗口和标签确认。
use super::*;
use weave_app::{
    first_save::{
        rename::{History, Operation, Preview, EXECUTION_SUPPORTED},
        versions::{Edit, View},
    },
    workspace::AccessMode,
};

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenamePreview {
    #[serde(flatten)]
    plan: Preview,
    execution_supported: bool,
    impact: Option<Impact>,
}
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Impact {
    version_groups: usize,
    final_groups: usize,
}
impl std::ops::Deref for RenamePreview {
    type Target = Preview;
    fn deref(&self) -> &Preview {
        &self.plan
    }
}

impl Desktop {
    pub fn versions_read(&self, s: &str, c: &str) -> Result<View> {
        self.review_snapshot(s, c, |inner, browser, writable| {
            let mut view = inner.store()?.versions(s, browser, c)?;
            view.can_edit &= writable;
            Ok(view)
        })
    }
    pub fn versions_edit(&self, s: &str, c: &str, edit: Edit) -> Result<bool> {
        if edit.version != 1 {
            return Err(ProjectError::InvalidMetadata.into());
        }
        self.review_snapshot(s, c, |inner, browser, writable| {
            if !writable {
                return Err(ProjectError::ReadOnly.into());
            }
            let changed = inner.store()?.edit_versions(s, browser, c, edit)?;
            if changed {
                self.refresh_project_catalog(inner, c)?;
            }
            Ok(changed)
        })
    }

    pub fn rename_history(&self, s: &str, c: &str) -> Result<History> {
        self.review_snapshot(s, c, |inner, browser, writable| {
            let mut history = inner
                .store()?
                .rename_history_checked(s, browser, c, writable)?;
            history.can_rename &= writable;
            if !writable {
                for row in &mut history.operations {
                    row.can_undo = false;
                }
            }
            Ok(history)
        })
    }

    fn prepare_rename(
        &self,
        s: &str,
        c: &str,
        issue: impl FnOnce(&mut WorkspaceStore, &Browser) -> std::result::Result<Preview, ProjectError>,
    ) -> Result<RenamePreview> {
        self.review_snapshot(s, c, |inner, browser, writable| {
            if !writable || inner.store()?.current()?.mode != AccessMode::Manage {
                return Err(ProjectError::ReadOnly.into());
            }
            inner.tab(&self.label, c)?.rename_plan = None;
            let preview = issue(inner.store()?, browser)?;
            inner.tab(&self.label, c)?.rename_plan = Some(preview.token.clone());
            let impact = inner
                .store()?
                .versions(s, browser, c)
                .ok()
                .map(|view| Impact {
                    version_groups: view
                        .groups
                        .iter()
                        .filter(|g| g.members.contains(&preview.record_id))
                        .count(),
                    final_groups: view
                        .groups
                        .iter()
                        .filter(|g| g.final_id.as_ref() == Some(&preview.record_id))
                        .count(),
                });
            Ok(RenamePreview {
                plan: preview,
                execution_supported: EXECUTION_SUPPORTED,
                impact,
            })
        })
    }

    pub fn rename_preview(
        &self,
        s: &str,
        c: &str,
        record: &str,
        name: &str,
    ) -> Result<RenamePreview> {
        self.prepare_rename(s, c, |store, browser| {
            store.rename_preview(s, browser, c, record, name)
        })
    }
    pub fn rename_undo_preview(&self, s: &str, c: &str, operation: &str) -> Result<RenamePreview> {
        self.prepare_rename(s, c, |store, browser| {
            store.rename_undo_preview(s, browser, c, operation)
        })
    }
    pub fn rename_execute(
        &self,
        s: &str,
        c: &str,
        token: &str,
        confirmed: bool,
    ) -> Result<Operation> {
        if !confirmed || !EXECUTION_SUPPORTED {
            return Err(ProjectError::ReadOnly.into());
        }
        self.review_snapshot(s, c, |inner, browser, writable| {
            if !writable || inner.store()?.current()?.mode != AccessMode::Manage {
                return Err(ProjectError::ReadOnly.into());
            }
            if inner.tab(&self.label, c)?.rename_plan.as_deref() != Some(token) {
                return Err(ProjectError::StorageChanged.into());
            }
            let result = inner.store()?.rename_execute(s, browser, c, token);
            // 原件可能在日志提交前发生变化，失败也要撤销旧目录和搜索快照。
            self.refresh_project_catalog(inner, c)?;
            Ok(result?)
        })
    }
}
