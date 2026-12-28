//! 织档工作台枢纽（`hub-v1`）宿主持久化与会话实现。
//!
//! 严格遵循织档离线与安全红线：
//! - 纯本地零联网，状态按工作空间隔离并原子持久化于 `{root}/hub-state/{space_id}.json`；
//! - 真实绝对路径仅存放在私密映射 `{root}/hub-state/{space_id}-paths.json`，绝不向前端暴露或接收不受信任的原始路径；
//! - 关联目录零污染：不向用户目录写入 `.folderweave/` 或任何字节；
//! - 所有接口先验会话 `self.active(session)?`，所有写操作严格拦截 `AccessMode::ReadOnly`；
//! - 自动备份默认关闭（`auto_backup_enabled = false`）；
//! - 数据包导出/导入支持明文与 Encrypt-then-MAC 加密、严格格式与 SHA-256 校验，导入前强制自动备份并采用非破坏性合并。

pub mod activity;
mod canvas;
pub mod canvas_share;
pub mod contacts;
pub mod handoff;
pub mod todo_details;
pub(super) use canvas::CanvasHistory;
use weave_app::work::contacts::ContactBook;
pub mod knowledge;
pub mod library_import;
mod originals;
pub mod project_template;
pub mod projects;
mod read_grant;
pub mod reports;
mod safety_snapshot;
pub(in crate::session) use safety_snapshot::{sanitize_safety_label, sanitize_safety_rel_path};
pub mod schedule;
pub mod standards;
pub mod word_template;
pub(super) use read_grant::PreviewToken;
pub mod targets;
use super::*;
use base64::prelude::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use weave_app::{
    crypto::{
        decrypt_with_key, derive_key_32, encrypt_with_key, random_bytes_16, CryptoError,
        EncryptedEnvelope, DEFAULT_KDF_ROUNDS,
    },
    workspace::AccessMode,
};

struct HubPending {
    display_change: Option<bool>,
    project_template: Option<Arc<project_template::Prepared>>,
    schedule_nonce: Option<Uuid>,
    lifecycle_change: Option<activity::LifecycleChange>,
    project_roots: Option<projects::RootChange>,
    library_removal: Option<(String, u64)>,
    standards: Option<Arc<standards::Preview>>,
    replacement: Option<standards::Replace>,
    subtask_changes: Vec<todo_details::SubtaskChange>,
    images: Vec<weave_app::graph::private_image::PendingImage>,
    history: CanvasHistory,
    proofs: Vec<targets::BatchProof>,
    watch: Option<targets::collection::Change>,
}

pub const HUB_PROTOCOL_VERSION: u32 = 1;
// 磁盘状态含私有索引，旧客户端必须拒绝重写。IPC 和交换包仍使用各自的 v1。
const HUB_DISK_VERSION: u32 = 2;

#[derive(Deserialize)]
struct DiskHeader {
    #[serde(default = "default_v1")]
    version: u32,
}
const PACKAGE_FORMAT_ID: &str = "folderweave-package";
const PACKAGE_AAD: &str = "folderweave-package-v1";
const MAX_KNOWLEDGE_VERSIONS: usize = 50;
const MAX_KDF_ROUNDS: u32 = 1_000_000;
const MAX_EXPORT_PROJECT_FILES: usize = 500;
const MAX_EXPORT_PROJECT_BYTES: u64 = 256 * 1024 * 1024;
const MAX_EXPORT_WALK_DEPTH: usize = 32;

fn unique_target<T>(mut matches: impl Iterator<Item = T>) -> Result<T> {
    let target = matches.next().ok_or(Error::Query { code: "NOT_FOUND" })?;
    if matches.next().is_some() {
        return Err(Error::Query { code: "AMBIGUOUS" });
    }
    Ok(target)
}

fn default_v1() -> u32 {
    HUB_PROTOCOL_VERSION
}

fn default_true() -> bool {
    true
}

fn default_project_type() -> String {
    "日常工作".to_owned()
}

fn default_stage_id() -> String {
    "stage-plan".to_owned()
}

fn default_progress() -> u8 {
    25
}

fn default_priority() -> String {
    "medium".to_owned()
}

fn default_todo_kind() -> String {
    "todo".to_owned()
}

fn default_note_color() -> String {
    "yellow".to_owned()
}

fn default_validity() -> String {
    "unverified".to_owned()
}

fn default_storage_mode() -> String {
    "reference".to_owned()
}

fn default_close_behavior() -> String {
    "hide".to_owned()
}

fn default_drop_policy() -> String {
    "ask".to_owned()
}

fn default_import_policy() -> String {
    "ask".to_owned()
}

fn default_stages() -> Vec<HubStage> {
    vec![
        HubStage {
            id: "stage-plan".to_owned(),
            name: "计划".to_owned(),
            default_progress: 25,
            color: "#6366f1".to_owned(),
            is_done: None,
        },
        HubStage {
            id: "stage-progress".to_owned(),
            name: "推进".to_owned(),
            default_progress: 50,
            color: "#3b82f6".to_owned(),
            is_done: None,
        },
        HubStage {
            id: "stage-summary".to_owned(),
            name: "总结".to_owned(),
            default_progress: 75,
            color: "#f59e0b".to_owned(),
            is_done: None,
        },
        HubStage {
            id: "stage-done".to_owned(),
            name: "已完成".to_owned(),
            default_progress: 100,
            color: "#10b981".to_owned(),
            is_done: Some(true),
        },
    ]
}

fn default_project_types() -> Vec<HubProjectType> {
    vec![HubProjectType {
        id: "type-daily".to_owned(),
        name: "日常工作".to_owned(),
    }]
}

fn default_folder_templates() -> Vec<HubFolderTemplate> {
    vec![HubFolderTemplate {
        id: "tpl-default".to_owned(),
        name: "项目总目录".to_owned(),
        folders: vec![
            "01 计划".to_owned(),
            "02 过程材料".to_owned(),
            "03 汇报".to_owned(),
            "04 总结".to_owned(),
        ],
    }]
}

fn default_review_stages() -> Vec<String> {
    vec!["初审".to_owned(), "复审".to_owned(), "终审".to_owned()]
}

pub fn default_library_types() -> Vec<HubLibraryType> {
    vec![
        HubLibraryType {
            id: "type-standards".to_owned(),
            name: "标准制度".to_owned(),
            icon: "book".to_owned(),
            subcategories: vec![
                "国家标准".to_owned(),
                "行业规范".to_owned(),
                "内部制度".to_owned(),
            ],
        },
        HubLibraryType {
            id: "type-contracts".to_owned(),
            name: "合同范本".to_owned(),
            icon: "file-text".to_owned(),
            subcategories: vec![
                "采购合同".to_owned(),
                "服务协议".to_owned(),
                "保密协议".to_owned(),
            ],
        },
        HubLibraryType {
            id: "type-products".to_owned(),
            name: "产品资料".to_owned(),
            icon: "package".to_owned(),
            subcategories: vec![
                "规格书".to_owned(),
                "画册手册".to_owned(),
                "报价清单".to_owned(),
            ],
        },
        HubLibraryType {
            id: "type-templates".to_owned(),
            name: "模板".to_owned(),
            icon: "layout".to_owned(),
            subcategories: vec![
                "汇报模板".to_owned(),
                "表格模板".to_owned(),
                "目录模板".to_owned(),
            ],
        },
        HubLibraryType {
            id: "type-media".to_owned(),
            name: "图片照片".to_owned(),
            icon: "image".to_owned(),
            subcategories: vec![
                "现场照片".to_owned(),
                "设计素材".to_owned(),
                "证件扫描".to_owned(),
            ],
        },
        HubLibraryType {
            id: "type-other".to_owned(),
            name: "其他资料".to_owned(),
            icon: "folder".to_owned(),
            subcategories: vec!["通用资料".to_owned()],
        },
    ]
}

fn deserialize_some_nullable<'de, D>(
    deserializer: D,
) -> std::result::Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let opt = Option::<String>::deserialize(deserializer)?;
    Ok(Some(opt.and_then(|s| {
        let trimmed = s.trim().to_owned();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    })))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubState {
    #[serde(default = "default_v1")]
    pub version: u32,
    pub space_id: String,
    #[serde(default)]
    pub revision: u64,
    // 仅随本机空间原子提交，不经 IPC、数据包或业务备份暴露、复制和回滚。
    #[serde(default, skip_serializing)]
    operations: BTreeMap<String, HubWriteReceipt>,
    #[serde(default, skip_serializing)]
    transfers: BTreeMap<String, targets::transfer::Batch>,
    #[serde(default, skip_serializing)]
    handoff: handoff::Ledger,
    #[serde(default, skip_serializing)]
    deliveries: BTreeMap<String, targets::delivery::Record>,
    #[serde(default, skip_serializing)]
    excerpts: BTreeMap<String, targets::excerpt::Record>,
    #[serde(default, skip_serializing)]
    library_import: library_import::Ledger,
    #[serde(default, skip_serializing)]
    activities: BTreeMap<String, activity::Activity>,
    #[serde(default, skip_serializing)]
    timeline: Vec<activity::Snapshot>,
    #[serde(default, skip_serializing)]
    root_bindings: BTreeMap<String, targets::RootBinding>,
    // 撤权后只留项目、原绑定编号和物理根键，仅用于阻止通过重叠根绕过交付限制。
    #[serde(default, skip_serializing)]
    delivery_denials: BTreeMap<String, BTreeSet<(String, String)>>,
    #[serde(default)]
    pub projects: Vec<HubProject>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub related_project_id: Option<String>,
    #[serde(default, skip_serializing)]
    removals: BTreeMap<String, projects::Removal>,
    #[serde(default, skip_deserializing)]
    pub removed_projects: Vec<projects::Summary>,
    // 私有字段仅落入当前空间的工作台和本机恢复副本，普通 IPC 只返回按需生成的摘要。
    #[serde(default, skip_serializing)]
    contact_book: ContactBook,
    #[serde(default, skip_serializing)]
    collection: Vec<targets::collection::Record>,
    #[serde(default, skip_deserializing)]
    pub contacts: Vec<contacts::Summary>,
    #[serde(default)]
    pub contact_assignments: Vec<contacts::Assignment>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    version_index: BTreeMap<String, targets::versions::Index>,
    #[serde(default)]
    pub todos: Vec<HubTodo>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Vec::is_empty")]
    pub schedule_conflicts: Vec<weave_app::work::schedule::ScheduleConflict>,
    #[serde(default)]
    pub notes: Vec<HubStickyNote>,
    #[serde(default)]
    pub knowledge_pages: Vec<HubKnowledgePage>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub knowledge_page_id: Option<String>,
    #[serde(default = "default_library_types")]
    pub library_types: Vec<HubLibraryType>,
    #[serde(default)]
    pub library_items: Vec<HubLibraryItem>,
    #[serde(default)]
    pub prefs: HubPrefs,
    #[serde(default)]
    pub backups: Vec<HubBackupRecord>,
    #[serde(default)]
    pub storage_stats: HubStorageStats,
}

impl HubState {
    pub fn new(space_id: String) -> Self {
        Self {
            version: HUB_PROTOCOL_VERSION,
            space_id,
            revision: 0,
            operations: BTreeMap::new(),
            transfers: BTreeMap::new(),
            handoff: Default::default(),
            deliveries: BTreeMap::new(),
            excerpts: BTreeMap::new(),
            library_import: Default::default(),
            activities: BTreeMap::new(),
            timeline: Vec::new(),
            root_bindings: BTreeMap::new(),
            delivery_denials: BTreeMap::new(),
            projects: Vec::new(),
            related_project_id: None,
            removals: BTreeMap::new(),
            removed_projects: Vec::new(),
            contact_book: ContactBook::new(),
            collection: Vec::new(),
            contacts: Vec::new(),
            contact_assignments: Vec::new(),
            version_index: BTreeMap::new(),
            todos: Vec::new(),
            schedule_conflicts: Vec::new(),
            notes: Vec::new(),
            knowledge_pages: Vec::new(),
            knowledge_page_id: None,
            library_types: default_library_types(),
            library_items: Vec::new(),
            prefs: HubPrefs::default(),
            backups: Vec::new(),
            storage_stats: HubStorageStats::default(),
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubWriteGuard {
    pub space_id: String,
    pub expected_revision: u64,
    pub operation_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HubWriteReceipt {
    request_sha256: String,
    revision: u64,
}

#[derive(Serialize)]
struct StoredHubState<'a> {
    #[serde(flatten)]
    state: &'a HubState,
    operations: &'a BTreeMap<String, HubWriteReceipt>,
    removals: &'a BTreeMap<String, projects::Removal>,
    transfers: &'a BTreeMap<String, targets::transfer::Batch>,
    handoff: &'a handoff::Ledger,
    deliveries: &'a BTreeMap<String, targets::delivery::Record>,
    excerpts: &'a BTreeMap<String, targets::excerpt::Record>,
    #[serde(rename = "libraryImport")]
    library_import: &'a library_import::Ledger,
    activities: &'a BTreeMap<String, activity::Activity>,
    timeline: &'a [activity::Snapshot],
    #[serde(rename = "contactBook")]
    contact_book: &'a ContactBook,
    collection: &'a [targets::collection::Record],
    #[serde(rename = "rootBindings")]
    root_bindings: &'a BTreeMap<String, targets::RootBinding>,
    #[serde(rename = "deliveryDenials")]
    delivery_denials: &'a BTreeMap<String, BTreeSet<(String, String)>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubMember {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubLinkedFolder {
    pub id: String,
    pub name: String,
    pub display_path: String,
    pub kind: String,
    pub status: String,
    pub linked_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubInboxItem {
    #[serde(default)]
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub source_kind: String,
    #[serde(default)]
    pub added_at: u64,
    #[serde(default)]
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubProject {
    #[serde(flatten)]
    details: projects::Details,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub department: String,
    #[serde(default)]
    pub code: String,
    #[serde(default = "default_project_type")]
    pub project_type: String,
    #[serde(default = "default_stage_id")]
    pub stage_id: String,
    #[serde(default = "default_progress")]
    pub progress: u8,
    #[serde(default)]
    pub manual_progress: bool,
    #[serde(default)]
    pub start_date: Option<String>,
    #[serde(default)]
    pub due_date: Option<String>,
    #[serde(default)]
    pub members: Vec<HubMember>,
    #[serde(default)]
    pub folders: Vec<HubLinkedFolder>,
    #[serde(default)]
    pub inbox_items: Vec<HubInboxItem>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub canvas_meta: HubProjectCanvasMeta,
    #[serde(default)]
    pub last_opened_at: u64,
    #[serde(default)]
    pub updated_at: u64,
    #[serde(default)]
    pub created_at: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubCanvasNodeMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<weave_app::templates::Visibility>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<canvas::Endpoint>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub version_status: Option<String>,
    #[serde(default)]
    pub sort_mode: Option<String>,
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubCanvasTopic {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub item_keys: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubCanvasFreeCard {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<canvas::Endpoint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reconnect_from: Option<targets::TodoTarget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_data_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment_id: Option<String>,
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub ref_folder_id: Option<String>,
    #[serde(default)]
    pub ref_rel_path: Vec<String>,
    #[serde(default)]
    pub ref_knowledge_id: Option<String>,
    #[serde(default)]
    pub x: i32,
    #[serde(default)]
    pub y: i32,
    #[serde(default)]
    pub created_at: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubCanvasLink {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_target: Option<canvas::Endpoint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_target: Option<canvas::Endpoint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<weave_app::graph::Direction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<weave_app::graph::Line>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dashed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_port: Option<weave_app::graph::Anchor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_port: Option<weave_app::graph::Anchor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    pub id: String,
    pub from_key: String,
    pub to_key: String,
    #[serde(default)]
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubProjectCanvasMeta {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub orders: Vec<targets::orders::Order>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub omitted_order_folders: BTreeSet<String>,
    #[serde(default)]
    pub node_styles: HashMap<String, HubCanvasNodeMeta>,
    #[serde(default)]
    pub hidden_exts: Vec<String>,
    #[serde(default)]
    pub topics: Vec<HubCanvasTopic>,
    #[serde(default)]
    pub free_cards: Vec<HubCanvasFreeCard>,
    #[serde(default)]
    pub links: Vec<HubCanvasLink>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubSubtask {
    #[serde(default)]
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub done: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubTodo {
    #[serde(default)]
    pub dependencies: Vec<String>,
    #[serde(default)]
    pub milestone: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub weight_excluded: bool,
    #[serde(default)]
    pub start_date: Option<String>,
    #[serde(default)]
    pub assignee_contact_id: Option<String>,
    #[serde(default = "todo_details::default_weight")]
    pub weight: u32,
    #[serde(default)]
    pub attachments: Vec<targets::TodoTarget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<targets::TodoTarget>,
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub completed: bool,
    #[serde(default)]
    pub due_date: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default = "default_priority")]
    pub priority: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default = "default_todo_kind")]
    pub kind: String,
    #[serde(default)]
    pub progress: u8,
    #[serde(default)]
    pub subtasks: Vec<HubSubtask>,
    #[serde(default)]
    pub source_note_id: Option<String>,
    #[serde(default)]
    pub completed_at: Option<u64>,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub updated_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubStickyNote {
    pub id: String,
    #[serde(default)]
    pub content: String,
    #[serde(default = "default_note_color")]
    pub color: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub converted_todo_id: Option<String>,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub updated_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubKnowledgeVersion {
    pub id: String,
    pub label: String,
    pub content: String,
    pub saved_at: u64,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub blocks: Vec<knowledge::Block>,
    #[serde(default)]
    pub references: Vec<knowledge::Reference>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubKnowledgePage {
    #[serde(default)]
    pub blocks: Vec<knowledge::Block>,
    #[serde(default)]
    pub references: Vec<knowledge::Reference>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Vec::is_empty")]
    pub backlink_ids: Vec<String>,
    pub id: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub trashed_at: Option<u64>,
    #[serde(default)]
    pub versions: Vec<HubKnowledgeVersion>,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub updated_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubLibraryType {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub subcategories: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubLibraryItem {
    pub id: String,
    pub title: String,
    pub type_id: String,
    #[serde(default)]
    pub subcategory: String,
    #[serde(default)]
    pub effective_date: String,
    #[serde(default)]
    pub expiry_date: String,
    #[serde(default)]
    pub superseded_by_id: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub source_org: String,
    #[serde(default)]
    pub region: String,
    #[serde(default)]
    pub code: String,
    #[serde(default = "default_validity")]
    pub validity: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub notes: String,
    #[serde(default = "default_storage_mode")]
    pub storage_mode: String,
    #[serde(default)]
    pub attached_file_name: Option<String>,
    #[serde(default)]
    pub project_ids: Vec<String>,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub updated_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubStage {
    pub id: String,
    pub name: String,
    #[serde(alias = "progress")]
    pub default_progress: u8,
    pub color: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_done: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubProjectType {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubFieldDisplay {
    pub label: String,
    pub visibility: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubFolderTemplate {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub folders: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubFileDisplayPrefs {
    #[serde(default = "default_true")]
    pub hide_cad_backup: bool,
    #[serde(default = "default_true")]
    pub hide_cad_plugins: bool,
    #[serde(default = "default_true")]
    pub hide_office_temp: bool,
    #[serde(default = "default_true")]
    pub hide_logs_cache: bool,
    #[serde(default)]
    pub custom_rules: Vec<String>,
    #[serde(default = "default_drop_policy")]
    pub drop_policy: String,
}

impl Default for HubFileDisplayPrefs {
    fn default() -> Self {
        Self {
            hide_cad_backup: true,
            hide_cad_plugins: true,
            hide_office_temp: true,
            hide_logs_cache: true,
            custom_rules: Vec::new(),
            drop_policy: default_drop_policy(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubLibraryPolicy {
    #[serde(default = "default_import_policy")]
    pub import_policy: String,
    #[serde(default)]
    pub custom_location: Option<String>,
}

impl Default for HubLibraryPolicy {
    fn default() -> Self {
        Self {
            import_policy: default_import_policy(),
            custom_location: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubPrefs {
    #[serde(default)]
    pub sidebar_collapsed: bool,
    #[serde(default = "default_true")]
    pub sidebar_show_todos: bool,
    #[serde(default = "default_true")]
    pub sidebar_show_knowledge: bool,
    #[serde(default = "default_true")]
    pub sidebar_show_library: bool,
    #[serde(default = "default_true")]
    pub show_holiday_countdown: bool,
    #[serde(default = "default_close_behavior")]
    pub close_behavior: String,
    #[serde(default = "default_true")]
    pub auto_stage_progress: bool,
    #[serde(default = "default_stages")]
    pub stages: Vec<HubStage>,
    #[serde(default = "default_project_types")]
    pub project_types: Vec<HubProjectType>,
    #[serde(default)]
    pub field_labels: BTreeMap<String, HubFieldDisplay>,
    #[serde(default = "default_folder_templates")]
    pub folder_templates: Vec<HubFolderTemplate>,
    #[serde(default = "default_review_stages")]
    pub review_stages: Vec<String>,
    #[serde(default)]
    pub todo_tags: Vec<String>,
    #[serde(default)]
    pub file_display: HubFileDisplayPrefs,
    #[serde(default)]
    pub library_policy: HubLibraryPolicy,
    #[serde(default)]
    pub auto_backup_enabled: bool,
}

impl Default for HubPrefs {
    fn default() -> Self {
        Self {
            sidebar_collapsed: false,
            sidebar_show_todos: true,
            sidebar_show_knowledge: true,
            sidebar_show_library: true,
            show_holiday_countdown: true,
            close_behavior: default_close_behavior(),
            auto_stage_progress: true,
            stages: default_stages(),
            project_types: default_project_types(),
            field_labels: BTreeMap::new(),
            folder_templates: default_folder_templates(),
            review_stages: default_review_stages(),
            todo_tags: Vec::new(),
            file_display: HubFileDisplayPrefs::default(),
            library_policy: HubLibraryPolicy::default(),
            auto_backup_enabled: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubBackupRecord {
    pub id: String,
    pub filename: String,
    pub size_bytes: u64,
    pub created_at: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubStorageStats {
    pub hub_data_bytes: u64,
    pub backups_bytes: u64,
    pub library_bytes: u64,
    pub total_bytes: u64,
    pub data_dir_display: String,
}

// ---------- IPC 输入与输出结构 ----------

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubProjectCreateInput {
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub progress_mode: Option<String>,
    pub name: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub department: String,
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub project_type: Option<String>,
    #[serde(default)]
    pub stage_id: Option<String>,
    #[serde(default)]
    pub progress: Option<u8>,
    #[serde(default)]
    pub start_date: Option<String>,
    #[serde(default)]
    pub due_date: Option<String>,
    #[serde(default)]
    pub members: Vec<HubMember>,
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubProjectUpdateInput {
    #[serde(default)]
    pub location: Option<String>,
    #[serde(
        default,
        deserialize_with = "deserialize_some_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub owner_contact_id: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_some_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub color: Option<Option<String>>,
    #[serde(default)]
    pub lifecycle_status: Option<String>,
    #[serde(default)]
    pub progress_mode: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub department: Option<String>,
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub project_type: Option<String>,
    #[serde(default)]
    pub stage_id: Option<String>,
    #[serde(default)]
    pub progress: Option<u8>,
    #[serde(default)]
    pub manual_progress: Option<bool>,
    #[serde(
        default,
        deserialize_with = "deserialize_some_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub start_date: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_some_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub due_date: Option<Option<String>>,
    #[serde(default)]
    pub members: Option<Vec<HubMember>>,
    #[serde(default)]
    pub inbox_items: Option<Vec<HubInboxItem>>,
    #[serde(default)]
    pub pinned: Option<bool>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HubParentPick {
    pub token: String,
    pub display_path: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubTodoUpsertInput {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "todo_details::nullable"
    )]
    pub start_date: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "todo_details::nullable"
    )]
    pub assignee_contact_id: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<canvas::Endpoint>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<targets::Selection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reconnect_from: Option<targets::TodoTarget>,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub completed: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "todo_details::nullable"
    )]
    pub due_date: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some_nullable"
    )]
    pub project_id: Option<Option<String>>,
    #[serde(default)]
    pub priority: Option<String>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub progress: Option<u8>,
    #[serde(default)]
    pub subtasks: Option<Vec<HubSubtask>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some_nullable"
    )]
    pub source_note_id: Option<Option<String>>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubNoteUpsertInput {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub pinned: Option<bool>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubKnowledgeUpsertInput {
    #[serde(default)]
    pub blocks: Option<Vec<knowledge::Block>>,
    #[serde(default)]
    pub references: Option<Vec<knowledge::Reference>>,
    #[serde(default)]
    pub uploads: Vec<knowledge::Upload>,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(
        default,
        deserialize_with = "deserialize_some_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub parent_id: Option<Option<String>>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(
        default,
        deserialize_with = "deserialize_some_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub cover: Option<Option<String>>,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub favorite: Option<bool>,
    #[serde(default)]
    pub save_version: Option<bool>,
    #[serde(default)]
    pub version_label: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubLibraryTypeUpsertInput {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub subcategories: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HubLibraryItemUpsertInput {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub type_id: Option<String>,
    #[serde(default)]
    pub subcategory: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expiry_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by_id: Option<String>,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub source_org: Option<String>,
    #[serde(default)]
    pub region: Option<String>,
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub validity: Option<String>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub storage_mode: Option<String>,
    #[serde(default)]
    pub project_ids: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubPackageCounts {
    pub projects: usize,
    pub todos: usize,
    pub notes: usize,
    pub knowledge_pages: usize,
    pub library_items: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubPackageExportOptions {
    #[serde(default = "default_true")]
    pub include_knowledge_attachments: bool,
    #[serde(default = "default_true")]
    pub include_library_files: bool,
    #[serde(default)]
    pub include_knowledge_history: bool,
    #[serde(default)]
    pub include_project_folders: bool,
    #[serde(default)]
    pub passphrase: Option<String>,
}

impl Default for HubPackageExportOptions {
    fn default() -> Self {
        Self {
            include_knowledge_attachments: true,
            include_library_files: true,
            include_knowledge_history: false,
            include_project_folders: false,
            passphrase: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubPackageExportFlags {
    #[serde(default = "default_true")]
    pub include_knowledge_attachments: bool,
    #[serde(default = "default_true")]
    pub include_library_files: bool,
    #[serde(default)]
    pub include_knowledge_history: bool,
    #[serde(default)]
    pub include_project_folders: bool,
}

impl Default for HubPackageExportFlags {
    fn default() -> Self {
        Self {
            include_knowledge_attachments: true,
            include_library_files: true,
            include_knowledge_history: false,
            include_project_folders: false,
        }
    }
}

impl From<&HubPackageExportOptions> for HubPackageExportFlags {
    fn from(options: &HubPackageExportOptions) -> Self {
        Self {
            include_knowledge_attachments: options.include_knowledge_attachments,
            include_library_files: options.include_library_files,
            include_knowledge_history: options.include_knowledge_history,
            include_project_folders: options.include_project_folders,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubPackageManifest {
    pub format: String,
    pub version: u32,
    pub created_at: u64,
    pub encrypted: bool,
    pub data_file: String,
    pub data_sha256: String,
    pub counts: HubPackageCounts,
    #[serde(default)]
    pub options: HubPackageExportFlags,
    #[serde(default)]
    pub bundled_library_files: usize,
    #[serde(default)]
    pub bundled_project_files: usize,
    #[serde(default)]
    pub bundled_files: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubPackageExportResult {
    pub display_path: String,
    pub encrypted: bool,
    pub incremental: bool,
    pub data_sha256: String,
    pub counts: HubPackageCounts,
    pub options: HubPackageExportFlags,
    pub bundled_library_files: usize,
    pub bundled_project_files: usize,
    pub bundled_files: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubPackageImportResult {
    pub backup_id: String,
    pub counts: HubPackageCounts,
    pub state: HubState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubCsvExportResult {
    pub display_path: String,
    pub bytes_written: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HubPackageData<P = HubProject, T = HubTodo, I = HubLibraryItem> {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    knowledge_attachments: BTreeMap<String, String>,
    version: u32,
    projects: Vec<P>,
    todos: Vec<T>,
    notes: Vec<HubStickyNote>,
    knowledge_pages: Vec<HubKnowledgePage>,
    library_types: Vec<HubLibraryType>,
    library_items: Vec<I>,
    prefs: HubPrefs,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HubEncryptedDataFile {
    version: u32,
    salt_b64: String,
    rounds: u32,
    envelope: EncryptedEnvelope,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HubBackupFile {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    knowledge_attachments: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    root_style_anchors: BTreeMap<String, String>,
    #[serde(default)]
    collection: Vec<targets::collection::Record>,
    #[serde(default)]
    contact_book: ContactBook,
    id: String,
    created_at: u64,
    #[serde(default)]
    label: Option<String>,
    state: HubState,
}

// ---------- 内部工具函数 ----------

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(1_700_000_000_000)
}

fn yyyymmdd_from_ms(ms: u64) -> String {
    let secs = (ms / 1000) as i64;
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}{m:02}{d:02}")
}

fn sanitize_space_id(space_id: &str) -> String {
    let cleaned: String = space_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "default".to_owned()
    } else {
        cleaned
    }
}

fn sanitize_file_component(name: &str, fallback: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| !matches!(c, '/' | '\\' | '\0' | ':') && !c.is_control())
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        fallback.to_owned()
    } else {
        trimmed.chars().take(120).collect()
    }
}

fn validate_folder_segment(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.len() > 200
        || trimmed
            .chars()
            .any(|c| matches!(c, '/' | '\\' | '\0' | ':') || c.is_control())
    {
        return Err(Error::Query {
            code: "INVALID_FOLDER_NAME",
        });
    }
    Ok(trimmed.to_owned())
}

fn format_display_path(path: &Path) -> String {
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let home_path = PathBuf::from(home);
        if let Ok(rel) = path.strip_prefix(&home_path) {
            let comps: Vec<String> = rel
                .components()
                .filter_map(|c| match c {
                    std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
                    _ => None,
                })
                .collect();
            if comps.is_empty() {
                return "~".to_owned();
            }
            if comps.len() <= 3 {
                return format!("~/{}", comps.join("/"));
            }
            let tail = &comps[comps.len() - 2..];
            return format!("~/…/{}", tail.join("/"));
        }
    }
    let comps: Vec<String> = path
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    if comps.is_empty() {
        return path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "本地目录".to_owned());
    }
    if comps.len() <= 3 {
        comps.join("/")
    } else {
        format!("…/{}", comps[comps.len() - 3..].join("/"))
    }
}

fn stage_bytes(path: &Path, payload: &[u8]) -> Result<PathBuf> {
    let parent = path.parent().ok_or(WorkspaceError::StorageError)?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("hub-state.json");
    let tmp_path = parent.join(format!(".{file_name}.{}.tmp", Uuid::new_v4()));
    {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&tmp_path)
            .map_err(|_| WorkspaceError::StorageError)?;
        if file
            .write_all(payload)
            .and_then(|()| file.sync_all())
            .is_err()
        {
            drop(file);
            let _ = fs::remove_file(&tmp_path);
            return Err(WorkspaceError::StorageError.into());
        }
    }
    Ok(tmp_path)
}

fn atomic_write_bytes(path: &Path, payload: &[u8]) -> Result<()> {
    let parent = path.parent().ok_or(WorkspaceError::StorageError)?;
    fs::create_dir_all(parent).map_err(|_| WorkspaceError::StorageError)?;
    publish_staged(stage_bytes(path, payload)?, path)
}

fn publish_staged(tmp_path: PathBuf, path: &Path) -> Result<()> {
    if fs::rename(&tmp_path, path).is_err() {
        let _ = fs::remove_file(&tmp_path);
        return Err(WorkspaceError::StorageError.into());
    }
    Ok(())
}

pub(super) fn atomic_write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let payload = serde_json::to_vec_pretty(value).map_err(|_| WorkspaceError::StorageError)?;
    atomic_write_bytes(path, &payload)
}

fn dir_size_bytes(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_file() {
            total = total.saturating_add(meta.len());
        } else if meta.is_dir() {
            total = total.saturating_add(dir_size_bytes(&entry.path()));
        }
    }
    total
}

fn normalize_member_role(role: &str) -> String {
    match role.trim() {
        "owner" | "participant" | "contact" => role.trim().to_owned(),
        _ => "participant".to_owned(),
    }
}

fn normalize_members(members: Vec<HubMember>) -> Vec<HubMember> {
    members
        .into_iter()
        .filter_map(|mut m| {
            let name = m.name.trim().to_owned();
            if name.is_empty() {
                return None;
            }
            if m.id.trim().is_empty() {
                m.id = Uuid::new_v4().to_string();
            }
            m.name = name;
            m.role = normalize_member_role(&m.role);
            m.note = m.note.trim().to_owned();
            Some(m)
        })
        .collect()
}

fn normalize_inbox_items(items: Vec<HubInboxItem>, now: u64) -> Vec<HubInboxItem> {
    items
        .into_iter()
        .filter_map(|mut item| {
            let title = item.title.trim().to_owned();
            if title.is_empty() {
                return None;
            }
            if item.id.trim().is_empty() {
                item.id = Uuid::new_v4().to_string();
            }
            item.title = title;
            if item.source_kind.trim().is_empty() {
                item.source_kind = "manual".to_owned();
            }
            if item.added_at == 0 {
                item.added_at = now;
            }
            Some(item)
        })
        .collect()
}

fn normalize_note_color(raw: &str) -> String {
    match raw.trim() {
        "yellow" | "blue" | "mint" | "pink" => raw.trim().to_owned(),
        _ => "yellow".to_owned(),
    }
}

fn normalize_validity(raw: &str) -> String {
    match raw.trim() {
        "unverified" | "effective" | "superseded" | "obsolete" | "upcoming" => {
            raw.trim().to_owned()
        }
        _ => "unverified".to_owned(),
    }
}

fn normalize_storage_mode(raw: &str) -> String {
    match raw.trim() {
        "reference" | "managed_copy" => raw.trim().to_owned(),
        _ => "reference".to_owned(),
    }
}

fn normalize_tags(tags: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for tag in tags {
        let cleaned = tag.trim().to_owned();
        if !cleaned.is_empty() && seen.insert(cleaned.clone()) {
            out.push(cleaned);
        }
    }
    out
}

fn normalize_prefs(mut prefs: HubPrefs) -> HubPrefs {
    if prefs.stages.is_empty() {
        prefs.stages = default_stages();
    } else {
        for stage in &mut prefs.stages {
            stage.default_progress = stage.default_progress.min(100);
        }
    }
    if prefs.project_types.is_empty() {
        prefs.project_types = default_project_types();
    }
    prefs.close_behavior = match prefs.close_behavior.trim() {
        "quit" | "hide" | "minimize" | "ask" => prefs.close_behavior.trim().to_owned(),
        _ => default_close_behavior(),
    };
    prefs.file_display.drop_policy = match prefs.file_display.drop_policy.trim() {
        "ask" | "link" | "copy" | "move" => prefs.file_display.drop_policy.trim().to_owned(),
        _ => default_drop_policy(),
    };
    prefs.library_policy.import_policy = match prefs.library_policy.import_policy.trim() {
        "ask" | "copy" | "move" | "reference" | "managed_copy" => {
            prefs.library_policy.import_policy.trim().to_owned()
        }
        _ => default_import_policy(),
    };
    prefs.todo_tags = normalize_tags(prefs.todo_tags);
    prefs
}

fn derive_todo_title_from_note(content: &str) -> String {
    let first_line = content
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    if first_line.is_empty() {
        return "便签待办".to_owned();
    }
    let truncated: String = first_line.chars().take(80).collect();
    if first_line.chars().count() > 80 {
        format!("{truncated}…")
    } else {
        truncated
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => a == b,
    }
}

fn package_counts<P, T, I>(data: &HubPackageData<P, T, I>) -> HubPackageCounts {
    HubPackageCounts {
        projects: data.projects.len(),
        todos: data.todos.len(),
        notes: data.notes.len(),
        knowledge_pages: data.knowledge_pages.len(),
        library_items: data.library_items.len(),
    }
}

fn validate_safe_backup_id(id: &str) -> Result<()> {
    if id.is_empty()
        || id.len() > 128
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(Error::Query {
            code: "INVALID_BACKUP_ID",
        });
    }
    Ok(())
}

fn copy_regular_file_incremental(src: &Path, src_meta: &fs::Metadata, dst: &Path) -> Result<()> {
    copy_checked_file(src_meta, dst, || fs::File::open(src))
}
fn copy_checked_file(
    src_meta: &fs::Metadata,
    dst: &Path,
    open: impl FnOnce() -> std::io::Result<fs::File>,
) -> Result<()> {
    if !src_meta.file_type().is_file() {
        return Ok(());
    }
    let src_len = src_meta.len();
    let src_mtime = src_meta.modified().ok();
    if let Ok(dst_meta) = fs::symlink_metadata(dst) {
        if dst_meta.file_type().is_file()
            && dst_meta.len() == src_len
            && src_mtime.is_some()
            && dst_meta.modified().ok() == src_mtime
        {
            return Ok(());
        }
    }
    let parent = dst.parent().ok_or(WorkspaceError::StorageError)?;
    fs::create_dir_all(parent).map_err(|_| WorkspaceError::StorageError)?;
    let tmp_path = parent.join(format!(".fw-export-{}.tmp", Uuid::new_v4()));
    let copy_result = (|| -> std::io::Result<()> {
        let mut src_file = open()?;
        let mut tmp_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        std::io::copy(&mut src_file, &mut tmp_file)?;
        tmp_file.flush()?;
        if let Some(mtime) = src_mtime {
            let _ = tmp_file.set_modified(mtime);
        }
        tmp_file.sync_all()?;
        Ok(())
    })();
    if copy_result.is_err() {
        let _ = fs::remove_file(&tmp_path);
        return Err(WorkspaceError::StorageError.into());
    }
    if fs::rename(&tmp_path, dst).is_err() {
        let _ = fs::remove_file(&tmp_path);
        return Err(WorkspaceError::StorageError.into());
    }
    Ok(())
}

fn is_skipped_project_dir_name(name: &str) -> bool {
    matches!(name, ".git" | "node_modules" | "target")
}

fn copy_project_dir_recursive(
    src_dir: &Path,
    dst_dir: &Path,
    canonical_target: &Path,
    private_root: &Path,
    depth: usize,
    copied_files: &mut usize,
    copied_bytes: &mut u64,
) -> Result<()> {
    if depth > MAX_EXPORT_WALK_DEPTH
        || *copied_files >= MAX_EXPORT_PROJECT_FILES
        || *copied_bytes >= MAX_EXPORT_PROJECT_BYTES
    {
        return Ok(());
    }
    // 即使用户关联了应用私有目录的上级，也不把私有附件、备份和草稿当作项目文件。
    let Ok(canon) = fs::canonicalize(src_dir) else {
        return Ok(());
    };
    if canon == canonical_target || canon.starts_with(private_root) {
        return Ok(());
    }
    let Ok(read_dir) = fs::read_dir(src_dir) else {
        return Ok(());
    };
    let mut entries: Vec<fs::DirEntry> = read_dir.flatten().collect();
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        if *copied_files >= MAX_EXPORT_PROJECT_FILES || *copied_bytes >= MAX_EXPORT_PROJECT_BYTES {
            break;
        }
        let raw_name = entry.file_name();
        let name = raw_name.to_string_lossy();
        if name == "." || name == ".." || name.contains('/') || name.contains('\\') {
            continue;
        }
        // 原件恢复区及交付的私有暂存件均不属于项目数据包。
        if name
            .to_ascii_lowercase()
            .starts_with(".folderweave-recovery-")
        {
            continue;
        }
        let entry_path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&entry_path) else {
            continue;
        };
        let ft = meta.file_type();
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            if is_skipped_project_dir_name(&name) {
                continue;
            }
            copy_project_dir_recursive(
                &entry_path,
                &dst_dir.join(&raw_name),
                canonical_target,
                private_root,
                depth + 1,
                copied_files,
                copied_bytes,
            )?;
        } else if ft.is_file() {
            let len = meta.len();
            if copied_bytes.saturating_add(len) > MAX_EXPORT_PROJECT_BYTES {
                continue;
            }
            copy_regular_file_incremental(&entry_path, &meta, &dst_dir.join(&raw_name))?;
            *copied_files += 1;
            *copied_bytes = copied_bytes.saturating_add(len);
        }
    }
    Ok(())
}

// ---------- Desktop Hub 方法实现 ----------

impl Desktop {
    fn hub_state_path(&self, space_id: &str) -> PathBuf {
        self.root
            .join("hub-state")
            .join(format!("{}.json", sanitize_space_id(space_id)))
    }

    fn hub_paths_file(&self, space_id: &str) -> PathBuf {
        self.root
            .join("hub-state")
            .join(format!("{}-paths.json", sanitize_space_id(space_id)))
    }

    fn hub_backups_dir(&self, space_id: &str) -> PathBuf {
        self.root
            .join("hub-backups")
            .join(sanitize_space_id(space_id))
    }

    fn hub_library_dir(&self, space_id: &str) -> PathBuf {
        self.root
            .join("hub-library")
            .join(sanitize_space_id(space_id))
    }

    fn all_private_paths(&self, space_id: &str) -> Result<BTreeMap<String, PathBuf>> {
        let path = self.hub_paths_file(space_id);
        match fs::read_to_string(&path) {
            Ok(raw) => serde_json::from_str(&raw).map_err(|_| WorkspaceError::StorageError.into()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(_) => Err(WorkspaceError::StorageError.into()),
        }
    }

    fn load_private_paths(&self, space_id: &str) -> Result<BTreeMap<String, PathBuf>> {
        let mut paths = self.all_private_paths(space_id)?;
        paths.retain(|id, _| {
            !id.starts_with(projects::RESERVED) && !id.starts_with(library_import::RESERVED)
        });
        Ok(paths)
    }
    fn save_private_paths(&self, space_id: &str, paths: &BTreeMap<String, PathBuf>) -> Result<()> {
        self.preserve_legacy_state(space_id)?;
        let mut all = self.all_private_paths(space_id)?;
        all.retain(|id, _| {
            id.starts_with(projects::RESERVED) || id.starts_with(library_import::RESERVED)
        });
        all.extend(paths.clone());
        atomic_write_json(&self.hub_paths_file(space_id), &all)
    }

    fn list_backups_for_space(&self, space_id: &str) -> Vec<HubBackupRecord> {
        let dir = self.hub_backups_dir(space_id);
        let Ok(entries) = fs::read_dir(&dir) else {
            return Vec::new();
        };
        let mut records = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Some(filename) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if filename.starts_with('.') {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let (id, created_at) = match fs::read_to_string(&path)
                .ok()
                .and_then(|raw| serde_json::from_str::<HubBackupFile>(&raw).ok())
            {
                Some(file) => (file.id, file.created_at),
                None => {
                    let fallback_id = filename.trim_end_matches(".json").to_owned();
                    let fallback_ts = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_millis() as u64)
                        .unwrap_or(0);
                    (fallback_id, fallback_ts)
                }
            };
            records.push(HubBackupRecord {
                id,
                filename: filename.to_owned(),
                size_bytes: meta.len(),
                created_at,
            });
        }
        records.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        records
    }

    fn compute_storage_stats(&self, space_id: &str) -> HubStorageStats {
        let state_bytes = fs::metadata(self.hub_state_path(space_id))
            .map(|m| m.len())
            .unwrap_or(0);
        let paths_bytes = fs::metadata(self.hub_paths_file(space_id))
            .map(|m| m.len())
            .unwrap_or(0);
        let hub_data_bytes = state_bytes.saturating_add(paths_bytes);
        let backups_bytes = dir_size_bytes(&self.hub_backups_dir(space_id));
        let library_bytes = dir_size_bytes(&self.hub_library_dir(space_id));
        let total_bytes = hub_data_bytes
            .saturating_add(backups_bytes)
            .saturating_add(library_bytes);
        HubStorageStats {
            hub_data_bytes,
            backups_bytes,
            library_bytes,
            total_bytes,
            data_dir_display: format_display_path(&self.root),
        }
    }

    fn hydrate_state(&self, mut state: HubState, paths: &BTreeMap<String, PathBuf>) -> HubState {
        standards::strip_private_projects(&mut state);
        state.strip_hidden_template_fields();
        state.removed_projects = state.removal_summaries();
        state.project_tree_for_view();
        state.project_backlinks();
        state.contacts = state
            .contact_book
            .list_for_workspace(&state.space_id)
            .into_iter()
            .map(contacts::Summary::from)
            .collect();
        if state.library_types.is_empty() {
            state.library_types = default_library_types();
        }
        for project in &mut state.projects {
            project.details.template_bindings = None;
            let meta = &mut project.canvas_meta;
            meta.omitted_order_folders.clear();
            meta.orders.retain(|o| {
                project
                    .folders
                    .iter()
                    .any(|f| f.id == o.root.target.folder_id)
            });
            for folder in &mut project.folders {
                let available = paths.get(&folder.id).is_some_and(|path| {
                    if let Some(expected) = state.root_bindings.get(&folder.id) {
                        targets::RootBinding::selected(&project.id, path)
                            .is_ok_and(|current| &current == expected)
                    } else {
                        // 旧授权仍可浏览，但不能从路径推导稳定身份。
                        fs::read_dir(path).is_ok()
                    }
                });
                folder.status = if available {
                    "available".to_owned()
                } else {
                    folder.display_path.clear();
                    if meta
                        .orders
                        .iter()
                        .any(|o| o.root.target.folder_id == folder.id)
                    {
                        meta.omitted_order_folders.insert(folder.id.clone());
                        meta.forget_orders(&folder.id);
                    }
                    "offline".to_owned()
                };
            }
        }
        state.backups = self.list_backups_for_space(&state.space_id);
        state.storage_stats = self.compute_storage_stats(&state.space_id);
        state
    }

    fn load_hub_state_raw(&self, space_id: &str) -> Result<HubState> {
        let path = self.hub_state_path(space_id);
        match fs::read_to_string(&path) {
            Ok(raw) => {
                let header: DiskHeader =
                    serde_json::from_str(&raw).map_err(|_| WorkspaceError::StorageError)?;
                if header.version > HUB_DISK_VERSION {
                    return Err(WorkspaceError::NewerFormat.into());
                }
                let mut state: HubState =
                    serde_json::from_str(&raw).map_err(|_| WorkspaceError::StorageError)?;
                state.version = HUB_PROTOCOL_VERSION;
                if state.space_id != space_id {
                    return Err(WorkspaceError::StaleSession.into());
                }
                for todo in &mut state.todos {
                    todo.normalize_subtask_ids();
                }
                state.validate_contacts()?;
                state.normalize_pins();
                state.read_schedule_conflicts()?;
                state.validate_versions()?;
                state.validate_collection()?;
                state.prefs = normalize_prefs(state.prefs);
                state.refresh_progress()?;
                Ok(state)
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                Ok(HubState::new(space_id.to_owned()))
            }
            Err(_) => Err(WorkspaceError::StorageError.into()),
        }
    }

    fn persist_hub_state(&self, state: &mut HubState) -> Result<()> {
        atomic_write_bytes(
            &self.hub_state_path(&state.space_id),
            &self.encode_next_hub_state(state)?,
        )
    }

    // 撤权不能靠回写旧路径来撤销。先完成工作台序列化和临时文件落盘，再删除授权。
    // 最后的原子发布若失败，保留失联占位，要求所有窗口失效并允许原操作安全重试。
    fn persist_root_removal(
        &self,
        state: &mut HubState,
        paths: &BTreeMap<String, PathBuf>,
        revoked: bool,
    ) -> Result<()> {
        if !revoked {
            return self.persist_hub_state(state);
        }
        let space_id = state.space_id.clone();
        self.persist_after_revocation(state, || self.save_private_paths(&space_id, paths))
    }

    fn persist_after_revocation(
        &self,
        state: &mut HubState,
        revoke: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let path = self.hub_state_path(&state.space_id);
        let staged = stage_bytes(&path, &self.encode_next_hub_state(state)?)?;
        if let Err(error) = revoke() {
            let _ = fs::remove_file(staged);
            return Err(error);
        }
        #[cfg(test)]
        tests::reads::after_io();
        publish_staged(staged, &path).map_err(|_| Error::Query {
            code: "ROOTS_REVOKED",
        })
    }

    fn preserve_legacy_state(&self, space: &str) -> Result<()> {
        let path = self.hub_state_path(space);
        let bytes = match fs::read(&path) {
            Ok(data) => data,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err(WorkspaceError::StorageError.into()),
        };
        let header: DiskHeader =
            serde_json::from_slice(&bytes).map_err(|_| WorkspaceError::StorageError)?;
        if header.version > HUB_DISK_VERSION {
            return Err(WorkspaceError::NewerFormat.into());
        }
        if header.version == HUB_DISK_VERSION {
            return Ok(());
        }
        // 不覆盖同名备份。首次写失败后仅在原始字节一致时允许重试。
        let backup = path.with_extension("v1.bak");
        let stage = stage_bytes(&backup, &bytes)?;
        let linked = fs::hard_link(&stage, &backup);
        let _ = fs::remove_file(stage);
        if linked.is_err()
            && !(fs::symlink_metadata(&backup).is_ok_and(|m| m.is_file())
                && fs::read(backup).is_ok_and(|saved| saved == bytes))
        {
            return Err(WorkspaceError::StorageError.into());
        }
        Ok(())
    }

    fn encode_next_hub_state(&self, state: &mut HubState) -> Result<Vec<u8>> {
        self.preserve_legacy_state(&state.space_id)?;
        state.normalize_pins();
        state.prune_detached_todos();
        state.check_schedule_edits()?;
        state.refresh_progress()?;
        state.validate_versions()?;
        state.validate_collection()?;
        // 与前端的 Number 保持精确一致，不能回绕到旧窗口仍持有的修订。
        if state.revision >= (1 << 53) - 1 {
            return Err(WorkspaceError::StorageError.into());
        }
        state.revision += 1;
        Self::serialize_hub_state(state)
    }

    fn serialize_hub_state(state: &HubState) -> Result<Vec<u8>> {
        let mut to_store = state.clone();
        to_store.version = HUB_DISK_VERSION;
        to_store.backups.clear();
        to_store.schedule_conflicts.clear();
        to_store.storage_stats = HubStorageStats::default();
        serde_json::to_vec_pretty(&StoredHubState {
            state: &to_store,
            operations: &to_store.operations,
            removals: &to_store.removals,
            transfers: &to_store.transfers,
            handoff: &to_store.handoff,
            deliveries: &to_store.deliveries,
            excerpts: &to_store.excerpts,
            library_import: &to_store.library_import,
            activities: &to_store.activities,
            timeline: &to_store.timeline,
            root_bindings: &to_store.root_bindings,
            delivery_denials: &to_store.delivery_denials,
            contact_book: &to_store.contact_book,
            collection: &to_store.collection,
        })
        .map_err(|_| WorkspaceError::StorageError.into())
    }

    fn create_backup_internal(
        &self,
        space_id: &str,
        snapshot_state: HubState,
        label: Option<&str>,
    ) -> Result<HubBackupRecord> {
        self.create_backup_with_digest(space_id, snapshot_state, label)
            .map(|(r, _)| r)
    }

    fn create_backup_with_digest(
        &self,
        space_id: &str,
        snapshot_state: HubState,
        label: Option<&str>,
    ) -> Result<(HubBackupRecord, String)> {
        self.write_backup(space_id, snapshot_state, label, false)
    }

    fn verified_daily(&self, space: &str, record: &HubBackupRecord) -> bool {
        if !record
            .id
            .strip_prefix("auto-")
            .is_some_and(|v| Uuid::parse_str(v).is_ok())
            || record.filename
                != format!(
                    "backup-{}-{}.json",
                    yyyymmdd_from_ms(record.created_at),
                    record.id
                )
        {
            return false;
        }
        let path = self.hub_backups_dir(space).join(&record.filename);
        if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
            return false;
        }
        let Ok(bytes) = fs::read(path) else {
            return false;
        };
        let Ok(doc) = serde_json::from_slice::<HubBackupFile>(&bytes) else {
            return false;
        };
        doc.id == record.id
            && doc.created_at == record.created_at
            && doc.state.space_id == space
            && doc.state.version == HUB_PROTOCOL_VERSION
            && handoff::Ledger::confirms_backup(self, space, &doc.id, &bytes)
    }

    fn backup_on_open(&self, state: &HubState) -> Result<()> {
        if !state.prefs.auto_backup_enabled {
            return Ok(());
        }
        let space = &state.space_id;
        let today = yyyymmdd_from_ms(now_ms());
        let mut daily: Vec<_> = self
            .list_backups_for_space(space)
            .into_iter()
            .filter(|r| self.verified_daily(space, r))
            .collect();
        if !daily
            .iter()
            .any(|r| yyyymmdd_from_ms(r.created_at) == today)
        {
            let (record, _) = self.write_backup(space, state.clone(), Some("自动备份"), true)?;
            daily.push(record);
        }
        daily.sort_by_key(|r| std::cmp::Reverse(r.created_at));
        for old in daily.into_iter().skip(7) {
            if !self.verified_daily(space, &old) {
                continue;
            }
            fs::remove_file(self.hub_backups_dir(space).join(old.filename))
                .map_err(|_| WorkspaceError::StorageError)?;
        }
        Ok(())
    }

    fn write_backup(
        &self,
        space_id: &str,
        mut snapshot_state: HubState,
        label: Option<&str>,
        automatic: bool,
    ) -> Result<(HubBackupRecord, String)> {
        snapshot_state.ensure_exportable_schedule()?;
        let now = now_ms();
        let uuid = Uuid::new_v4();
        let id = if automatic {
            format!("auto-{uuid}")
        } else {
            uuid.to_string()
        };
        let date = yyyymmdd_from_ms(now);
        let filename = format!("backup-{date}-{id}.json");
        let backup_path = self.hub_backups_dir(space_id).join(&filename);
        let root_style_anchors = snapshot_state.root_style_anchors();
        snapshot_state.backups.clear();
        snapshot_state.storage_stats = HubStorageStats::default();
        let (knowledge_attachments, pending_knowledge) =
            self.pack_knowledge(&mut snapshot_state, false, true)?;
        let file_doc = HubBackupFile {
            knowledge_attachments,
            root_style_anchors,
            collection: std::mem::take(&mut snapshot_state.collection),
            contact_book: std::mem::take(&mut snapshot_state.contact_book),
            id: id.clone(),
            created_at: now,
            label: label
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned),
            state: snapshot_state,
        };
        let payload =
            serde_json::to_vec_pretty(&file_doc).map_err(|_| WorkspaceError::StorageError)?;
        let checksum = weave_app::sha256_hex(&payload);
        file_doc
            .state
            .handoff
            .register_backup(self, space_id, &id, &checksum)?;
        atomic_write_bytes(&backup_path, &payload)?;
        for file in pending_knowledge {
            file.commit();
        }
        Ok((
            HubBackupRecord {
                id,
                filename,
                size_bytes: payload.len() as u64,
                created_at: now,
            },
            checksum,
        ))
    }

    /// 校验当前会话有效（供无需写入的导出/对话框前检查使用）。
    pub fn hub_require_session(&self, session: &str) -> Result<()> {
        drop(self.active(session)?);
        Ok(())
    }

    /// 校验当前会话有效且处于可写模式（供打开原生选择器前快速拦截只读模式）。
    pub fn hub_require_writable(&self, session: &str) -> Result<String> {
        let mut inner = self.active(session)?;
        let view = inner.store()?.current()?;
        if view.mode == AccessMode::ReadOnly {
            return Err(WorkspaceError::ReadOnly.into());
        }
        Ok(view.active_id)
    }

    /// 校验可写且目标项目存在（用于打开原生选择器前快速失败）。
    pub fn hub_require_writable_project(&self, session: &str, project_id: &str) -> Result<()> {
        let space_id = self.hub_require_writable(session)?;
        let state = self.load_hub_state_raw(&space_id)?;
        if !state.projects.iter().any(|p| p.id == project_id) {
            return Err(Error::Query { code: "NOT_FOUND" });
        }
        Ok(())
    }

    /// 校验可写且目标资料条目存在（用于打开原生选择器前快速失败）。
    pub fn hub_require_writable_library_item(&self, session: &str, item_id: &str) -> Result<()> {
        let space_id = self.hub_require_writable(session)?;
        let state = self.load_hub_state_raw(&space_id)?;
        if !state.library_items.iter().any(|item| item.id == item_id) {
            return Err(Error::Query { code: "NOT_FOUND" });
        }
        if state.library_import.owns(item_id) {
            return Err(Error::Query {
                code: "STORAGE_MODE_CONFLICT",
            });
        }
        Ok(())
    }

    fn active_space_for_write(&self, session: &str) -> Result<(MutexGuard<'_, Inner>, String)> {
        let mut inner = self.active(session)?;
        let view = inner.store()?.current()?;
        if view.mode == AccessMode::ReadOnly {
            return Err(WorkspaceError::ReadOnly.into());
        }
        self.preserve_legacy_state(&view.active_id)?;
        Ok((inner, view.active_id))
    }

    /// 真实文件操作必须持有当前会话锁直到完成，不能沿用管理数据的整理权限。
    fn active_space_for_original_write(
        &self,
        session: &str,
    ) -> Result<(MutexGuard<'_, Inner>, String)> {
        let mut inner = self.active(session)?;
        let view = inner.store()?.current()?;
        if view.mode != AccessMode::Manage {
            return Err(WorkspaceError::ReadOnly.into());
        }
        self.preserve_legacy_state(&view.active_id)?;
        Ok((inner, view.active_id))
    }

    pub fn hub_state_read(&self, session: &str) -> Result<HubState> {
        let mut inner = self.active(session)?;
        let view = inner.store()?.current()?;
        let state = self.load_hub_state_raw(&view.active_id)?;
        if view.mode.can_organize() {
            // 未知残留不阻断工作台读取；下一次交接写入会给出明确错误。
            let _ = handoff::recover(self, &state);
            // 持有当前空间锁，首次可写读取时按 UTC 日去重，备份故障不能锁死工作台。
            if self.backup_on_open(&state).is_err() {
                eprintln!("工作台自动备份失败，将在下次打开时重试");
            }
        }
        let paths = self.load_private_paths(&view.active_id)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_project_create(
        &self,
        session: &str,
        input: HubProjectCreateInput,
    ) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let mut state = self.load_hub_state_raw(&space_id)?;
        let paths = self.load_private_paths(&space_id)?;
        let project = Self::new_project(&state, input)?;
        state
            .timeline
            .push(activity::Snapshot::created(&project, state.revision + 1));
        state.projects.push(project);
        self.persist_hub_state(&mut state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    fn new_project(state: &HubState, input: HubProjectCreateInput) -> Result<HubProject> {
        let name = input.name.trim().to_owned();
        if name.is_empty() {
            return Err(Error::Query {
                code: "INVALID_INPUT",
            });
        }
        let now = now_ms();
        let stage_id = input
            .stage_id
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                state
                    .prefs
                    .stages
                    .first()
                    .map(|s| s.id.clone())
                    .unwrap_or_else(default_stage_id)
            });
        let stage_default_progress = state
            .prefs
            .stages
            .iter()
            .find(|s| s.id == stage_id)
            .map(|s| s.default_progress.min(100))
            .unwrap_or_else(default_progress);
        let progress = input.progress.unwrap_or(stage_default_progress);
        let mut details = projects::Details::new(input.progress_mode.as_deref(), progress)?;
        details.location = projects::location(&input.location)?;
        if !state.prefs.stages.iter().any(|s| s.id == stage_id) {
            return Err(projects::invalid());
        }
        todo_details::check_dates(input.start_date.as_deref(), input.due_date.as_deref())?;
        let project_type = input
            .project_type
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(default_project_type);
        let project = HubProject {
            id: Uuid::new_v4().to_string(),
            name,
            notes: input.notes,
            department: input.department.trim().to_owned(),
            code: input.code.trim().to_owned(),
            project_type,
            stage_id,
            progress,
            manual_progress: true,
            details,
            start_date: input
                .start_date
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            due_date: input
                .due_date
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            members: normalize_members(input.members),
            folders: Vec::new(),
            inbox_items: Vec::new(),
            pinned: input.pinned,
            canvas_meta: HubProjectCanvasMeta::default(),
            last_opened_at: now,
            updated_at: now,
            created_at: now,
        };
        Ok(project)
    }

    pub fn hub_project_touch(&self, session: &str, project_id: &str) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let mut state = self.load_hub_state_raw(&space_id)?;
        let paths = self.load_private_paths(&space_id)?;
        let project = state
            .projects
            .iter_mut()
            .find(|p| p.id == project_id)
            .ok_or(Error::Query { code: "NOT_FOUND" })?;
        project.last_opened_at = now_ms();
        self.persist_hub_state(&mut state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    /// 零污染目录关联内部实现：不向用户目录写入 `.folderweave/` 或任何字节。
    pub fn hub_project_link_folder_path(
        &self,
        session: &str,
        project_id: &str,
        folder_path: &Path,
        kind: Option<&str>,
    ) -> Result<HubState> {
        let (mut inner, space_id) = self.active_space_for_write(session)?;
        if !folder_path.exists() || !folder_path.is_dir() {
            return Err(BrowseError::VolumeOffline.into());
        }
        let mut state = self.load_hub_state_raw(&space_id)?;
        let mut paths = self.load_private_paths(&space_id)?;
        let project = state
            .projects
            .iter_mut()
            .find(|p| p.id == project_id)
            .ok_or(Error::Query { code: "NOT_FOUND" })?;

        let binding = targets::RootBinding::selected(project_id, folder_path)?;
        let now = now_ms();
        // 撤销项目移除时可能只恢复了原绑定，未恢复私有路径。只在用户重新选择
        // 同一物理根且项目内仅有一个匹配项时接回原号，绝不按目录名称接替。
        let same_binding = |f: &HubLinkedFolder| state.root_bindings.get(&f.id) == Some(&binding);
        let name = folder_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "已关联目录".to_owned());
        let mut matches = project.folders.iter_mut().filter(|f| same_binding(f));
        if let (Some(folder), None) = (matches.next(), matches.next()) {
            if !paths.contains_key(&folder.id) {
                let id = folder.id.clone();
                folder.name = name;
                folder.display_path = format_display_path(folder_path);
                folder.status = "available".into();
                project.updated_at = now;
                self.reauthorize_original(&mut state, project_id, &id, folder_path, &binding)?;
                paths.insert(id.clone(), folder_path.to_path_buf());
                inner.clear_folder_pages();
                inner.clear_versions();
                inner.stop_collection(Some(&id));
                return Ok(self.hydrate_state(state, &paths));
            }
        }
        // 同一路径存在多个旧入口时，优先刷新已确认的实际根，不将其他绑定悄悄改指它。
        let same_location = |f: &HubLinkedFolder| {
            paths
                .get(&f.id)
                .is_some_and(|stored| same_path(stored, folder_path))
        };
        let existing = project
            .folders
            .iter()
            .position(|f| same_binding(f) && same_location(f))
            .or_else(|| project.folders.iter().position(same_location));
        if let Some(pos) = existing {
            let existing = &mut project.folders[pos];
            let id = existing.id.clone();
            if state.root_bindings.get(&id) != Some(&binding) {
                if let Some(old) = state.root_bindings.get(&id) {
                    state
                        .delivery_denials
                        .entry(project_id.to_owned())
                        .or_default()
                        .insert((id.clone(), old.root_key.clone()));
                }
                project.canvas_meta.isolate_root_style(&id);
            }
            state.root_bindings.insert(existing.id.clone(), binding);
            existing.status = "available".to_owned();
            existing.display_path = format_display_path(folder_path);
            project.updated_at = now;
            self.persist_hub_state(&mut state)?;
            inner.clear_folder_pages();
            inner.clear_versions();
            inner.stop_collection(Some(&id));
            return Ok(self.hydrate_state(state, &paths));
        }

        let folder_id = Uuid::new_v4().to_string();
        let resolved_kind = if project.folders.is_empty() {
            "primary".to_owned()
        } else {
            match kind.map(str::trim) {
                Some("primary") => {
                    for f in &mut project.folders {
                        if f.kind == "primary" {
                            f.kind = "linked".to_owned();
                        }
                    }
                    "primary".to_owned()
                }
                _ => "linked".to_owned(),
            }
        };

        let linked = HubLinkedFolder {
            id: folder_id.clone(),
            name,
            display_path: format_display_path(folder_path),
            kind: resolved_kind,
            status: "available".to_owned(),
            linked_at: now,
        };
        project.folders.push(linked);
        project.updated_at = now;
        state.root_bindings.insert(folder_id.clone(), binding);
        paths.insert(folder_id, folder_path.to_path_buf());
        self.save_private_paths(&space_id, &paths)?;
        self.persist_hub_state(&mut state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_register_parent_pick(
        &self,
        session: &str,
        parent_path: PathBuf,
    ) -> Result<HubParentPick> {
        let (mut inner, _space_id) = self.active_space_for_write(session)?;
        if !parent_path.exists() || !parent_path.is_dir() {
            return Err(BrowseError::VolumeOffline.into());
        }
        let token = Uuid::new_v4().to_string();
        let display_path = format_display_path(&parent_path);
        let key = Browser::probe_root(&parent_path)?;
        inner.parent_picks.insert(token.clone(), (parent_path, key));
        Ok(HubParentPick {
            token,
            display_path,
        })
    }

    pub fn hub_project_create_folder(
        &self,
        session: &str,
        project_id: &str,
        parent_token: &str,
        folder_name: &str,
        subfolders: Vec<String>,
    ) -> Result<HubState> {
        let clean_name = validate_folder_segment(folder_name)?;
        let mut clean_subs = Vec::new();
        let mut seen_subs = BTreeSet::new();
        for sub in subfolders {
            let trimmed = sub.trim();
            if trimmed.is_empty() {
                continue;
            }
            let valid = validate_folder_segment(trimmed)?;
            if seen_subs.insert(valid.clone()) {
                clean_subs.push(valid);
            }
        }

        let (mut inner, space_id) = self.active_space_for_original_write(session)?;
        let mut state = self.load_hub_state_raw(&space_id)?;
        let mut paths = self.load_private_paths(&space_id)?;
        if !state.projects.iter().any(|p| p.id == project_id) {
            return Err(Error::Query { code: "NOT_FOUND" });
        }

        let (parent_dir, expected) =
            inner
                .parent_picks
                .get(parent_token)
                .cloned()
                .ok_or(Error::Query {
                    code: "INVALID_PARENT_TOKEN",
                })?;
        if !parent_dir.exists() || !parent_dir.is_dir() {
            return Err(BrowseError::VolumeOffline.into());
        }

        if Browser::probe_root(&parent_dir)? != expected {
            return Err(Error::Query {
                code: "IDENTITY_CHANGED",
            });
        }
        Browser::require_non_repository(&parent_dir)?;
        originals::check_name(&clean_name)?;
        for name in &clean_subs {
            originals::check_name(name)?;
        }
        let target = parent_dir.join(&clean_name);
        if target.exists() {
            return Err(Error::Query {
                code: "TARGET_EXISTS",
            });
        }
        fs::create_dir(&target).map_err(|err| {
            if err.kind() == std::io::ErrorKind::AlreadyExists {
                Error::Query {
                    code: "TARGET_EXISTS",
                }
            } else {
                WorkspaceError::StorageError.into()
            }
        })?;
        for sub in &clean_subs {
            fs::create_dir(target.join(sub)).map_err(|_| WorkspaceError::StorageError)?;
        }
        inner.parent_picks.remove(parent_token);

        let now = now_ms();
        let folder_id = Uuid::new_v4().to_string();
        let project = state
            .projects
            .iter_mut()
            .find(|p| p.id == project_id)
            .ok_or(Error::Query { code: "NOT_FOUND" })?;
        let kind = if project.folders.is_empty() {
            "primary".to_owned()
        } else {
            "linked".to_owned()
        };
        project.folders.push(HubLinkedFolder {
            id: folder_id.clone(),
            name: clean_name,
            display_path: format_display_path(&target),
            kind,
            status: "available".to_owned(),
            linked_at: now,
        });
        project.updated_at = now;
        state.root_bindings.insert(
            folder_id.clone(),
            targets::RootBinding::selected(project_id, &target)?,
        );
        paths.insert(folder_id, target);
        self.save_private_paths(&space_id, &paths)?;
        self.persist_hub_state(&mut state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_project_unlink_folder(
        &self,
        session: &str,
        project_id: &str,
        folder_id: &str,
    ) -> Result<HubState> {
        let (mut inner, space_id) = self.active_space_for_write(session)?;
        let mut state = self.load_hub_state_raw(&space_id)?;
        let mut paths = self.load_private_paths(&space_id)?;
        let project = state
            .projects
            .iter_mut()
            .find(|p| p.id == project_id)
            .ok_or(Error::Query { code: "NOT_FOUND" })?;
        let Some(pos) = project.folders.iter().position(|f| f.id == folder_id) else {
            return Err(Error::Query { code: "NOT_FOUND" });
        };
        let removed = project.folders.remove(pos);
        project.canvas_meta.forget_orders(folder_id);
        if removed.kind == "primary" {
            if let Some(first) = project.folders.first_mut() {
                first.kind = "primary".to_owned();
            }
        }
        project.updated_at = now_ms();
        if let Some(old) = state.root_bindings.remove(folder_id) {
            state
                .delivery_denials
                .entry(project_id.to_owned())
                .or_default()
                .insert((folder_id.to_owned(), old.root_key));
        }
        let revoked = paths.remove(folder_id).is_some();
        inner.stop_collection(Some(folder_id));
        inner.clear_folder_pages();
        inner.clear_versions();
        self.persist_root_removal(&mut state, &paths, revoked)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_project_open_folder(
        &self,
        session: &str,
        project_id: &str,
        folder_id: &str,
    ) -> Result<Page> {
        let (abs_path, expected) = {
            let mut inner = self.active(session)?;
            let view = inner.store()?.current()?;
            let space_id = view.active_id;
            let state = self.load_hub_state_raw(&space_id)?;
            let project = state
                .projects
                .iter()
                .find(|p| p.id == project_id)
                .ok_or(Error::Query { code: "NOT_FOUND" })?;
            if !project.folders.iter().any(|f| f.id == folder_id) {
                return Err(Error::Query { code: "NOT_FOUND" });
            }
            let paths = self.load_private_paths(&space_id)?;
            let path = state.checked_folder_path(&paths, project_id, folder_id, false)?;
            (
                path,
                state
                    .root_bindings
                    .get(folder_id)
                    .map(|binding| binding.root_key.clone()),
            )
        };

        if !abs_path.exists() || !abs_path.is_dir() {
            return Err(BrowseError::VolumeOffline.into());
        }

        let ticket = self.begin(session)?;
        // 目录浏览只返回 Page。最近访问由显式 hub_project_touch 更新并返回工作台修订。
        self.selected_with_root(session, ticket, Some(&abs_path), expected.as_deref())?
            .ok_or(BrowseError::VolumeOffline.into())
    }

    /// 所有原生窗口共享会话锁。授权、读取、重放判定和原子替换在同一临界区。
    fn guarded_hub_write<T: Serialize>(
        &self,
        session: &str,
        guard: HubWriteGuard,
        action: &str,
        input: T,
        select: impl FnOnce(&HubState, &T) -> Result<Vec<targets::Selection>>,
        apply: impl FnOnce(&mut HubState, T, &mut HubPending) -> Result<Option<activity::Change>>,
    ) -> Result<HubState> {
        self.guarded_hub_write_while(session, guard, (action, None), input, select, apply)
    }

    fn guarded_hub_write_while<T: Serialize>(
        &self,
        session: &str,
        guard: HubWriteGuard,
        (action, watch): (&str, Option<Uuid>),
        input: T,
        select: impl FnOnce(&HubState, &T) -> Result<Vec<targets::Selection>>,
        apply: impl FnOnce(&mut HubState, T, &mut HubPending) -> Result<Option<activity::Change>>,
    ) -> Result<HubState> {
        let space_id = guard.space_id.clone();
        if guard.operation_id.is_empty()
            || guard.operation_id.len() > 128
            || !guard
                .operation_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_:.".contains(&b))
        {
            return Err(Error::Query {
                code: "INVALID_INPUT",
            });
        }
        // 先经 Value 规范化对象键顺序，避免画布散列表在重试时产生不同摘要。
        let mut request =
            serde_json::to_value((&space_id, guard.expected_revision, action, &input)).map_err(
                |_| Error::Query {
                    code: "INVALID_INPUT",
                },
            )?;
        request.sort_all_objects();
        let request_sha256 =
            weave_app::sha256_hex(&serde_json::to_vec(&request).map_err(|_| Error::Query {
                code: "INVALID_INPUT",
            })?);
        // 扫描期间释放会话锁。重新加锁后再次判定权限、重放和版本，再核验扫描证据。
        let mut select = Some(select);
        let mut prepared = None;
        let (mut inner, mut state, mut paths) = loop {
            let (inner, active) = self.active_space_for_write(session)?;
            if active != space_id {
                return Err(WorkspaceError::StaleSession.into());
            }
            let state = self.load_hub_state_raw(&space_id)?;
            let paths = self.load_private_paths(&space_id)?;
            if state
                .transfers
                .values()
                .any(|b| b.reserves(&guard.operation_id))
            {
                return Err(Error::Query {
                    code: "OPERATION_CONFLICT",
                });
            }
            if let Some(prior) = state.operations.get(&guard.operation_id) {
                if prior.request_sha256 != request_sha256 {
                    return Err(Error::Query {
                        code: "OPERATION_CONFLICT",
                    });
                }
                return Ok(self.hydrate_state(state, &paths));
            }
            if state.revision != guard.expected_revision {
                return Err(WorkspaceError::StaleRevision.into());
            }
            if let Some(select) = select.take() {
                let requested = select(&state, &input)?;
                if !requested.is_empty() {
                    let permit = watch
                        .map(|id| inner.watch_permission(&self.label, id))
                        .transpose()?;
                    drop(inner);
                    prepared = Some(self.prepare_selections(
                        session,
                        &guard,
                        requested,
                        action,
                        permit.as_ref(),
                    ));
                    continue;
                }
            }
            break (inner, state, paths);
        };
        let proofs = prepared.transpose()?.unwrap_or_default();
        let window = inner.window(&self.label)?;
        let mut pending = HubPending {
            display_change: None,
            project_template: window.project_template.prepared.clone(),
            schedule_nonce: window.schedule_nonce,
            lifecycle_change: None,
            project_roots: None,
            library_removal: None,
            standards: window.standards.clone(),
            replacement: None,
            subtask_changes: Vec::new(),
            proofs,
            watch: None,
            images: Vec::new(),
            history: window.canvas_history.clone(),
        };
        let change = apply(&mut state, input, &mut pending)?;
        if action == "project.template" {
            pending
                .project_template
                .as_ref()
                .ok_or(WorkspaceError::StaleRevision)?
                .check_grants(self, &mut inner)?;
        }
        if let Some(change) = &pending.watch {
            change.verify(&inner, &self.label)?;
        }
        for proof in pending.proofs {
            proof.verify(self, session, &mut inner)?;
        }
        let revision = state
            .revision
            .checked_add(1)
            .ok_or(WorkspaceError::StorageError)?;
        if let Some(change) = change {
            let mut committed = change.commit(space_id, revision);
            committed.subtask_changes = pending.subtask_changes;
            committed.standard_replacement = pending.replacement;
            committed.removed_library_created_at =
                pending.library_removal.as_ref().map(|(_, at)| *at);
            committed.lifecycle_change = pending.lifecycle_change;
            state
                .activities
                .insert(guard.operation_id.clone(), committed);
        }
        state.operations.insert(
            guard.operation_id,
            HubWriteReceipt {
                request_sha256,
                revision,
            },
        );
        if let Some(change) = pending.project_roots {
            self.commit_project_roots(&mut inner, &mut state, &mut paths, change)?;
        } else if let Some((id, _)) = pending.library_removal {
            let mut all = self.all_private_paths(&state.space_id)?;
            state.library_import.forget(&id, &mut all);
            let key = format!("lib:{id}");
            all.remove(&key);
            paths.remove(&key);
            let path = self.hub_paths_file(&state.space_id);
            self.persist_after_revocation(&mut state, || {
                atomic_write_json(&path, &all)?;
                inner.revoke_library_reads();
                Ok(())
            })?;
        } else {
            self.persist_hub_state(&mut state)?;
        }
        if let Some(change) = pending.watch {
            change.commit(&mut inner, &self.label);
        }
        // 仅已提交的文件可见性变化才撤销全部窗口的旧目录证据和收集监听。
        if let Some(changed) = pending.display_change {
            if changed {
                inner.clear_folder_pages();
                inner.clear_versions();
                inner.stop_collection(None);
            }
        } else if let Some(window) = inner.windows.get_mut(&self.label) {
            window.standards = None;
            window.canvas_history = pending.history;
            window.clear_versions();
        }
        for image in pending.images {
            image.commit();
        }
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_todo_upsert(
        &self,
        session: &str,
        input: HubTodoUpsertInput,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        self.guarded_hub_write(
            session,
            guard,
            "todo.upsert",
            input,
            |state, input| input.todo_selections(state),
            Self::apply_todo,
        )
    }

    pub fn hub_todo_delete(
        &self,
        session: &str,
        todo_id: &str,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        self.guarded_hub_write(
            session,
            guard,
            "todo.delete",
            todo_id,
            |_, _| Ok(Vec::new()),
            |state, todo_id, _| {
                let (pos, _) = unique_target(
                    state
                        .todos
                        .iter()
                        .enumerate()
                        .filter(|(_, t)| t.id == todo_id),
                )?;
                if state.has_successor(todo_id) {
                    return Err(Error::Query {
                        code: "DEPENDENCY_IN_USE",
                    });
                }
                let removed = state.todos.remove(pos);
                state.forget_detached_todo(todo_id);
                for note in &mut state.notes {
                    if note.converted_todo_id.as_deref() == Some(todo_id) {
                        note.converted_todo_id = None;
                    }
                }
                Ok(Some(activity::Change {
                    object_kind: "todo",
                    object_id: removed.id,
                    project_id: removed.project_id,
                    reason: "todo.deleted",
                }))
            },
        )
    }

    pub fn hub_note_upsert(
        &self,
        session: &str,
        input: HubNoteUpsertInput,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        self.guarded_hub_write(
            session,
            guard,
            "note.upsert",
            input,
            |_, _| Ok(vec![]),
            |state, input, _| {
                let now = now_ms();
                let (note, reason) = if let Some(id) = input.id {
                    // 带编号的请求只能编辑现存便笺，失焦晚到不得重建已删除的来源。
                    let note = unique_target(state.notes.iter_mut().filter(|n| n.id == id))?;
                    let prior = note.clone();
                    if let Some(content) = input.content {
                        note.content = content;
                    }
                    if let Some(color) = input.color {
                        note.color = normalize_note_color(&color);
                    }
                    if let Some(pinned) = input.pinned {
                        note.pinned = pinned;
                    }
                    if *note == prior {
                        return Ok(None);
                    }
                    note.updated_at = now;
                    (&*note, "note.updated")
                } else {
                    state.notes.push(HubStickyNote {
                        id: Uuid::new_v4().to_string(),
                        content: input.content.unwrap_or_default(),
                        color: input
                            .color
                            .as_deref()
                            .map(normalize_note_color)
                            .unwrap_or_else(default_note_color),
                        pinned: input.pinned.unwrap_or(false),
                        converted_todo_id: None,
                        created_at: now,
                        updated_at: now,
                    });
                    (
                        state.notes.last().ok_or(WorkspaceError::StorageError)?,
                        "note.created",
                    )
                };
                Ok(Some(activity::Change {
                    object_kind: "note",
                    object_id: note.id.clone(),
                    project_id: None,
                    reason,
                }))
            },
        )
    }

    pub fn hub_note_delete(
        &self,
        session: &str,
        note_id: &str,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        self.guarded_hub_write(
            session,
            guard,
            "note.delete",
            note_id,
            |_, _| Ok(vec![]),
            |state, id, _| {
                let (pos, _) =
                    unique_target(state.notes.iter().enumerate().filter(|(_, n)| n.id == id))?;
                state.notes.remove(pos);
                for todo in &mut state.todos {
                    if todo.source_note_id.as_deref() == Some(id) {
                        todo.source_note_id = None;
                    }
                }
                Ok(Some(activity::Change {
                    object_kind: "note",
                    object_id: id.into(),
                    project_id: None,
                    reason: "note.deleted",
                }))
            },
        )
    }

    pub fn hub_note_to_todo(
        &self,
        session: &str,
        note_id: &str,
        project_id: Option<&str>,
        due_date: Option<&str>,
        priority: Option<&str>,
        guard: Option<HubWriteGuard>,
    ) -> Result<HubState> {
        self.convert_note(
            session,
            note_id,
            project_id,
            due_date,
            priority,
            guard.ok_or(WorkspaceError::StaleRevision)?,
        )
    }

    pub fn hub_library_type_upsert(
        &self,
        session: &str,
        input: HubLibraryTypeUpsertInput,
    ) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let name = input.name.trim().to_owned();
        if name.is_empty() {
            return Err(Error::Query {
                code: "INVALID_INPUT",
            });
        }
        let mut state = self.load_hub_state_raw(&space_id)?;
        let paths = self.load_private_paths(&space_id)?;
        if state.library_types.is_empty() {
            state.library_types = default_library_types();
        }
        let existing_pos = input
            .id
            .as_deref()
            .filter(|id| !id.trim().is_empty())
            .and_then(|id| state.library_types.iter().position(|t| t.id == id));

        if let Some(pos) = existing_pos {
            let lib_type = &mut state.library_types[pos];
            lib_type.name = name;
            if let Some(icon) = input.icon {
                let trimmed = icon.trim().to_owned();
                if !trimmed.is_empty() {
                    lib_type.icon = trimmed;
                }
            }
            if let Some(subs) = input.subcategories {
                lib_type.subcategories = normalize_tags(subs);
            }
        } else {
            let id = input
                .id
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("type-{}", Uuid::new_v4()));
            state.library_types.push(HubLibraryType {
                id,
                name,
                icon: input
                    .icon
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "folder".to_owned()),
                subcategories: input.subcategories.map(normalize_tags).unwrap_or_default(),
            });
        }

        self.persist_hub_state(&mut state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    #[cfg(test)]
    fn hub_library_item_upsert(
        &self,
        s: &str,
        input: HubLibraryItemUpsertInput,
    ) -> Result<HubState> {
        self.library_item_upsert(
            s,
            input,
            tests::write_guard(&self.hub_state_read(s)?, &Uuid::new_v4().to_string()),
        )
    }
    #[cfg(test)]
    fn hub_library_item_delete(&self, s: &str, id: &str) -> Result<HubState> {
        self.library_item_delete(
            s,
            id,
            tests::write_guard(&self.hub_state_read(s)?, &Uuid::new_v4().to_string()),
        )
    }

    pub fn library_item_upsert(
        &self,
        session: &str,
        input: HubLibraryItemUpsertInput,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        self.guarded_hub_write(
            session,
            guard,
            "library_item_upsert",
            input,
            |_, _| Ok(vec![]),
            |state, input, _| Self::edit_library_item(state, input).map(Some),
        )
    }

    fn edit_library_item(
        state: &mut HubState,
        mut input: HubLibraryItemUpsertInput,
    ) -> Result<activity::Change> {
        let now = now_ms();

        let object_id;
        standards::check_edit(state, &mut input)?;
        let updating = input.id.is_some();
        let successor = input.superseded_by_id;
        if let Some(id) = input.id {
            let item = unique_target(state.library_items.iter_mut().filter(|item| item.id == id))?;
            object_id = id;
            if let Some(title) = input.title {
                let trimmed = title.trim().to_owned();
                if trimmed.is_empty() {
                    return Err(Error::Query {
                        code: "INVALID_INPUT",
                    });
                }
                item.title = trimmed;
            }
            if let Some(type_id) = input.type_id {
                let trimmed = type_id.trim().to_owned();
                if !trimmed.is_empty() {
                    item.type_id = trimmed;
                }
            }
            if let Some(subcategory) = input.subcategory {
                item.subcategory = subcategory.trim().to_owned();
            }
            if let Some(date) = input.effective_date {
                item.effective_date = date;
            }
            if let Some(date) = input.expiry_date {
                item.expiry_date = date;
            }
            if let Some(date) = input.date {
                item.date = date.trim().to_owned();
            }
            if let Some(source_org) = input.source_org {
                item.source_org = source_org.trim().to_owned();
            }
            if let Some(region) = input.region {
                item.region = region.trim().to_owned();
            }
            if let Some(code) = input.code {
                item.code = code.trim().to_owned();
            }
            if let Some(validity) = input.validity {
                item.validity = normalize_validity(&validity);
            }
            if let Some(tags) = input.tags {
                item.tags = normalize_tags(tags);
            }
            if let Some(notes) = input.notes {
                item.notes = notes;
            }
            if let Some(storage_mode) = input.storage_mode {
                if state.library_import.owns(&item.id) && storage_mode != item.storage_mode {
                    return Err(Error::Query {
                        code: "STORAGE_MODE_CONFLICT",
                    });
                }
                item.storage_mode = normalize_storage_mode(&storage_mode);
            }
            if let Some(project_ids) = input.project_ids {
                item.project_ids = project_ids;
            }
            item.updated_at = now;
        } else {
            let title = input
                .title
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .ok_or(Error::Query {
                    code: "INVALID_INPUT",
                })?;
            let id = Uuid::new_v4().to_string();
            object_id = id.clone();
            let type_id = input
                .type_id
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "type-other".to_owned());
            state.library_items.push(HubLibraryItem {
                id,
                title,
                type_id,
                subcategory: input
                    .subcategory
                    .map(|s| s.trim().to_owned())
                    .unwrap_or_default(),
                effective_date: input.effective_date.unwrap_or_default(),
                expiry_date: input.expiry_date.unwrap_or_default(),
                superseded_by_id: String::new(),
                date: input.date.map(|s| s.trim().to_owned()).unwrap_or_default(),
                source_org: input
                    .source_org
                    .map(|s| s.trim().to_owned())
                    .unwrap_or_default(),
                region: input
                    .region
                    .map(|s| s.trim().to_owned())
                    .unwrap_or_default(),
                code: input.code.map(|s| s.trim().to_owned()).unwrap_or_default(),
                validity: input
                    .validity
                    .as_deref()
                    .map(normalize_validity)
                    .unwrap_or_else(default_validity),
                tags: input.tags.map(normalize_tags).unwrap_or_default(),
                notes: input.notes.unwrap_or_default(),
                storage_mode: input
                    .storage_mode
                    .as_deref()
                    .map(normalize_storage_mode)
                    .unwrap_or_else(default_storage_mode),
                attached_file_name: None,
                project_ids: input.project_ids.unwrap_or_default(),
                created_at: now,
                updated_at: now,
            });
        }

        if let Some(next) = successor {
            let item = unique_target(state.library_items.iter_mut().filter(|i| i.id == object_id))?;
            if !next.is_empty() {
                item.validity = "superseded".into();
            }
            item.superseded_by_id = next;
        }
        standards::validate(&state.library_items)?;
        Ok(activity::Change {
            object_kind: "library",
            object_id,
            project_id: None,
            reason: if updating { "updated" } else { "created" },
        })
    }

    pub fn library_item_delete(
        &self,
        session: &str,
        item_id: &str,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        self.guarded_hub_write(
            session,
            guard,
            "library_item_delete",
            item_id,
            |_, _| Ok(vec![]),
            |state, id, pending| {
                let pos = unique_target(
                    state
                        .library_items
                        .iter()
                        .enumerate()
                        .filter_map(|(i, item)| (item.id == id).then_some(i)),
                )?;
                // Q71 移除记录仅撤销授权，不清理来源、旧私有副本或用户选定的托管目录。
                if state
                    .library_items
                    .iter()
                    .any(|item| item.superseded_by_id == id)
                {
                    return Err(Error::Query {
                        code: "STANDARD_IN_USE",
                    });
                }
                let removed = state.library_items.remove(pos);
                state.forget_detached_library(id);
                pending.library_removal = Some((id.to_owned(), removed.created_at));
                Ok(Some(activity::Change {
                    object_kind: "library",
                    object_id: id.to_owned(),
                    project_id: None,
                    reason: "deleted",
                }))
            },
        )
    }

    pub fn hub_library_attach_file_path(
        &self,
        session: &str,
        item_id: &str,
        file_path: &Path,
        storage_mode: Option<&str>,
    ) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        if !file_path.exists() || !file_path.is_file() {
            return Err(BrowseError::VolumeOffline.into());
        }
        let mut state = self.load_hub_state_raw(&space_id)?;
        let mut paths = self.load_private_paths(&space_id)?;
        if state.library_import.owns(item_id) {
            return Err(Error::Query {
                code: "STORAGE_MODE_CONFLICT",
            });
        }
        let item = state
            .library_items
            .iter_mut()
            .find(|i| i.id == item_id)
            .ok_or(Error::Query { code: "NOT_FOUND" })?;

        let raw_name = file_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "attachment".to_owned());
        let safe_name = sanitize_file_component(&raw_name, "attachment");
        let mode = storage_mode
            .map(normalize_storage_mode)
            .unwrap_or_else(|| normalize_storage_mode(&item.storage_mode));

        let stored_path = if mode == "managed_copy" {
            let lib_dir = self.hub_library_dir(&space_id);
            fs::create_dir_all(&lib_dir).map_err(|_| WorkspaceError::StorageError)?;
            let dest = lib_dir.join(format!("{}-{safe_name}", Uuid::new_v4()));
            let bytes = fs::read(file_path).map_err(|_| WorkspaceError::StorageError)?;
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options
                .open(&dest)
                .map_err(|_| WorkspaceError::StorageError)?;
            file.write_all(&bytes)
                .and_then(|()| file.sync_all())
                .map_err(|_| WorkspaceError::StorageError)?;
            dest
        } else {
            file_path.to_path_buf()
        };

        item.storage_mode = mode;
        item.attached_file_name = Some(raw_name);
        item.updated_at = now_ms();
        paths.insert(format!("lib:{item_id}"), stored_path);
        self.save_private_paths(&space_id, &paths)?;
        self.persist_hub_state(&mut state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_seed_samples(&self, session: &str) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let mut state = self.load_hub_state_raw(&space_id)?;
        let paths = self.load_private_paths(&space_id)?;
        let now = now_ms();

        if !state.removals.contains_key("sample-proj-design")
            && !state.projects.iter().any(|p| p.id == "sample-proj-design")
        {
            state.projects.push(HubProject {
                id: "sample-proj-design".to_owned(),
                name: "滨江办公楼方案整理".to_owned(),
                notes: "示例项目：包含前期计划、图纸归档与汇报节点，可随时编辑或删除。".to_owned(),
                department: "方案一部".to_owned(),
                code: "FW-2026-001".to_owned(),
                project_type: "日常工作".to_owned(),
                stage_id: "stage-progress".to_owned(),
                progress: 50,
                details: Default::default(),
                manual_progress: false,
                start_date: Some("2026-03-01".to_owned()),
                due_date: Some("2026-06-30".to_owned()),
                members: vec![
                    HubMember {
                        id: "sample-m-1".to_owned(),
                        name: "林工".to_owned(),
                        role: "owner".to_owned(),
                        note: "总负责".to_owned(),
                    },
                    HubMember {
                        id: "sample-m-2".to_owned(),
                        name: "周工".to_owned(),
                        role: "participant".to_owned(),
                        note: "图纸校对".to_owned(),
                    },
                ],
                folders: Vec::new(),
                inbox_items: vec![HubInboxItem {
                    id: "sample-inbox-1".to_owned(),
                    title: "甲方第一轮意见纪要.pdf".to_owned(),
                    source_kind: "sample".to_owned(),
                    added_at: now,
                    note: "待归入 02 过程材料".to_owned(),
                }],
                pinned: true,
                canvas_meta: HubProjectCanvasMeta::default(),
                last_opened_at: now,
                updated_at: now,
                created_at: now,
            });
        }

        if !state.removals.contains_key("sample-proj-delivery")
            && !state
                .projects
                .iter()
                .any(|p| p.id == "sample-proj-delivery")
        {
            state.projects.push(HubProject {
                id: "sample-proj-delivery".to_owned(),
                name: "年度采购合同归档".to_owned(),
                notes: "示例项目：用于演示合同台账与资料库关联。".to_owned(),
                department: "综合管理部".to_owned(),
                code: "FW-2026-002".to_owned(),
                project_type: "日常工作".to_owned(),
                stage_id: "stage-plan".to_owned(),
                progress: 25,
                details: Default::default(),
                manual_progress: false,
                start_date: Some("2026-04-01".to_owned()),
                due_date: Some("2026-05-15".to_owned()),
                members: Vec::new(),
                folders: Vec::new(),
                inbox_items: Vec::new(),
                pinned: false,
                canvas_meta: HubProjectCanvasMeta::default(),
                last_opened_at: now.saturating_sub(60_000),
                updated_at: now,
                created_at: now,
            });
        }

        if !state.removals.contains_key("sample-proj-design")
            && !state.todos.iter().any(|t| t.id == "sample-todo-1")
        {
            state.todos.push(HubTodo {
                dependencies: Vec::new(),
                milestone: false,
                weight_excluded: false,
                start_date: None,
                assignee_contact_id: None,
                weight: 1,
                attachments: Vec::new(),
                target: None,
                id: "sample-todo-1".to_owned(),
                title: "核对首层平面图最新版本号".to_owned(),
                completed: false,
                due_date: Some("2026-05-10".to_owned()),
                project_id: Some("sample-proj-design".to_owned()),
                priority: "high".to_owned(),
                tags: vec!["图纸".to_owned(), "校审".to_owned()],
                kind: "task".to_owned(),
                progress: 40,
                subtasks: vec![
                    HubSubtask {
                        id: "sample-sub-1".to_owned(),
                        title: "确认轴号标注".to_owned(),
                        done: true,
                    },
                    HubSubtask {
                        id: "sample-sub-2".to_owned(),
                        title: "补齐消防分区说明".to_owned(),
                        done: false,
                    },
                ],
                source_note_id: None,
                completed_at: None,
                created_at: now,
                updated_at: now,
            });
        }

        if !state.notes.iter().any(|n| n.id == "sample-note-1") {
            state.notes.push(HubStickyNote {
                id: "sample-note-1".to_owned(),
                content: "周五前汇总各专业提资清单，确认归档命名规范。".to_owned(),
                color: "yellow".to_owned(),
                pinned: true,
                converted_todo_id: None,
                created_at: now,
                updated_at: now,
            });
        }

        if !state
            .knowledge_pages
            .iter()
            .any(|p| p.id == "sample-page-guide")
        {
            state.knowledge_pages.push(HubKnowledgePage {
                blocks: Vec::new(), references: Vec::new(), backlink_ids: Vec::new(),
                id: "sample-page-guide".to_owned(),
                parent_id: None,
                title: "项目归档命名规范".to_owned(),
                icon: "book-open".to_owned(),
                cover: None,
                content: "# 项目归档命名规范\n\n- 目录遵循 `01 计划 / 02 过程材料 / 03 汇报 / 04 总结`\n- 对外发版前先保留只读快照，不覆盖历史版本。\n".to_owned(),
                favorite: true,
                trashed_at: None,
                versions: Vec::new(),
                created_at: now,
                updated_at: now,
            });
        }

        if !state
            .library_items
            .iter()
            .any(|i| i.id == "sample-lib-standard")
        {
            state.library_items.push(HubLibraryItem {
                id: "sample-lib-standard".to_owned(),
                title: "工程文件归档整理规范（示例）".to_owned(),
                type_id: "type-standards".to_owned(),
                subcategory: "内部制度".to_owned(),
                effective_date: String::new(),
                expiry_date: String::new(),
                superseded_by_id: String::new(),
                date: "2026-01-15".to_owned(),
                source_org: "标准管理组".to_owned(),
                region: "通用".to_owned(),
                code: "FW-STD-01".to_owned(),
                validity: "effective".to_owned(),
                tags: vec!["归档".to_owned(), "制度".to_owned()],
                notes: "示例资料条目，支持引用原件或托管副本。".to_owned(),
                storage_mode: "reference".to_owned(),
                attached_file_name: None,
                project_ids: vec!["sample-proj-design".to_owned()],
                created_at: now,
                updated_at: now,
            });
        }

        self.persist_hub_state(&mut state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    #[cfg(test)]
    pub fn hub_prefs_save(&self, session: &str, prefs: HubPrefs) -> Result<HubState> {
        let state = self.hub_state_read(session)?;
        self.save_display_preferences(
            session,
            prefs,
            tests::write_guard(&state, &Uuid::new_v4().to_string()),
        )
        .map(|(state, _)| state)
    }

    pub fn save_display_preferences(
        &self,
        session: &str,
        prefs: HubPrefs,
        guard: HubWriteGuard,
    ) -> Result<(HubState, bool)> {
        let mut changed = false;
        let saved = self.guarded_hub_write(
            session,
            guard,
            "prefs.save",
            prefs,
            |_, _| Ok(Vec::new()),
            |state, prefs, pending| {
                let next = normalize_prefs(prefs);
                // 拖入时采取的动作不改变已有文件的可见性。
                let mut before = std::mem::replace(&mut state.prefs, next).file_display;
                before
                    .drop_policy
                    .clone_from(&state.prefs.file_display.drop_policy);
                changed = before != state.prefs.file_display;
                pending.display_change = Some(changed);
                Ok(None)
            },
        )?;
        Ok((saved, changed))
    }

    pub fn hub_backup_create(&self, session: &str, label: Option<&str>) -> Result<HubBackupRecord> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let state = self.load_hub_state_raw(&space_id)?;
        self.create_backup_internal(&space_id, state, label)
    }

    pub fn hub_backup_restore(&self, session: &str, backup_id: &str) -> Result<HubState> {
        validate_safe_backup_id(backup_id)?;
        let (mut inner, space_id) = self.active_space_for_write(session)?;
        let mut paths = self.load_private_paths(&space_id)?;
        let dir = self.hub_backups_dir(&space_id);
        let Ok(entries) = fs::read_dir(&dir) else {
            return Err(Error::Query { code: "NOT_FOUND" });
        };

        let mut matched = None;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&path) else {
                continue;
            };
            if let Ok(doc) = serde_json::from_str::<HubBackupFile>(&raw) {
                if doc.id == backup_id {
                    if doc.state.version > HUB_PROTOCOL_VERSION {
                        return Err(WorkspaceError::NewerFormat.into());
                    }
                    let mut snapshot = doc.state;
                    snapshot.contact_book = doc.contact_book;
                    snapshot.collection = doc.collection;
                    matched = Some((
                        snapshot,
                        doc.root_style_anchors,
                        doc.knowledge_attachments,
                        weave_app::sha256_hex(raw.as_bytes()),
                    ));
                    break;
                }
            }
        }

        let (mut restored, anchors, knowledge_attachments, backup_hash) =
            matched.ok_or(Error::Query { code: "NOT_FOUND" })?;
        if restored.space_id != space_id {
            return Err(WorkspaceError::StaleSession.into());
        }
        restored.version = HUB_PROTOCOL_VERSION;
        let current = self.load_hub_state_raw(&space_id)?;
        current.check_project_documents(&restored.projects)?;
        current.check_knowledge_identity(&restored.knowledge_pages)?;
        standards::validate_documents(&current, &restored.library_items)?;
        todo_details::validate_documents(&mut restored.todos)?;
        todo_details::validate_backup_attachments(&restored)?;
        schedule::validate(&restored.projects, &restored.todos)?;
        restored.validate_contacts()?;
        restored.validate_versions()?;
        current.check_transfer_restore(&restored)?;
        self.check_contact_restore(&current, &restored)?;
        let pending_knowledge = self.unpack_knowledge(
            &space_id,
            &mut restored.knowledge_pages,
            &knowledge_attachments,
            false,
        )?;
        restored.restore_root_styles(&current, &anchors);
        restored.revision = current.revision;
        restored.operations = current.operations;
        restored.transfers = current.transfers;
        restored.handoff = current.handoff;
        restored
            .handoff
            .restore(self, &space_id, backup_id, &backup_hash, &restored.todos)?;
        restored.deliveries = current.deliveries;
        restored.excerpts = current.excerpts;
        restored.activities = current.activities;
        restored.timeline = current.timeline;
        restored.removals = current.removals;
        restored.root_bindings = current.root_bindings;
        restored.delivery_denials = current.delivery_denials;
        restored.prefs = normalize_prefs(restored.prefs);
        restored.reconcile_restored_tree();
        // 备份只能沿用当前仍属于同一项目的授权。丢弃备份已没有的授权，防止同号包重新取得路径。
        let saved: BTreeSet<_> = restored
            .projects
            .iter()
            .flat_map(|p| p.folders.iter().map(|f| (&p.id, &f.id)))
            .collect();
        let mut retained = BTreeSet::new();
        for project in &current.projects {
            for folder in &project.folders {
                if saved.contains(&(&project.id, &folder.id)) {
                    retained.insert(&folder.id);
                }
            }
        }
        let count = paths.len();
        // 旧式附件只沿用仍在本机授权且记录完全相同的条目，绝不从备份恢复路径。
        let live: BTreeMap<_, _> = current
            .library_items
            .iter()
            .map(|item| (&item.id, item))
            .collect();
        let attachments: BTreeSet<_> = restored
            .library_items
            .iter()
            .filter(|item| {
                item.attached_file_name.is_some()
                    && !current.library_import.owns(&item.id)
                    && live.get(&item.id).copied() == Some(*item)
            })
            .map(|item| format!("lib:{}", item.id))
            .collect();
        restored.library_import = current
            .library_import
            .restore(&mut restored.library_items)?;
        paths.retain(|id, _| retained.contains(id) || attachments.contains(id));
        restored.root_bindings.retain(|id, b| {
            if retained.contains(id) {
                return true;
            }
            restored
                .delivery_denials
                .entry(b.project_id.clone())
                .or_default()
                .insert((id.clone(), b.root_key.clone()));
            false
        });
        let result = self.persist_root_removal(&mut restored, &paths, paths.len() != count);
        if result.is_ok()
            || matches!(
                result,
                Err(Error::Query {
                    code: "ROOTS_REVOKED"
                })
            )
        {
            inner.revoke_library_reads();
            inner.stop_collection(None);
            inner.clear_folder_pages();
            inner.clear_versions();
        }
        result?;
        for file in pending_knowledge {
            file.commit();
        }
        Ok(self.hydrate_state(restored, &paths))
    }

    pub fn hub_package_export_to(
        &self,
        session: &str,
        dest: &Path,
        options: &HubPackageExportOptions,
    ) -> Result<HubPackageExportResult> {
        let mut inner = self.active(session)?;
        let space_id = inner.store()?.current()?.active_id;
        let mut state = self.load_hub_state_raw(&space_id)?;
        state.ensure_exportable_schedule()?;
        let paths = self.load_private_paths(&space_id)?;
        if !dest.exists() || !dest.is_dir() {
            return Err(BrowseError::VolumeOffline.into());
        }

        let now = now_ms();
        let existing_manifest_path = dest.join("folderweave-package.json");
        let new_dir = dest.join(format!("织档数据包-{}", yyyymmdd_from_ms(now)));
        // 整树复制没有逐件审批；增量目录可能仍留有旧副本。发现受限来源时只可新建纯数据包。
        let restricted = state
            .projects
            .iter()
            .any(|p| p.canvas_meta.restricts_sources());
        if restricted && (options.include_project_folders || existing_manifest_path.exists()) {
            return Err(Error::Query {
                code: "PACKAGE_VISIBILITY_CONFLICT",
            });
        }
        // 数据包按次隔离。禁止改写旧包或复用残留目录，包括符号链接。
        if existing_manifest_path
            .try_exists()
            .map_err(|_| WorkspaceError::StorageError)?
        {
            return Err(Error::Query {
                code: "PACKAGE_ALREADY_EXISTS",
            });
        }
        let target_dir = match fs::create_dir(&new_dir) {
            Ok(()) => new_dir,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if restricted {
                    return Err(Error::Query {
                        code: "PACKAGE_VISIBILITY_CONFLICT",
                    });
                }
                let fresh = dest.join(format!(
                    "织档数据包-{}-{}",
                    yyyymmdd_from_ms(now),
                    Uuid::new_v4()
                ));
                fs::create_dir(&fresh).map_err(|_| WorkspaceError::StorageError)?;
                fresh
            }
            Err(_) => return Err(WorkspaceError::StorageError.into()),
        };

        if !options.include_knowledge_history {
            for page in &mut state.knowledge_pages {
                page.versions.clear();
            }
        }

        let canonical_target = fs::canonicalize(&target_dir).unwrap_or_else(|_| target_dir.clone());

        let private_root =
            fs::canonicalize(&self.root).map_err(|_| WorkspaceError::StorageError)?;
        let scoped_library = private_root
            .join("hub-library")
            .join(sanitize_space_id(&space_id));
        let (knowledge_attachments, _) =
            self.pack_knowledge(&mut state, true, options.include_knowledge_attachments)?;
        let bundled_knowledge_files = knowledge_attachments.len();

        let approved = restricted.then(|| {
            targets::share::approved_library_sources(self, session, &mut inner, &state, &paths)
        });
        if let Some(sources) = &approved {
            for item in &mut state.library_items {
                if !sources.contains_key(&item.id) {
                    item.attached_file_name = None;
                }
            }
        }
        let mut bundled_library_files = 0usize;
        if options.include_library_files {
            for item in &state.library_items {
                let Some(src_path) = paths.get(&format!("lib:{}", item.id)) else {
                    continue;
                };
                let source = if let Some(sources) = &approved {
                    let Some(origin) = sources.get(&item.id) else {
                        continue;
                    };
                    Some(origin)
                } else {
                    None
                };
                let Ok(src_meta) = fs::symlink_metadata(src_path) else {
                    continue;
                };
                if !src_meta.file_type().is_file()
                    || !fs::canonicalize(src_path).is_ok_and(|p| {
                        !p.starts_with(&private_root) || p.starts_with(&scoped_library)
                    })
                {
                    continue;
                }
                let raw_name = item
                    .attached_file_name
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map(ToOwned::to_owned)
                    .or_else(|| {
                        src_path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                    })
                    .unwrap_or_else(|| "attachment".to_owned());
                let safe_name = sanitize_file_component(&raw_name, "attachment");
                let safe_item_id = sanitize_space_id(&item.id);
                let dst_path = target_dir
                    .join("library-files")
                    .join(safe_item_id)
                    .join(safe_name);
                if let Some(origin) = source {
                    let file = origin
                        .open(src_path)
                        .map_err(|_| WorkspaceError::StaleRevision)?;
                    copy_checked_file(&src_meta, &dst_path, || Ok(file))?;
                } else {
                    copy_regular_file_incremental(src_path, &src_meta, &dst_path)?;
                }
                bundled_library_files += 1;
            }
        }

        let mut bundled_project_files = 0usize;
        if options.include_project_folders {
            let mut copied_bytes = 0u64;
            for project in &state.projects {
                let safe_project_id = sanitize_space_id(&project.id);
                for folder in &project.folders {
                    if bundled_project_files >= MAX_EXPORT_PROJECT_FILES
                        || copied_bytes >= MAX_EXPORT_PROJECT_BYTES
                    {
                        break;
                    }
                    if !paths.contains_key(&folder.id) {
                        continue;
                    }
                    let folder_path =
                        &state.checked_folder_path(&paths, &project.id, &folder.id, false)?;
                    let Ok(folder_meta) = fs::symlink_metadata(folder_path) else {
                        continue;
                    };
                    if !folder_meta.file_type().is_dir() {
                        continue;
                    }
                    let safe_folder_id = sanitize_space_id(&folder.id);
                    let dst_folder = target_dir
                        .join("project-folders")
                        .join(&safe_project_id)
                        .join(safe_folder_id);
                    copy_project_dir_recursive(
                        folder_path,
                        &dst_folder,
                        &canonical_target,
                        &private_root,
                        0,
                        &mut bundled_project_files,
                        &mut copied_bytes,
                    )?;
                }
            }
        }

        let bundled_files = bundled_knowledge_files
            .saturating_add(bundled_library_files)
            .saturating_add(bundled_project_files);
        let flags = HubPackageExportFlags::from(options);

        // 本机目录授权及身份不能随数据包迁移，导出时保留项目级待办。
        for todo in &mut state.todos {
            todo.target = None;
            todo.attachments.clear();
            todo.assignee_contact_id = None;
        }
        standards::strip_private_projects(&mut state);
        state.strip_hidden_template_fields();
        let projects = state.exchange_projects();
        let data = HubPackageData {
            knowledge_attachments,
            version: HUB_PROTOCOL_VERSION,
            projects,
            todos: state.todos,
            notes: state.notes,
            knowledge_pages: state.knowledge_pages,
            library_types: state.library_types,
            library_items: state.library_items,
            prefs: state.prefs,
        };
        let counts = package_counts(&data);
        let plain_bytes =
            serde_json::to_vec_pretty(&data).map_err(|_| WorkspaceError::StorageError)?;

        let pw = options
            .passphrase
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let (encrypted, data_file, file_bytes) = if let Some(password) = pw {
            let salt = random_bytes_16(b"folderweave-hub-pkg-salt-v1");
            let key = derive_key_32(password.as_bytes(), &salt, DEFAULT_KDF_ROUNDS)
                .map_err(|_| WorkspaceError::StorageError)?;
            let envelope = encrypt_with_key(&key, &plain_bytes, Some(PACKAGE_AAD))
                .map_err(|_| WorkspaceError::StorageError)?;
            let enc_doc = HubEncryptedDataFile {
                version: HUB_PROTOCOL_VERSION,
                salt_b64: BASE64_STANDARD.encode(salt),
                rounds: DEFAULT_KDF_ROUNDS,
                envelope,
            };
            let bytes =
                serde_json::to_vec_pretty(&enc_doc).map_err(|_| WorkspaceError::StorageError)?;
            (true, "data.enc.json".to_owned(), bytes)
        } else {
            (false, "data.json".to_owned(), plain_bytes)
        };

        let data_sha256 = weave_app::sha256_hex(&file_bytes);
        atomic_write_bytes(&target_dir.join(&data_file), &file_bytes)?;
        let manifest = HubPackageManifest {
            format: PACKAGE_FORMAT_ID.to_owned(),
            version: HUB_PROTOCOL_VERSION,
            created_at: now,
            encrypted,
            data_file,
            data_sha256: data_sha256.clone(),
            counts: counts.clone(),
            options: flags.clone(),
            bundled_library_files,
            bundled_project_files,
            bundled_files,
        };
        atomic_write_json(&target_dir.join("folderweave-package.json"), &manifest)?;

        Ok(HubPackageExportResult {
            display_path: format_display_path(&target_dir),
            encrypted,
            incremental: false,
            data_sha256,
            counts,
            options: flags,
            bundled_library_files,
            bundled_project_files,
            bundled_files,
        })
    }

    pub fn hub_package_import_from(
        &self,
        session: &str,
        dir: &Path,
        passphrase: Option<&str>,
    ) -> Result<HubPackageImportResult> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        if !dir.exists() || !dir.is_dir() {
            return Err(Error::Query {
                code: "NOT_A_PACKAGE",
            });
        }
        let manifest_path = dir.join("folderweave-package.json");
        let manifest_raw = fs::read_to_string(&manifest_path).map_err(|_| Error::Query {
            code: "NOT_A_PACKAGE",
        })?;
        let manifest: HubPackageManifest =
            serde_json::from_str(&manifest_raw).map_err(|_| Error::Query {
                code: "NOT_A_PACKAGE",
            })?;
        if manifest.format != PACKAGE_FORMAT_ID {
            return Err(Error::Query {
                code: "NOT_A_PACKAGE",
            });
        }
        if manifest.version > HUB_PROTOCOL_VERSION {
            return Err(WorkspaceError::NewerFormat.into());
        }
        if manifest.data_file != "data.json" && manifest.data_file != "data.enc.json" {
            return Err(Error::Query {
                code: "CORRUPTED_PACKAGE",
            });
        }

        let data_bytes = fs::read(dir.join(&manifest.data_file)).map_err(|_| Error::Query {
            code: "CORRUPTED_PACKAGE",
        })?;
        let actual_sha = weave_app::sha256_hex(&data_bytes);
        if actual_sha != manifest.data_sha256 {
            return Err(Error::Query {
                code: "CORRUPTED_PACKAGE",
            });
        }

        let plain_bytes = if manifest.encrypted {
            let pw = passphrase
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or(Error::Query {
                    code: "PASSPHRASE_REQUIRED",
                })?;
            let enc_doc: HubEncryptedDataFile =
                serde_json::from_slice(&data_bytes).map_err(|_| Error::Query {
                    code: "CORRUPTED_PACKAGE",
                })?;
            if enc_doc.version > HUB_PROTOCOL_VERSION {
                return Err(WorkspaceError::NewerFormat.into());
            }
            if enc_doc.rounds == 0 || enc_doc.rounds > MAX_KDF_ROUNDS {
                return Err(Error::Query {
                    code: "CORRUPTED_PACKAGE",
                });
            }
            let salt = BASE64_STANDARD
                .decode(&enc_doc.salt_b64)
                .map_err(|_| Error::Query {
                    code: "CORRUPTED_PACKAGE",
                })?;
            if salt.is_empty() {
                return Err(Error::Query {
                    code: "CORRUPTED_PACKAGE",
                });
            }
            let key =
                derive_key_32(pw.as_bytes(), &salt, enc_doc.rounds).map_err(|_| Error::Query {
                    code: "WRONG_PASSPHRASE",
                })?;
            decrypt_with_key(&key, &enc_doc.envelope, Some(PACKAGE_AAD)).map_err(
                |err| match err {
                    CryptoError::AuthenticationFailed | CryptoError::InvalidKey => Error::Query {
                        code: "WRONG_PASSPHRASE",
                    },
                    CryptoError::NewerFormat => WorkspaceError::NewerFormat.into(),
                    _ => Error::Query {
                        code: "CORRUPTED_PACKAGE",
                    },
                },
            )?
        } else {
            data_bytes
        };

        let mut incoming: HubPackageData<
            projects::Incoming,
            schedule::Incoming,
            standards::Incoming,
        > = serde_json::from_slice(&plain_bytes).map_err(|_| Error::Query {
            code: "CORRUPTED_PACKAGE",
        })?;
        if incoming.version > HUB_PROTOCOL_VERSION {
            return Err(WorkspaceError::NewerFormat.into());
        }
        let counts = package_counts(&incoming);
        let (mut todos, missing): (Vec<_>, Vec<_>) = incoming
            .todos
            .into_iter()
            .map(schedule::Incoming::unpack)
            .unzip();
        todo_details::validate_documents(&mut todos).map_err(|_| Error::Query {
            code: "CORRUPTED_PACKAGE",
        })?;

        let state = self.load_hub_state_raw(&space_id)?;
        let paths = self.load_private_paths(&space_id)?;

        // 交换包可能由本机项目复制而来。保留可导入的项目内容，但不能让副本
        // 通过沿用另一项目的目录号，获得其私有路径或使整个包无法导入。
        let owners: BTreeMap<_, _> = state
            .projects
            .iter()
            .flat_map(|p| p.folders.iter().map(|f| (&f.id, &p.id)))
            .collect();
        let mut projects = state.prepare_project_import(incoming.projects)?;
        for p in &mut projects {
            p.folders
                .retain(|f| owners.get(&f.id).is_none_or(|id| **id == p.id));
        }
        state.check_project_documents(&projects)?;
        let library_items =
            standards::unpack(incoming.library_items, &state, &projects).map_err(|_| {
                Error::Query {
                    code: "CORRUPTED_PACKAGE",
                }
            })?;
        schedule::validate(&projects, &todos).map_err(|_| Error::Query {
            code: "CORRUPTED_PACKAGE",
        })?;
        let pending_knowledge = self
            .unpack_knowledge(
                &space_id,
                &mut incoming.knowledge_pages,
                &incoming.knowledge_attachments,
                true,
            )
            .map_err(|_| Error::Query {
                code: "CORRUPTED_PACKAGE",
            })?;
        state
            .check_knowledge_merge(&incoming.knowledge_pages)
            .map_err(|_| Error::Query {
                code: "CORRUPTED_PACKAGE",
            })?;
        // 包与本机可能各自没有环，合并后却成环。先在内存完成合并校验再落盘。
        let original = state;
        let mut state = original.clone();

        // 非破坏性合并：新增缺失 ID，已存在 ID 按 updated_at 较新者更新，绝不清空本地既有数据。
        for mut proj in projects {
            proj.strip_private_for_exchange();
            if let Some(existing) = state.projects.iter_mut().find(|p| p.id == proj.id) {
                if proj.updated_at > existing.updated_at {
                    let local_folders = existing.folders.clone();
                    for f in proj.folders {
                        if !local_folders.iter().any(|lf| lf.id == f.id) {
                            existing.folders.push(f);
                        }
                    }
                    proj.folders = existing.folders.clone();
                    proj.details
                        .owner_contact_id
                        .clone_from(&existing.details.owner_contact_id);
                    if proj.details.parent_id == existing.details.parent_id {
                        proj.details
                            .public_materials
                            .clone_from(&existing.details.public_materials);
                    }
                    proj.inbox_items.clone_from(&existing.inbox_items);
                    // 新包不含本机附件和稳定端点，不能用缺少它们的快照覆盖整张本地画布。
                    if existing.canvas_meta.has_private_items() {
                        proj.canvas_meta = existing.canvas_meta.clone();
                    }
                    *existing = proj;
                }
            } else {
                state.projects.push(proj);
            }
        }

        // 只接受数据包中成对的新便笺和待办，不能将来源指向本机已有的同号对象。
        let new_notes: BTreeMap<_, _> = incoming
            .notes
            .iter()
            .filter(|n| !state.notes.iter().any(|current| current.id == n.id))
            .filter_map(|n| Some((n.id.clone(), n.converted_todo_id.clone()?)))
            .collect();
        for (mut todo, missing) in todos.into_iter().zip(missing) {
            todo.source_note_id = todo
                .source_note_id
                .filter(|note| new_notes.get(note) == Some(&todo.id));
            todo.target = None;
            todo.attachments.clear();
            todo.assignee_contact_id = None;
            if let Some(existing) = state.todos.iter_mut().find(|t| t.id == todo.id) {
                if todo.updated_at > existing.updated_at {
                    missing.restore(&mut todo, existing);
                    todo.assignee_contact_id
                        .clone_from(&existing.assignee_contact_id);
                    todo.source_note_id.clone_from(&existing.source_note_id);
                    if existing.target.is_some() || !existing.attachments.is_empty() {
                        todo.attachments.clone_from(&existing.attachments);
                        todo.target.clone_from(&existing.target);
                        todo.project_id.clone_from(&existing.project_id);
                    }
                    *existing = todo;
                }
            } else {
                state.todos.push(todo);
            }
        }

        for mut note in incoming.notes {
            if let Some(existing) = state.notes.iter_mut().find(|n| n.id == note.id) {
                if note.updated_at > existing.updated_at {
                    note.converted_todo_id
                        .clone_from(&existing.converted_todo_id);
                    *existing = note;
                }
            } else {
                note.converted_todo_id = note.converted_todo_id.filter(|id| {
                    state
                        .todos
                        .iter()
                        .any(|t| t.id == *id && t.source_note_id.as_ref() == Some(&note.id))
                });
                state.notes.push(note);
            }
        }

        for page in incoming.knowledge_pages {
            if let Some(existing) = state.knowledge_pages.iter_mut().find(|p| p.id == page.id) {
                if page.updated_at > existing.updated_at && existing.trashed_at.is_none() {
                    *existing = page;
                }
            } else {
                state.knowledge_pages.push(page);
            }
        }

        for lib_type in incoming.library_types {
            if let Some(existing) = state.library_types.iter_mut().find(|t| t.id == lib_type.id) {
                let mut merged = existing.subcategories.clone();
                merged.extend(lib_type.subcategories);
                existing.subcategories = normalize_tags(merged);
            } else {
                state.library_types.push(lib_type);
            }
        }

        for mut item in library_items {
            if let Some(existing) = state.library_items.iter_mut().find(|i| i.id == item.id) {
                if state.library_import.owns(&existing.id)
                    || paths.contains_key(&format!("lib:{}", existing.id))
                {
                    item.storage_mode.clone_from(&existing.storage_mode);
                    item.attached_file_name
                        .clone_from(&existing.attached_file_name);
                }
                if item.updated_at > existing.updated_at {
                    *existing = item;
                }
            } else {
                state.library_items.push(item);
            }
        }

        state.retain_local_template_bindings(&original);
        standards::validate(&state.library_items).map_err(|_| Error::Query {
            code: "CORRUPTED_PACKAGE",
        })?;
        state.check_schedule_edits().map_err(|_| Error::Query {
            code: "CORRUPTED_PACKAGE",
        })?;
        let backup = self.create_backup_internal(&space_id, original, Some("导入前自动备份"))?;
        self.persist_hub_state(&mut state)?;
        for file in pending_knowledge {
            file.commit();
        }
        let hydrated = self.hydrate_state(state, &paths);
        Ok(HubPackageImportResult {
            backup_id: backup.id,
            counts,
            state: hydrated,
        })
    }

    pub fn hub_import_legacy_project_from(&self, session: &str, dir: &Path) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let manifest_path = dir.join(".folderweave").join("manifest.json");
        if !manifest_path.exists() || !manifest_path.is_file() {
            return Err(Error::Query {
                code: "NOT_A_LEGACY_PROJECT",
            });
        }
        let raw = fs::read_to_string(&manifest_path).map_err(|_| Error::Query {
            code: "NOT_A_LEGACY_PROJECT",
        })?;
        let parsed: serde_json::Value = serde_json::from_str(&raw).map_err(|_| Error::Query {
            code: "NOT_A_LEGACY_PROJECT",
        })?;
        let Some(obj) = parsed.as_object() else {
            return Err(Error::Query {
                code: "NOT_A_LEGACY_PROJECT",
            });
        };

        let folder_name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "历史项目".to_owned());
        let project_name = ["name", "topic", "title"]
            .iter()
            .find_map(|k| obj.get(*k).and_then(|v| v.as_str()))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| folder_name.clone());
        let notes = ["notes", "description"]
            .iter()
            .find_map(|k| obj.get(*k).and_then(|v| v.as_str()))
            .map(str::trim)
            .unwrap_or("")
            .to_owned();

        let mut state = self.load_hub_state_raw(&space_id)?;
        let mut paths = self.load_private_paths(&space_id)?;
        let now = now_ms();
        let folder_id = Uuid::new_v4().to_string();
        let stage_id = state
            .prefs
            .stages
            .first()
            .map(|s| s.id.clone())
            .unwrap_or_else(default_stage_id);
        let progress = state
            .prefs
            .stages
            .first()
            .map(|s| s.default_progress.min(100))
            .unwrap_or_else(default_progress);

        let project = HubProject {
            id: Uuid::new_v4().to_string(),
            name: project_name,
            notes,
            department: String::new(),
            code: String::new(),
            project_type: default_project_type(),
            stage_id,
            progress,
            details: Default::default(),
            manual_progress: true,
            start_date: None,
            due_date: None,
            members: Vec::new(),
            folders: vec![HubLinkedFolder {
                id: folder_id.clone(),
                name: folder_name,
                display_path: format_display_path(dir),
                kind: "primary".to_owned(),
                status: "available".to_owned(),
                linked_at: now,
            }],
            inbox_items: Vec::new(),
            pinned: false,
            canvas_meta: HubProjectCanvasMeta::default(),
            last_opened_at: now,
            updated_at: now,
            created_at: now,
        };
        state.root_bindings.insert(
            folder_id.clone(),
            targets::RootBinding::selected(&project.id, dir)?,
        );
        state.projects.push(project);
        paths.insert(folder_id, dir.to_path_buf());
        self.save_private_paths(&space_id, &paths)?;
        self.persist_hub_state(&mut state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_export_csv_to(
        &self,
        session: &str,
        dest_file: &Path,
        content: &str,
    ) -> Result<HubCsvExportResult> {
        let _inner = self.active(session)?;
        let mut bytes = Vec::with_capacity(3 + content.len());
        bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        bytes.extend_from_slice(content.as_bytes());
        atomic_write_bytes(dest_file, &bytes)?;
        Ok(HubCsvExportResult {
            display_path: format_display_path(dest_file),
            bytes_written: bytes.len() as u64,
        })
    }

    pub fn hub_project_folder_entries(
        &self,
        session: &str,
        project_id: &str,
        folder_id: &str,
        rel_path: Vec<String>,
        show_hidden: bool,
        include_name: Option<&str>,
    ) -> Result<HubFolderEntriesReply> {
        self.direct_entries(
            session,
            project_id,
            folder_id,
            rel_path,
            show_hidden,
            include_name,
        )
    }

    fn folder_page(
        folder_id: &str,
        rel_path: Vec<String>,
        mut raw_entries: Vec<HubDirEntry>,
        include_name: Option<&str>,
    ) -> HubFolderEntriesReply {
        raw_entries.sort_by(|a, b| {
            let a_dir = a.kind == "folder";
            let b_dir = b.kind == "folder";
            b_dir.cmp(&a_dir).then_with(|| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            })
        });

        let total_count = raw_entries.len();
        const MAX_CANVAS_ENTRIES: usize = 200;
        let truncated = total_count > MAX_CANVAS_ENTRIES;
        if truncated {
            // 回跳只能补回当前授权、过滤及排序后的一个子项，名称不参与路径读取。
            let extra = include_name
                .and_then(|name| raw_entries.iter().position(|entry| entry.name == name))
                .filter(|&index| index >= MAX_CANVAS_ENTRIES);
            if let Some(index) = extra {
                raw_entries.swap(MAX_CANVAS_ENTRIES, index);
            }
            raw_entries.truncate(MAX_CANVAS_ENTRIES + usize::from(extra.is_some()));
        }

        HubFolderEntriesReply {
            folder_id: folder_id.to_owned(),
            rel_path,
            total_count,
            truncated,
            entries: raw_entries,
        }
    }

    #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
    pub fn hub_project_folder_reveal(
        &self,
        session: &str,
        project_id: &str,
        folder_id: &str,
        rel_path: Vec<String>,
        action: &str,
    ) -> Result<()> {
        if !matches!(action, "open" | "reveal") {
            return Err(Error::Query {
                code: "INVALID_INPUT",
            });
        }
        let abs_root = {
            let mut inner = self.active(session)?;
            let space_id = inner.store()?.current()?.active_id;
            let state = self.load_hub_state_raw(&space_id)?;
            let project = state
                .projects
                .iter()
                .find(|p| p.id == project_id)
                .ok_or(Error::Query { code: "NOT_FOUND" })?;
            if !project.folders.iter().any(|f| f.id == folder_id) {
                return Err(Error::Query { code: "NOT_FOUND" });
            }
            let paths = self.load_private_paths(&space_id)?;
            state.checked_folder_path(&paths, project_id, folder_id, false)?
        };

        let target = resolve_read_path(&abs_root, &rel_path)?;
        if !target.exists() {
            return Err(BrowseError::VolumeOffline.into());
        }
        if action == "open" {
            targets::external::allow_open(
                &target,
                if target.is_dir() {
                    targets::TargetKind::Folder
                } else {
                    targets::TargetKind::File
                },
            )?;
        }
        #[cfg(target_os = "macos")]
        {
            // 在既有阻塞池中等待系统接收请求，不持有会话锁，也不等待应用退出。
            run_mac_open(&target, action, std::process::Command::status)
        }
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            let raw_path = target.to_string_lossy();
            let clean = raw_path.strip_prefix(r"\\?\").unwrap_or(&raw_path);
            if clean.contains('"') || clean.chars().any(|c| c.is_control()) {
                return Err(BrowseError::AccessDenied.into());
            }
            let mut cmd = std::process::Command::new("explorer.exe");
            if action == "reveal" {
                cmd.raw_arg(format!("/select,\"{clean}\""));
            } else {
                cmd.arg(clean);
            }
            cmd.spawn().map_err(|_| BrowseError::ReadFailed)?;
            Ok(())
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (target, action);
            Err(BrowseError::AccessDenied.into())
        }
    }

    /// 纯本地安全内置文件预览：严格校验证书与授权边界，绝不暴露宿主机绝对路径。
    pub fn hub_project_file_preview(
        &self,
        session: &str,
        project_id: &str,
        folder_id: &str,
        rel_path: Vec<String>,
    ) -> Result<HubFilePreviewReply> {
        self.hub_project_file_preview_checked(session, project_id, folder_id, rel_path, None)
    }

    pub fn hub_project_file_preview_checked(
        &self,
        session: &str,
        project_id: &str,
        folder_id: &str,
        rel_path: Vec<String>,
        proof: Option<targets::external::PreviewProof>,
    ) -> Result<HubFilePreviewReply> {
        let (read, stamp) = {
            let mut inner = self.lock()?;
            let read = read_grant::FolderRead::capture(
                self,
                &mut inner,
                &self.label,
                session,
                project_id,
                folder_id,
            )?;
            let stamp = read.stamp(&rel_path)?;
            (read, stamp)
        };
        let checked = proof
            .map(|p| p.verify(self, session, project_id, folder_id, &rel_path))
            .transpose()?;
        #[cfg(test)]
        if let Some(hook) = read_grant::checks::BEFORE_OPEN.take() {
            hook();
        }
        let file = {
            let mut inner = self.lock()?;
            read.open_preview(self, &mut inner, &rel_path, &stamp)?
        };
        let mut reply = Self::read_file_preview(&read, rel_path, file, &stamp)?;
        let mut inner = read.finish(self)?;
        if let Some(proof) = checked {
            proof.verify(self, session, &mut inner)?;
        }
        let after = read.stamp(&reply.rel_path)?;
        // DOC/RTF 转换前已从原句柄完整取证。转换时短暂改名不影响已读取的内容，
        // 但不能据此签发新摘录凭据。其他预览一律要求读取前后的版本完整一致。
        let converted = reply.kind == "document" && matches!(reply.ext.as_str(), "doc" | "rtf");
        if stamp != after && !(converted && stamp.same_preview(&after)) {
            return Err(WorkspaceError::StaleRevision.into());
        }
        if stamp == after {
            reply.source_version = stamp.version();
        }
        reply.file_key = stamp.key.clone();
        if reply.ext != "psd" && matches!(reply.kind.as_str(), "image" | "pdf" | "audio" | "video")
        {
            if let Some(mime) = &reply.mime_type {
                reply.stream_url = Some(read.issue(&mut inner, &reply.rel_path, mime, stamp));
            }
        }
        Ok(reply)
    }

    fn read_file_preview(
        read: &read_grant::FolderRead,
        rel_path: Vec<String>,
        file: fs::File,
        expected: &read_grant::PreviewStamp,
    ) -> Result<HubFilePreviewReply> {
        use base64::Engine as _;
        use std::io::Read as _;
        let folder_id = &read.folder;
        let meta = file.metadata().map_err(|_| BrowseError::ReadFailed)?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err(BrowseError::AccessDenied.into());
        }

        let name = rel_path
            .last()
            .cloned()
            .unwrap_or_else(|| "未命名文件".to_owned());
        let ext = Path::new(&name)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        let size_bytes = meta.len();
        let read_bytes = || -> Result<Vec<u8>> {
            let mut bytes = Vec::new();
            (&file)
                .take(size_bytes)
                .read_to_end(&mut bytes)
                .map_err(|_| BrowseError::ReadFailed)?;
            Ok(bytes)
        };
        let modified_at = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs());

        let base = |kind: &str| HubFilePreviewReply {
            cad: None,
            source_version: None,
            file_key: None,
            folder_id: folder_id.to_owned(),
            rel_path: rel_path.clone(),
            name: name.clone(),
            ext: ext.clone(),
            size_bytes,
            modified_at,
            kind: kind.to_owned(),
            mime_type: None,
            stream_url: None,
            data_url: None,
            data_base64: None,
            text: None,
            language: None,
            line_count: None,
            page_count: None,
            pages: Vec::new(),
            rows: Vec::new(),
            total_rows: None,
            sheets: Vec::new(),
            default_sheet_index: 0,
            archive_entries: Vec::new(),
            truncated: false,
            warnings: Vec::new(),
            summary: None,
        };

        const MAX_TEXT_BYTES: u64 = 512 * 1024;
        const MAX_OFFICE_BYTES: u64 = 20 * 1024 * 1024;
        const MAX_CAD_BYTES: u64 = 10 * 1024 * 1024;

        let image_mime = match ext.as_str() {
            "png" => Some("image/png"),
            "jpg" | "jpeg" => Some("image/jpeg"),
            "webp" => Some("image/webp"),
            "gif" => Some("image/gif"),
            "bmp" => Some("image/bmp"),
            "ico" => Some("image/x-icon"),
            "avif" => Some("image/avif"),
            "svg" => Some("image/svg+xml"),
            "heic" | "heif" => Some("image/heic"),
            "tif" | "tiff" => Some("image/tiff"),
            _ => None,
        };
        if let Some(mime) = image_mime {
            let mut reply = base("image");
            reply.mime_type = Some(mime.to_owned());
            if size_bytes <= 2 * 1024 * 1024 {
                if let Ok(bytes) = read_bytes() {
                    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                    reply.data_url = Some(format!("data:{mime};base64,{b64}"));
                }
            }
            return Ok(reply);
        }

        if ext == "pdf" {
            // 限量读取文件头、尾和交叉引用，明显截断的文件不签发空白预览。完整解析仍交给原生 PDF 引擎。
            use std::io::{Seek, SeekFrom};
            let mut stream = &file;
            let mut head = vec![0u8; size_bytes.min(1024) as usize];
            let mut tail = vec![0u8; size_bytes.min(8192) as usize];
            let valid = stream.read_exact(&mut head).is_ok()
                && head.windows(5).any(|x| x == b"%PDF-")
                && stream.seek(SeekFrom::End(-(tail.len() as i64))).is_ok()
                && stream.read_exact(&mut tail).is_ok()
                && plausible_pdf_tail(&tail, size_bytes, &file);
            if !valid {
                let mut reply = base("unsupported");
                reply.summary =
                    Some("PDF 文件头、索引或结束标记异常，文件可能损坏或未完整保存。".into());
                return Ok(reply);
            }
            let mut reply = base("pdf");
            reply.mime_type = Some("application/pdf".to_owned());
            return Ok(reply);
        }

        let audio_mime = match ext.as_str() {
            "mp3" => Some("audio/mpeg"),
            "wav" => Some("audio/wav"),
            "m4a" | "aac" => Some("audio/mp4"),
            "ogg" => Some("audio/ogg"),
            "flac" => Some("audio/flac"),
            _ => None,
        };
        if let Some(mime) = audio_mime {
            let mut reply = base("audio");
            reply.mime_type = Some(mime.to_owned());
            return Ok(reply);
        }

        let video_mime = match ext.as_str() {
            "mp4" | "m4v" => Some("video/mp4"),
            "mov" => Some("video/quicktime"),
            "webm" => Some("video/webm"),
            _ => None,
        };
        if let Some(mime) = video_mime {
            let mut reply = base("video");
            reply.mime_type = Some(mime.to_owned());
            return Ok(reply);
        }

        if ext == "zip" {
            if let Some((entries, total)) =
                weave_preview::documents::list_zip_entries_from_file(&file)
            {
                let mut reply = base("archive");
                reply.total_rows = Some(total);
                reply.truncated = total > entries.len();
                reply.archive_entries = entries
                    .into_iter()
                    .map(|(path, size_bytes, is_dir)| HubArchiveEntry {
                        path,
                        size_bytes,
                        is_dir,
                    })
                    .collect();
                return Ok(reply);
            }
        }

        if matches!(ext.as_str(), "dxf" | "psd" | "dwg") {
            use std::io::ErrorKind;
            use weave_preview::technical::Preview;
            let mut reply = base("unsupported");
            let limit = if ext == "psd" {
                MAX_OFFICE_BYTES
            } else {
                MAX_CAD_BYTES
            };
            if size_bytes > limit {
                reply.summary = Some(format!(
                    "文件超出 {} MiB 的离线预览上限，可选择用本机应用打开。",
                    limit / 1024 / 1024
                ));
                return Ok(reply);
            }
            if !read.authorized() {
                return Err(WorkspaceError::StaleRevision.into());
            }
            let bytes = read_bytes()?;
            if bytes.len() as u64 != size_bytes
                || expected
                    != &read.stamp_meta(&file.metadata().map_err(|_| BrowseError::ReadFailed)?)?
            {
                return Err(WorkspaceError::StaleRevision.into());
            }
            match weave_preview::technical::isolated(&ext,&bytes,||read.authorized(),cfg!(test)){
                Ok(Preview::Drawing(doc))=>{
                    reply.kind="cad".into();
                    let b64=base64::engine::general_purpose::STANDARD.encode(doc.render_svg().as_bytes());
                    reply.mime_type=Some("image/svg+xml".into());
                    reply.data_url=Some(format!("data:image/svg+xml;base64,{b64}"));
                    reply.summary=Some(format!("{} 个图层 · {} 个图元",doc.layers.len(),doc.entities.len()));
                    reply.warnings.push("仅预览支持的二维图元，未加载外部参照；测量按图纸坐标单位计算。".into());
                    reply.cad=Some(doc);
                }
                Ok(Preview::Composite{width,height,data_url})=>{
                    reply.kind="image".into();reply.mime_type=Some("image/png".into());reply.data_url=Some(data_url);
                    reply.summary=Some(format!("{width} × {height} · PSD 合成图"));
                    reply.warnings.push("只读合成图，不能切换或编辑图层。".into());
                }
                Err(e)=>reply.summary=Some(match e.kind(){
                    ErrorKind::Interrupted=>return Err(WorkspaceError::StaleRevision.into()),
                    ErrorKind::WouldBlock=>"预览任务繁忙，请稍后重试。",
                    ErrorKind::TimedOut|ErrorKind::OutOfMemory=>"解析超时或超出资源上限，已结束预览任务。",
                    ErrorKind::InvalidInput if ext!="psd"=>"图纸包含多个布局或暂不支持的图元，无法完整预览和测量，请用本机应用打开。",
                    ErrorKind::NotFound if ext=="dwg"=>"请手动安装受支持的本地 LibreDWG 0.14 离线组件，或选择用本机应用打开。",
                    ErrorKind::Unsupported|ErrorKind::PermissionDenied|ErrorKind::NotFound=>"当前系统无法启动隔离预览，请用本机应用打开。",
                    _ if ext=="psd"=>"未能读取 PSD 合成图，请检查是否保存了完整的 8 位 RGB 合成图（原始或 RLE 压缩）。",
                    _=>"图纸损坏或不含支持的二维图元，可选择用本机应用打开。"
                }.into())
            }
            return Ok(reply);
        }

        if matches!(
            ext.as_str(),
            "doc"
                | "dot"
                | "rtf"
                | "docx"
                | "docm"
                | "dotx"
                | "xls"
                | "xlt"
                | "xlsx"
                | "xlsm"
                | "xltx"
                | "ppt"
                | "pps"
                | "pot"
                | "pptx"
                | "pptm"
                | "ppsx"
                | "wps"
                | "wpt"
                | "et"
                | "ett"
                | "dps"
                | "dpt"
                | "ofd"
        ) {
            let mut reply = base("unsupported");
            if size_bytes > MAX_OFFICE_BYTES {
                reply.summary =
                    Some("文件超出 20 MiB 的离线预览上限，可选择用本机应用打开。".into());
                return Ok(reply);
            }
            if !read.authorized() {
                return Err(WorkspaceError::StaleRevision.into());
            }
            let bytes = read_bytes()?;
            if bytes.len() as u64 != size_bytes
                || expected
                    != &read.stamp_meta(&file.metadata().map_err(|_| BrowseError::ReadFailed)?)?
            {
                return Err(WorkspaceError::StaleRevision.into());
            }
            #[cfg(all(test, target_os = "macos"))]
            if let Some(swap) = tests::reads::BEFORE_CONVERSION.take() {
                swap();
            }
            use std::io::ErrorKind;
            let reason=match weave_preview::office::isolated(&ext,&bytes,||read.authorized(),cfg!(test)){
                Ok(doc)=>return Ok(reply.office(doc)),
                Err(e)=>match e.kind(){
                    ErrorKind::Interrupted=>return Err(WorkspaceError::StaleRevision.into()),
                    ErrorKind::Unsupported|ErrorKind::NotFound|ErrorKind::PermissionDenied=>"当前系统无法启动隔离预览。受支持的系统可用本地完整安装包修复，也可选择用本机应用打开。",
                    ErrorKind::WouldBlock=>"预览任务繁忙，请稍后重试。",
                    ErrorKind::TimedOut|ErrorKind::OutOfMemory=>"文档解析超时或超出资源上限，已结束预览任务。",
                    ErrorKind::InvalidInput=>"文档结构暂不支持或内容被加密，可选择用本机应用打开。",
                    ErrorKind::InvalidData=>"文档损坏、截断或与扩展名不符，请核对文件是否完整。",
                    _=>"隔离预览进程异常结束，可选择用本机应用打开。"
                }
            };
            reply.summary = Some(reason.into());
            return Ok(reply);
        }

        if matches!(ext.as_str(), "csv" | "tsv") {
            let mut buf = Vec::new();
            file.take(MAX_TEXT_BYTES)
                .read_to_end(&mut buf)
                .map_err(|_| BrowseError::ReadFailed)?;
            let raw = String::from_utf8_lossy(&buf)
                .trim_start_matches('\u{feff}')
                .to_owned();
            let delim = if ext == "tsv" { '\t' } else { ',' };
            let mut rows: Vec<Vec<String>> = Vec::new();
            let mut total_rows = 0usize;
            for line in raw.lines() {
                if line.trim().is_empty() {
                    continue;
                }
                total_rows += 1;
                if rows.len() < 200 {
                    rows.push(parse_delimited_row(line, delim));
                }
            }
            let mut reply = base("table");
            reply.rows = rows;
            reply.total_rows = Some(total_rows);
            reply.truncated = size_bytes > MAX_TEXT_BYTES || total_rows > 200;
            return Ok(reply);
        }

        let is_text_like = matches!(
            ext.as_str(),
            "md" | "markdown"
                | "txt"
                | "json"
                | "jsonl"
                | "yaml"
                | "yml"
                | "toml"
                | "xml"
                | "html"
                | "htm"
                | "css"
                | "scss"
                | "less"
                | "js"
                | "jsx"
                | "mjs"
                | "cjs"
                | "ts"
                | "tsx"
                | "rs"
                | "py"
                | "go"
                | "java"
                | "kt"
                | "swift"
                | "c"
                | "cc"
                | "cpp"
                | "h"
                | "hpp"
                | "sh"
                | "bash"
                | "zsh"
                | "sql"
                | "ini"
                | "conf"
                | "cfg"
                | "env"
                | "log"
                | "gitignore"
                | "editorconfig"
                | "dockerfile"
                | "makefile"
        ) || ext.is_empty();

        if is_text_like {
            let mut buf = Vec::new();
            file.take(MAX_TEXT_BYTES)
                .read_to_end(&mut buf)
                .map_err(|_| BrowseError::ReadFailed)?;
            // 拒绝含 NUL 字节的二进制无后缀文件
            if ext.is_empty() && buf.iter().take(4096).any(|&b| b == 0) {
                let mut reply = base("unsupported");
                reply.summary =
                    Some("二进制文件暂不支持文本预览，请点击上方「打开」查看。".to_owned());
                return Ok(reply);
            }
            let truncated = size_bytes > MAX_TEXT_BYTES;
            let raw = String::from_utf8_lossy(&buf)
                .trim_start_matches('\u{feff}')
                .to_owned();
            let text = if ext == "json" && !truncated {
                weave_preview::documents::validate_and_format_json(&raw).unwrap_or(raw)
            } else {
                raw
            };
            let line_count = text.lines().count();
            let kind = if matches!(ext.as_str(), "md" | "markdown") {
                "markdown"
            } else {
                "text"
            };
            let mut reply = base(kind);
            reply.language = Some(if ext.is_empty() {
                "text".to_owned()
            } else {
                ext
            });
            reply.line_count = Some(line_count);
            reply.text = Some(text);
            reply.truncated = truncated;
            return Ok(reply);
        }

        let mut reply = base("unsupported");
        reply.summary = Some(
            "当前格式暂不支持内置直接渲染，可直接点击上方「打开」调用本机应用查看，或在「访达显示」中定位原文件。"
                .to_owned(),
        );
        Ok(reply)
    }

    #[cfg(test)]
    pub fn hub_project_canvas_meta_save(
        &self,
        session: &str,
        project_id: &str,
        canvas_meta: HubProjectCanvasMeta,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        self.save_canvas_visibility(session, project_id, canvas_meta, guard)
            .map(|(state, _)| state)
    }
    pub fn save_canvas_visibility(
        &self,
        session: &str,
        project_id: &str,
        canvas_meta: HubProjectCanvasMeta,
        guard: HubWriteGuard,
    ) -> Result<(HubState, bool)> {
        let mut visibility_changed = false;
        let saved = self.guarded_hub_write(
            session,
            guard,
            "canvas.meta.save",
            (project_id, canvas_meta),
            |state, (id, meta)| {
                let prior =
                    &unique_target(state.projects.iter().filter(|p| p.id == *id))?.canvas_meta;
                if prior
                    .orders
                    .iter()
                    .all(|old| meta.orders.iter().any(|o| o.root.target == old.root.target))
                {
                    return meta.selections(state, id);
                }
                let mut merged = meta.clone();
                merged.preserve_orders(self, state, id)?;
                merged.selections(state, id)
            },
            |state, (project_id, mut canvas_meta), pending| {
                canvas_meta.check_pins(state, project_id)?;
                canvas_meta.preserve_orders(self, state, project_id)?;
                canvas_meta.check_orders(state, project_id, &pending.proofs)?;
                self.prepare_images(state, project_id, &mut canvas_meta, &mut pending.images)?;
                pending
                    .history
                    .advance(self, session, state, project_id, &mut canvas_meta)?;
                let project =
                    unique_target(state.projects.iter_mut().filter(|p| p.id == project_id))?;
                let changed = project.canvas_meta.business_changed(&canvas_meta);
                let before = &project.canvas_meta;
                visibility_changed = before.hidden_exts != canvas_meta.hidden_exts
                    || [
                        (&before.node_styles, &canvas_meta.node_styles),
                        (&canvas_meta.node_styles, &before.node_styles),
                    ]
                    .into_iter()
                    .any(|(old, new)| {
                        old.iter().any(|(key, style)| {
                            style.hidden && !new.get(key).is_some_and(|v| v.hidden)
                        })
                    });
                project.canvas_meta = canvas_meta;
                project.updated_at = now_ms();
                Ok(changed.then(|| activity::Change {
                    object_kind: "canvas",
                    object_id: project.id.clone(),
                    project_id: Some(project.id.clone()),
                    reason: "canvas.content.updated",
                }))
            },
        )?;
        Ok((saved, visibility_changed))
    }

    /// 旧菜单不得绕过真实新建预演。已失效的根仍返回原先的明确授权错误。
    pub fn hub_project_folder_create_item(
        &self,
        session: &str,
        project_id: &str,
        folder_id: &str,
        _parent_rel_path: Vec<String>,
        _kind: &str,
        _raw_name: &str,
    ) -> Result<HubDirEntry> {
        let (_inner, space_id) = self.active_space_for_original_write(session)?;
        let state = self.load_hub_state_raw(&space_id)?;
        state.checked_folder_path(
            &self.load_private_paths(&space_id)?,
            project_id,
            folder_id,
            true,
        )?;
        Err(Error::Query {
            code: "PREVIEW_REQUIRED",
        })
    }

    pub fn hub_project_item_copy_text(
        &self,
        session: &str,
        project_id: &str,
        folder_id: &str,
        rel_path: Vec<String>,
        mode: &str,
    ) -> Result<String> {
        let (abs_root, folder_name) = {
            let mut inner = self.active(session)?;
            let space_id = inner.store()?.current()?.active_id;
            let state = self.load_hub_state_raw(&space_id)?;
            let project = state
                .projects
                .iter()
                .find(|p| p.id == project_id)
                .ok_or(Error::Query { code: "NOT_FOUND" })?;
            let folder = project
                .folders
                .iter()
                .find(|f| f.id == folder_id)
                .ok_or(Error::Query { code: "NOT_FOUND" })?;
            let paths = self.load_private_paths(&space_id)?;
            let abs = state.checked_folder_path(&paths, project_id, folder_id, false)?;
            (abs, folder.name.clone())
        };
        let target = resolve_read_path(&abs_root, &rel_path)?;
        if !target.exists() {
            return Err(BrowseError::VolumeOffline.into());
        }
        match mode {
            "name" => Ok(rel_path.last().cloned().unwrap_or(folder_name)),
            "relativePath" => {
                if rel_path.is_empty() {
                    Ok(folder_name)
                } else {
                    Ok(format!("{folder_name}/{}", rel_path.join("/")))
                }
            }
            "fullPath" => Err(BrowseError::AccessDenied.into()),
            _ => Err(Error::Query {
                code: "INVALID_INPUT",
            }),
        }
    }

    // 旧桥接只提供路径，没有预演、确认、目录修订和可撤销批次。保留明确的升级错误。
    pub fn hub_project_item_move(
        &self,
        session: &str,
        _project_id: &str,
        _src_folder_id: &str,
        _src_rel_path: Vec<String>,
        _dst_folder_id: &str,
        _dst_rel_path: Vec<String>,
    ) -> Result<()> {
        let _mode = self.active_space_for_original_write(session)?;
        Err(Error::Query {
            code: "PREVIEW_REQUIRED",
        })
    }

    pub fn hub_project_item_trash(
        &self,
        session: &str,
        project_id: &str,
        folder_id: &str,
        rel_path: Vec<String>,
    ) -> Result<()> {
        if rel_path.is_empty() {
            return Err(Error::Query {
                code: "INVALID_INPUT",
            });
        }
        let (_inner, space_id) = self.active_space_for_original_write(session)?;
        let abs_root = {
            let state = self.load_hub_state_raw(&space_id)?;
            let project = state
                .projects
                .iter()
                .find(|p| p.id == project_id)
                .ok_or(Error::Query { code: "NOT_FOUND" })?;
            if !project.folders.iter().any(|f| f.id == folder_id) {
                return Err(Error::Query { code: "NOT_FOUND" });
            }
            let paths = self.load_private_paths(&space_id)?;
            state.checked_folder_path(&paths, project_id, folder_id, true)?
        };

        let target = resolve_bound_rel_path(&abs_root, &rel_path)?;
        let meta = fs::symlink_metadata(&target).map_err(|_| BrowseError::VolumeOffline)?;
        if meta.file_type().is_symlink() {
            return Err(BrowseError::AccessDenied.into());
        }

        originals::check_path(&abs_root, &target)?;
        Err(Error::Query {
            code: "PREVIEW_REQUIRED",
        })
    }

    pub fn hub_project_folder_save_template(
        &self,
        session: &str,
        project_id: &str,
        folder_id: &str,
        rel_path: Vec<String>,
        template_name: &str,
    ) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let mut state = self.load_hub_state_raw(&space_id)?;
        let paths = self.load_private_paths(&space_id)?;
        let project = state
            .projects
            .iter()
            .find(|p| p.id == project_id)
            .ok_or(Error::Query { code: "NOT_FOUND" })?;
        if !project.folders.iter().any(|f| f.id == folder_id) {
            return Err(Error::Query { code: "NOT_FOUND" });
        }
        let abs_root = state.checked_folder_path(&paths, project_id, folder_id, false)?;
        let target = resolve_bound_rel_path(&abs_root, &rel_path)?;
        if !target.is_dir() {
            return Err(BrowseError::VolumeOffline.into());
        }
        let name = template_name.trim();
        if name.is_empty() {
            return Err(Error::Query {
                code: "INVALID_INPUT",
            });
        }

        let mut folders = Vec::new();
        if let Ok(rd) = fs::read_dir(&target) {
            let mut entries: Vec<String> = rd
                .flatten()
                .filter_map(|e| {
                    let ft = e.file_type().ok()?;
                    if !ft.is_dir() || ft.is_symlink() {
                        return None;
                    }
                    let n = e.file_name().to_string_lossy().into_owned();
                    if n.starts_with('.') {
                        return None;
                    }
                    Some(n)
                })
                .collect();
            entries.sort();
            for top in entries.into_iter().take(24) {
                folders.push(top);
            }
        }
        state.prefs.folder_templates.push(HubFolderTemplate {
            id: Uuid::new_v4().to_string(),
            name: name.to_owned(),
            folders,
        });
        self.persist_hub_state(&mut state)?;
        Ok(self.hydrate_state(state, &paths))
    }
}

fn ensure_extension(name: &str, ext: &str) -> String {
    let suffix = format!(".{ext}");
    if name.to_ascii_lowercase().ends_with(&suffix) {
        name.to_owned()
    } else {
        format!("{name}{suffix}")
    }
}

fn classify_preview_category(ext: &str) -> &'static str {
    match ext {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "bmp" | "ico" | "avif" | "heic"
        | "heif" | "tif" | "tiff" | "psd" => "image",
        "pdf" | "ofd" => "pdf",
        "doc" | "docx" | "wps" | "rtf" | "pages" | "md" | "markdown" | "txt" => "document",
        "xls" | "xlsx" | "xlsm" | "csv" | "tsv" | "et" | "numbers" => "spreadsheet",
        "ppt" | "pptx" | "dps" | "key" => "presentation",
        "dwg" | "dxf" | "step" | "stp" | "iges" | "stl" => "cad",
        "mp4" | "mov" | "mkv" | "avi" | "webm" | "m4v" | "flv" => "video",
        "mp3" | "wav" | "flac" | "m4a" | "aac" | "ogg" => "audio",
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" => "archive",
        "json" | "yaml" | "yml" | "toml" | "xml" | "html" | "css" | "js" | "jsx" | "ts" | "tsx"
        | "rs" | "py" | "go" | "java" | "sql" | "sh" => "code",
        _ => "other",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HubFolderTypeCount {
    pub category: String,
    pub count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HubFolderSummaryReply {
    pub folder_id: String,
    pub rel_path: Vec<String>,
    pub name: String,
    pub modified_at: Option<u64>,
    pub direct_folder_count: usize,
    pub direct_file_count: usize,
    pub recursive_file_count: usize,
    pub recursive_total_bytes: u64,
    pub recursive_truncated: bool,
    pub recent_14d_count: usize,
    pub type_counts: Vec<HubFolderTypeCount>,
    pub entries: Vec<HubDirEntry>,
    pub total_count: usize,
    pub truncated: bool,
}

fn parse_delimited_row(line: &str, delim: char) -> Vec<String> {
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cur.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                cur.push(ch);
            }
        } else if ch == '"' && cur.is_empty() {
            in_quotes = true;
        } else if ch == delim {
            cells.push(cur.trim().to_owned());
            cur.clear();
            if cells.len() >= 40 {
                break;
            }
        } else {
            cur.push(ch);
        }
    }
    if cells.len() < 40 {
        cells.push(cur.trim().to_owned());
    }
    cells
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HubArchiveEntry {
    pub path: String,
    pub size_bytes: u64,
    pub is_dir: bool,
}

pub use weave_preview::office::{Page as HubPreviewDocPage, Sheet as HubPreviewSheet};

impl HubFilePreviewReply {
    fn office(mut self, mut doc: weave_preview::office::Document) -> Self {
        self.warnings = doc.warnings;
        self.truncated = doc.truncated;
        if let Some(sheet) = doc.sheets.get(doc.default_sheet_index) {
            self.kind = "table".into();
            self.default_sheet_index = doc.default_sheet_index;
            self.rows = sheet.rows.clone();
            self.total_rows = Some(sheet.total_rows);

            for sheet in &mut doc.sheets {
                sheet.truncated |= sheet.rows.len() < sheet.total_rows;
                self.truncated |= sheet.truncated;
            }
            self.sheets = doc.sheets;
        } else {
            self.kind = "document".into();
            self.page_count = Some(doc.page_count.unwrap_or(doc.pages.len()));
            self.pages = doc.pages;
        }
        self
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HubFilePreviewReply {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cad: Option<weave_preview::cad::CadDocument>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_key: Option<String>,
    pub folder_id: String,
    pub rel_path: Vec<String>,
    pub name: String,
    pub ext: String,
    pub size_bytes: u64,
    pub modified_at: Option<u64>,
    pub kind: String,
    pub mime_type: Option<String>,
    pub stream_url: Option<String>,
    pub data_url: Option<String>,
    pub data_base64: Option<String>,
    pub text: Option<String>,
    pub language: Option<String>,
    pub line_count: Option<usize>,
    pub page_count: Option<usize>,
    pub pages: Vec<HubPreviewDocPage>,
    pub rows: Vec<Vec<String>>,
    pub total_rows: Option<usize>,
    pub sheets: Vec<HubPreviewSheet>,
    pub default_sheet_index: usize,
    pub archive_entries: Vec<HubArchiveEntry>,
    pub truncated: bool,
    pub warnings: Vec<String>,
    pub summary: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HubDirEntry {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rank: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stable_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_stable_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason_before: Option<String>,
    pub name: String,
    pub kind: String,
    pub ext: String,
    pub size_bytes: Option<u64>,
    pub child_count: Option<usize>,
    pub modified_at: Option<u64>,
    pub rel_path: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HubFolderEntriesReply {
    pub folder_id: String,
    pub rel_path: Vec<String>,
    pub total_count: usize,
    pub truncated: bool,
    pub entries: Vec<HubDirEntry>,
}

fn should_hide_entry(name: &str, is_dir: bool, prefs: &HubFileDisplayPrefs) -> bool {
    if name.starts_with('.') || name == "Thumbs.db" {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    if prefs.hide_cad_backup
        && (lower.ends_with(".bak")
            || lower.ends_with(".sv$")
            || lower.ends_with(".ac$")
            || lower.ends_with(".err")
            || lower.ends_with(".dmp")
            || lower == "plot.log"
            || lower == "acad.err")
    {
        return true;
    }
    if prefs.hide_cad_plugins
        && (lower.ends_with(".fas")
            || lower.ends_with(".vlx")
            || lower.ends_with(".lsp")
            || lower.ends_with(".mnl")
            || lower.ends_with(".arx")
            || lower.ends_with(".dvb")
            || lower.ends_with(".cuix"))
    {
        return true;
    }
    if prefs.hide_office_temp
        && (lower.ends_with(".tmp")
            || lower.ends_with(".wbk")
            || lower.ends_with(".asd")
            || lower.ends_with(".xlk")
            || lower.starts_with("~$")
            || lower.contains(".~"))
    {
        return true;
    }
    if prefs.hide_logs_cache {
        if !is_dir && lower.ends_with(".log") {
            return true;
        }
        if is_dir
            && matches!(
                lower.as_str(),
                "temp" | "tmp" | "cache" | "缓存" | "临时文件"
            )
        {
            return true;
        }
    }
    for rule in &prefs.custom_rules {
        let r = rule.trim().to_ascii_lowercase();
        if r.is_empty() {
            continue;
        }
        if let Some(dir_name) = r.strip_suffix('/') {
            if is_dir && lower == dir_name {
                return true;
            }
        } else if let Some(ext) = r.strip_prefix("*.") {
            if !is_dir && lower.ends_with(&format!(".{ext}")) {
                return true;
            }
        } else if lower == r {
            return true;
        }
    }
    false
}

#[cfg(target_os = "macos")]
fn run_mac_open(
    target: &Path,
    action: &str,
    run: impl FnOnce(&mut std::process::Command) -> std::io::Result<std::process::ExitStatus>,
) -> Result<()> {
    let mut cmd = std::process::Command::new("/usr/bin/open");
    match action {
        "reveal" => {
            cmd.arg("-R");
        }
        "open" => {}
        _ => {
            return Err(Error::Query {
                code: "INVALID_INPUT",
            })
        }
    }
    cmd.arg(target)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if !run(&mut cmd)
        .map_err(|_| BrowseError::ReadFailed)?
        .success()
    {
        return Err(BrowseError::ReadFailed.into());
    }
    Ok(())
}

fn resolve_bound_rel_path(root: &Path, rel_path: &[String]) -> Result<PathBuf> {
    let segments = rel_path
        .iter()
        .map(|s| validate_folder_segment(s))
        .collect::<Result<Vec<_>>>()?;
    resolve_read_path(root, &segments)
}

// 原件的现有名称逐字核对，不能套用新建目录时的 trim 和长度限制。
fn resolve_read_path(root: &Path, rel_path: &[String]) -> Result<PathBuf> {
    let root_meta = fs::symlink_metadata(root).map_err(|_| BrowseError::VolumeOffline)?;
    if !root_meta.is_dir() {
        return Err(BrowseError::VolumeOffline.into());
    }
    let mut current = root.to_path_buf();
    for seg in rel_path {
        if !targets::references::valid_segment(seg) {
            return Err(BrowseError::AccessDenied.into());
        }
        current.push(seg);
        let meta = fs::symlink_metadata(&current).map_err(|_| BrowseError::VolumeOffline)?;
        if meta.file_type().is_symlink() {
            return Err(BrowseError::LinkBlocked.into());
        }
    }
    Ok(current)
}

pub fn sanitize_csv_filename(raw: &str) -> String {
    let base = sanitize_file_component(raw, "export.csv");
    if base.to_ascii_lowercase().ends_with(".csv") {
        base
    } else {
        format!("{base}.csv")
    }
}

fn plausible_pdf_tail(tail: &[u8], size: u64, mut file: &std::fs::File) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Some(end) = tail.windows(5).rposition(|x| x == b"%%EOF") else {
        return false;
    };
    let Some(start) = tail[..end].windows(9).rposition(|x| x == b"startxref") else {
        return false;
    };
    let Some(offset) = std::str::from_utf8(tail[start + 9..end].trim_ascii())
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
    else {
        return false;
    };
    let boundary = size - (tail.len() - start) as u64;
    if offset == 0 || offset >= boundary || file.seek(SeekFrom::Start(offset)).is_err() {
        return false;
    }
    // 传统 xref 表和 PDF 1.5 起的间接交叉引用流均可作为入口。
    let mut bytes = vec![0; (boundary - offset).min(8192) as usize];
    if file.read_exact(&mut bytes).is_err() {
        return false;
    }
    let bytes = bytes.trim_ascii_start();
    if let Some(table) = bytes.strip_prefix(b"xref") {
        return table
            .trim_ascii_start()
            .first()
            .is_some_and(u8::is_ascii_digit);
    }
    let mut parts = bytes
        .split(u8::is_ascii_whitespace)
        .filter(|x| !x.is_empty());
    parts
        .next()
        .is_some_and(|x| x.iter().all(u8::is_ascii_digit))
        && parts
            .next()
            .is_some_and(|x| x.iter().all(u8::is_ascii_digit))
        && parts.next().is_some_and(|x| x.starts_with(b"obj"))
        && bytes.windows(5).any(|w| w == b"/XRef")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    pub(super) mod events;
    mod guards;
    pub(super) mod reads;

    pub(super) fn write_guard(state: &HubState, id: &str) -> HubWriteGuard {
        HubWriteGuard {
            space_id: state.space_id.clone(),
            expected_revision: state.revision,
            operation_id: id.to_owned(),
        }
    }

    #[test]
    fn beta_upgrade_preserves_v1_and_blocks_legacy_rewrite() {
        let home = tempdir().unwrap();
        let host = Desktop::new(home.path().to_owned());
        let view = host.current().unwrap();
        let old = host.hub_state_read(&view.session).unwrap();
        let path = host.hub_state_path(&view.active_id);
        let legacy = serde_json::to_vec(&old).unwrap();
        atomic_write_bytes(&path, &legacy).unwrap();
        assert_eq!(host.hub_state_read(&view.session).unwrap().version, 1);
        assert_eq!(fs::read(&path).unwrap(), legacy);
        host.hub_prefs_save(&view.session, old.prefs).unwrap();
        let raw = fs::read(&path).unwrap();
        let header: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(header["version"], 2);
        assert_eq!(fs::read(path.with_extension("v1.bak")).unwrap(), legacy);
        assert_eq!(host.hub_state_read(&view.session).unwrap().version, 1);
    }

    #[test]
    fn beta_daily_rotation_protects_foreign_manual_unknown_and_unregistered_backups() {
        let home = tempdir().unwrap();
        let h = Desktop::new(home.path().to_owned());
        let v = h.current().unwrap();
        let mut st = h.hub_state_read(&v.session).unwrap();
        let dir = h.hub_backups_dir(&v.active_id);
        let manual = h.hub_backup_create(&v.session, Some("自动备份")).unwrap();
        let original = fs::read(dir.join(&manual.filename)).unwrap();
        let mut keep = vec![(dir.join(manual.filename), original.clone())];
        for day in 1..=11 {
            let mut doc: HubBackupFile = serde_json::from_slice(&original).unwrap();
            doc.created_at -= day * 86_400_000;
            doc.id = format!("auto-{}", Uuid::new_v4());
            if day == 9 {
                doc.state.space_id = "another".into();
            }
            if day == 10 {
                doc.state.version = 99;
            }
            let bytes = serde_json::to_vec(&doc).unwrap();
            let name = dir.join(format!(
                "backup-{}-{}.json",
                yyyymmdd_from_ms(doc.created_at),
                doc.id
            ));
            if day != 11 {
                st.handoff
                    .register_backup(&h, &v.active_id, &doc.id, &weave_app::sha256_hex(&bytes))
                    .unwrap();
            }
            fs::write(&name, &bytes).unwrap();
            if day >= 9 {
                keep.push((name, bytes));
            }
        }
        st.handoff.register_legacy(&h, &v.active_id).unwrap();
        st.prefs.auto_backup_enabled = true;
        h.backup_on_open(&st).unwrap();
        assert_eq!(h.list_backups_for_space(&v.active_id).len(), 11);
        for (name, bytes) in keep {
            assert_eq!(fs::read(name).unwrap(), bytes);
        }
    }

    #[test]
    fn beta_upgrade_conflict_cannot_redirect_attachment() {
        let home = tempdir().unwrap();
        let files = tempdir().unwrap();
        let h = Desktop::new(home.path().to_owned());
        let v = h.current().unwrap();
        let s = &v.session;
        let state = h
            .hub_library_item_upsert(
                s,
                HubLibraryItemUpsertInput {
                    title: Some("资料".into()),
                    type_id: Some("type-standards".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        let id = &state.library_items[0].id;
        for name in ["a", "b"] {
            fs::write(files.path().join(name), name).unwrap();
        }
        h.hub_library_attach_file_path(s, id, &files.path().join("a"), Some("reference"))
            .unwrap();
        let path = h.hub_state_path(&v.active_id);
        let mut doc: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        doc["version"] = 1.into();
        let old = serde_json::to_vec(&doc).unwrap();
        fs::write(&path, &old).unwrap();
        fs::write(path.with_extension("v1.bak"), b"previous").unwrap();
        let paths = h.load_private_paths(&v.active_id).unwrap();
        assert!(h
            .hub_library_attach_file_path(s, id, &files.path().join("b"), Some("reference"))
            .is_err());
        assert_eq!(fs::read(path).unwrap(), old);
        assert_eq!(h.load_private_paths(&v.active_id).unwrap(), paths);
        let out = tempdir().unwrap();
        h.hub_package_export_to(
            s,
            out.path(),
            &HubPackageExportOptions {
                include_library_files: true,
                include_project_folders: false,
                include_knowledge_history: false,
                include_knowledge_attachments: false,
                passphrase: None,
            },
        )
        .unwrap();
        let package = fs::read_dir(out.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(
            fs::read(package.join("library-files").join(id).join("a")).unwrap(),
            b"a"
        );
    }

    #[test]
    fn beta_daily_backup_is_opt_in_and_deduplicated() {
        let home = tempdir().unwrap();
        let host = Desktop::new(home.path().to_owned());
        let view = host.current().unwrap();
        let mut state = host.hub_state_read(&view.session).unwrap();
        assert!(state.backups.is_empty());
        state.prefs.auto_backup_enabled = true;
        host.hub_prefs_save(&view.session, state.prefs).unwrap();
        for _ in 0..2 {
            assert_eq!(host.hub_state_read(&view.session).unwrap().backups.len(), 1);
        }
    }

    #[test]
    fn default_state_honors_safety_defaults_and_read_only_rejection() {
        let home = tempdir().unwrap();
        let host = Desktop::new(home.path().to_owned());
        let initial = host.current().unwrap();

        let state = host.hub_state_read(&initial.session).unwrap();
        assert_eq!(state.version, 1);
        assert_eq!(state.space_id, initial.active_id);
        assert!(!state.prefs.auto_backup_enabled);
        assert_eq!(state.library_types.len(), 6);
        assert_eq!(state.prefs.stages.len(), 4);
        assert!(state.prefs.auto_stage_progress);

        let ro = host
            .change(|store| store.set_mode(&initial.session, AccessMode::ReadOnly))
            .unwrap();
        // 过期会话拒绝
        assert!(matches!(
            host.hub_state_read(&initial.session),
            Err(Error::Workspace(WorkspaceError::StaleSession))
        ));
        // 只读模式下可读
        assert_eq!(
            host.hub_state_read(&ro.session).unwrap().space_id,
            ro.active_id
        );
        // 只读模式下所有写操作均被拒绝
        assert!(matches!(
            host.hub_project_create(
                &ro.session,
                HubProjectCreateInput {
                    name: "只读测试".to_owned(),
                    ..Default::default()
                }
            ),
            Err(Error::Workspace(WorkspaceError::ReadOnly))
        ));
        assert!(matches!(
            host.hub_prefs_save(&ro.session, HubPrefs::default()),
            Err(Error::Workspace(WorkspaceError::ReadOnly))
        ));
        assert!(matches!(
            host.hub_backup_create(&ro.session, None),
            Err(Error::Workspace(WorkspaceError::ReadOnly))
        ));
        assert!(matches!(
            host.hub_seed_samples(&ro.session),
            Err(Error::Workspace(WorkspaceError::ReadOnly))
        ));
    }

    #[test]
    fn linking_folder_causes_zero_pollution_and_opens_safely() {
        let home = tempdir().unwrap();
        let user_dir = tempdir().unwrap();
        fs::write(user_dir.path().join("合同.txt"), b"original").unwrap();

        let host = Desktop::new(home.path().to_owned());
        let view = host.current().unwrap();
        let s = view.session;

        let state = host
            .hub_project_create(
                &s,
                HubProjectCreateInput {
                    name: "零污染项目".to_owned(),
                    ..Default::default()
                },
            )
            .unwrap();
        let proj_id = state.projects[0].id.clone();

        let state = host
            .hub_project_link_folder_path(&s, &proj_id, user_dir.path(), None)
            .unwrap();
        assert_eq!(state.projects[0].folders.len(), 1);
        let folder = &state.projects[0].folders[0];
        assert_eq!(folder.kind, "primary");
        assert_eq!(folder.status, "available");
        // 不得泄露用户目录原始绝对路径
        assert_ne!(
            folder.display_path,
            user_dir.path().to_string_lossy().as_ref()
        );
        // 零污染：用户目录下无 .folderweave 且文件数保持为 1
        assert!(!user_dir.path().join(".folderweave").exists());
        assert_eq!(fs::read_dir(user_dir.path()).unwrap().count(), 1);

        // 通过私有映射打开关联目录并返回合法 Page
        let page = host
            .hub_project_open_folder(&s, &proj_id, &folder.id)
            .unwrap();
        assert!(!page.cursor.is_empty());
        assert_eq!(page.entries.len(), 1);
        assert_eq!(page.entries[0].name, "合同.txt");
        // 再次确认打开后依然零污染
        assert!(!user_dir.path().join(".folderweave").exists());

        // 目录离线时返回 VolumeOffline
        let missing_dir = tempdir().unwrap();
        let state = host
            .hub_project_link_folder_path(&s, &proj_id, missing_dir.path(), Some("linked"))
            .unwrap();
        let second_folder_id = state.projects[0].folders[1].id.clone();
        drop(missing_dir);
        assert!(matches!(
            host.hub_project_open_folder(&s, &proj_id, &second_folder_id),
            Err(Error::Folder(BrowseError::VolumeOffline))
        ));
        let refreshed = host.hub_state_read(&s).unwrap();
        assert_eq!(refreshed.projects[0].folders[1].status, "offline");
    }

    #[test]
    fn safe_folder_creation_rejects_traversal_and_collisions_and_stage_syncs_progress() {
        let home = tempdir().unwrap();
        let parent = tempdir().unwrap();
        let host = Desktop::new(home.path().to_owned());
        let initial = host.current().unwrap();
        let s = host
            .change(|store| store.set_mode(&initial.session, AccessMode::Manage))
            .unwrap()
            .session;

        let state = host
            .hub_project_create(
                &s,
                HubProjectCreateInput {
                    name: "阶段进度项目".to_owned(),
                    progress_mode: Some("byStage".to_owned()),
                    ..Default::default()
                },
            )
            .unwrap();
        let proj_id = state.projects[0].id.clone();
        assert_eq!(state.projects[0].stage_id, "stage-plan");
        assert_eq!(state.projects[0].progress, 25);
        assert!(!state.projects[0].manual_progress);

        // 切换阶段自动同步进度
        let state = host
            .hub_project_update(
                &s,
                &proj_id,
                HubProjectUpdateInput {
                    stage_id: Some("stage-summary".to_owned()),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(state.projects[0].progress, 75);

        // 手动改进度后，再改阶段不覆盖手动值
        let state = host
            .hub_project_update(
                &s,
                &proj_id,
                HubProjectUpdateInput {
                    progress: Some(88),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(state.projects[0].manual_progress);
        assert_eq!(state.projects[0].progress, 88);

        let state = host
            .hub_project_update(
                &s,
                &proj_id,
                HubProjectUpdateInput {
                    stage_id: Some("stage-done".to_owned()),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(state.projects[0].progress, 88);

        // 非法目录名与路径穿越被拒
        let pick = host
            .hub_register_parent_pick(&s, parent.path().to_path_buf())
            .unwrap();
        for bad in ["", "..", "a/b", "a\\b", "foo\x00bar"] {
            assert!(matches!(
                host.hub_project_create_folder(&s, &proj_id, &pick.token, bad, vec![]),
                Err(Error::Query {
                    code: "INVALID_FOLDER_NAME"
                })
            ));
        }

        // 合法创建并生成子目录
        let state = host
            .hub_project_create_folder(
                &s,
                &proj_id,
                &pick.token,
                "新建项目目录",
                vec!["01 计划".to_owned(), "02 过程材料".to_owned()],
            )
            .unwrap();
        assert!(parent.path().join("新建项目目录/01 计划").is_dir());
        assert!(parent.path().join("新建项目目录/02 过程材料").is_dir());
        assert_eq!(state.projects[0].folders.len(), 1);
        assert_eq!(state.projects[0].folders[0].kind, "primary");

        // 同 token 不可重复消费
        assert!(matches!(
            host.hub_project_create_folder(&s, &proj_id, &pick.token, "另一个", vec![]),
            Err(Error::Query {
                code: "INVALID_PARENT_TOKEN"
            })
        ));

        // 同名冲突拒绝覆盖，且保留 parent_token 允许改名重试
        let pick2 = host
            .hub_register_parent_pick(&s, parent.path().to_path_buf())
            .unwrap();
        assert!(matches!(
            host.hub_project_create_folder(&s, &proj_id, &pick2.token, "新建项目目录", vec![]),
            Err(Error::Query {
                code: "TARGET_EXISTS"
            })
        ));
        // 复用同一 parent_token 改名重试必须成功
        let state_retry = host
            .hub_project_create_folder(
                &s,
                &proj_id,
                &pick2.token,
                "新建项目目录-重试",
                vec!["01 计划".to_owned()],
            )
            .unwrap();
        assert!(parent.path().join("新建项目目录-重试/01 计划").is_dir());
        assert_eq!(state_retry.projects[0].folders.len(), 2);
        // 创建成功后 token 已被消费，再次使用必须被拒绝
        assert!(matches!(
            host.hub_project_create_folder(
                &s,
                &proj_id,
                &pick2.token,
                "新建项目目录-第三次",
                vec![]
            ),
            Err(Error::Query {
                code: "INVALID_PARENT_TOKEN"
            })
        ));
    }

    #[test]
    fn note_to_todo_keeps_original_note_and_knowledge_versions_restore() {
        let home = tempdir().unwrap();
        let host = Desktop::new(home.path().to_owned());
        let s = host.current().unwrap().session;

        let state = host
            .hub_note_upsert(
                &s,
                HubNoteUpsertInput {
                    content: Some("第一行：完成方案评审\n第二行：补充预算表".to_owned()),
                    color: Some("mint".to_owned()),
                    pinned: Some(true),
                    ..Default::default()
                },
                write_guard(&host.hub_state_read(&s).unwrap(), "note"),
            )
            .unwrap();
        let note_id = state.notes[0].id.clone();

        let state = host
            .hub_note_to_todo(
                &s,
                &note_id,
                None,
                Some("2026-06-01"),
                Some("high"),
                Some(write_guard(&state, "convert-note")),
            )
            .unwrap();
        assert_eq!(state.notes.len(), 1);
        assert_eq!(state.todos.len(), 1);
        assert_eq!(state.todos[0].title, "第一行：完成方案评审");
        assert_eq!(
            state.todos[0].source_note_id.as_deref(),
            Some(note_id.as_str())
        );
        assert_eq!(
            state.notes[0].converted_todo_id.as_deref(),
            Some(state.todos[0].id.as_str())
        );

        // 知识页版本历史与恢复
        let state = host
            .hub_knowledge_upsert(
                &s,
                HubKnowledgeUpsertInput {
                    title: Some("审图纪要".to_owned()),
                    content: Some("第一版正文".to_owned()),
                    ..Default::default()
                },
            )
            .unwrap();
        let page_id = state.knowledge_pages[0].id.clone();
        let state = host
            .hub_knowledge_upsert(
                &s,
                HubKnowledgeUpsertInput {
                    id: Some(page_id.clone()),
                    content: Some("第二版正文".to_owned()),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(state.knowledge_pages[0].versions.len(), 1);
        let v1_id = state.knowledge_pages[0].versions[0].id.clone();
        let state = host
            .hub_knowledge_restore_version(&s, &page_id, &v1_id)
            .unwrap();
        assert_eq!(state.knowledge_pages[0].content, "第一版正文");
        assert_eq!(state.knowledge_pages[0].versions.len(), 2);

        // 回收站软删与恢复
        let state = host.hub_knowledge_trash(&s, &page_id, false).unwrap();
        assert!(state.knowledge_pages[0].trashed_at.is_some());
        let state = host.hub_knowledge_trash(&s, &page_id, true).unwrap();
        assert!(state.knowledge_pages[0].trashed_at.is_none());
    }

    #[test]
    fn package_export_import_enforces_manifest_checksum_encryption_and_pre_backup() {
        let home_a = tempdir().unwrap();
        let home_b = tempdir().unwrap();
        let export_root = tempdir().unwrap();
        let plain_root = tempdir().unwrap();

        let host_a = Desktop::new(home_a.path().to_owned());
        let sa = host_a.current().unwrap().session;
        let _ = host_a.hub_seed_samples(&sa).unwrap();

        // 1) 加密导出
        let enc_opts = HubPackageExportOptions {
            passphrase: Some("my-secret-pass".to_owned()),
            ..Default::default()
        };
        let enc_res = host_a
            .hub_package_export_to(&sa, export_root.path(), &enc_opts)
            .unwrap();
        assert!(enc_res.encrypted);
        assert!(!enc_res.incremental);
        assert!(enc_res.counts.projects >= 2);

        let pkg_dir = fs::read_dir(export_root.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert!(pkg_dir.join("folderweave-package.json").is_file());
        assert!(pkg_dir.join("data.enc.json").is_file());
        assert!(!pkg_dir.join("data.json").exists());

        assert!(matches!(
            host_a.hub_package_export_to(&sa, &pkg_dir, &enc_opts),
            Err(Error::Query {
                code: "PACKAGE_ALREADY_EXISTS"
            })
        ));

        // 2) 导入到空间 B（先预置一条本地项目，验证非破坏性合并与导入前自动备份）
        let host_b = Desktop::new(home_b.path().to_owned());
        let sb = host_b.current().unwrap().session;
        let _ = host_b
            .hub_project_create(
                &sb,
                HubProjectCreateInput {
                    name: "本地独有项目".to_owned(),
                    ..Default::default()
                },
            )
            .unwrap();

        // 非数据包目录拒绝
        let random_dir = tempdir().unwrap();
        assert!(matches!(
            host_b.hub_package_import_from(&sb, random_dir.path(), None),
            Err(Error::Query {
                code: "NOT_A_PACKAGE"
            })
        ));

        // 缺少口令拒绝
        assert!(matches!(
            host_b.hub_package_import_from(&sb, &pkg_dir, None),
            Err(Error::Query {
                code: "PASSPHRASE_REQUIRED"
            })
        ));

        // 错误口令拒绝
        assert!(matches!(
            host_b.hub_package_import_from(&sb, &pkg_dir, Some("wrong-pass")),
            Err(Error::Query {
                code: "WRONG_PASSPHRASE"
            })
        ));

        // 正确口令成功导入，保留本地项目并生成导入前自动备份
        let imported = host_b
            .hub_package_import_from(&sb, &pkg_dir, Some("my-secret-pass"))
            .unwrap();
        assert!(!imported.backup_id.is_empty());
        assert!(imported
            .state
            .projects
            .iter()
            .any(|p| p.name == "本地独有项目"));
        assert!(imported
            .state
            .projects
            .iter()
            .any(|p| p.id == "sample-proj-design"));
        assert!(imported
            .state
            .backups
            .iter()
            .any(|b| b.id == imported.backup_id));

        // 回滚到导入前备份可恢复仅剩“本地独有项目”
        let rolled_back = host_b.hub_backup_restore(&sb, &imported.backup_id).unwrap();
        assert_eq!(rolled_back.projects.len(), 1);
        assert_eq!(rolled_back.projects[0].name, "本地独有项目");

        // 3) 明文导出与篡改校验失败检测
        let plain_res = host_a
            .hub_package_export_to(&sa, plain_root.path(), &HubPackageExportOptions::default())
            .unwrap();
        assert!(!plain_res.encrypted);
        let plain_pkg_dir = fs::read_dir(plain_root.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let ok_plain = host_b
            .hub_package_import_from(&sb, &plain_pkg_dir, None)
            .unwrap();
        assert!(ok_plain.counts.projects >= 2);

        // 篡改 data.json 字节后 SHA-256 校验必报 CORRUPTED_PACKAGE
        let mut tampered = fs::read(plain_pkg_dir.join("data.json")).unwrap();
        tampered.push(b' ');
        fs::write(plain_pkg_dir.join("data.json"), tampered).unwrap();
        assert!(matches!(
            host_b.hub_package_import_from(&sb, &plain_pkg_dir, None),
            Err(Error::Query {
                code: "CORRUPTED_PACKAGE"
            })
        ));
    }

    #[test]
    fn legacy_project_import_and_workspace_isolation_and_csv_bom() {
        let home = tempdir().unwrap();
        let legacy_dir = tempdir().unwrap();
        let non_legacy_dir = tempdir().unwrap();
        let csv_dir = tempdir().unwrap();

        let host = Desktop::new(home.path().to_owned());
        let view_a = host.current().unwrap();
        let sa = view_a.session.clone();

        // 缺少 .folderweave/manifest.json 必拒
        assert!(matches!(
            host.hub_import_legacy_project_from(&sa, non_legacy_dir.path()),
            Err(Error::Query {
                code: "NOT_A_LEGACY_PROJECT"
            })
        ));

        // 构造合法历史项目并验证导入不改原件
        let meta_dir = legacy_dir.path().join(".folderweave");
        fs::create_dir_all(&meta_dir).unwrap();
        let original_manifest = r#"{"name":"旧版历史工程","notes":"来自 0.9 版本"}"#;
        fs::write(meta_dir.join("manifest.json"), original_manifest).unwrap();

        let state_a = host
            .hub_import_legacy_project_from(&sa, legacy_dir.path())
            .unwrap();
        assert_eq!(state_a.projects.len(), 1);
        assert_eq!(state_a.projects[0].name, "旧版历史工程");
        assert_eq!(state_a.projects[0].folders.len(), 1);
        assert_eq!(
            fs::read_to_string(meta_dir.join("manifest.json")).unwrap(),
            original_manifest
        );

        // 资料库引用与托管副本测试
        let lib_file = tempdir().unwrap();
        let doc_path = lib_file.path().join("规范.txt");
        fs::write(&doc_path, b"standard-content").unwrap();
        let state_a = host
            .hub_library_item_upsert(
                &sa,
                HubLibraryItemUpsertInput {
                    title: Some("归档规范".to_owned()),
                    type_id: Some("type-standards".to_owned()),
                    ..Default::default()
                },
            )
            .unwrap();
        let item_id = state_a.library_items[0].id.clone();
        let state_a = host
            .hub_library_attach_file_path(&sa, &item_id, &doc_path, Some("managed_copy"))
            .unwrap();
        assert_eq!(state_a.library_items[0].storage_mode, "managed_copy");
        assert_eq!(
            state_a.library_items[0].attached_file_name.as_deref(),
            Some("规范.txt")
        );
        assert!(state_a.storage_stats.library_bytes > 0);

        // CSV 导出带 UTF-8 BOM
        let csv_path = csv_dir.path().join("projects.csv");
        let csv_res = host
            .hub_export_csv_to(&sa, &csv_path, "项目名,进度\n测试,50%\n")
            .unwrap();
        let raw_csv = fs::read(&csv_path).unwrap();
        assert!(raw_csv.starts_with(&[0xEF, 0xBB, 0xBF]));
        assert_eq!(csv_res.bytes_written as usize, raw_csv.len());

        // 切换到新工作空间 B：完全隔离且清除 parent_picks
        let pick_a = host
            .hub_register_parent_pick(&sa, non_legacy_dir.path().to_path_buf())
            .unwrap();
        let view_b = host
            .change(|store| store.create(&sa, "隔离工作空间B"))
            .unwrap();
        let state_b = host.hub_state_read(&view_b.session).unwrap();
        assert!(state_b.projects.is_empty());
        assert!(state_b.library_items.is_empty());
        // 空间 A 的 parent_pick token 已被清空
        assert!(!host
            .lock()
            .unwrap()
            .parent_picks
            .contains_key(&pick_a.token));
    }

    #[test]
    fn crud_cascades_reference_protection_and_restart_persistence() {
        let home = tempdir().unwrap();
        let dir1 = tempdir().unwrap();
        let dir2 = tempdir().unwrap();
        let ref_file_dir = tempdir().unwrap();
        let ref_file = ref_file_dir.path().join("合同原件.txt");
        fs::write(&ref_file, b"keep-untouched").unwrap();

        let (proj_id, custom_type_id) = {
            let host = Desktop::new(home.path().to_owned());
            let s = host.current().unwrap().session;

            // 创建项目并关联两个目录，解绑主目录后次目录晋升为 primary 且磁盘目录未被删除
            let state = host
                .hub_project_create(
                    &s,
                    HubProjectCreateInput {
                        name: "级联验证项目".to_owned(),
                        ..Default::default()
                    },
                )
                .unwrap();
            let proj_id = state.projects[0].id.clone();
            let state = host
                .hub_project_link_folder_path(&s, &proj_id, dir1.path(), None)
                .unwrap();
            let f1_id = state.projects[0].folders[0].id.clone();
            let state = host
                .hub_project_link_folder_path(&s, &proj_id, dir2.path(), None)
                .unwrap();
            assert_eq!(state.projects[0].folders[1].kind, "linked");

            let state = host
                .hub_project_unlink_folder(&s, &proj_id, &f1_id)
                .unwrap();
            assert_eq!(state.projects[0].folders.len(), 1);
            assert_eq!(state.projects[0].folders[0].kind, "primary");
            assert!(dir1.path().is_dir());

            let state = host.hub_project_touch(&s, &proj_id).unwrap();

            // 待办完成状态与删除
            let state = host
                .hub_todo_upsert(
                    &s,
                    HubTodoUpsertInput {
                        title: Some("关联待办".to_owned()),
                        project_id: Some(Some(proj_id.clone())),
                        ..Default::default()
                    },
                    write_guard(&state, "create"),
                )
                .unwrap();
            let todo_id = state.todos[0].id.clone();
            let state = host
                .hub_todo_upsert(
                    &s,
                    HubTodoUpsertInput {
                        id: Some(todo_id.clone()),
                        completed: Some(true),
                        ..Default::default()
                    },
                    write_guard(&state, "complete"),
                )
                .unwrap();
            assert!(state.todos[0].completed);
            assert!(state.todos[0].completed_at.is_some());
            assert_eq!(state.todos[0].progress, 100);

            // 自定义资料分类与引用模式删除保护（不删除用户原件）
            let state = host
                .hub_library_type_upsert(
                    &s,
                    HubLibraryTypeUpsertInput {
                        name: "勘察报告".to_owned(),
                        icon: Some("map".to_owned()),
                        subcategories: Some(vec!["地勘".to_owned(), "水文".to_owned()]),
                        ..Default::default()
                    },
                )
                .unwrap();
            let custom_type_id = state.library_types.last().unwrap().id.clone();

            let state = host
                .hub_library_item_upsert(
                    &s,
                    HubLibraryItemUpsertInput {
                        title: Some("引用合同".to_owned()),
                        type_id: Some(custom_type_id.clone()),
                        storage_mode: Some("reference".to_owned()),
                        project_ids: Some(vec![proj_id.clone()]),
                        ..Default::default()
                    },
                )
                .unwrap();
            let item_id = state.library_items[0].id.clone();
            let _ = host
                .hub_library_attach_file_path(&s, &item_id, &ref_file, Some("reference"))
                .unwrap();
            let _ = host.hub_library_item_delete(&s, &item_id).unwrap();
            // 引用模式下删除资料条目绝不删除原件
            assert_eq!(fs::read(&ref_file).unwrap(), b"keep-untouched");

            // 知识页父子关系：删除父页时子页 parent_id 置空
            let state = host
                .hub_knowledge_upsert(
                    &s,
                    HubKnowledgeUpsertInput {
                        title: Some("父页面".to_owned()),
                        ..Default::default()
                    },
                )
                .unwrap();
            let parent_page_id = state.knowledge_pages[0].id.clone();
            let state = host
                .hub_knowledge_upsert(
                    &s,
                    HubKnowledgeUpsertInput {
                        title: Some("子页面".to_owned()),
                        parent_id: Some(Some(parent_page_id.clone())),
                        ..Default::default()
                    },
                )
                .unwrap();
            assert_eq!(state.knowledge_pages.len(), 2);
            host.hub_knowledge_trash(&s, &parent_page_id, false)
                .unwrap();
            let state = host.hub_knowledge_delete(&s, &parent_page_id).unwrap();
            assert_eq!(state.knowledge_pages.len(), 1);
            assert!(state.knowledge_pages[0].parent_id.is_none());

            // 删除项目级联清理待办 project_id
            let state = host.hub_project_delete(&s, &proj_id).unwrap();
            assert!(state.projects.is_empty());
            assert!(state.todos[0].project_id.is_none());
            let state = host
                .hub_todo_delete(&s, &todo_id, write_guard(&state, "delete"))
                .unwrap();
            assert!(state.todos.is_empty());

            // 偏好保存并持久化
            let mut prefs = state.prefs;
            prefs.sidebar_collapsed = true;
            prefs.auto_stage_progress = false;
            let _ = host.hub_prefs_save(&s, prefs).unwrap();

            (proj_id, custom_type_id)
        };

        // 模拟重启后验证持久化
        let reopened = Desktop::new(home.path().to_owned());
        let s2 = reopened.current().unwrap().session;
        let state_after = reopened.hub_state_read(&s2).unwrap();
        assert!(state_after.prefs.sidebar_collapsed);
        assert!(!state_after.prefs.auto_stage_progress);
        assert!(!state_after.prefs.auto_backup_enabled);
        assert!(state_after
            .library_types
            .iter()
            .any(|t| t.id == custom_type_id));
        assert!(!state_after.projects.iter().any(|p| p.id == proj_id));
    }

    #[test]
    fn package_export_honors_history_library_files_and_project_folders_options() {
        let home = tempdir().unwrap();
        let proj_dir = tempdir().unwrap();
        let lib_dir = tempdir().unwrap();
        let out_stripped = tempdir().unwrap();
        let out_full = tempdir().unwrap();

        // 准备项目文件夹（含正常文件、子目录、忽略目录及符号链接）
        fs::write(proj_dir.path().join("方案说明.txt"), b"plan-v1").unwrap();
        fs::create_dir_all(proj_dir.path().join("图纸")).unwrap();
        fs::write(proj_dir.path().join("图纸/首层.txt"), b"floor-1").unwrap();
        fs::create_dir_all(proj_dir.path().join(".git")).unwrap();
        fs::write(proj_dir.path().join(".git/HEAD"), b"ref: refs/heads/main").unwrap();
        fs::create_dir_all(proj_dir.path().join("node_modules/pkg")).unwrap();
        fs::write(proj_dir.path().join("node_modules/pkg/index.js"), b"x").unwrap();
        fs::create_dir_all(proj_dir.path().join("target/debug")).unwrap();
        fs::write(proj_dir.path().join("target/debug/bin"), b"bin").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(
                proj_dir.path().join("方案说明.txt"),
                proj_dir.path().join("link-to-plan.txt"),
            )
            .unwrap();
        }

        // 准备资料库附件
        let lib_file = lib_dir.path().join("防火规范.txt");
        fs::write(&lib_file, b"gb-50016-content").unwrap();

        let host = Desktop::new(home.path().to_owned());
        let s = host.current().unwrap().session;

        // 1) 创建项目并关联目录
        let state = host
            .hub_project_create(
                &s,
                HubProjectCreateInput {
                    name: "导出选项测试项目".to_owned(),
                    ..Default::default()
                },
            )
            .unwrap();
        let proj_id = state.projects[0].id.clone();
        let state = host
            .hub_project_link_folder_path(&s, &proj_id, proj_dir.path(), None)
            .unwrap();
        let folder_id = state.projects[0].folders[0].id.clone();

        // 2) 创建知识页并写入历史版本
        let state = host
            .hub_knowledge_upsert(
                &s,
                HubKnowledgeUpsertInput {
                    title: Some("导出历史验证".to_owned()),
                    content: Some("第一版正文".to_owned()),
                    ..Default::default()
                },
            )
            .unwrap();
        let page_id = state.knowledge_pages[0].id.clone();
        let state = host
            .hub_knowledge_upsert(
                &s,
                HubKnowledgeUpsertInput {
                    id: Some(page_id.clone()),
                    content: Some("第二版正文".to_owned()),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(state.knowledge_pages[0].versions.len(), 1);

        // 3) 创建资料条目并附加真实文件
        let state = host
            .hub_library_item_upsert(
                &s,
                HubLibraryItemUpsertInput {
                    title: Some("建筑设计防火规范".to_owned()),
                    type_id: Some("type-standards".to_owned()),
                    ..Default::default()
                },
            )
            .unwrap();
        let lib_item_id = state.library_items[0].id.clone();
        let _ = host
            .hub_library_attach_file_path(&s, &lib_item_id, &lib_file, Some("reference"))
            .unwrap();

        let backup = host.hub_backup_create(&s, None).unwrap();
        host.hub_backup_restore(&s, &backup.id).unwrap();
        drop(host);
        let host = Desktop::new(home.path().to_owned());
        let s = host.current().unwrap().session;

        // Case A: 关闭所有可选项 -> 知识库历史被清空，且不复制资料文件与项目目录
        let stripped_opts = HubPackageExportOptions {
            include_knowledge_attachments: false,
            include_library_files: false,
            include_knowledge_history: false,
            include_project_folders: false,
            passphrase: None,
        };
        let stripped_res = host
            .hub_package_export_to(&s, out_stripped.path(), &stripped_opts)
            .unwrap();
        assert_eq!(stripped_res.bundled_library_files, 0);
        assert_eq!(stripped_res.bundled_project_files, 0);
        assert_eq!(stripped_res.bundled_files, 0);
        assert!(!stripped_res.options.include_knowledge_history);
        assert!(!stripped_res.options.include_library_files);
        assert!(!stripped_res.options.include_project_folders);

        let stripped_pkg = fs::read_dir(out_stripped.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let stripped_data: HubPackageData =
            serde_json::from_slice(&fs::read(stripped_pkg.join("data.json")).unwrap()).unwrap();
        assert!(stripped_data.knowledge_pages[0].versions.is_empty());
        assert!(!stripped_pkg.join("library-files").exists());
        assert!(!stripped_pkg.join("project-folders").exists());
        // 原空间内历史版本完好无损
        assert_eq!(
            host.hub_state_read(&s).unwrap().knowledge_pages[0]
                .versions
                .len(),
            1
        );

        // Case B: 开启所有选项 -> 保留历史版本、复制资料文件、安全复制项目文件（跳过忽略目录与符号链接）
        let full_opts = HubPackageExportOptions {
            include_knowledge_attachments: true,
            include_library_files: true,
            include_knowledge_history: true,
            include_project_folders: true,
            passphrase: None,
        };
        let full_res = host
            .hub_package_export_to(&s, out_full.path(), &full_opts)
            .unwrap();
        assert_eq!(full_res.bundled_library_files, 1);
        assert_eq!(full_res.bundled_project_files, 2);
        assert_eq!(full_res.bundled_files, 3);
        assert!(full_res.options.include_knowledge_history);
        assert!(full_res.options.include_library_files);
        assert!(full_res.options.include_project_folders);

        let full_pkg = fs::read_dir(out_full.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let full_manifest: HubPackageManifest =
            serde_json::from_slice(&fs::read(full_pkg.join("folderweave-package.json")).unwrap())
                .unwrap();
        assert_eq!(full_manifest.bundled_library_files, 1);
        assert_eq!(full_manifest.bundled_project_files, 2);
        assert_eq!(full_manifest.bundled_files, 3);
        assert!(full_manifest.options.include_knowledge_history);

        let full_data: HubPackageData =
            serde_json::from_slice(&fs::read(full_pkg.join("data.json")).unwrap()).unwrap();
        assert_eq!(full_data.knowledge_pages[0].versions.len(), 1);

        let copied_lib = full_pkg
            .join("library-files")
            .join(&lib_item_id)
            .join("防火规范.txt");
        assert_eq!(fs::read(&copied_lib).unwrap(), b"gb-50016-content");

        let copied_proj_root = full_pkg
            .join("project-folders")
            .join(&proj_id)
            .join(&folder_id);
        assert_eq!(
            fs::read(copied_proj_root.join("方案说明.txt")).unwrap(),
            b"plan-v1"
        );
        assert_eq!(
            fs::read(copied_proj_root.join("图纸/首层.txt")).unwrap(),
            b"floor-1"
        );
        assert!(!copied_proj_root.join(".git").exists());
        assert!(!copied_proj_root.join("node_modules").exists());
        assert!(!copied_proj_root.join("target").exists());
        assert!(!copied_proj_root.join("link-to-plan.txt").exists());

        let repeated = host
            .hub_package_export_to(&s, out_full.path(), &stripped_opts)
            .unwrap();
        assert!(!repeated.incremental);
        let clean = fs::read_dir(out_full.path())
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .find(|p| p != &full_pkg)
            .unwrap();
        assert_eq!(repeated.display_path, format_display_path(&clean));
        assert!(clean.join("folderweave-package.json").exists());
        assert!(!clean.join("library-files").exists());
        assert!(!clean.join("project-folders").exists());
        assert!(host
            .hub_package_export_to(&s, &full_pkg, &stripped_opts)
            .is_err());
        assert_eq!(fs::read(&copied_lib).unwrap(), b"gb-50016-content");
    }
}

#[cfg(test)]
#[path = "workbench_hub/knowledge/tests.rs"]
mod knowledge_tests;

#[cfg(test)]
/// 单页 PDF，含真实对象偏移和交叉引用表，供预览权限测试使用。
fn pdf_fixture(label: &str) -> String {
    let mut doc = format!("%PDF-1.4\n%{label}\n");
    let mut table = String::from("xref\n0 4\n0000000000 65535 f \n");
    for (i, body) in [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 800] /Resources << >> >>",
    ]
    .iter()
    .enumerate()
    {
        table.push_str(&format!("{:010} 00000 n \n", doc.len()));
        doc.push_str(&format!("{} 0 obj\n{body}\nendobj\n", i + 1));
    }
    format!(
        "{doc}{table}trailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
        doc.len()
    )
}
