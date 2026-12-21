//! 版本与原件操作共享复核入口。操作计划只能在签发它的会话、窗口和标签确认。
use super::*;
use weave_app::{
    first_save::{
        rename::{History, Operation, Preview, EXECUTION_SUPPORTED},
        snapshots::{
            CaptureRequest, CaptureResult, PreparedCapture, VerifyResult, View as SnapshotsView,
        },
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

    pub fn snapshots_read(&self, s: &str, c: &str) -> Result<SnapshotsView> {
        self.review_snapshot(s, c, |inner, browser, writable| {
            let mut view = inner.store()?.snapshots_read(s, browser, c)?;
            view.can_capture &= writable;
            Ok(view)
        })
    }

    pub fn snapshots_capture(
        &self,
        s: &str,
        c: &str,
        request: CaptureRequest,
    ) -> Result<CaptureResult> {
        if request.version != 1 {
            return Err(ProjectError::InvalidMetadata.into());
        }
        let (prepared_capture, epoch, prepared_rev, root) =
            self.review_snapshot(s, c, |inner, browser, writable| {
                if !writable {
                    return Err(ProjectError::ReadOnly.into());
                }
                let tab = inner.tab(&self.label, c)?;
                let epoch = tab.rule_epoch;
                let prepared_rev = tab
                    .catalog_revision
                    .clone()
                    .ok_or(WorkspaceError::StaleRevision)?;
                let step = inner
                    .store()?
                    .prepare_snapshot_capture(s, browser, c, request)?;
                Ok((step, epoch, prepared_rev, browser.root_key()?))
            })?;
        let stager = match prepared_capture {
            PreparedCapture::Replayed(result) => return Ok(*result),
            PreparedCapture::Stage(stager) => stager,
        };
        // 阶段 2 会向 .folderweave/snapshots/ 写入暂存与正文文件，目录监听会据此置 dirty。
        // 原件稳定性与项目影像由 stager 双遍校验和 commit 阶段的 verified_exact + Image 复核保障。
        let staged = stager.run(&|| {
            self.active(s).is_ok_and(|mut inner| {
                inner.tab(&self.label, c).is_ok_and(|tab| {
                    !tab.stale
                        && tab.rule_epoch == epoch
                        && tab.catalog_revision.as_ref() == Some(&prepared_rev)
                        && tab.page.require_bound().is_ok()
                }) && inner.store().is_ok_and(|store| {
                    store
                        .validate_catalog_revision(s, &root, &prepared_rev)
                        .is_ok()
                })
            })
        })?;
        self.with_roots(s, c, |inner, roots, index| {
            let browser = roots[index].0;
            let tab = inner.tab(&self.label, c)?;
            tab.page.require_bound()?;
            if tab.rule_epoch != epoch || tab.catalog_revision.as_ref() != Some(&prepared_rev) {
                return Err(WorkspaceError::StaleRevision.into());
            }
            let local = tab.sharing.ensure_local(browser).is_ok();
            let store = inner.store()?;
            store.validate_catalog_revision(s, &root, &prepared_rev)?;
            let owner = store.project_scope(s)?.organization_current(c, roots)?;
            let conflicts = organization::duplicate_projects(inner, s, &self.label, c, &owner)?;
            let writable = local
                && owner.can_save
                && owner
                    .project_id
                    .as_ref()
                    .is_some_and(|id| !conflicts.contains(id));
            if !writable {
                return Err(ProjectError::ReadOnly.into());
            }
            let result = inner
                .store()?
                .commit_snapshot_capture(s, browser, c, staged)?;
            if !result.replayed {
                self.refresh_project_catalog(inner, c)?;
            }
            Ok(result)
        })
    }

    pub fn snapshots_verify(&self, s: &str, c: &str, snapshot_id: &str) -> Result<VerifyResult> {
        let (verify, epoch, prepared_rev, root) =
            self.review_snapshot(s, c, |inner, browser, _| {
                let tab = inner.tab(&self.label, c)?;
                let epoch = tab.rule_epoch;
                let prepared_rev = tab
                    .catalog_revision
                    .clone()
                    .ok_or(WorkspaceError::StaleRevision)?;
                let verify = inner
                    .store()?
                    .prepare_snapshot_verify(s, browser, c, snapshot_id)?;
                Ok((verify, epoch, prepared_rev, browser.root_key()?))
            })?;
        let result = verify(&|| {
            self.active(s).is_ok_and(|mut inner| {
                inner.tab(&self.label, c).is_ok_and(|tab| {
                    !tab.stale
                        && tab.rule_epoch == epoch
                        && !tab.catalog.dirty()
                        && tab.catalog_revision.as_ref() == Some(&prepared_rev)
                        && tab.page.require_bound().is_ok()
                }) && inner.store().is_ok_and(|store| {
                    store
                        .validate_catalog_revision(s, &root, &prepared_rev)
                        .is_ok()
                })
            })
        })?;
        self.with_tab(s, c, true, |inner, _, page| {
            page.require_bound()?;
            let tab = inner.tab(&self.label, c)?;
            if tab.rule_epoch != epoch
                || tab.catalog.dirty()
                || tab.catalog_revision.as_ref() != Some(&prepared_rev)
            {
                return Err(WorkspaceError::StaleRevision.into());
            }
            Ok(result)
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
