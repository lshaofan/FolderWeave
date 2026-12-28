//! 操作回执只负责重放。业务活动只保存对象标识和当时修订，不保存路径、标题或正文。
use super::*;
use weave_app::work::schedule::LifecycleStatus;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct LifecycleChange {
    pub from: LifecycleStatus,
    pub to: LifecycleStatus,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Activity {
    space_id: String,
    project_id: Option<String>,
    object_kind: String,
    object_id: String,
    revision: u64,
    reason: String,
    committed_at: u64,
    visibility: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) lifecycle_change: Option<LifecycleChange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) standard_replacement: Option<standards::Replace>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) removed_library_created_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) subtask_changes: Vec<todo_details::SubtaskChange>,
}

pub(super) struct Change {
    pub object_kind: &'static str,
    pub object_id: String,
    pub project_id: Option<String>,
    pub reason: &'static str,
}

impl Change {
    pub fn commit(self, space_id: String, revision: u64) -> Activity {
        Activity {
            space_id,
            project_id: self.project_id,
            object_kind: self.object_kind.to_owned(),
            object_id: self.object_id,
            revision,
            reason: self.reason.to_owned(),
            committed_at: now_ms(),
            visibility: "private".to_owned(),
            subtask_changes: Vec::new(),
            standard_replacement: None,
            removed_library_created_at: None,
            lifecycle_change: None,
        }
    }
}

impl HubProjectCanvasMeta {
    // Q148 将节点位置、颜色和显示偏好保留在编辑状态，不产生业务活动。
    pub(super) fn business_changed(&self, other: &Self) -> bool {
        fn annotations(
            canvas: &HubProjectCanvasMeta,
        ) -> BTreeMap<&String, (&String, &Option<String>)> {
            canvas
                .node_styles
                .iter()
                .filter(|(_, style)| !style.note.is_empty() || style.version_status.is_some())
                .map(|(id, style)| (id, (&style.note, &style.version_status)))
                .collect()
        }
        fn same_cards(a: &[HubCanvasFreeCard], b: &[HubCanvasFreeCard]) -> bool {
            a.len() == b.len()
                && a.iter().zip(b).all(|(a, b)| {
                    a.id == b.id
                        && a.kind == b.kind
                        && a.title == b.title
                        && a.content == b.content
                        && a.attachment_id == b.attachment_id
                        && a.reference == b.reference
                        && a.topic_key == b.topic_key
                        && a.ref_folder_id == b.ref_folder_id
                        && a.ref_rel_path == b.ref_rel_path
                        && a.ref_knowledge_id == b.ref_knowledge_id
                })
        }
        fn topics(
            canvas: &HubProjectCanvasMeta,
        ) -> impl Iterator<Item = (&String, &String, &[String])> {
            canvas
                .topics
                .iter()
                .map(|topic| (&topic.id, &topic.name, topic.item_keys.as_slice()))
        }
        let same_links = self.links.len() == other.links.len()
            && self.links.iter().zip(&other.links).all(|(a, b)| {
                a.id == b.id
                    && a.from_key == b.from_key
                    && a.to_key == b.to_key
                    && a.label == b.label
                    && a.direction == b.direction
                    && a.from_target == b.from_target
                    && a.to_target == b.to_target
            });
        !same_links
            || !topics(self).eq(topics(other))
            || !same_cards(&self.free_cards, &other.free_cards)
            || annotations(self) != annotations(other)
    }
}

impl Activity {
    pub(super) fn related_project(&self) -> Option<&str> {
        (self.object_kind == "project" && self.reason.starts_with("project.relation."))
            .then_some(self.object_id.as_str())
    }
    pub(super) fn library_deleted(&self) -> Option<(&str, u64, Option<u64>)> {
        (self.object_kind == "library" && self.reason == "deleted").then_some((
            &self.object_id,
            self.revision,
            self.removed_library_created_at,
        ))
    }
    pub(super) fn knowledge_deleted(&self, id: &str) -> Option<u64> {
        (self.knowledge_page() == Some(id) && self.reason == "knowledge.delete")
            .then_some(self.revision)
    }

    pub(super) fn knowledge_page(&self) -> Option<&str> {
        (self.object_kind == "knowledge").then_some(&self.object_id)
    }

    pub(super) fn todo_event(&self, space: &str, id: &str) -> Option<todo_details::Event> {
        (self.space_id == space
            && self.object_kind == "todo"
            && self.object_id == id
            && self.visibility == "private")
            .then(|| todo_details::Event {
                revision: self.revision,
                at: self.committed_at,
                reason: self.reason.clone(),
                subtask_changes: self.subtask_changes.clone(),
            })
    }
}

mod report;
mod reviews;
mod timeline;
pub(in crate::session) use report::Cache;
pub use report::{Export, Preview, ReportQuery};
pub use reviews::{Review, ReviewQuery};
pub(super) use timeline::{matches_project, Kind, Snapshot};
pub use timeline::{Input, Query, Today, View};
#[cfg(test)]
mod tests;
