//! C13 区分三类历史（Q148）与 C14 共享卷写权边界（Q17、Q22、Q29）。
//!
//! 1. `HistoryLedger` 严格隔离编辑撤销、文件操作日志与业务时间线，三者独立生命周期、互不污染；
//! 2. `SharedVolumeGuard` 按卷排他锁能力与单调写权代次 `generation` 校验提交，旧代次或未验证卷始终只读。

use super::now_ms;
use crate::project::ProjectError;
use serde::{Deserialize, Serialize};

pub const HISTORY_SUMMARY_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EditActionKind {
    NodeMove,
    NodeStyle,
    EdgeStyle,
    CanvasViewport,
    NoteEdit,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditHistoryEntry {
    pub id: String,
    pub canvas_id: String,
    pub action: EditActionKind,
    pub target_node_id: String,
    pub summary: String,
    pub created_at_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FileOpKind {
    Create,
    Rename,
    BatchRename,
    Copy,
    Move,
    Trash,
    Restore,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileOpHistoryEntry {
    pub operation_id: String,
    pub record_id: String,
    pub kind: FileOpKind,
    pub from_path: Option<Vec<String>>,
    pub to_path: Option<Vec<String>>,
    pub reverse_info: String,
    pub reversible: bool,
    pub created_at_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BusinessEventKind {
    ProjectCreated,
    FinalVersionChanged,
    ReviewSubmitted,
    ReviewResolved,
    DeliveryExported,
    ProjectArchived,
    ManualMilestone,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BusinessEvent {
    pub id: String,
    pub kind: BusinessEventKind,
    pub target_id: String,
    pub summary: String,
    pub created_at_ms: u64,
}

/// 候选活动输入，用于在统一入口过滤日常点击、节点拖动与样式微调，防止污染业务时间线。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CandidateActivity {
    Business(BusinessEvent),
    RoutineClick { target_id: String },
    NodeDrag { canvas_id: String, node_id: String },
    StyleTweak { canvas_id: String, node_id: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistorySummary {
    pub version: u32,
    pub edit_undo_count: usize,
    pub file_op_log_count: usize,
    pub business_timeline_count: usize,
}

/// 严格隔离的三类历史容器：
/// - `edit_undo`：画布位置拖动/样式编辑撤销栈，绝不写入业务时间线；
/// - `file_ops`：改名/移动/复制/回收等可恢复磁盘操作日志，保留 `record_id` 与反向信息；
/// - `business_timeline`：仅记录建档、定稿切换、审查、交付、归档等业务事件。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryLedger {
    pub edit_undo: Vec<EditHistoryEntry>,
    pub file_ops: Vec<FileOpHistoryEntry>,
    pub business_timeline: Vec<BusinessEvent>,
}

impl HistoryLedger {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_edit_undo(&mut self, entry: EditHistoryEntry) {
        self.edit_undo.push(entry);
    }

    pub fn pop_edit_undo(&mut self) -> Option<EditHistoryEntry> {
        self.edit_undo.pop()
    }

    pub fn clear_edit_undo(&mut self) {
        self.edit_undo.clear();
    }

    pub fn record_file_op(&mut self, entry: FileOpHistoryEntry) {
        self.file_ops.push(entry);
    }

    pub fn record_business_event(&mut self, event: BusinessEvent) {
        self.business_timeline.push(event);
    }

    /// 过滤非业务交互事件（普通点击、节点拖动、样式调整），仅允许真实业务事件进入业务时间线。
    pub fn ingest_business_activity(&mut self, candidate: CandidateActivity) -> bool {
        match candidate {
            CandidateActivity::Business(event) => {
                self.business_timeline.push(event);
                true
            }
            CandidateActivity::RoutineClick { .. }
            | CandidateActivity::NodeDrag { .. }
            | CandidateActivity::StyleTweak { .. } => false,
        }
    }

    pub fn summary(&self) -> HistorySummary {
        HistorySummary {
            version: HISTORY_SUMMARY_VERSION,
            edit_undo_count: self.edit_undo.len(),
            file_op_log_count: self.file_ops.len(),
            business_timeline_count: self.business_timeline.len(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VolumeLockCapability {
    /// 经独立发布点验证的排他锁与原子发布能力。
    VerifiedExclusive,
    /// 未验证排他锁或原子重命名（如网络挂载 NAS/SMB、U 盘），默认只读。
    Unverified,
    /// 介质明确只读。
    ReadOnlyMedium,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteGrant {
    pub holder: String,
    pub generation: u64,
    pub acquired_at_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedVolumeStatus {
    pub volume_id: String,
    pub capability: VolumeLockCapability,
    pub writable: bool,
    pub current_generation: u64,
    pub active_holder: Option<String>,
    pub capability_gap: Option<String>,
}

/// C14 共享卷写权代次与排他锁能力守卫。
#[derive(Clone, Debug)]
pub struct SharedVolumeGuard {
    volume_id: String,
    capability: VolumeLockCapability,
    capability_gap: Option<String>,
    current_generation: u64,
    active_grant: Option<WriteGrant>,
}

impl SharedVolumeGuard {
    pub fn new(
        volume_id: impl Into<String>,
        capability: VolumeLockCapability,
        capability_gap: Option<String>,
    ) -> Self {
        let gap = match capability {
            VolumeLockCapability::VerifiedExclusive => None,
            VolumeLockCapability::Unverified => Some(capability_gap.unwrap_or_else(|| {
                "当前共享卷未通过排他锁与原子发布验证，系统强制保持只读".to_owned()
            })),
            VolumeLockCapability::ReadOnlyMedium => Some(
                capability_gap
                    .unwrap_or_else(|| "当前存储介质为只读卷，不具备排他写入条件".to_owned()),
            ),
        };
        Self {
            volume_id: volume_id.into(),
            capability,
            capability_gap: gap,
            current_generation: 0,
            active_grant: None,
        }
    }

    pub fn is_writable(&self) -> bool {
        self.capability == VolumeLockCapability::VerifiedExclusive
    }

    pub fn capability_gap(&self) -> Option<&str> {
        self.capability_gap.as_deref()
    }

    pub fn current_generation(&self) -> u64 {
        self.current_generation
    }

    pub fn status(&self) -> SharedVolumeStatus {
        SharedVolumeStatus {
            volume_id: self.volume_id.clone(),
            capability: self.capability,
            writable: self.is_writable(),
            current_generation: self.current_generation,
            active_holder: self.active_grant.as_ref().map(|g| g.holder.clone()),
            capability_gap: self.capability_gap.clone(),
        }
    }

    /// 申请单写者排他写权并递增代次；未验证卷或已有其他编辑者时拒绝并返回 `ReadOnly`。
    pub fn acquire_write_grant(&mut self, holder: &str) -> Result<WriteGrant, ProjectError> {
        if !self.is_writable() {
            return Err(ProjectError::ReadOnly);
        }
        let trimmed = holder.trim();
        if trimmed.is_empty() {
            return Err(ProjectError::InvalidName);
        }
        if self.active_grant.is_some() {
            return Err(ProjectError::ReadOnly);
        }
        self.current_generation = self.current_generation.saturating_add(1);
        let grant = WriteGrant {
            holder: trimmed.to_owned(),
            generation: self.current_generation,
            acquired_at_ms: now_ms(),
        };
        self.active_grant = Some(grant.clone());
        Ok(grant)
    }

    /// 显式释放当前写权；过期或非持有者凭据返回 `ReadOnly`。
    pub fn release_write_grant(&mut self, grant: &WriteGrant) -> Result<(), ProjectError> {
        self.validate_commit(grant)?;
        self.active_grant = None;
        Ok(())
    }

    /// 异常断线后由新客户端接管写权：推进代次使旧客户端所有后续提交立即失效。
    pub fn reclaim_after_disconnect(
        &mut self,
        new_holder: &str,
    ) -> Result<WriteGrant, ProjectError> {
        if !self.is_writable() {
            return Err(ProjectError::ReadOnly);
        }
        let trimmed = new_holder.trim();
        if trimmed.is_empty() {
            return Err(ProjectError::InvalidName);
        }
        self.current_generation = self.current_generation.saturating_add(1);
        let grant = WriteGrant {
            holder: trimmed.to_owned(),
            generation: self.current_generation,
            acquired_at_ms: now_ms(),
        };
        self.active_grant = Some(grant.clone());
        Ok(grant)
    }

    /// 校验提交时的写权代次与排他条件；旧代次客户端提交一律返回 `Err(ProjectError::ReadOnly)`。
    pub fn validate_commit(&self, grant: &WriteGrant) -> Result<(), ProjectError> {
        if !self.is_writable() {
            return Err(ProjectError::ReadOnly);
        }
        let Some(active) = &self.active_grant else {
            return Err(ProjectError::ReadOnly);
        };
        if active.generation != self.current_generation
            || grant.generation != self.current_generation
            || grant.holder != active.holder
        {
            return Err(ProjectError::ReadOnly);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn isolates_three_histories_and_matches_safety_v1_contract() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../../tests/safety-v1.json")).unwrap();
        let mut ledger = HistoryLedger::new();

        // 2 条编辑撤销（画布拖动与样式调整）——绝不进入业务时间线
        ledger.record_edit_undo(EditHistoryEntry {
            id: "e1".into(),
            canvas_id: "c1".into(),
            action: EditActionKind::NodeMove,
            target_node_id: "n1".into(),
            summary: "拖动节点到 (120, 80)".into(),
            created_at_ms: 1000,
        });
        ledger.record_edit_undo(EditHistoryEntry {
            id: "e2".into(),
            canvas_id: "c1".into(),
            action: EditActionKind::NodeStyle,
            target_node_id: "n1".into(),
            summary: "调整节点边框色".into(),
            created_at_ms: 1001,
        });

        // 1 条文件操作日志
        ledger.record_file_op(FileOpHistoryEntry {
            operation_id: "op-1".into(),
            record_id: "rec-1".into(),
            kind: FileOpKind::Rename,
            from_path: Some(vec!["草稿.pdf".into()]),
            to_path: Some(vec!["方案_v1.pdf".into()]),
            reverse_info: "rename:方案_v1.pdf->草稿.pdf".into(),
            reversible: true,
            created_at_ms: 1002,
        });

        // 日常点击与拖动被业务时间线严格过滤
        assert!(
            !ledger.ingest_business_activity(CandidateActivity::RoutineClick {
                target_id: "n1".into(),
            })
        );
        assert!(
            !ledger.ingest_business_activity(CandidateActivity::NodeDrag {
                canvas_id: "c1".into(),
                node_id: "n1".into(),
            })
        );
        assert!(
            !ledger.ingest_business_activity(CandidateActivity::StyleTweak {
                canvas_id: "c1".into(),
                node_id: "n1".into(),
            })
        );

        // 3 条真实业务事件
        for (id, kind, summary) in [
            ("b1", BusinessEventKind::ProjectCreated, "初始化项目"),
            ("b2", BusinessEventKind::FinalVersionChanged, "切换当前定稿"),
            ("b3", BusinessEventKind::DeliveryExported, "导出客户交付包"),
        ] {
            assert!(
                ledger.ingest_business_activity(CandidateActivity::Business(BusinessEvent {
                    id: id.into(),
                    kind,
                    target_id: "p1".into(),
                    summary: summary.into(),
                    created_at_ms: 2000,
                }))
            );
        }

        let summary = ledger.summary();
        assert_eq!(
            serde_json::to_value(&summary).unwrap(),
            fixture["histories"]
        );

        // 清空编辑撤销不影响文件操作日志与业务时间线
        ledger.clear_edit_undo();
        assert_eq!(ledger.summary().edit_undo_count, 0);
        assert_eq!(ledger.summary().file_op_log_count, 1);
        assert_eq!(ledger.summary().business_timeline_count, 3);
    }

    #[test]
    fn shared_volume_guard_rejects_stale_generation_and_unverified_volumes() {
        // 1. 不具备排他锁条件的共享卷始终只读，并附带清晰能力缺口说明
        let mut unverified =
            SharedVolumeGuard::new("nas-smb-01", VolumeLockCapability::Unverified, None);
        assert!(!unverified.is_writable());
        assert!(unverified.capability_gap().is_some());
        assert!(unverified.capability_gap().unwrap().contains("排他锁"));
        assert_eq!(
            unverified.acquire_write_grant("client-a").unwrap_err(),
            ProjectError::ReadOnly
        );

        // 2. 已验证卷单写多读 + 代次递增防旧代次提交
        let mut verified =
            SharedVolumeGuard::new("local-apfs", VolumeLockCapability::VerifiedExclusive, None);
        assert!(verified.is_writable());
        assert_eq!(verified.capability_gap(), None);

        let grant_a = verified.acquire_write_grant("client-a").unwrap();
        assert_eq!(grant_a.generation, 1);
        assert!(verified.validate_commit(&grant_a).is_ok());

        // 已有活跃编辑者时，第二客户端申请被拒
        assert_eq!(
            verified.acquire_write_grant("client-b").unwrap_err(),
            ProjectError::ReadOnly
        );

        // 异常断线后由 client-b 接管写权，代次推进至 2
        let grant_b = verified.reclaim_after_disconnect("client-b").unwrap();
        assert_eq!(grant_b.generation, 2);
        assert!(verified.validate_commit(&grant_b).is_ok());

        // 旧代次 client-a 后续提交必须返回 Err(ProjectError::ReadOnly)
        assert_eq!(
            verified.validate_commit(&grant_a).unwrap_err(),
            ProjectError::ReadOnly
        );
        assert_eq!(
            verified.release_write_grant(&grant_a).unwrap_err(),
            ProjectError::ReadOnly
        );

        // 活跃编辑者正常释放后，其凭据也不可再提交
        verified.release_write_grant(&grant_b).unwrap();
        assert_eq!(
            verified.validate_commit(&grant_b).unwrap_err(),
            ProjectError::ReadOnly
        );
    }
}
