//! F01 创建并升级待办与 F08 从证据生成工作项（Q87、Q88）。
//!
//! 统一承载待办（`Todo`）与带进度任务（`Task`），支持原地升级且保留同一 `id`、子项、
//! 截止日期、附件、历史与全部关联；并支持按 `(evidence_id, action_key)` 幂等去重生成工作项。

use crate::project::ProjectError;
use crate::work::date_util::parse_iso_date_days;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

pub const WORK_ITEM_VERSION: u32 = 1;
const MAX_TITLE_CHARS: usize = 200;

/// 工作项类型：轻量待办或带进度任务。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkItemKind {
    #[default]
    Todo,
    Task,
}

/// 工作项优先级。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Priority {
    Low,
    #[default]
    Medium,
    High,
    Urgent,
}

/// 子项清单条目。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Subtask {
    pub title: String,
    pub done: bool,
}

/// 工作项关联附件描述（仅保存本地元数据，不改原件）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkAttachment {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record_id: Option<String>,
}

/// 工作项变更历史条目。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkHistoryEntry {
    pub at_ms: u64,
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// 多入口来源类型（Q88 / F08）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EvidenceSourceKind {
    QuickCapture,
    File,
    Directory,
    CanvasNode,
    Note,
    Knowledge,
    Annotation,
    ReviewComment,
    OcrExcerpt,
    Template,
    Album,
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// 统一工作项结构（严格对齐 `tests/templates-work-v1.json#workItem`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkItem {
    pub version: u32,
    pub id: String,
    pub title: String,
    pub kind: WorkItemKind,
    pub completed: bool,
    pub progress: u8,
    pub priority: Priority,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_date: Option<String>,
    pub dependencies: Vec<String>,
    pub subtasks: Vec<Subtask>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_milestone: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linked_record_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linked_node_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<WorkAttachment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<WorkHistoryEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_evidence_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_action_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_kind: Option<EvidenceSourceKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee_contact_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

impl WorkItem {
    /// 创建一个标准待办项。
    pub fn new_todo(title: impl Into<String>) -> Result<Self, ProjectError> {
        let title = validate_title(&title.into())?;
        Ok(Self {
            version: WORK_ITEM_VERSION,
            id: Uuid::new_v4().to_string(),
            title,
            kind: WorkItemKind::Todo,
            completed: false,
            progress: 0,
            priority: Priority::Medium,
            due_date: None,
            dependencies: Vec::new(),
            subtasks: Vec::new(),
            start_date: None,
            weight: None,
            stage: None,
            is_milestone: false,
            linked_record_ids: Vec::new(),
            linked_node_ids: Vec::new(),
            attachments: Vec::new(),
            history: Vec::new(),
            source_evidence_id: None,
            source_action_key: None,
            source_kind: None,
            assignee_contact_id: None,
            project_id: None,
            notes: None,
        })
    }

    /// 校验工作项字段合法性。
    pub fn validate(&self) -> Result<(), ProjectError> {
        if self.version != WORK_ITEM_VERSION || self.id.trim().is_empty() {
            return Err(ProjectError::InvalidMetadata);
        }
        validate_title(&self.title)?;
        if self.progress > 100 {
            return Err(ProjectError::InvalidMetadata);
        }
        validate_date_range(self.start_date.as_deref(), self.due_date.as_deref())?;
        for sub in &self.subtasks {
            validate_title(&sub.title)?;
        }
        Ok(())
    }
}

/// 工作项和工作台项目共用同一套完整公历日期检查。
pub fn validate_date_range(start: Option<&str>, due: Option<&str>) -> Result<(), ProjectError> {
    let start = start.map(parse_iso_date_days).transpose()?;
    let due = due.map(parse_iso_date_days).transpose()?;
    if start.zip(due).is_some_and(|(s, d)| s > d) {
        return Err(ProjectError::InvalidMetadata);
    }
    Ok(())
}

pub(crate) fn validate_title(raw: &str) -> Result<String, ProjectError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_TITLE_CHARS
        || raw.chars().any(char::is_control)
    {
        return Err(ProjectError::InvalidName);
    }
    Ok(trimmed.to_owned())
}

/// 将待办原地升级为带进度任务：严格保持同一 `id`，保留全部子项、截止日、附件、历史与关联。
pub fn upgrade_todo_to_task(item: &mut WorkItem) -> Result<(), ProjectError> {
    item.validate()?;
    if item.kind == WorkItemKind::Task {
        return Ok(());
    }
    item.kind = WorkItemKind::Task;
    if item.completed && item.progress == 0 {
        item.progress = 100;
    }
    item.history.push(WorkHistoryEntry {
        at_ms: 0,
        action: "upgraded_to_task".to_owned(),
        detail: Some("待办升级为任务，保留原 ID 与全部关联".to_owned()),
    });
    Ok(())
}

/// 实时精确统计画布指定节点关联的未完成工作项数（F01 / Q88）。
pub fn node_incomplete_count(items: &[WorkItem], node_id: &str) -> usize {
    items
        .iter()
        .filter(|item| !item.completed && item.linked_node_ids.iter().any(|n| n == node_id))
        .count()
}

/// F08 从证据生成工作项的请求参数。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceWorkItemRequest {
    pub evidence_id: String,
    pub action_key: String,
    pub title: String,
    pub kind: WorkItemKind,
    pub source_kind: EvidenceSourceKind,
    pub priority: Priority,
    pub due_date: Option<String>,
    pub linked_record_ids: Vec<String>,
    pub linked_node_ids: Vec<String>,
    pub assignee_contact_id: Option<String>,
    pub project_id: Option<String>,
    pub at_ms: u64,
}

/// F08 证据生成结果：`created == false` 表示命中 `(evidence_id, action_key)` 幂等去重。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceCreateOutcome {
    pub item: WorkItem,
    pub created: bool,
}

/// 本地工作项存储，支持多入口统一管理、画布计数与 `(evidence_id, action_key)` 幂等去重。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkStore {
    items: Vec<WorkItem>,
    /// 幂等索引：`(evidence_id, action_key) -> work_item_id`。
    #[serde(default)]
    evidence_index: HashMap<(String, String), String>,
}

impl WorkStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn items(&self) -> &[WorkItem] {
        &self.items
    }

    pub fn items_mut(&mut self) -> &mut [WorkItem] {
        &mut self.items
    }

    pub fn get(&self, id: &str) -> Option<&WorkItem> {
        self.items.iter().find(|item| item.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut WorkItem> {
        self.items.iter_mut().find(|item| item.id == id)
    }

    pub fn add_item(&mut self, item: WorkItem) -> Result<(), ProjectError> {
        item.validate()?;
        if self.items.iter().any(|existing| existing.id == item.id) {
            return Err(ProjectError::AlreadyExists);
        }
        if let (Some(ev), Some(ak)) = (&item.source_evidence_id, &item.source_action_key) {
            self.evidence_index
                .insert((ev.clone(), ak.clone()), item.id.clone());
        }
        self.items.push(item);
        Ok(())
    }

    /// 统一勾选完成/取消完成，并记录历史（保留原关联、附件与来源）。
    pub fn set_completed(
        &mut self,
        id: &str,
        completed: bool,
        at_ms: u64,
    ) -> Result<&WorkItem, ProjectError> {
        let item = self
            .items
            .iter_mut()
            .find(|i| i.id == id)
            .ok_or(ProjectError::InvalidMetadata)?;
        if item.completed != completed {
            item.completed = completed;
            if completed && item.kind == WorkItemKind::Task {
                item.progress = 100;
            }
            item.history.push(WorkHistoryEntry {
                at_ms,
                action: if completed {
                    "completed".to_owned()
                } else {
                    "reopened".to_owned()
                },
                detail: None,
            });
        }
        Ok(item)
    }

    /// 升级指定待办为任务并记录时间戳。
    pub fn upgrade_todo(&mut self, id: &str, at_ms: u64) -> Result<&WorkItem, ProjectError> {
        let item = self
            .items
            .iter_mut()
            .find(|i| i.id == id)
            .ok_or(ProjectError::InvalidMetadata)?;
        let was_todo = item.kind == WorkItemKind::Todo;
        upgrade_todo_to_task(item)?;
        if was_todo {
            if let Some(last) = item.history.last_mut() {
                last.at_ms = at_ms;
            }
        }
        Ok(item)
    }

    /// 绑定画布节点（去重）。
    pub fn link_node(&mut self, item_id: &str, node_id: &str) -> Result<(), ProjectError> {
        if node_id.trim().is_empty() {
            return Err(ProjectError::InvalidMetadata);
        }
        let item = self.get_mut(item_id).ok_or(ProjectError::InvalidMetadata)?;
        if !item.linked_node_ids.iter().any(|n| n == node_id) {
            item.linked_node_ids.push(node_id.to_owned());
        }
        Ok(())
    }

    /// 绑定文件/相册记录（去重）。当来源记录路径/内容变化时，按稳定 `record_id` 保持关联。
    pub fn link_record(&mut self, item_id: &str, record_id: &str) -> Result<(), ProjectError> {
        if record_id.trim().is_empty() {
            return Err(ProjectError::InvalidMetadata);
        }
        let item = self.get_mut(item_id).ok_or(ProjectError::InvalidMetadata)?;
        if !item.linked_record_ids.iter().any(|r| r == record_id) {
            item.linked_record_ids.push(record_id.to_owned());
        }
        Ok(())
    }

    /// 统计画布节点的未完成工作项数。
    pub fn node_incomplete_count(&self, node_id: &str) -> usize {
        node_incomplete_count(&self.items, node_id)
    }

    /// 按关联记录筛选工作项（含相册图片、文件等）。
    pub fn items_for_record(&self, record_id: &str) -> Vec<&WorkItem> {
        self.items
            .iter()
            .filter(|i| i.linked_record_ids.iter().any(|r| r == record_id))
            .collect()
    }

    /// 来源文件/证据变更通知：不删除已有工作项，也不丢失其 `linked_record_ids` 与 `source_evidence_id`，
    /// 仅追加一条可追溯历史提示复核（F08）。
    pub fn note_source_changed(
        &mut self,
        evidence_or_record_id: &str,
        detail: &str,
        at_ms: u64,
    ) -> usize {
        let mut updated = 0;
        for item in &mut self.items {
            let matches_ev = item.source_evidence_id.as_deref() == Some(evidence_or_record_id);
            let matches_rec = item
                .linked_record_ids
                .iter()
                .any(|r| r == evidence_or_record_id);
            if matches_ev || matches_rec {
                item.history.push(WorkHistoryEntry {
                    at_ms,
                    action: "source_changed".to_owned(),
                    detail: Some(detail.to_owned()),
                });
                updated += 1;
            }
        }
        updated
    }

    /// 完整请求版 F08 幂等生成工作项。
    pub fn create_from_evidence_request(
        &mut self,
        req: EvidenceWorkItemRequest,
    ) -> Result<EvidenceCreateOutcome, ProjectError> {
        let ev = req.evidence_id.trim();
        let ak = req.action_key.trim();
        if ev.is_empty() || ak.is_empty() {
            return Err(ProjectError::InvalidMetadata);
        }
        let key = (ev.to_owned(), ak.to_owned());
        if let Some(existing_id) = self.evidence_index.get(&key) {
            if let Some(existing) = self.get(existing_id) {
                return Ok(EvidenceCreateOutcome {
                    item: existing.clone(),
                    created: false,
                });
            }
        }
        // 兜底检查未建索引的反序列化数据
        if let Some(existing) = self.items.iter().find(|i| {
            i.source_evidence_id.as_deref() == Some(ev)
                && i.source_action_key.as_deref() == Some(ak)
        }) {
            let id = existing.id.clone();
            let cloned = existing.clone();
            self.evidence_index.insert(key, id);
            return Ok(EvidenceCreateOutcome {
                item: cloned,
                created: false,
            });
        }

        let mut item = WorkItem::new_todo(req.title)?;
        item.kind = req.kind;
        item.priority = req.priority;
        item.due_date = req.due_date;
        item.linked_record_ids = dedup_vec(req.linked_record_ids);
        item.linked_node_ids = dedup_vec(req.linked_node_ids);
        item.source_evidence_id = Some(ev.to_owned());
        item.source_action_key = Some(ak.to_owned());
        item.source_kind = Some(req.source_kind);
        item.assignee_contact_id = req.assignee_contact_id;
        item.project_id = req.project_id;
        item.history.push(WorkHistoryEntry {
            at_ms: req.at_ms,
            action: "created_from_evidence".to_owned(),
            detail: Some(format!("evidence={ev}, action={ak}")),
        });
        item.validate()?;

        let id = item.id.clone();
        self.evidence_index.insert(key, id);
        self.items.push(item.clone());
        Ok(EvidenceCreateOutcome {
            item,
            created: true,
        })
    }
}

/// F08 便捷函数：按 `(evidence_id, action_key)` 幂等生成工作项，防重复创建。
#[allow(clippy::too_many_arguments)]
pub fn create_from_evidence(
    store: &mut WorkStore,
    evidence_id: &str,
    action_key: &str,
    title: &str,
    source_kind: EvidenceSourceKind,
    priority: Priority,
    due_date: Option<String>,
    linked_record_ids: Vec<String>,
    linked_node_ids: Vec<String>,
    at_ms: u64,
) -> Result<EvidenceCreateOutcome, ProjectError> {
    store.create_from_evidence_request(EvidenceWorkItemRequest {
        evidence_id: evidence_id.to_owned(),
        action_key: action_key.to_owned(),
        title: title.to_owned(),
        kind: WorkItemKind::Todo,
        source_kind,
        priority,
        due_date,
        linked_record_ids,
        linked_node_ids,
        assignee_contact_id: None,
        project_id: None,
        at_ms,
    })
}

/// F08 批量从模板/批注/OCR/意见导入工作项，按 `(evidence_id, action_key)` 自动去重。
pub fn batch_create_from_evidence(
    store: &mut WorkStore,
    requests: Vec<EvidenceWorkItemRequest>,
) -> Result<Vec<EvidenceCreateOutcome>, ProjectError> {
    let mut outcomes = Vec::with_capacity(requests.len());
    for req in requests {
        outcomes.push(store.create_from_evidence_request(req)?);
    }
    Ok(outcomes)
}

fn dedup_vec(input: Vec<String>) -> Vec<String> {
    let mut out = Vec::with_capacity(input.len());
    for v in input {
        if !v.trim().is_empty() && !out.iter().any(|x| x == &v) {
            out.push(v);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrade_todo_to_task_preserves_id_and_all_fields() {
        let mut todo = WorkItem::new_todo("复核总平面尺寸").unwrap();
        let original_id = todo.id.clone();
        todo.priority = Priority::High;
        todo.due_date = Some("2026-12-31".to_owned());
        todo.subtasks.push(Subtask {
            title: "核对红线退距".to_owned(),
            done: true,
        });
        todo.linked_record_ids.push("rec-1".to_owned());
        todo.linked_node_ids.push("node-a".to_owned());
        todo.attachments.push(WorkAttachment {
            id: "att-1".to_owned(),
            name: "总图.pdf".to_owned(),
            record_id: Some("rec-1".to_owned()),
        });
        todo.history.push(WorkHistoryEntry {
            at_ms: 1000,
            action: "created".to_owned(),
            detail: None,
        });
        todo.source_evidence_id = Some("ann-42".to_owned());

        upgrade_todo_to_task(&mut todo).unwrap();

        assert_eq!(todo.id, original_id);
        assert_eq!(todo.kind, WorkItemKind::Task);
        assert_eq!(todo.due_date.as_deref(), Some("2026-12-31"));
        assert_eq!(todo.subtasks.len(), 1);
        assert_eq!(todo.attachments.len(), 1);
        assert_eq!(todo.linked_record_ids, vec!["rec-1"]);
        assert_eq!(todo.linked_node_ids, vec!["node-a"]);
        assert_eq!(todo.source_evidence_id.as_deref(), Some("ann-42"));
        assert_eq!(todo.history.len(), 2);

        // 重复升级保持幂等，不再追加重复历史
        upgrade_todo_to_task(&mut todo).unwrap();
        assert_eq!(todo.history.len(), 2);
    }

    #[test]
    fn node_incomplete_count_tracks_live_completion_changes() {
        let mut store = WorkStore::new();
        let mut a = WorkItem::new_todo("校核立面图").unwrap();
        a.linked_node_ids = vec!["node-1".to_owned(), "node-2".to_owned()];
        let a_id = a.id.clone();

        let mut b = WorkItem::new_todo("补齐门窗表").unwrap();
        b.linked_node_ids = vec!["node-1".to_owned()];

        let mut c = WorkItem::new_todo("已完成项").unwrap();
        c.linked_node_ids = vec!["node-1".to_owned()];
        c.completed = true;

        store.add_item(a).unwrap();
        store.add_item(b).unwrap();
        store.add_item(c).unwrap();

        assert_eq!(node_incomplete_count(store.items(), "node-1"), 2);
        assert_eq!(node_incomplete_count(store.items(), "node-2"), 1);
        assert_eq!(node_incomplete_count(store.items(), "node-missing"), 0);

        store.set_completed(&a_id, true, 2000).unwrap();
        assert_eq!(store.node_incomplete_count("node-1"), 1);
        assert_eq!(store.node_incomplete_count("node-2"), 0);

        store.set_completed(&a_id, false, 3000).unwrap();
        assert_eq!(store.node_incomplete_count("node-1"), 2);
    }

    #[test]
    fn create_from_evidence_is_idempotent_by_evidence_and_action_key() {
        let mut store = WorkStore::new();
        let first = create_from_evidence(
            &mut store,
            "ann-001",
            "batch-convert-v1",
            "整改楼梯净宽",
            EvidenceSourceKind::Annotation,
            Priority::High,
            Some("2026-11-15".to_owned()),
            vec!["rec-drawing-1".to_owned()],
            vec!["node-plan".to_owned()],
            5_000,
        )
        .unwrap();
        assert!(first.created);
        assert_eq!(store.items().len(), 1);

        // 同一 (evidence_id, action_key) 重试不会重复创建
        let retry = create_from_evidence(
            &mut store,
            "ann-001",
            "batch-convert-v1",
            "整改楼梯净宽（重试）",
            EvidenceSourceKind::Annotation,
            Priority::Urgent,
            None,
            vec![],
            vec![],
            6_000,
        )
        .unwrap();
        assert!(!retry.created);
        assert_eq!(retry.item.id, first.item.id);
        assert_eq!(store.items().len(), 1);

        // 不同 action_key 允许独立生成
        let second = create_from_evidence(
            &mut store,
            "ann-001",
            "follow-up-v2",
            "复核楼梯栏杆高度",
            EvidenceSourceKind::Annotation,
            Priority::Medium,
            None,
            vec!["rec-drawing-1".to_owned()],
            vec![],
            7_000,
        )
        .unwrap();
        assert!(second.created);
        assert_ne!(second.item.id, first.item.id);
        assert_eq!(store.items().len(), 2);
    }

    #[test]
    fn album_and_source_change_preserve_links() {
        let mut store = WorkStore::new();
        let outcome = create_from_evidence(
            &mut store,
            "photo-rec-9",
            "album-todo",
            "补拍现场隐蔽工程照片",
            EvidenceSourceKind::Album,
            Priority::Medium,
            None,
            vec!["photo-rec-9".to_owned()],
            vec![],
            1_000,
        )
        .unwrap();
        assert_eq!(store.items_for_record("photo-rec-9").len(), 1);

        let touched = store.note_source_changed("photo-rec-9", "原件文件已改名并更新内容", 2_000);
        assert_eq!(touched, 1);
        let item = store.get(&outcome.item.id).unwrap();
        assert_eq!(item.linked_record_ids, vec!["photo-rec-9"]);
        assert_eq!(item.source_evidence_id.as_deref(), Some("photo-rec-9"));
        assert!(item.history.iter().any(|h| h.action == "source_changed"));
    }

    #[test]
    fn rejects_invalid_progress_or_date_range() {
        let mut item = WorkItem::new_todo("非法日期区间").unwrap();
        item.start_date = Some("2026-12-31".to_owned());
        item.due_date = Some("2026-12-01".to_owned());
        assert_eq!(item.validate(), Err(ProjectError::InvalidMetadata));

        item.start_date = None;
        item.progress = 101;
        assert_eq!(item.validate(), Err(ProjectError::InvalidMetadata));
    }
}
