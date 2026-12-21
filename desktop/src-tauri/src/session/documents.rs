//! 版本与原件操作共享复核入口。操作计划只能在签发它的会话、窗口和标签确认。
use super::*;
use weave_app::{
    first_save::{
        rename::{History, Operation, Preview, EXECUTION_SUPPORTED, REQUIRES_APFS_RISK_ACK},
        snapshots::{
            CaptureRequest, CaptureResult, PreparedCapture, VerifyResult, View as SnapshotsView,
        },
        versions::{Edit, View},
    },
    workspace::AccessMode,
};

#[derive(Clone, Debug)]
pub struct IssuedRenamePlan {
    pub token: String,
    pub record_id: String,
    pub from_name: String,
    pub to_name: String,
    pub undo_of: Option<String>,
    pub snapshot_revision: String,
    pub owner_revision: String,
    pub in_flight: bool,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenamePreview {
    #[serde(flatten)]
    plan: Preview,
    execution_supported: bool,
    requires_risk_ack: bool,
    pre_snapshot_required: bool,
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
        self.snapshots_capture_inner(s, c, request, false)
            .map(|(result, _)| result)
    }

    fn snapshots_capture_with_owner_revision(
        &self,
        s: &str,
        c: &str,
        request: CaptureRequest,
    ) -> Result<(CaptureResult, String)> {
        let (result, owner_rev) = self.snapshots_capture_inner(s, c, request, true)?;
        Ok((result, owner_rev.ok_or(ProjectError::StorageError)?))
    }

    fn snapshots_capture_inner(
        &self,
        s: &str,
        c: &str,
        request: CaptureRequest,
        capture_owner_revision: bool,
    ) -> Result<(CaptureResult, Option<String>)> {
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
            PreparedCapture::Replayed(result) => {
                let owner_rev = if capture_owner_revision {
                    Some(self.review_snapshot(s, c, |inner, browser, _| {
                        Ok(inner.store()?.rename_owner_revision(s, browser, c)?)
                    })?)
                } else {
                    None
                };
                return Ok((*result, owner_rev));
            }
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
            let post_owner_revision = if capture_owner_revision {
                Some(inner.store()?.rename_owner_revision(s, browser, c)?)
            } else {
                None
            };
            Ok((result, post_owner_revision))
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
            let pre_snapshot_required = preview.undo_of.is_none();
            let snapshot_revision = if pre_snapshot_required {
                inner.store()?.snapshots_read(s, browser, c)?.revision
            } else {
                String::new()
            };
            let owner_revision = inner.store()?.rename_owner_revision(s, browser, c)?;
            let from_name = preview.from.last().cloned().unwrap_or_default();
            let to_name = preview.to.last().cloned().unwrap_or_default();
            inner.tab(&self.label, c)?.rename_plan = Some(IssuedRenamePlan {
                token: preview.token.clone(),
                record_id: preview.record_id.clone(),
                from_name,
                to_name,
                undo_of: preview.undo_of.clone(),
                snapshot_revision,
                owner_revision,
                in_flight: false,
            });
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
                requires_risk_ack: REQUIRES_APFS_RISK_ACK,
                pre_snapshot_required,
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
        acknowledge_risk: bool,
    ) -> Result<Operation> {
        if !confirmed || !EXECUTION_SUPPORTED || (REQUIRES_APFS_RISK_ACK && !acknowledge_risk) {
            return Err(ProjectError::ReadOnly.into());
        }
        let issued = self.review_snapshot(s, c, |inner, _, writable| {
            if !writable || inner.store()?.current()?.mode != AccessMode::Manage {
                return Err(ProjectError::ReadOnly.into());
            }
            let slot = inner
                .tab(&self.label, c)?
                .rename_plan
                .as_mut()
                .filter(|p| p.token == token && !p.in_flight)
                .ok_or(ProjectError::StorageChanged)?;
            slot.in_flight = true;
            Ok(slot.clone())
        })?;

        let clear_in_flight = || {
            if let Ok(mut inner) = self.active(s) {
                if let Ok(tab) = inner.tab(&self.label, c) {
                    if tab.rename_plan.as_ref().is_some_and(|p| p.token == token) {
                        tab.rename_plan = None;
                    }
                }
            }
        };

        // C06 方案 B：正向改名前强制自动捕获一条受保护的 C04 原件内容快照留底。
        // 若快照捕获失败（磁盘不足、原件变动或超限），立即中止，绝不改名。
        let pre_snapshot = if issued.undo_of.is_none() {
            let raw_note: String =
                format!("C06 改名前留底：{} → {}", issued.from_name, issued.to_name)
                    .chars()
                    .filter(|ch| !ch.is_control())
                    .take(120)
                    .collect();
            let clean_note = raw_note.trim().to_owned();
            let note = if clean_note.is_empty() {
                "C06 改名前留底".to_owned()
            } else {
                clean_note
            };
            let (captured, post_owner_revision) = match self.snapshots_capture_with_owner_revision(
                s,
                c,
                CaptureRequest {
                    version: 1,
                    operation_id: token.to_owned(),
                    revision: issued.snapshot_revision.clone(),
                    record_id: issued.record_id.clone(),
                    note: Some(note),
                },
            ) {
                Ok(ok) => ok,
                Err(err) => {
                    clear_in_flight();
                    return Err(err);
                }
            };
            if !captured.snapshot.protected {
                clear_in_flight();
                return Err(ProjectError::StorageError.into());
            }
            Some((captured.snapshot.id, post_owner_revision))
        } else {
            None
        };

        let final_result = self.review_snapshot(s, c, |inner, browser, writable| {
            if !writable || inner.store()?.current()?.mode != AccessMode::Manage {
                return Err(ProjectError::ReadOnly.into());
            }
            if inner
                .tab(&self.label, c)?
                .rename_plan
                .as_ref()
                .map(|p| (p.token.as_str(), p.in_flight))
                != Some((token, true))
            {
                return Err(ProjectError::StorageChanged.into());
            }
            let (pre_snap_id, pre_rev, post_rev) = match &pre_snapshot {
                Some((id, post)) => (
                    Some(id.clone()),
                    Some(issued.owner_revision.as_str()),
                    Some(post.as_str()),
                ),
                None => (None, None, None),
            };
            let result = inner.store()?.rename_execute_after_snapshot(
                s,
                browser,
                c,
                token,
                pre_snap_id,
                pre_rev,
                post_rev,
            );
            inner.tab(&self.label, c)?.rename_plan = None;
            // 原件可能在日志提交前发生变化，失败也要撤销旧目录和搜索快照。
            self.refresh_project_catalog(inner, c)?;
            Ok(result?)
        });
        if final_result.is_err() {
            clear_in_flight();
        }
        final_result
    }
}
