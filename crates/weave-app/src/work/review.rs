//! F06 发起送审并整改与 F07 复审及过程时间线（Q92、Q93、Q148）。
//!
//! 关键业务红线：
//! 1. 严格意见状态机：`Raised → Pending → InProgress → PendingReview → Resolved | Returned`，
//!    `Returned → InProgress`；任何非法跳转直接报错 `ProjectError::OpConflict`。
//! 2. 送审固定 `submitted_snapshot_id` 与意见 `anchor_record_id`；版本组切换定稿后，旧意见依然
//!    牢牢指向原送审快照，绝不漂移。
//! 3. 批量转待办按 `(comment_id, action_key)` 幂等去重。
//! 4. 完成关联工作项绝不自动把审查意见改为 `Resolved`，必须由评审人显式复审通过。
//! 5. 过程时间线仅记录业务关键事件与手动补录事件，屏蔽普通点击/平移/选区噪声。

use crate::project::ProjectError;
use crate::work::tasks::{
    EvidenceSourceKind, EvidenceWorkItemRequest, Priority, WorkItemKind, WorkStore,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const REVIEW_SESSION_VERSION: u32 = 1;

/// 审查意见严格状态机（Q92）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CommentStatus {
    Raised,
    Pending,
    InProgress,
    PendingReview,
    Resolved,
    Returned,
}

impl CommentStatus {
    /// 判断 `self -> next` 是否符合 Q92 合法状态迁移。
    pub fn can_transition_to(self, next: Self) -> bool {
        matches!(
            (self, next),
            (Self::Raised, Self::Pending)
                | (Self::Pending, Self::InProgress)
                | (Self::InProgress, Self::PendingReview)
                | (Self::PendingReview, Self::Resolved)
                | (Self::PendingReview, Self::Returned)
                | (Self::Returned, Self::InProgress)
        )
    }
}

/// 评审人复审结论。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReviewDecision {
    Approve,
    Return,
}

/// 审查参与人员及角色（引用本地通讯录，不联网发送）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewParticipant {
    pub contact_id: String,
    pub name: String,
    pub role: String,
}

/// 审查意见单轮处理/复审历史，支持每轮退回与再整改完整回查。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewRound {
    pub round: u32,
    pub from_status: CommentStatus,
    pub to_status: CommentStatus,
    pub actor: String,
    pub reply_text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<String>,
    pub at_ms: u64,
}

/// 单条审查意见（严格对齐 `tests/templates-work-v1.json#reviewSession.comments[]`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewComment {
    pub id: String,
    pub status: CommentStatus,
    pub original_text: String,
    pub anchor_record_id: String,
    pub linked_task_ids: Vec<String>,
    /// 意见自身绑定的送审快照（缺省继承场次 `submitted_snapshot_id`），切换定稿绝不改写。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_snapshot_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_location: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee_contact_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_date: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rounds: Vec<ReviewRound>,
}

/// 审查场次（严格对齐 `tests/templates-work-v1.json#reviewSession`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewSession {
    pub version: u32,
    pub id: String,
    pub title: String,
    pub stage: String,
    pub submitted_snapshot_id: String,
    pub comments: Vec<ReviewComment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub participants: Vec<ReviewParticipant>,
}

/// 版本组当前定稿状态（用于演示/校验：切换定稿绝不漂移已有送审依据）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionGroupRef {
    pub group_id: String,
    pub current_final_snapshot_id: String,
}

/// 批量转待办结果摘要。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchConvertResult {
    pub created_task_ids: Vec<String>,
    pub reused_task_ids: Vec<String>,
}

impl ReviewSession {
    /// 创建新审查场次并永久锁定 `submitted_snapshot_id`。
    pub fn new(
        title: impl Into<String>,
        stage: impl Into<String>,
        submitted_snapshot_id: impl Into<String>,
    ) -> Result<Self, ProjectError> {
        let title = title.into();
        let stage = stage.into();
        let snap = submitted_snapshot_id.into();
        if title.trim().is_empty() || stage.trim().is_empty() || snap.trim().is_empty() {
            return Err(ProjectError::InvalidMetadata);
        }
        Ok(Self {
            version: REVIEW_SESSION_VERSION,
            id: Uuid::new_v4().to_string(),
            title: title.trim().to_owned(),
            stage: stage.trim().to_owned(),
            submitted_snapshot_id: snap.trim().to_owned(),
            comments: Vec::new(),
            review_type: None,
            location: None,
            scheduled_at_ms: None,
            project_id: None,
            participants: Vec::new(),
        })
    }

    /// 登记一条审查意见，初始状态为 `Raised`，并锁定原送审快照与图纸/文件锚点。
    pub fn add_comment(
        &mut self,
        original_text: impl Into<String>,
        anchor_record_id: impl Into<String>,
        anchor_location: Option<String>,
        assignee_contact_id: Option<String>,
        due_date: Option<String>,
    ) -> Result<&ReviewComment, ProjectError> {
        let text = original_text.into();
        let anchor = anchor_record_id.into();
        if text.trim().is_empty() || anchor.trim().is_empty() {
            return Err(ProjectError::InvalidMetadata);
        }
        let comment = ReviewComment {
            id: Uuid::new_v4().to_string(),
            status: CommentStatus::Raised,
            original_text: text.trim().to_owned(),
            anchor_record_id: anchor.trim().to_owned(),
            linked_task_ids: Vec::new(),
            pinned_snapshot_id: Some(self.submitted_snapshot_id.clone()),
            anchor_location,
            assignee_contact_id,
            due_date,
            rounds: Vec::new(),
        };
        self.comments.push(comment);
        self.comments.last().ok_or(ProjectError::StorageError)
    }

    pub fn comment(&self, comment_id: &str) -> Option<&ReviewComment> {
        self.comments.iter().find(|c| c.id == comment_id)
    }

    /// 返回指定意见永久锁定的送审快照 ID。
    /// 即使所属版本组后续切换了最新定稿（`VersionGroupRef.current_final_snapshot_id` 变化），
    /// 旧意见依然返回原送审版 `submitted_snapshot_id`，绝不漂移。
    pub fn comment_basis_snapshot_id(&self, comment_id: &str) -> Result<&str, ProjectError> {
        let comment = self
            .comment(comment_id)
            .ok_or(ProjectError::InvalidMetadata)?;
        Ok(comment
            .pinned_snapshot_id
            .as_deref()
            .unwrap_or(&self.submitted_snapshot_id))
    }

    /// 按状态机规则推进意见状态并记录本轮回复与附件历史；非法跳转返回 `ProjectError::OpConflict`。
    pub fn transition_comment(
        &mut self,
        comment_id: &str,
        next: CommentStatus,
        actor: impl Into<String>,
        reply_text: impl Into<String>,
        attachments: Vec<String>,
        at_ms: u64,
    ) -> Result<&ReviewComment, ProjectError> {
        let actor = actor.into();
        if actor.trim().is_empty() {
            return Err(ProjectError::InvalidMetadata);
        }
        let comment = self
            .comments
            .iter_mut()
            .find(|c| c.id == comment_id)
            .ok_or(ProjectError::InvalidMetadata)?;
        if !comment.status.can_transition_to(next) {
            return Err(ProjectError::OpConflict);
        }
        let from_status = comment.status;
        comment.status = next;
        let round = (comment.rounds.len() as u32) + 1;
        comment.rounds.push(ReviewRound {
            round,
            from_status,
            to_status: next,
            actor: actor.trim().to_owned(),
            reply_text: reply_text.into().trim().to_owned(),
            attachments,
            at_ms,
        });
        Ok(comment)
    }

    /// 评审人显式复审结论（仅允许在 `PendingReview` 状态下通过或退回）。
    pub fn submit_reviewer_decision(
        &mut self,
        comment_id: &str,
        reviewer: impl Into<String>,
        decision: ReviewDecision,
        note: impl Into<String>,
        attachments: Vec<String>,
        at_ms: u64,
    ) -> Result<&ReviewComment, ProjectError> {
        let target = match decision {
            ReviewDecision::Approve => CommentStatus::Resolved,
            ReviewDecision::Return => CommentStatus::Returned,
        };
        self.transition_comment(comment_id, target, reviewer, note, attachments, at_ms)
    }

    /// 当关联工作项被勾选完成时调用：返回受关联的意见 ID 列表供界面提示“可提交复审”，
    /// 但**绝不自动将任何审查意见的状态改为 `Resolved`**（必须由评审人显式复审通过）。
    pub fn on_linked_task_completed(&self, task_id: &str) -> Vec<String> {
        self.comments
            .iter()
            .filter(|c| c.linked_task_ids.iter().any(|id| id == task_id))
            .map(|c| c.id.clone())
            .collect()
    }
}

/// 版本组切换定稿后检查审查依据：返回 `(comment_basis_snapshot_id, group_latest_final_id)`，
/// 保证意见依据保持原送审版不变。
pub fn resolve_comment_basis_after_final_switch<'a>(
    session: &'a ReviewSession,
    comment_id: &str,
    group: &'a VersionGroupRef,
) -> Result<(&'a str, &'a str), ProjectError> {
    let basis = session.comment_basis_snapshot_id(comment_id)?;
    Ok((basis, group.current_final_snapshot_id.as_str()))
}

/// F06 批量将审查意见转为待办/任务，按 `(comment_id, action_key)` 幂等去重，重试不重复建项。
pub fn batch_convert_comments_to_tasks(
    session: &mut ReviewSession,
    comment_ids: &[String],
    action_key: &str,
    store: &mut WorkStore,
    at_ms: u64,
) -> Result<BatchConvertResult, ProjectError> {
    if action_key.trim().is_empty() {
        return Err(ProjectError::InvalidMetadata);
    }
    let mut created_task_ids = Vec::new();
    let mut reused_task_ids = Vec::new();

    for cid in comment_ids {
        let comment = session
            .comments
            .iter_mut()
            .find(|c| c.id == *cid)
            .ok_or(ProjectError::InvalidMetadata)?;

        let outcome = store.create_from_evidence_request(EvidenceWorkItemRequest {
            evidence_id: comment.id.clone(),
            action_key: action_key.to_owned(),
            title: format!("[整改] {}", comment.original_text),
            kind: WorkItemKind::Task,
            source_kind: EvidenceSourceKind::ReviewComment,
            priority: Priority::High,
            due_date: comment.due_date.clone(),
            linked_record_ids: vec![comment.anchor_record_id.clone()],
            linked_node_ids: Vec::new(),
            assignee_contact_id: comment.assignee_contact_id.clone(),
            project_id: session.project_id.clone(),
            at_ms,
        })?;

        if !comment
            .linked_task_ids
            .iter()
            .any(|id| id == &outcome.item.id)
        {
            comment.linked_task_ids.push(outcome.item.id.clone());
        }
        if outcome.created {
            created_task_ids.push(outcome.item.id);
        } else {
            reused_task_ids.push(outcome.item.id);
        }
    }

    Ok(BatchConvertResult {
        created_task_ids,
        reused_task_ids,
    })
}

/// F07 离线导出审查问题与多轮整改报告（Markdown）。
pub fn export_review_report_markdown(session: &ReviewSession) -> String {
    let mut out = String::new();
    out.push_str(&format!("# 审查与整改报告：{}\n\n", session.title));
    out.push_str(&format!("- 审查阶段：{}\n", session.stage));
    out.push_str(&format!(
        "- 送审快照依据：`{}`\n",
        session.submitted_snapshot_id
    ));
    out.push_str(&format!("- 意见总数：{}\n\n", session.comments.len()));

    for (idx, c) in session.comments.iter().enumerate() {
        out.push_str(&format!("## {}. {}\n", idx + 1, c.original_text));
        out.push_str(&format!("- 状态：`{:?}`\n", c.status));
        out.push_str(&format!("- 图纸/文件锚点：`{}`\n", c.anchor_record_id));
        if let Some(loc) = &c.anchor_location {
            out.push_str(&format!("- 定位坐标：{loc}\n"));
        }
        if !c.rounds.is_empty() {
            out.push_str("- 整改与复审记录：\n");
            for r in &c.rounds {
                out.push_str(&format!(
                    "  - 第 {} 轮（{:?} → {:?}，{}）：{}\n",
                    r.round, r.from_status, r.to_status, r.actor, r.reply_text
                ));
            }
        }
        out.push('\n');
    }
    out
}

/// F07 / Q93 过程活动时间线合法业务事件类别。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ActivityCategory {
    ProjectCreated,
    StageChanged,
    VersionFinalized,
    MajorFileOperation,
    ReviewSubmitted,
    ReviewUpdated,
    MilestoneCompleted,
    Delivered,
    Archived,
    ManualEntry,
}

/// 应被时间线屏蔽的日常界面交互噪声（Q93 / Q148：普通点击与画布拖动不入业务历史）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UiNoiseEvent {
    Click,
    Hover,
    SelectionChanged,
    ViewportPanOrZoom,
    CanvasNodePositionMoved,
    Scroll,
}

/// 统一时间线输入：明确区分重要业务事件与日常交互噪声。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimelineSignal {
    Business {
        at_ms: u64,
        category: ActivityCategory,
        title: String,
        reason: Option<String>,
        actor: Option<String>,
        attachments: Vec<String>,
        linked_ids: Vec<String>,
    },
    UiNoise(UiNoiseEvent),
}

/// 单条过程时间线事件。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityEvent {
    pub id: String,
    pub at_ms: u64,
    pub category: ActivityCategory,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linked_ids: Vec<String>,
    pub is_manual: bool,
}

/// F07 过程活动时间线（自动屏蔽普通点击/平移等噪声，支持手动补录原因与附件）。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityTimeline {
    events: Vec<ActivityEvent>,
}

impl ActivityTimeline {
    pub fn new() -> Self {
        Self::default()
    }

    /// 接入信号：业务事件入库并返回 `Ok(true)`；普通点击/节点位置拖动等 UI 噪声直接忽略并返回 `Ok(false)`。
    pub fn ingest(&mut self, signal: TimelineSignal) -> Result<bool, ProjectError> {
        match signal {
            TimelineSignal::UiNoise(_) => Ok(false),
            TimelineSignal::Business {
                at_ms,
                category,
                title,
                reason,
                actor,
                attachments,
                linked_ids,
            } => {
                if title.trim().is_empty() {
                    return Err(ProjectError::InvalidName);
                }
                let is_manual = category == ActivityCategory::ManualEntry;
                self.events.push(ActivityEvent {
                    id: Uuid::new_v4().to_string(),
                    at_ms,
                    category,
                    title: title.trim().to_owned(),
                    reason: reason
                        .map(|r| r.trim().to_owned())
                        .filter(|r| !r.is_empty()),
                    actor: actor.map(|a| a.trim().to_owned()).filter(|a| !a.is_empty()),
                    attachments,
                    linked_ids,
                    is_manual,
                });
                Ok(true)
            }
        }
    }

    /// 手动补录重要过程事件（要求非空标题与补录原因，支持附带佐证附件）。
    pub fn record_manual_event(
        &mut self,
        at_ms: u64,
        title: impl Into<String>,
        reason: impl Into<String>,
        actor: Option<String>,
        attachments: Vec<String>,
    ) -> Result<&ActivityEvent, ProjectError> {
        let title = title.into();
        let reason = reason.into();
        if title.trim().is_empty() || reason.trim().is_empty() {
            return Err(ProjectError::InvalidMetadata);
        }
        self.ingest(TimelineSignal::Business {
            at_ms,
            category: ActivityCategory::ManualEntry,
            title,
            reason: Some(reason),
            actor,
            attachments,
            linked_ids: Vec::new(),
        })?;
        self.events.last().ok_or(ProjectError::StorageError)
    }

    /// 按时间正序返回全部业务过程事件。
    pub fn events_chronological(&self) -> Vec<&ActivityEvent> {
        let mut refs: Vec<(usize, &ActivityEvent)> = self.events.iter().enumerate().collect();
        refs.sort_by(|(ia, a), (ib, b)| a.at_ms.cmp(&b.at_ms).then_with(|| ia.cmp(ib)));
        refs.into_iter().map(|(_, e)| e).collect()
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comment_state_machine_enforces_valid_paths_and_return_rework_history() {
        let mut session = ReviewSession::new("施工图一审", "施工图", "snap-v1").unwrap();
        let cid = session
            .add_comment(
                "楼梯净宽不足",
                "rec-stair-plan",
                Some("CAD:A-STAIR(120.5,45.0)".to_owned()),
                Some("contact-1".to_owned()),
                Some("2026-11-30".to_owned()),
            )
            .unwrap()
            .id
            .clone();

        // 非法跳转：Raised -> Resolved 或 Raised -> InProgress 均被拒
        assert_eq!(
            session.transition_comment(&cid, CommentStatus::Resolved, "评审人", "跳过", vec![], 1),
            Err(ProjectError::OpConflict)
        );
        assert_eq!(
            session.transition_comment(
                &cid,
                CommentStatus::InProgress,
                "设计人",
                "跳过",
                vec![],
                1
            ),
            Err(ProjectError::OpConflict)
        );

        // 合法路径：Raised -> Pending -> InProgress -> PendingReview -> Returned -> InProgress -> PendingReview -> Resolved
        session
            .transition_comment(&cid, CommentStatus::Pending, "主设", "已分派", vec![], 100)
            .unwrap();
        session
            .transition_comment(
                &cid,
                CommentStatus::InProgress,
                "设计人",
                "开始调整",
                vec![],
                200,
            )
            .unwrap();
        session
            .transition_comment(
                &cid,
                CommentStatus::PendingReview,
                "设计人",
                "第一轮加宽至 1.2m",
                vec!["att-r1.pdf".to_owned()],
                300,
            )
            .unwrap();
        session
            .submit_reviewer_decision(
                &cid,
                "审图专家",
                ReviewDecision::Return,
                "平台转向处仍不足，退回整改",
                vec!["att-mark1.png".to_owned()],
                400,
            )
            .unwrap();
        assert_eq!(
            session.comment(&cid).unwrap().status,
            CommentStatus::Returned
        );

        // 退回不能直接 Resolved，必须先回到 InProgress
        assert_eq!(
            session.transition_comment(
                &cid,
                CommentStatus::Resolved,
                "审图专家",
                "跳过",
                vec![],
                450
            ),
            Err(ProjectError::OpConflict)
        );

        session
            .transition_comment(
                &cid,
                CommentStatus::InProgress,
                "设计人",
                "第二轮修改",
                vec![],
                500,
            )
            .unwrap();
        session
            .transition_comment(
                &cid,
                CommentStatus::PendingReview,
                "设计人",
                "已同步调整休息平台",
                vec!["att-r2.pdf".to_owned()],
                600,
            )
            .unwrap();
        session
            .submit_reviewer_decision(
                &cid,
                "审图专家",
                ReviewDecision::Approve,
                "复审通过",
                vec![],
                700,
            )
            .unwrap();

        let final_c = session.comment(&cid).unwrap();
        assert_eq!(final_c.status, CommentStatus::Resolved);
        // 完整保留 7 步流转与每轮附件历史
        assert_eq!(final_c.rounds.len(), 7);
        assert_eq!(final_c.rounds[2].attachments, vec!["att-r1.pdf"]);
        assert_eq!(final_c.rounds[3].attachments, vec!["att-mark1.png"]);
        assert_eq!(final_c.rounds[5].attachments, vec!["att-r2.pdf"]);

        // 已解决状态不可再随意变更
        assert_eq!(
            session.transition_comment(
                &cid,
                CommentStatus::InProgress,
                "设计人",
                "重开",
                vec![],
                800
            ),
            Err(ProjectError::OpConflict)
        );

        let report = export_review_report_markdown(&session);
        assert!(report.contains("施工图一审"));
        assert!(report.contains("snap-v1"));
        assert!(report.contains("楼梯净宽不足"));
        assert!(report.contains("CAD:A-STAIR(120.5,45.0)"));
        assert!(report.contains("复审通过"));
    }

    #[test]
    fn switching_final_version_never_drifts_submitted_snapshot_anchor() {
        let mut session = ReviewSession::new("施工图一审", "施工图", "snap-submitted-v1").unwrap();
        let cid = session
            .add_comment("防火分区面积超限", "rec-fire-01", None, None, None)
            .unwrap()
            .id
            .clone();

        let mut group = VersionGroupRef {
            group_id: "vg-arch".to_owned(),
            current_final_snapshot_id: "snap-submitted-v1".to_owned(),
        };
        // 切换版本组定稿到 v2
        group.current_final_snapshot_id = "snap-final-v2".to_owned();

        let (basis, latest_final) =
            resolve_comment_basis_after_final_switch(&session, &cid, &group).unwrap();
        assert_eq!(basis, "snap-submitted-v1");
        assert_eq!(latest_final, "snap-final-v2");
        assert_eq!(session.submitted_snapshot_id, "snap-submitted-v1");
        assert_eq!(
            session.comment(&cid).unwrap().anchor_record_id,
            "rec-fire-01"
        );
    }

    #[test]
    fn batch_convert_deduplicates_and_task_completion_never_auto_resolves_comment() {
        let mut session = ReviewSession::new("施工图一审", "施工图", "snap-1").unwrap();
        let cid = session
            .add_comment("楼梯净宽不足", "rec-1", None, None, None)
            .unwrap()
            .id
            .clone();
        session
            .transition_comment(&cid, CommentStatus::Pending, "主设", "受理", vec![], 10)
            .unwrap();
        session
            .transition_comment(
                &cid,
                CommentStatus::InProgress,
                "设计人",
                "处理中",
                vec![],
                20,
            )
            .unwrap();

        let mut store = WorkStore::new();
        let first = batch_convert_comments_to_tasks(
            &mut session,
            std::slice::from_ref(&cid),
            "batch-2026-01",
            &mut store,
            30,
        )
        .unwrap();
        assert_eq!(first.created_task_ids.len(), 1);
        assert!(first.reused_task_ids.is_empty());

        // 同动作重试：严格幂等去重
        let retry = batch_convert_comments_to_tasks(
            &mut session,
            std::slice::from_ref(&cid),
            "batch-2026-01",
            &mut store,
            40,
        )
        .unwrap();
        assert!(retry.created_task_ids.is_empty());
        assert_eq!(retry.reused_task_ids, first.created_task_ids);
        assert_eq!(store.items().len(), 1);
        assert_eq!(session.comment(&cid).unwrap().linked_task_ids.len(), 1);

        // 完成关联工作项：绝不自动将审查意见改为 Resolved！
        let task_id = &first.created_task_ids[0];
        store.set_completed(task_id, true, 50).unwrap();
        let impacted = session.on_linked_task_completed(task_id);
        assert_eq!(impacted, vec![cid.clone()]);
        assert_eq!(
            session.comment(&cid).unwrap().status,
            CommentStatus::InProgress
        );
        assert_ne!(
            session.comment(&cid).unwrap().status,
            CommentStatus::Resolved
        );
    }

    #[test]
    fn activity_timeline_filters_ui_noise_and_keeps_business_and_manual_events() {
        let mut timeline = ActivityTimeline::new();

        // 屏蔽普通点击、平移、节点拖动等噪声
        assert!(!timeline
            .ingest(TimelineSignal::UiNoise(UiNoiseEvent::Click))
            .unwrap());
        assert!(!timeline
            .ingest(TimelineSignal::UiNoise(
                UiNoiseEvent::CanvasNodePositionMoved
            ))
            .unwrap());
        assert!(!timeline
            .ingest(TimelineSignal::UiNoise(UiNoiseEvent::ViewportPanOrZoom))
            .unwrap());
        assert!(timeline.is_empty());

        // 记录业务事件 + 手动补录
        assert!(timeline
            .ingest(TimelineSignal::Business {
                at_ms: 2_000,
                category: ActivityCategory::VersionFinalized,
                title: "确定施工图 V2 定稿".to_owned(),
                reason: Some("一审全部通过".to_owned()),
                actor: Some("张工".to_owned()),
                attachments: vec![],
                linked_ids: vec!["snap-v2".to_owned()],
            })
            .unwrap());
        timeline
            .record_manual_event(
                1_000,
                "线下甲方面谈纪要",
                "补录口头确认的立面材质变更",
                Some("项目经理".to_owned()),
                vec!["minutes.pdf".to_owned()],
            )
            .unwrap();

        let ordered = timeline.events_chronological();
        assert_eq!(ordered.len(), 2);
        assert_eq!(ordered[0].category, ActivityCategory::ManualEntry);
        assert!(ordered[0].is_manual);
        assert_eq!(ordered[1].category, ActivityCategory::VersionFinalized);

        // 手动补录缺少原因时报错
        assert_eq!(
            timeline.record_manual_event(3_000, "缺少原因", "   ", None, vec![]),
            Err(ProjectError::InvalidMetadata)
        );
    }
}
