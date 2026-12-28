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

    fn cursor_has_initialized_project(
        &self,
        session: &str,
        cursor: &str,
        project_id: Option<&str>,
    ) -> Result<bool> {
        let (has_project, root_key) = self.with_roots(session, cursor, |inner, roots, index| {
            let browser = roots[index].0;
            let tab = inner.tab(&self.label, cursor)?;
            tab.page.require_bound()?;
            let view = inner
                .store()?
                .project_scope(session)?
                .organization_current(cursor, roots)?;
            Ok((view.project_id.is_some(), browser.root_key()?))
        })?;
        // 非空游标搭配显式 project_id 时，无论目录是否已初始化项目均统一核验归属关系。
        if let Some(pid) = project_id {
            self.verify_explicit_hub_project(session, pid, Some(root_key.as_str()))?;
        }
        Ok(has_project)
    }

    pub fn safety_health_check(
        &self,
        session: &str,
        cursor: &str,
        project_id: Option<&str>,
    ) -> Result<HealthReport> {
        if cursor.is_empty() {
            let input = self.safety_hub_health(session, project_id)?;
            return Ok(diagnose_project_health(&input));
        }
        if !self.cursor_has_initialized_project(session, cursor, project_id)? {
            // 仅在明确确认浏览目录尚未初始化项目时回退至只读工作台诊断，绝不吞掉损坏项目错误。
            let input = self.safety_hub_health(session, project_id)?;
            return Ok(diagnose_project_health(&input));
        }
        self.review_snapshot(session, cursor, |inner, browser, _| {
            let review = inner.store()?.file_review(session, browser, cursor)?;
            let versions = inner.store()?.versions(session, browser, cursor)?;
            let files: Vec<FileHealthEntry> = review
                .items
                .iter()
                .map(|item| FileHealthEntry {
                    record_id: item.id.clone(),
                    label: workbench_hub::sanitize_safety_rel_path(&item.path, "文件", &item.id),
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
                    label: workbench_hub::sanitize_safety_label(&group.name, "版本组", &group.id),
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
        project_id: Option<&str>,
    ) -> Result<OutputCheckResult> {
        let policy = OutputPolicy {
            allow_internal: !wire.exclude_internal.unwrap_or(true),
            allow_private: !wire.exclude_private.unwrap_or(true),
            strip_absolute_path: wire.strip_absolute_path.unwrap_or(true),
            strip_gps: wire.strip_gps.unwrap_or(true),
            strip_internal_notes: wire.strip_internal_notes.unwrap_or(true),
            require_final_only: false,
        };
        if cursor.is_empty() {
            let items = self.safety_hub_output_items(session, project_id)?;
            return Ok(check_all_output(&items, &policy, false));
        }
        if !self.cursor_has_initialized_project(session, cursor, project_id)? {
            let items = self.safety_hub_output_items(session, project_id)?;
            return Ok(check_all_output(&items, &policy, false));
        }
        self.review_snapshot(session, cursor, |inner, browser, _| {
            let review = inner.store()?.file_review(session, browser, cursor)?;
            let items: Vec<OutputItem> = review
                .items
                .iter()
                .filter(|item| item.available)
                .map(|item| OutputItem {
                    id: item.id.clone(),
                    label: workbench_hub::sanitize_safety_rel_path(&item.path, "文件", &item.id),
                    visibility: Visibility::Public,
                    references: Vec::new(),
                    authorized: true,
                    has_absolute_path: true,
                    has_gps: false,
                    has_internal_notes: false,
                    is_final: true,
                })
                .collect();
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

    pub fn safety_history_summary(
        &self,
        session: &str,
        cursor: &str,
        project_id: Option<&str>,
    ) -> Result<HistorySummary> {
        if cursor.is_empty() {
            let history = self.safety_hub_history(session, project_id)?;
            return Ok(HistorySummary {
                version: 1,
                edit_undo_count: 0,
                file_op_log_count: history.file_op_log_count,
                business_timeline_count: history.business_timeline_count,
            });
        }
        if !self.cursor_has_initialized_project(session, cursor, project_id)? {
            let history = self.safety_hub_history(session, project_id)?;
            return Ok(HistorySummary {
                version: 1,
                edit_undo_count: 0,
                file_op_log_count: history.file_op_log_count,
                business_timeline_count: history.business_timeline_count,
            });
        }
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
    use crate::session::workbench_hub::{
        HubCanvasFreeCard, HubCanvasLink, HubCanvasNodeMeta, HubCanvasTopic, HubProjectCanvasMeta,
        HubProjectCreateInput, HubWriteGuard,
    };
    use serde_json::json;
    use std::fs;
    use tempfile::tempdir;
    use weave_app::{health::HealthIssueKind, workspace::AccessMode};

    fn default_wire_policy() -> WireOutputGuardPolicy {
        WireOutputGuardPolicy {
            version: 1,
            exclude_private: Some(true),
            exclude_internal: Some(true),
            strip_absolute_path: Some(true),
            strip_gps: Some(true),
            strip_internal_notes: Some(true),
        }
    }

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

        let health = host.safety_health_check(&s, &page.cursor, None).unwrap();
        assert_eq!(health.version, 1);

        let guard = host
            .safety_output_guard_check(&s, &page.cursor, default_wire_policy(), None)
            .unwrap();
        assert!(guard.allowed);

        // 非空游标搭配不存在的 project_id 必须被拒绝，绝不绕过项目作用域
        assert!(host
            .safety_health_check(&s, &page.cursor, Some("missing-project-id"))
            .is_err());

        let trash = host.safety_trash_summary(&s).unwrap();
        assert!(!trash.can_delete);
        assert_eq!(trash.retention_days, 30);

        let history = host.safety_history_summary(&s, &page.cursor, None).unwrap();
        assert_eq!(history.business_timeline_count, 1);
    }

    #[test]
    fn safety_commands_work_in_hub_workspace_without_folder_cursor() {
        let home = tempdir().unwrap();
        let online_dir = tempdir().unwrap();
        let offline_parent = tempdir().unwrap();
        let offline_dir = offline_parent.path().join("外接盘图纸");
        fs::create_dir_all(&offline_dir).unwrap();
        let clean_dir = tempdir().unwrap();

        let host = Desktop::new(home.path().into());
        let s = host.current().unwrap().session;

        // 空工作台无目录游标时，三个子页均应正常返回且不报错
        let empty_health = host.safety_health_check(&s, "", None).unwrap();
        assert_eq!(empty_health.version, 1);
        assert!(empty_health.issues.is_empty());

        let empty_history = host.safety_history_summary(&s, "", None).unwrap();
        assert_eq!(empty_history.version, 1);
        assert_eq!(empty_history.edit_undo_count, 0);
        assert_eq!(empty_history.file_op_log_count, 0);
        assert_eq!(empty_history.business_timeline_count, 0);

        let empty_guard = host
            .safety_output_guard_check(&s, "", default_wire_policy(), None)
            .unwrap();
        assert_eq!(empty_guard.version, 1);
        assert!(empty_guard.allowed);

        // 纯空白游标不得被视作无游标工作台入口
        assert!(host.safety_health_check(&s, "   ", None).is_err());

        // 在工作台创建项目 A（故意含嵌入式绝对路径名称测试脱敏），关联在线与离线目录，添加坏引用与私密主题继承泄露
        let created_a = host
            .hub_project_create(
                &s,
                HubProjectCreateInput {
                    name: "附件位于 /tmp/customer/项目甲".into(),
                    notes: "内部备注".into(),
                    ..Default::default()
                },
            )
            .unwrap();
        let proj_a = created_a.projects[0].id.clone();
        host.hub_project_link_folder_path(&s, &proj_a, online_dir.path(), None)
            .unwrap();
        let linked = host
            .hub_project_link_folder_path(&s, &proj_a, &offline_dir, None)
            .unwrap();
        let mut meta = HubProjectCanvasMeta::default();
        meta.topics.push(HubCanvasTopic {
            id: "priv-topic".into(),
            name: "私密分组".into(),
            color: String::new(),
            item_keys: vec!["card:inherited-priv".into()],
        });
        meta.free_cards.push(HubCanvasFreeCard {
            id: "inherited-priv".into(),
            kind: "note".into(),
            title: "主题内卡片".into(),
            ..Default::default()
        });
        meta.free_cards.push(HubCanvasFreeCard {
            id: "broken-card".into(),
            kind: "note".into(),
            title: "资料来源 D:/客户资料/失联知识卡".into(),
            ref_knowledge_id: Some("missing-knowledge-id".into()),
            ..Default::default()
        });
        meta.node_styles.insert(
            "topic:priv-topic".into(),
            HubCanvasNodeMeta {
                visibility: Some(Visibility::Private),
                ..Default::default()
            },
        );
        // 项目主节点直接连线到继承自私密主题的卡片，必须触发私密引用泄露阻断
        meta.links.push(HubCanvasLink {
            id: "project-to-priv".into(),
            from_key: format!("project:{proj_a}"),
            to_key: "card:inherited-priv".into(),
            ..Default::default()
        });
        host.hub_project_canvas_meta_save(
            &s,
            &proj_a,
            meta,
            HubWriteGuard {
                space_id: linked.space_id.clone(),
                expected_revision: linked.revision,
                operation_id: Uuid::new_v4().to_string(),
            },
        )
        .unwrap();

        // 模拟外接盘目录离线
        fs::remove_dir_all(&offline_dir).unwrap();

        // 创建干净项目 B（仅在线目录、含公开节点 → 项目主节点连线，验证合法项目主节点连线不误拦截）
        let created_b = host
            .hub_project_create(
                &s,
                HubProjectCreateInput {
                    name: "项目乙".into(),
                    ..Default::default()
                },
            )
            .unwrap();
        let proj_b = created_b
            .projects
            .iter()
            .find(|p| p.name == "项目乙")
            .unwrap()
            .id
            .clone();
        let linked_b = host
            .hub_project_link_folder_path(&s, &proj_b, clean_dir.path(), None)
            .unwrap();
        let mut meta_b = HubProjectCanvasMeta::default();
        meta_b.free_cards.push(HubCanvasFreeCard {
            id: "pub-note".into(),
            kind: "note".into(),
            title: "公开摘要".into(),
            ..Default::default()
        });
        meta_b.links.push(HubCanvasLink {
            id: "note-to-project".into(),
            from_key: "card:pub-note".into(),
            to_key: format!("project:{proj_b}"),
            ..Default::default()
        });
        host.hub_project_canvas_meta_save(
            &s,
            &proj_b,
            meta_b,
            HubWriteGuard {
                space_id: linked_b.space_id.clone(),
                expected_revision: linked_b.revision,
                operation_id: Uuid::new_v4().to_string(),
            },
        )
        .unwrap();

        // 全空间健康检查：检出卷离线与坏引用，且绝不泄露任何本地绝对路径或路径形标题
        let health_all = host.safety_health_check(&s, "", None).unwrap();
        assert!(health_all
            .issues
            .iter()
            .any(|i| i.kind == HealthIssueKind::VolumeOffline));
        assert!(health_all
            .issues
            .iter()
            .any(|i| i.kind == HealthIssueKind::BrokenReference));
        assert!(!health_all
            .issues
            .iter()
            .any(|i| i.kind == HealthIssueKind::Missing));
        let offline_abs = offline_dir.to_string_lossy().to_string();
        for issue in &health_all.issues {
            assert!(!issue.label.contains(&offline_abs));
            assert!(!issue.label.contains("/tmp/customer"));
            assert!(!issue.label.contains("D:/客户资料"));
            assert!(!issue.target_id.contains(&offline_abs));
        }

        // 全空间输出隐私预检：检出项目主节点→私密主题继承卡片的私密泄露与离线来源阻断
        let guard_all = host
            .safety_output_guard_check(&s, "", default_wire_policy(), None)
            .unwrap();
        assert!(!guard_all.allowed);
        assert!(guard_all
            .blocked_reasons
            .iter()
            .any(|r| r == "PRIVATE_REFERENCE_LEAK"));
        assert!(guard_all
            .blocked_reasons
            .iter()
            .any(|r| r == "REVOKED_OR_UNKNOWN_SOURCE"));
        assert!(guard_all.excluded_count >= 1);

        // 全空间三类历史计数真实反映工作台时间线
        let history_all = host.safety_history_summary(&s, "", None).unwrap();
        assert!(history_all.business_timeline_count >= 2);

        // 按项目 B 过滤：聚焦干净项目，健康无异常、公开节点→项目主节点连线预检通过
        let health_b = host.safety_health_check(&s, "", Some(&proj_b)).unwrap();
        assert!(health_b.issues.is_empty());
        let guard_b = host
            .safety_output_guard_check(&s, "", default_wire_policy(), Some(&proj_b))
            .unwrap();
        assert!(guard_b.allowed);
        assert!(guard_b
            .stripped_metadata
            .iter()
            .any(|m| m == "absolutePath"));
        let history_b = host.safety_history_summary(&s, "", Some(&proj_b)).unwrap();
        assert_eq!(history_b.business_timeline_count, 1);

        // 不存在或空白 project_id 必须报错，绝不越界回退全空间
        for bad_pid in ["missing-project-id", "   ", ""] {
            assert!(host.safety_health_check(&s, "", Some(bad_pid)).is_err());
            assert!(host
                .safety_output_guard_check(&s, "", default_wire_policy(), Some(bad_pid))
                .is_err());
            assert!(host.safety_history_summary(&s, "", Some(bad_pid)).is_err());
        }

        // 过期或伪造的非空 cursor 必须报错不吞错
        assert!(host
            .safety_health_check(&s, "stale-cursor-id", None)
            .is_err());
        assert!(host
            .safety_history_summary(&s, "stale-cursor-id", None)
            .is_err());
        assert!(host
            .safety_output_guard_check(&s, "stale-cursor-id", default_wire_policy(), None)
            .is_err());

        // 过期会话必须拒绝并返回 StaleSession
        assert!(matches!(
            host.safety_health_check("expired-session", "", None),
            Err(Error::Workspace(WorkspaceError::StaleSession))
        ));
        assert!(matches!(
            host.safety_history_summary("expired-session", "", None),
            Err(Error::Workspace(WorkspaceError::StaleSession))
        ));
        assert!(matches!(
            host.safety_output_guard_check("expired-session", "", default_wire_policy(), None),
            Err(Error::Workspace(WorkspaceError::StaleSession))
        ));
    }

    #[test]
    fn safety_commands_fallback_cleanly_for_uninitialized_folder_and_reject_corrupted_project() {
        let home = tempdir().unwrap();
        let uninit_root = tempdir().unwrap();
        fs::write(uninit_root.path().join("只读原件.txt"), b"keep-untouched").unwrap();

        let host = Desktop::new(home.path().into());
        let s = host.current().unwrap().session;
        let page = host
            .selected(&s, host.begin(&s).unwrap(), Some(uninit_root.path()))
            .unwrap()
            .unwrap();

        // 未调用 project_save：浏览模式不得初始化项目，且安全中心三项查询应正常返回
        let health = host.safety_health_check(&s, &page.cursor, None).unwrap();
        assert_eq!(health.version, 1);
        let history = host.safety_history_summary(&s, &page.cursor, None).unwrap();
        assert_eq!(history.version, 1);
        let guard = host
            .safety_output_guard_check(&s, &page.cursor, default_wire_policy(), None)
            .unwrap();
        assert_eq!(guard.version, 1);
        assert!(guard.allowed);

        // 确认未向用户目录写入 .folderweave 且原件未改动
        assert!(!uninit_root.path().join(".folderweave").exists());
        assert_eq!(
            fs::read(uninit_root.path().join("只读原件.txt")).unwrap(),
            b"keep-untouched"
        );

        // 构造已损坏的 .folderweave/project.json：绝不可回退 Hub 假装健康通过
        let corrupt_root = tempdir().unwrap();
        fs::create_dir_all(corrupt_root.path().join(".folderweave")).unwrap();
        fs::write(
            corrupt_root.path().join(".folderweave/project.json"),
            b"{broken-json",
        )
        .unwrap();
        let corrupt_page = host
            .selected(&s, host.begin(&s).unwrap(), Some(corrupt_root.path()))
            .unwrap()
            .unwrap();
        assert!(host
            .safety_health_check(&s, &corrupt_page.cursor, None)
            .is_err());
        assert!(host
            .safety_history_summary(&s, &corrupt_page.cursor, None)
            .is_err());
        assert!(host
            .safety_output_guard_check(&s, &corrupt_page.cursor, default_wire_policy(), None)
            .is_err());
    }

    #[test]
    fn safety_hub_readonly_checks_do_not_create_backups_or_modify_state() {
        let home = tempdir().unwrap();
        let host = Desktop::new(home.path().into());
        let initial = host.current().unwrap();
        let ro = host
            .change(|store| store.set_mode(&initial.session, AccessMode::ReadOnly))
            .unwrap();

        let health = host.safety_health_check(&ro.session, "", None).unwrap();
        let history = host.safety_history_summary(&ro.session, "", None).unwrap();
        let guard = host
            .safety_output_guard_check(&ro.session, "", default_wire_policy(), None)
            .unwrap();
        assert_eq!(health.version, 1);
        assert_eq!(history.version, 1);
        assert_eq!(guard.version, 1);

        // 确认纯只读查询未触发自动备份目录或文件写入
        let backups_dir = home.path().join("hub-backups");
        assert!(!backups_dir.exists());
    }

    #[test]
    fn safety_hub_verifies_folder_references_legacy_paths_and_cross_form_privacy() {
        use crate::session::workbench_hub::targets::{HubTargetQuery, Selector, TargetKind};

        let home = tempdir().unwrap();
        let root = tempdir().unwrap();
        fs::create_dir_all(root.path().join("图纸子目录")).unwrap();
        fs::write(root.path().join("图纸子目录/总平图.txt"), b"plan-v1").unwrap();
        fs::write(root.path().join("旧引用附件.txt"), b"legacy-v1").unwrap();

        let host = Desktop::new(home.path().into());
        let s = host.current().unwrap().session;

        let created = host
            .hub_project_create(
                &s,
                HubProjectCreateInput {
                    name: "引用核验项目".into(),
                    ..Default::default()
                },
            )
            .unwrap();
        let project_id = created.projects[0].id.clone();
        let linked = host
            .hub_project_link_folder_path(&s, &project_id, root.path(), None)
            .unwrap();
        let folder_id = linked.projects[0].folders[0].id.clone();

        // 通过真实目标解析获取根目录、子目录与文件的稳定 ID
        let root_target = host
            .hub_target_resolve(
                &s,
                HubTargetQuery {
                    space_id: linked.space_id.clone(),
                    project_id: project_id.clone(),
                    folder_id: folder_id.clone(),
                    expected_revision: linked.revision,
                    kind: TargetKind::Folder,
                    selector: Selector::Entry { rel_path: vec![] },
                },
            )
            .unwrap();
        let sub_target = host
            .hub_target_resolve(
                &s,
                HubTargetQuery {
                    space_id: linked.space_id.clone(),
                    project_id: project_id.clone(),
                    folder_id: folder_id.clone(),
                    expected_revision: linked.revision,
                    kind: TargetKind::Folder,
                    selector: Selector::Entry {
                        rel_path: vec!["图纸子目录".into()],
                    },
                },
            )
            .unwrap();
        let file_target = host
            .hub_target_resolve(
                &s,
                HubTargetQuery {
                    space_id: linked.space_id.clone(),
                    project_id: project_id.clone(),
                    folder_id: folder_id.clone(),
                    expected_revision: linked.revision,
                    kind: TargetKind::File,
                    selector: Selector::Entry {
                        rel_path: vec!["旧引用附件.txt".into()],
                    },
                },
            )
            .unwrap();

        // 1) 正常根目录引用 + 子目录引用 + 有效旧路径引用：健康检查应无异常且输出预检通过
        let clean_meta: HubProjectCanvasMeta = serde_json::from_value(json!({
            "freeCards": [
                {
                    "id": "ref-root",
                    "kind": "reference",
                    "reference": {
                        "spaceId": linked.space_id,
                        "projectId": project_id,
                        "folderId": folder_id,
                        "kind": "folder",
                        "stableId": root_target.stable_id,
                        "catalogRevision": root_target.catalog_revision
                    }
                },
                {
                    "id": "ref-sub",
                    "kind": "reference",
                    "reference": {
                        "spaceId": linked.space_id,
                        "projectId": project_id,
                        "folderId": folder_id,
                        "kind": "folder",
                        "stableId": sub_target.stable_id,
                        "catalogRevision": sub_target.catalog_revision
                    }
                },
                {
                    "id": "legacy-ref",
                    "kind": "note",
                    "title": "旧版路径卡片",
                    "refFolderId": folder_id,
                    "refRelPath": ["旧引用附件.txt"]
                }
            ]
        }))
        .unwrap();
        let saved = host
            .hub_project_canvas_meta_save(
                &s,
                &project_id,
                clean_meta,
                HubWriteGuard {
                    space_id: linked.space_id.clone(),
                    expected_revision: linked.revision,
                    operation_id: Uuid::new_v4().to_string(),
                },
            )
            .unwrap();

        let health_ok = host.safety_health_check(&s, "", Some(&project_id)).unwrap();
        assert!(health_ok.issues.is_empty());
        let guard_ok = host
            .safety_output_guard_check(&s, "", default_wire_policy(), Some(&project_id))
            .unwrap();
        assert!(guard_ok.allowed);

        // 2) 新旧同源私密传播：旧路径卡片标为 Private，公开节点引用同一文件的新版 stableId 引用卡，必须阻断泄露
        let cross_form_meta: HubProjectCanvasMeta = serde_json::from_value(json!({
            "freeCards": [
                {
                    "id": "legacy-priv",
                    "kind": "note",
                    "title": "旧版私密卡片",
                    "refFolderId": folder_id,
                    "refRelPath": ["旧引用附件.txt"]
                },
                {
                    "id": "new-ref-same-file",
                    "kind": "reference",
                    "reference": {
                        "spaceId": linked.space_id,
                        "projectId": project_id,
                        "folderId": folder_id,
                        "kind": "file",
                        "stableId": file_target.stable_id,
                        "catalogRevision": file_target.catalog_revision
                    }
                },
                {
                    "id": "pub-entry",
                    "kind": "note",
                    "title": "对外入口"
                }
            ],
            "nodeStyles": {
                "card:legacy-priv": {
                    "visibility": "private"
                }
            },
            "links": [
                {
                    "id": "cross-leak",
                    "fromKey": "card:pub-entry",
                    "toKey": "card:new-ref-same-file"
                }
            ]
        }))
        .unwrap();
        host.hub_project_canvas_meta_save(
            &s,
            &project_id,
            cross_form_meta,
            HubWriteGuard {
                space_id: saved.space_id.clone(),
                expected_revision: saved.revision,
                operation_id: Uuid::new_v4().to_string(),
            },
        )
        .unwrap();

        let guard_leak = host
            .safety_output_guard_check(&s, "", default_wire_policy(), Some(&project_id))
            .unwrap();
        assert!(!guard_leak.allowed);
        assert!(guard_leak
            .blocked_reasons
            .iter()
            .any(|r| r == "PRIVATE_REFERENCE_LEAK"));

        // 3) 保留在线目录但删除旧路径指向的文件：健康检查必须准确报告 card:legacy-priv 坏引用
        fs::remove_file(root.path().join("旧引用附件.txt")).unwrap();
        let health_broken = host.safety_health_check(&s, "", Some(&project_id)).unwrap();
        assert!(health_broken.issues.iter().any(|i| {
            i.kind == HealthIssueKind::BrokenReference && i.target_id == "card:legacy-priv"
        }));
    }

    #[test]
    fn safety_hub_propagates_privacy_across_upgraded_aliases_and_private_root_dir() {
        use crate::session::workbench_hub::targets::{HubTargetQuery, Selector, TargetKind};

        let home_a = tempdir().unwrap();
        let home_b = tempdir().unwrap();
        let shared_dir = tempdir().unwrap();
        fs::write(shared_dir.path().join("合同.txt"), b"contract-v1").unwrap();

        let host_a = Desktop::new(home_a.path().into());
        let s_a = host_a.current().unwrap().session;
        let created = host_a
            .hub_project_create(
                &s_a,
                HubProjectCreateInput {
                    name: "别名隐私项目".into(),
                    ..Default::default()
                },
            )
            .unwrap();
        let project_id = created.projects[0].id.clone();
        let linked = host_a
            .hub_project_link_folder_path(&s_a, &project_id, shared_dir.path(), None)
            .unwrap();
        let folder_id = linked.projects[0].folders[0].id.clone();

        // 1) 在目录尚未初始化为旧项目时获取原始稳定 ID
        let old_target = host_a
            .hub_target_resolve(
                &s_a,
                HubTargetQuery {
                    space_id: linked.space_id.clone(),
                    project_id: project_id.clone(),
                    folder_id: folder_id.clone(),
                    expected_revision: linked.revision,
                    kind: TargetKind::File,
                    selector: Selector::Entry {
                        rel_path: vec!["合同.txt".into()],
                    },
                },
            )
            .unwrap();

        // 保存引用旧稳定 ID 的公开卡片，同时将根目录设为 Private，公开节点连向旧卡片
        let meta: HubProjectCanvasMeta = serde_json::from_value(json!({
            "freeCards": [
                {
                    "id": "old-alias-ref",
                    "kind": "reference",
                    "reference": {
                        "spaceId": linked.space_id,
                        "projectId": project_id,
                        "folderId": folder_id,
                        "kind": "file",
                        "stableId": old_target.stable_id,
                        "catalogRevision": old_target.catalog_revision
                    }
                },
                {
                    "id": "public-hub-note",
                    "kind": "note",
                    "title": "公开说明"
                }
            ],
            "nodeStyles": {
                format!("folder:{folder_id}"): {
                    "visibility": "private"
                }
            },
            "links": [
                {
                    "id": "leak-via-alias",
                    "fromKey": "card:public-hub-note",
                    "toKey": "card:old-alias-ref"
                }
            ]
        }))
        .unwrap();
        host_a
            .hub_project_canvas_meta_save(
                &s_a,
                &project_id,
                meta,
                HubWriteGuard {
                    space_id: linked.space_id.clone(),
                    expected_revision: linked.revision,
                    operation_id: Uuid::new_v4().to_string(),
                },
            )
            .unwrap();

        // 2) 独立工作空间 B 将同一目录初始化为项目并为「合同.txt」建立项目标签绑定，真实触发稳定 ID 升级与历史别名
        {
            use weave_app::metadata::Scope;
            let host_b = Desktop::new(home_b.path().into());
            let s_b = &host_b.current().unwrap().session;
            let page_b = host_b
                .selected(s_b, host_b.begin(s_b).unwrap(), Some(shared_dir.path()))
                .unwrap()
                .unwrap();
            let cursor_b = &page_b.cursor;
            host_b
                .project_save(s_b, cursor_b, "升级目录", StorageHint::Project, false)
                .unwrap();
            let view_b = host_b.catalog(s_b, cursor_b, None).unwrap().unwrap();
            let ids: Vec<_> = view_b
                .records
                .iter()
                .filter(|entry| entry.path == ["合同.txt"])
                .map(|entry| entry.id.clone())
                .collect();
            assert!(!ids.is_empty());
            let apply_meta = |action: serde_json::Value| {
                let current = host_b
                    .metadata(s_b, cursor_b, Scope::Project)
                    .unwrap()
                    .data
                    .unwrap();
                let edit = serde_json::from_value(json!({
                    "version": 1,
                    "revision": current.revision,
                    "scope": "project",
                    "confirmed": true,
                    "action": action
                }))
                .unwrap();
                host_b
                    .apply_metadata(s_b, cursor_b, &view_b.revision, edit)
                    .unwrap()
                    .data
                    .unwrap()
            };
            let tags = apply_meta(json!({
                "op": "createTag",
                "name": "跨空间登记",
                "icon": "flag",
                "color": "#445566",
                "parentId": null
            }));
            apply_meta(json!({
                "op": "tag",
                "tagIds": [tags.tags[0].id],
                "recordIds": ids,
                "remove": false
            }));
        }

        // 确认文件当前稳定 ID 确实已升级，与画布中保留的旧稳定 ID 不同
        let latest_a = host_a.hub_state_read(&s_a).unwrap();
        let current_target = host_a
            .hub_target_resolve(
                &s_a,
                HubTargetQuery {
                    space_id: latest_a.space_id.clone(),
                    project_id: project_id.clone(),
                    folder_id: folder_id.clone(),
                    expected_revision: latest_a.revision,
                    kind: TargetKind::File,
                    selector: Selector::Entry {
                        rel_path: vec!["合同.txt".into()],
                    },
                },
            )
            .unwrap();
        assert_ne!(old_target.stable_id, current_target.stable_id);

        // 3) 回到 A：旧稳定 ID 通过历史别名核验，不误报坏引用；同时继承私密根目录限制，准确阻断泄露
        let health = host_a
            .safety_health_check(&s_a, "", Some(&project_id))
            .unwrap();
        assert!(
            health.issues.is_empty(),
            "unexpected health issues: {:?}",
            health.issues
        );
        let guard = host_a
            .safety_output_guard_check(&s_a, "", default_wire_policy(), Some(&project_id))
            .unwrap();
        assert!(!guard.allowed);
        assert!(guard
            .blocked_reasons
            .iter()
            .any(|reason| reason == "PRIVATE_REFERENCE_LEAK"));
    }
}
