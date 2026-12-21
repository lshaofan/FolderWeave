//! v0.3 安全文件管理中心（C07–C15）宿主会话接入。
use super::*;
use serde::{Deserialize, Serialize};
use weave_app::{
    file_ops::{
        history::HistorySummary,
        trash::{ManagedTrash, DEFAULT_RETENTION_DAYS},
    },
    health::{
        diagnose_project_health, FileHealthEntry, FileHealthStatus, HealthCheckInput, HealthReport,
        VersionGroupHealthEntry,
    },
    output_guard::{check_all_output, OutputCheckResult, OutputItem, OutputPolicy, Visibility},
    snapshot_policy::{AutoSnapshotPolicy, RestoreReport},
};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireOutputGuardPolicy {
    pub version: u32,
    #[serde(default)]
    pub exclude_private: Option<bool>,
    #[serde(default)]
    pub exclude_internal: Option<bool>,
    #[serde(default)]
    pub strip_absolute_path: Option<bool>,
    #[serde(default)]
    pub strip_gps: Option<bool>,
    #[serde(default)]
    pub strip_internal_notes: Option<bool>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireTrashItem {
    pub id: String,
    pub label: String,
    pub original_path: Vec<String>,
    pub deleted_at_ms: u64,
    pub size_bytes: u64,
    pub source: &'static str,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireTrashSummary {
    pub version: u32,
    pub retention_days: u32,
    pub can_delete: bool,
    pub items: Vec<WireTrashItem>,
}

impl Desktop {
    pub fn safety_snapshot_policy_read(&self, session: &str) -> Result<AutoSnapshotPolicy> {
        let mut inner = self.active(session)?;
        Ok(inner.store()?.snapshot_policy_read(session)?)
    }

    pub fn safety_snapshot_policy_save(
        &self,
        session: &str,
        policy: AutoSnapshotPolicy,
    ) -> Result<AutoSnapshotPolicy> {
        let mut inner = self.active(session)?;
        Ok(inner.store()?.snapshot_policy_save(session, &policy)?)
    }

    pub fn safety_snapshot_restore_as_new(
        &self,
        session: &str,
        cursor: &str,
        snapshot_id: &str,
        dest_name: &str,
    ) -> Result<RestoreReport> {
        self.review_snapshot(session, cursor, |inner, browser, writable| {
            if !writable {
                return Err(ProjectError::ReadOnly.into());
            }
            let report = inner.store()?.restore_snapshot_as_new(
                session,
                browser,
                cursor,
                snapshot_id,
                dest_name,
            )?;
            self.refresh_project_catalog(inner, cursor)?;
            Ok(report)
        })
    }

    pub fn safety_health_check(&self, session: &str, cursor: &str) -> Result<HealthReport> {
        self.review_snapshot(session, cursor, |inner, browser, _| {
            let review = inner.store()?.file_review(session, browser, cursor)?;
            let versions = inner.store()?.versions(session, browser, cursor)?;
            let files: Vec<FileHealthEntry> = review
                .items
                .iter()
                .map(|item| FileHealthEntry {
                    record_id: item.id.clone(),
                    label: item.path.join("/"),
                    volume_id: "local".into(),
                    volume_offline: false,
                    status: match item.state.as_str() {
                        "missing" | "disconnected" => FileHealthStatus::Missing,
                        "replaced" | "replacement" => FileHealthStatus::Replaced,
                        _ => FileHealthStatus::Present,
                    },
                })
                .collect();
            let available_ids: std::collections::HashSet<&str> = review
                .items
                .iter()
                .filter(|item| item.available)
                .map(|item| item.id.as_str())
                .collect();
            let version_groups: Vec<VersionGroupHealthEntry> = versions
                .groups
                .iter()
                .map(|group| VersionGroupHealthEntry {
                    group_id: group.id.clone(),
                    label: group.name.clone(),
                    final_record_id: group.final_id.clone(),
                    final_available: group
                        .final_id
                        .as_deref()
                        .is_none_or(|id| available_ids.contains(id)),
                    volume_offline: false,
                })
                .collect();
            let input = HealthCheckInput {
                offline_volumes: std::collections::HashSet::new(),
                files,
                references: Vec::new(),
                version_groups,
                snapshots: Vec::new(),
                duplicates: Vec::new(),
                indexes: Vec::new(),
            };
            Ok(diagnose_project_health(&input))
        })
    }

    pub fn safety_output_guard_check(
        &self,
        session: &str,
        cursor: &str,
        wire: WireOutputGuardPolicy,
    ) -> Result<OutputCheckResult> {
        self.review_snapshot(session, cursor, |inner, browser, _| {
            let review = inner.store()?.file_review(session, browser, cursor)?;
            let items: Vec<OutputItem> = review
                .items
                .iter()
                .filter(|item| item.available)
                .map(|item| OutputItem {
                    id: item.id.clone(),
                    label: item.path.join("/"),
                    visibility: Visibility::Public,
                    references: Vec::new(),
                    authorized: true,
                    has_absolute_path: true,
                    has_gps: false,
                    has_internal_notes: false,
                    is_final: true,
                })
                .collect();
            let policy = OutputPolicy {
                allow_internal: !wire.exclude_internal.unwrap_or(true),
                allow_private: !wire.exclude_private.unwrap_or(true),
                strip_absolute_path: wire.strip_absolute_path.unwrap_or(true),
                strip_gps: wire.strip_gps.unwrap_or(true),
                strip_internal_notes: wire.strip_internal_notes.unwrap_or(true),
                require_final_only: false,
            };
            Ok(check_all_output(&items, &policy, false))
        })
    }

    pub fn safety_trash_summary(&self, session: &str) -> Result<WireTrashSummary> {
        let space_id = {
            let mut inner = self.active(session)?;
            let store = inner.store()?;
            store.validate(session)?;
            store.current()?.active_id
        };
        let trash_dir = self.root.join("spaces").join(&space_id).join("trash");
        let summary = ManagedTrash::open(&trash_dir, DEFAULT_RETENTION_DAYS)?.summary(false);
        let items = summary
            .items
            .into_iter()
            .map(|entry| WireTrashItem {
                id: entry.id,
                label: entry
                    .original_path
                    .last()
                    .cloned()
                    .unwrap_or_else(|| entry.record_id.clone()),
                original_path: entry.original_path,
                deleted_at_ms: entry.trashed_at_ms,
                size_bytes: entry.size,
                source: "managed",
            })
            .collect();
        Ok(WireTrashSummary {
            version: 1,
            retention_days: summary.retention_days,
            // 生产构建遵循 C06 保护红线，保持删除门控关闭
            can_delete: false,
            items,
        })
    }

    pub fn safety_history_summary(&self, session: &str, cursor: &str) -> Result<HistorySummary> {
        self.review_snapshot(session, cursor, |inner, browser, _| {
            let versions = inner.store()?.versions(session, browser, cursor)?;
            let snapshots = inner.store()?.snapshots_read(session, browser, cursor)?;
            let renames = inner
                .store()?
                .rename_history_checked(session, browser, cursor, false)?;
            let business_count = versions
                .groups
                .iter()
                .map(|g| g.history.len())
                .sum::<usize>()
                + snapshots.summary.total_snapshots;
            Ok(HistorySummary {
                version: 1,
                edit_undo_count: 0,
                file_op_log_count: renames.operations.len(),
                business_timeline_count: business_count,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn safety_commands_enforce_auto_off_restore_non_overwrite_and_health_checks() {
        let home = tempdir().unwrap();
        let root = tempdir().unwrap();
        fs::write(root.path().join("设计.txt"), b"snapshot-body-v1").unwrap();
        let host = Desktop::new(home.path().into());
        let s = host.current().unwrap().session;
        let page = host
            .selected(&s, host.begin(&s).unwrap(), Some(root.path()))
            .unwrap()
            .unwrap();
        host.project_save(&s, &page.cursor, "安全中心", StorageHint::Project, false)
            .unwrap();

        let policy = host.safety_snapshot_policy_read(&s).unwrap();
        assert!(!policy.enabled);
        assert_eq!(policy.retention_days, 30);

        // 先捕获快照，再另存恢复为新文件，验证绝不覆盖已有文件且逐字节还原
        let snap_view = host.snapshots_read(&s, &page.cursor).unwrap();
        let captured = host
            .snapshots_capture(
                &s,
                &page.cursor,
                serde_json::from_value(json!({
                    "version": 1,
                    "operationId": Uuid::new_v4(),
                    "revision": snap_view.revision,
                    "recordId": snap_view.files[0].id
                }))
                .unwrap(),
            )
            .unwrap();
        // 拒绝覆盖原件
        assert!(host
            .safety_snapshot_restore_as_new(&s, &page.cursor, &captured.snapshot.id, "设计.txt")
            .is_err());
        let restored = host
            .safety_snapshot_restore_as_new(
                &s,
                &page.cursor,
                &captured.snapshot.id,
                "设计-恢复副本.txt",
            )
            .unwrap();
        assert!(restored.verified);
        assert_eq!(
            fs::read(root.path().join("设计-恢复副本.txt")).unwrap(),
            b"snapshot-body-v1"
        );

        let health = host.safety_health_check(&s, &page.cursor).unwrap();
        assert_eq!(health.version, 1);

        let guard = host
            .safety_output_guard_check(
                &s,
                &page.cursor,
                WireOutputGuardPolicy {
                    version: 1,
                    exclude_private: Some(true),
                    exclude_internal: Some(true),
                    strip_absolute_path: Some(true),
                    strip_gps: Some(true),
                    strip_internal_notes: Some(true),
                },
            )
            .unwrap();
        assert!(guard.allowed);

        let trash = host.safety_trash_summary(&s).unwrap();
        assert!(!trash.can_delete);
        assert_eq!(trash.retention_days, 30);

        let history = host.safety_history_summary(&s, &page.cursor).unwrap();
        assert_eq!(history.business_timeline_count, 1);
    }
}
