//! 织档工作台枢纽（`hub-v1`）宿主持久化与会话实现。
//!
//! 严格遵循织档离线与安全红线：
//! - 纯本地零联网，状态按工作空间隔离并原子持久化于 `{root}/hub-state/{space_id}.json`；
//! - 真实绝对路径仅存放在私密映射 `{root}/hub-state/{space_id}-paths.json`，绝不向前端暴露或接收不受信任的原始路径；
//! - 关联目录零污染：不向用户目录写入 `.folderweave/` 或任何字节；
//! - 所有接口先验会话 `self.active(session)?`，所有写操作严格拦截 `AccessMode::ReadOnly`；
//! - 自动备份默认关闭（`auto_backup_enabled = false`）；
//! - 数据包导出/导入支持明文与 Encrypt-then-MAC 加密、严格格式与 SHA-256 校验，导入前强制自动备份并采用非破坏性合并。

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

pub const HUB_PROTOCOL_VERSION: u32 = 1;
const PACKAGE_FORMAT_ID: &str = "folderweave-package";
const PACKAGE_AAD: &str = "folderweave-package-v1";
const MAX_KNOWLEDGE_VERSIONS: usize = 50;
const MAX_KDF_ROUNDS: u32 = 1_000_000;
const MAX_EXPORT_PROJECT_FILES: usize = 500;
const MAX_EXPORT_PROJECT_BYTES: u64 = 256 * 1024 * 1024;
const MAX_EXPORT_WALK_DEPTH: usize = 32;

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
    "quit".to_owned()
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
    pub projects: Vec<HubProject>,
    #[serde(default)]
    pub todos: Vec<HubTodo>,
    #[serde(default)]
    pub notes: Vec<HubStickyNote>,
    #[serde(default)]
    pub knowledge_pages: Vec<HubKnowledgePage>,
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
            projects: Vec::new(),
            todos: Vec::new(),
            notes: Vec::new(),
            knowledge_pages: Vec::new(),
            library_types: default_library_types(),
            library_items: Vec::new(),
            prefs: HubPrefs::default(),
            backups: Vec::new(),
            storage_stats: HubStorageStats::default(),
        }
    }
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubCanvasFreeCard {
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubCanvasLink {
    pub id: String,
    pub from_key: String,
    pub to_key: String,
    #[serde(default)]
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubProjectCanvasMeta {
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
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubKnowledgePage {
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

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubProjectUpdateInput {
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
    #[serde(default, deserialize_with = "deserialize_some_nullable")]
    pub start_date: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some_nullable")]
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

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubTodoUpsertInput {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub completed: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_some_nullable")]
    pub due_date: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some_nullable")]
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
    #[serde(default, deserialize_with = "deserialize_some_nullable")]
    pub source_note_id: Option<Option<String>>,
}

#[derive(Clone, Debug, Default, Deserialize)]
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

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubKnowledgeUpsertInput {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default, deserialize_with = "deserialize_some_nullable")]
    pub parent_id: Option<Option<String>>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default, deserialize_with = "deserialize_some_nullable")]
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

#[derive(Clone, Debug, Default, Deserialize)]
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
struct HubPackageData {
    version: u32,
    projects: Vec<HubProject>,
    todos: Vec<HubTodo>,
    notes: Vec<HubStickyNote>,
    knowledge_pages: Vec<HubKnowledgePage>,
    library_types: Vec<HubLibraryType>,
    library_items: Vec<HubLibraryItem>,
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

fn atomic_write_bytes(path: &Path, payload: &[u8]) -> Result<()> {
    let parent = path.parent().ok_or(WorkspaceError::StorageError)?;
    fs::create_dir_all(parent).map_err(|_| WorkspaceError::StorageError)?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("hub-state.json");
    let tmp_path = parent.join(format!(".{file_name}.{}.tmp", Uuid::new_v4()));
    {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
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
    if fs::rename(&tmp_path, path).is_err() {
        let _ = fs::remove_file(&tmp_path);
        return Err(WorkspaceError::StorageError.into());
    }
    Ok(())
}

fn atomic_write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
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

fn normalize_priority(raw: &str) -> String {
    match raw.trim() {
        "low" | "medium" | "high" | "urgent" => raw.trim().to_owned(),
        _ => "medium".to_owned(),
    }
}

fn normalize_todo_kind(raw: &str) -> String {
    match raw.trim() {
        "todo" | "task" => raw.trim().to_owned(),
        _ => "todo".to_owned(),
    }
}

fn normalize_note_color(raw: &str) -> String {
    match raw.trim() {
        "yellow" | "blue" | "mint" | "pink" => raw.trim().to_owned(),
        _ => "yellow".to_owned(),
    }
}

fn normalize_validity(raw: &str) -> String {
    match raw.trim() {
        "unverified" | "effective" | "superseded" | "obsolete" => raw.trim().to_owned(),
        _ => "unverified".to_owned(),
    }
}

fn normalize_storage_mode(raw: &str) -> String {
    match raw.trim() {
        "reference" | "managed_copy" => raw.trim().to_owned(),
        _ => "reference".to_owned(),
    }
}

fn normalize_subtasks(subtasks: Vec<HubSubtask>) -> Vec<HubSubtask> {
    subtasks
        .into_iter()
        .filter_map(|mut s| {
            let title = s.title.trim().to_owned();
            if title.is_empty() {
                return None;
            }
            if s.id.trim().is_empty() {
                s.id = Uuid::new_v4().to_string();
            }
            s.title = title;
            Some(s)
        })
        .collect()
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

fn package_counts(data: &HubPackageData) -> HubPackageCounts {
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
        let mut src_file = fs::File::open(src)?;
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
    if let Ok(canon) = fs::canonicalize(src_dir) {
        if canon == canonical_target {
            return Ok(());
        }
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

    fn hub_knowledge_dir(&self, space_id: &str) -> PathBuf {
        self.root
            .join("hub-knowledge")
            .join(sanitize_space_id(space_id))
    }

    fn load_private_paths(&self, space_id: &str) -> Result<BTreeMap<String, PathBuf>> {
        let path = self.hub_paths_file(space_id);
        match fs::read_to_string(&path) {
            Ok(raw) => serde_json::from_str(&raw).map_err(|_| WorkspaceError::StorageError.into()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(_) => Err(WorkspaceError::StorageError.into()),
        }
    }

    fn save_private_paths(&self, space_id: &str, paths: &BTreeMap<String, PathBuf>) -> Result<()> {
        atomic_write_json(&self.hub_paths_file(space_id), paths)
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
        if state.library_types.is_empty() {
            state.library_types = default_library_types();
        }
        for project in &mut state.projects {
            for folder in &mut project.folders {
                let available = paths
                    .get(&folder.id)
                    .is_some_and(|p| p.exists() && p.is_dir());
                folder.status = if available {
                    "available".to_owned()
                } else {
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
                #[derive(Deserialize)]
                struct Header {
                    #[serde(default = "default_v1")]
                    version: u32,
                }
                let header: Header =
                    serde_json::from_str(&raw).map_err(|_| WorkspaceError::StorageError)?;
                if header.version > HUB_PROTOCOL_VERSION {
                    return Err(WorkspaceError::NewerFormat.into());
                }
                let mut state: HubState =
                    serde_json::from_str(&raw).map_err(|_| WorkspaceError::StorageError)?;
                state.version = HUB_PROTOCOL_VERSION;
                state.space_id = space_id.to_owned();
                state.prefs = normalize_prefs(state.prefs);
                Ok(state)
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                Ok(HubState::new(space_id.to_owned()))
            }
            Err(_) => Err(WorkspaceError::StorageError.into()),
        }
    }

    fn persist_hub_state(&self, state: &HubState) -> Result<()> {
        let mut to_store = state.clone();
        to_store.version = HUB_PROTOCOL_VERSION;
        to_store.backups.clear();
        to_store.storage_stats = HubStorageStats::default();
        atomic_write_json(&self.hub_state_path(&state.space_id), &to_store)
    }

    fn create_backup_internal(
        &self,
        space_id: &str,
        state: &HubState,
        label: Option<&str>,
    ) -> Result<HubBackupRecord> {
        let now = now_ms();
        let id = Uuid::new_v4().to_string();
        let date = yyyymmdd_from_ms(now);
        let filename = format!("backup-{date}-{id}.json");
        let backup_path = self.hub_backups_dir(space_id).join(&filename);
        let mut snapshot_state = state.clone();
        snapshot_state.backups.clear();
        snapshot_state.storage_stats = HubStorageStats::default();
        let file_doc = HubBackupFile {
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
        atomic_write_bytes(&backup_path, &payload)?;
        Ok(HubBackupRecord {
            id,
            filename,
            size_bytes: payload.len() as u64,
            created_at: now,
        })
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
        Ok(())
    }

    fn active_space_for_write(&self, session: &str) -> Result<(MutexGuard<'_, Inner>, String)> {
        let mut inner = self.active(session)?;
        let view = inner.store()?.current()?;
        if view.mode == AccessMode::ReadOnly {
            return Err(WorkspaceError::ReadOnly.into());
        }
        Ok((inner, view.active_id))
    }

    pub fn hub_state_read(&self, session: &str) -> Result<HubState> {
        let mut inner = self.active(session)?;
        let space_id = inner.store()?.current()?.active_id;
        let state = self.load_hub_state_raw(&space_id)?;
        let paths = self.load_private_paths(&space_id)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_project_create(
        &self,
        session: &str,
        input: HubProjectCreateInput,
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
        let (progress, manual_progress) = match input.progress {
            Some(p) => (p.min(100), true),
            None => (stage_default_progress, false),
        };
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
            manual_progress,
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
        state.projects.push(project);
        self.persist_hub_state(&state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_project_update(
        &self,
        session: &str,
        project_id: &str,
        input: HubProjectUpdateInput,
    ) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let mut state = self.load_hub_state_raw(&space_id)?;
        let paths = self.load_private_paths(&space_id)?;
        let auto_stage_progress = state.prefs.auto_stage_progress;
        let stages = state.prefs.stages.clone();
        let now = now_ms();

        let project = state
            .projects
            .iter_mut()
            .find(|p| p.id == project_id)
            .ok_or(Error::Query { code: "NOT_FOUND" })?;

        if let Some(name) = input.name {
            let trimmed = name.trim().to_owned();
            if trimmed.is_empty() {
                return Err(Error::Query {
                    code: "INVALID_INPUT",
                });
            }
            project.name = trimmed;
        }
        if let Some(notes) = input.notes {
            project.notes = notes;
        }
        if let Some(department) = input.department {
            project.department = department.trim().to_owned();
        }
        if let Some(code) = input.code {
            project.code = code.trim().to_owned();
        }
        if let Some(project_type) = input.project_type {
            let trimmed = project_type.trim().to_owned();
            if !trimmed.is_empty() {
                project.project_type = trimmed;
            }
        }
        if let Some(manual) = input.manual_progress {
            project.manual_progress = manual;
        }
        let mut stage_changed = false;
        if let Some(stage_id) = input.stage_id {
            let trimmed = stage_id.trim().to_owned();
            if !trimmed.is_empty() && trimmed != project.stage_id {
                project.stage_id = trimmed;
                stage_changed = true;
            }
        }
        if let Some(progress) = input.progress {
            project.progress = progress.min(100);
            if input.manual_progress.is_none() {
                project.manual_progress = true;
            }
        } else if stage_changed && auto_stage_progress && !project.manual_progress {
            if let Some(stage) = stages.iter().find(|s| s.id == project.stage_id) {
                project.progress = stage.default_progress.min(100);
            }
        }
        if let Some(start_date) = input.start_date {
            project.start_date = start_date;
        }
        if let Some(due_date) = input.due_date {
            project.due_date = due_date;
        }
        if let Some(members) = input.members {
            project.members = normalize_members(members);
        }
        if let Some(inbox_items) = input.inbox_items {
            project.inbox_items = normalize_inbox_items(inbox_items, now);
        }
        if let Some(pinned) = input.pinned {
            project.pinned = pinned;
        }
        project.updated_at = now;

        self.persist_hub_state(&state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_project_delete(&self, session: &str, project_id: &str) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let mut state = self.load_hub_state_raw(&space_id)?;
        let mut paths = self.load_private_paths(&space_id)?;
        let Some(pos) = state.projects.iter().position(|p| p.id == project_id) else {
            return Err(Error::Query { code: "NOT_FOUND" });
        };
        let removed = state.projects.remove(pos);
        for folder in &removed.folders {
            paths.remove(&folder.id);
        }
        for todo in &mut state.todos {
            if todo.project_id.as_deref() == Some(project_id) {
                todo.project_id = None;
            }
        }
        for item in &mut state.library_items {
            item.project_ids.retain(|id| id != project_id);
        }
        self.save_private_paths(&space_id, &paths)?;
        self.persist_hub_state(&state)?;
        Ok(self.hydrate_state(state, &paths))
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
        self.persist_hub_state(&state)?;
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
        let (_inner, space_id) = self.active_space_for_write(session)?;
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

        let now = now_ms();
        // 若该目录已关联到本项目，直接刷新状态返回，不重复插入。
        if let Some(existing) = project.folders.iter_mut().find(|f| {
            paths
                .get(&f.id)
                .is_some_and(|stored| same_path(stored, folder_path))
        }) {
            existing.status = "available".to_owned();
            existing.display_path = format_display_path(folder_path);
            project.updated_at = now;
            self.persist_hub_state(&state)?;
            return Ok(self.hydrate_state(state, &paths));
        }

        let folder_id = Uuid::new_v4().to_string();
        let name = folder_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "已关联目录".to_owned());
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
        paths.insert(folder_id, folder_path.to_path_buf());
        self.save_private_paths(&space_id, &paths)?;
        self.persist_hub_state(&state)?;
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
        inner.parent_picks.insert(token.clone(), parent_path);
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

        let (mut inner, space_id) = self.active_space_for_write(session)?;
        let mut state = self.load_hub_state_raw(&space_id)?;
        let mut paths = self.load_private_paths(&space_id)?;
        if !state.projects.iter().any(|p| p.id == project_id) {
            return Err(Error::Query { code: "NOT_FOUND" });
        }

        let parent_dir = inner
            .parent_picks
            .get(parent_token)
            .cloned()
            .ok_or(Error::Query {
                code: "INVALID_PARENT_TOKEN",
            })?;
        if !parent_dir.exists() || !parent_dir.is_dir() {
            return Err(BrowseError::VolumeOffline.into());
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
        paths.insert(folder_id, target);
        self.save_private_paths(&space_id, &paths)?;
        self.persist_hub_state(&state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_project_unlink_folder(
        &self,
        session: &str,
        project_id: &str,
        folder_id: &str,
    ) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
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
        if removed.kind == "primary" {
            if let Some(first) = project.folders.first_mut() {
                first.kind = "primary".to_owned();
            }
        }
        project.updated_at = now_ms();
        paths.remove(folder_id);
        self.save_private_paths(&space_id, &paths)?;
        self.persist_hub_state(&state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_project_open_folder(
        &self,
        session: &str,
        project_id: &str,
        folder_id: &str,
    ) -> Result<Page> {
        let (space_id, mode, abs_path) = {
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
            let abs_path = paths
                .get(folder_id)
                .cloned()
                .ok_or(BrowseError::VolumeOffline)?;
            (space_id, view.mode, abs_path)
        };

        if !abs_path.exists() || !abs_path.is_dir() {
            return Err(BrowseError::VolumeOffline.into());
        }

        let ticket = self.begin(session)?;
        let page = self
            .selected(session, ticket, Some(&abs_path))?
            .ok_or(BrowseError::VolumeOffline)?;

        if mode != AccessMode::ReadOnly {
            let _guard = self.active(session)?;
            let mut state = self.load_hub_state_raw(&space_id)?;
            if let Some(project) = state.projects.iter_mut().find(|p| p.id == project_id) {
                project.last_opened_at = now_ms();
                let _ = self.persist_hub_state(&state);
            }
        }

        Ok(page)
    }

    pub fn hub_todo_upsert(&self, session: &str, input: HubTodoUpsertInput) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let mut state = self.load_hub_state_raw(&space_id)?;
        let paths = self.load_private_paths(&space_id)?;
        let now = now_ms();

        let existing_pos = input
            .id
            .as_deref()
            .filter(|id| !id.trim().is_empty())
            .and_then(|id| state.todos.iter().position(|t| t.id == id));

        if let Some(pos) = existing_pos {
            let todo = &mut state.todos[pos];
            if let Some(title) = input.title {
                let trimmed = title.trim().to_owned();
                if trimmed.is_empty() {
                    return Err(Error::Query {
                        code: "INVALID_INPUT",
                    });
                }
                todo.title = trimmed;
            }
            if let Some(due_date) = input.due_date {
                todo.due_date = due_date;
            }
            if let Some(project_id) = input.project_id {
                todo.project_id = project_id;
            }
            if let Some(priority) = input.priority {
                todo.priority = normalize_priority(&priority);
            }
            if let Some(tags) = input.tags {
                todo.tags = normalize_tags(tags);
            }
            if let Some(kind) = input.kind {
                todo.kind = normalize_todo_kind(&kind);
            }
            if let Some(subtasks) = input.subtasks {
                todo.subtasks = normalize_subtasks(subtasks);
            }
            if let Some(source_note_id) = input.source_note_id {
                todo.source_note_id = source_note_id;
            }
            if let Some(progress) = input.progress {
                todo.progress = progress.min(100);
            }
            if let Some(completed) = input.completed {
                if completed && !todo.completed {
                    todo.completed = true;
                    todo.completed_at = Some(now);
                    if input.progress.is_none() {
                        todo.progress = 100;
                    }
                } else if !completed && todo.completed {
                    todo.completed = false;
                    todo.completed_at = None;
                }
            }
            todo.updated_at = now;
        } else {
            let title = input
                .title
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .ok_or(Error::Query {
                    code: "INVALID_INPUT",
                })?;
            let id = input
                .id
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| Uuid::new_v4().to_string());
            let completed = input.completed.unwrap_or(false);
            let progress =
                input
                    .progress
                    .map(|p| p.min(100))
                    .unwrap_or(if completed { 100 } else { 0 });
            let todo = HubTodo {
                id,
                title,
                completed,
                due_date: input.due_date.flatten(),
                project_id: input.project_id.flatten(),
                priority: input
                    .priority
                    .as_deref()
                    .map(normalize_priority)
                    .unwrap_or_else(default_priority),
                tags: input.tags.map(normalize_tags).unwrap_or_default(),
                kind: input
                    .kind
                    .as_deref()
                    .map(normalize_todo_kind)
                    .unwrap_or_else(default_todo_kind),
                progress,
                subtasks: input.subtasks.map(normalize_subtasks).unwrap_or_default(),
                source_note_id: input.source_note_id.flatten(),
                completed_at: if completed { Some(now) } else { None },
                created_at: now,
                updated_at: now,
            };
            state.todos.push(todo);
        }

        self.persist_hub_state(&state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_todo_delete(&self, session: &str, todo_id: &str) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let mut state = self.load_hub_state_raw(&space_id)?;
        let paths = self.load_private_paths(&space_id)?;
        let Some(pos) = state.todos.iter().position(|t| t.id == todo_id) else {
            return Err(Error::Query { code: "NOT_FOUND" });
        };
        state.todos.remove(pos);
        for note in &mut state.notes {
            if note.converted_todo_id.as_deref() == Some(todo_id) {
                note.converted_todo_id = None;
            }
        }
        self.persist_hub_state(&state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_note_upsert(&self, session: &str, input: HubNoteUpsertInput) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let mut state = self.load_hub_state_raw(&space_id)?;
        let paths = self.load_private_paths(&space_id)?;
        let now = now_ms();

        let existing_pos = input
            .id
            .as_deref()
            .filter(|id| !id.trim().is_empty())
            .and_then(|id| state.notes.iter().position(|n| n.id == id));

        if let Some(pos) = existing_pos {
            let note = &mut state.notes[pos];
            if let Some(content) = input.content {
                note.content = content;
            }
            if let Some(color) = input.color {
                note.color = normalize_note_color(&color);
            }
            if let Some(pinned) = input.pinned {
                note.pinned = pinned;
            }
            note.updated_at = now;
        } else {
            let id = input
                .id
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| Uuid::new_v4().to_string());
            state.notes.push(HubStickyNote {
                id,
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
        }

        self.persist_hub_state(&state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_note_delete(&self, session: &str, note_id: &str) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let mut state = self.load_hub_state_raw(&space_id)?;
        let paths = self.load_private_paths(&space_id)?;
        let Some(pos) = state.notes.iter().position(|n| n.id == note_id) else {
            return Err(Error::Query { code: "NOT_FOUND" });
        };
        state.notes.remove(pos);
        self.persist_hub_state(&state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_note_to_todo(
        &self,
        session: &str,
        note_id: &str,
        project_id: Option<&str>,
        due_date: Option<&str>,
        priority: Option<&str>,
    ) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let mut state = self.load_hub_state_raw(&space_id)?;
        let paths = self.load_private_paths(&space_id)?;
        let now = now_ms();

        let Some(note_pos) = state.notes.iter().position(|n| n.id == note_id) else {
            return Err(Error::Query { code: "NOT_FOUND" });
        };
        let title = derive_todo_title_from_note(&state.notes[note_pos].content);
        let todo_id = Uuid::new_v4().to_string();
        let todo = HubTodo {
            id: todo_id.clone(),
            title,
            completed: false,
            due_date: due_date
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned),
            project_id: project_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned),
            priority: priority
                .map(normalize_priority)
                .unwrap_or_else(default_priority),
            tags: Vec::new(),
            kind: default_todo_kind(),
            progress: 0,
            subtasks: Vec::new(),
            source_note_id: Some(note_id.to_owned()),
            completed_at: None,
            created_at: now,
            updated_at: now,
        };
        state.notes[note_pos].converted_todo_id = Some(todo_id);
        state.notes[note_pos].updated_at = now;
        state.todos.push(todo);

        self.persist_hub_state(&state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_knowledge_upsert(
        &self,
        session: &str,
        input: HubKnowledgeUpsertInput,
    ) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let mut state = self.load_hub_state_raw(&space_id)?;
        let paths = self.load_private_paths(&space_id)?;
        let now = now_ms();

        let existing_pos = input
            .id
            .as_deref()
            .filter(|id| !id.trim().is_empty())
            .and_then(|id| state.knowledge_pages.iter().position(|p| p.id == id));

        if let Some(pos) = existing_pos {
            let page = &mut state.knowledge_pages[pos];
            let should_snapshot = input.save_version.unwrap_or(false)
                || input
                    .content
                    .as_ref()
                    .is_some_and(|next| next != &page.content && !page.content.is_empty());
            if should_snapshot {
                let label = input
                    .version_label
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| format!("版本 {}", page.versions.len() + 1));
                page.versions.push(HubKnowledgeVersion {
                    id: Uuid::new_v4().to_string(),
                    label,
                    content: page.content.clone(),
                    saved_at: now,
                });
                if page.versions.len() > MAX_KNOWLEDGE_VERSIONS {
                    let excess = page.versions.len() - MAX_KNOWLEDGE_VERSIONS;
                    page.versions.drain(0..excess);
                }
            }
            if let Some(parent_id) = input.parent_id {
                if parent_id.as_deref() != Some(page.id.as_str()) {
                    page.parent_id = parent_id;
                }
            }
            if let Some(title) = input.title {
                let trimmed = title.trim().to_owned();
                if !trimmed.is_empty() {
                    page.title = trimmed;
                }
            }
            if let Some(icon) = input.icon {
                page.icon = icon.trim().to_owned();
            }
            if let Some(cover) = input.cover {
                page.cover = cover;
            }
            if let Some(content) = input.content {
                page.content = content;
            }
            if let Some(favorite) = input.favorite {
                page.favorite = favorite;
            }
            page.updated_at = now;
        } else {
            let id = input
                .id
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| Uuid::new_v4().to_string());
            let title = input
                .title
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "未命名页面".to_owned());
            state.knowledge_pages.push(HubKnowledgePage {
                id,
                parent_id: input.parent_id.flatten(),
                title,
                icon: input
                    .icon
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "file-text".to_owned()),
                cover: input.cover.flatten(),
                content: input.content.unwrap_or_default(),
                favorite: input.favorite.unwrap_or(false),
                trashed_at: None,
                versions: Vec::new(),
                created_at: now,
                updated_at: now,
            });
        }

        self.persist_hub_state(&state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_knowledge_trash(
        &self,
        session: &str,
        page_id: &str,
        restore: bool,
    ) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let mut state = self.load_hub_state_raw(&space_id)?;
        let paths = self.load_private_paths(&space_id)?;
        let now = now_ms();
        let page = state
            .knowledge_pages
            .iter_mut()
            .find(|p| p.id == page_id)
            .ok_or(Error::Query { code: "NOT_FOUND" })?;
        page.trashed_at = if restore { None } else { Some(now) };
        page.updated_at = now;
        self.persist_hub_state(&state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_knowledge_delete(&self, session: &str, page_id: &str) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let mut state = self.load_hub_state_raw(&space_id)?;
        let paths = self.load_private_paths(&space_id)?;
        let Some(pos) = state.knowledge_pages.iter().position(|p| p.id == page_id) else {
            return Err(Error::Query { code: "NOT_FOUND" });
        };
        state.knowledge_pages.remove(pos);
        for child in &mut state.knowledge_pages {
            if child.parent_id.as_deref() == Some(page_id) {
                child.parent_id = None;
            }
        }
        self.persist_hub_state(&state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_knowledge_restore_version(
        &self,
        session: &str,
        page_id: &str,
        version_id: &str,
    ) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let mut state = self.load_hub_state_raw(&space_id)?;
        let paths = self.load_private_paths(&space_id)?;
        let now = now_ms();
        let page = state
            .knowledge_pages
            .iter_mut()
            .find(|p| p.id == page_id)
            .ok_or(Error::Query { code: "NOT_FOUND" })?;
        let target_content = page
            .versions
            .iter()
            .find(|v| v.id == version_id)
            .map(|v| v.content.clone())
            .ok_or(Error::Query { code: "NOT_FOUND" })?;

        let current_content = page.content.clone();
        page.versions.push(HubKnowledgeVersion {
            id: Uuid::new_v4().to_string(),
            label: "恢复前备份".to_owned(),
            content: current_content,
            saved_at: now,
        });
        if page.versions.len() > MAX_KNOWLEDGE_VERSIONS {
            let excess = page.versions.len() - MAX_KNOWLEDGE_VERSIONS;
            page.versions.drain(0..excess);
        }
        page.content = target_content;
        page.updated_at = now;
        self.persist_hub_state(&state)?;
        Ok(self.hydrate_state(state, &paths))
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

        self.persist_hub_state(&state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_library_item_upsert(
        &self,
        session: &str,
        input: HubLibraryItemUpsertInput,
    ) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let mut state = self.load_hub_state_raw(&space_id)?;
        let paths = self.load_private_paths(&space_id)?;
        let now = now_ms();

        let existing_pos = input
            .id
            .as_deref()
            .filter(|id| !id.trim().is_empty())
            .and_then(|id| state.library_items.iter().position(|i| i.id == id));

        if let Some(pos) = existing_pos {
            let item = &mut state.library_items[pos];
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
                item.storage_mode = normalize_storage_mode(&storage_mode);
            }
            if let Some(project_ids) = input.project_ids {
                item.project_ids = normalize_tags(project_ids);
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
            let id = input
                .id
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| Uuid::new_v4().to_string());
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
                project_ids: input.project_ids.map(normalize_tags).unwrap_or_default(),
                created_at: now,
                updated_at: now,
            });
        }

        self.persist_hub_state(&state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_library_item_delete(&self, session: &str, item_id: &str) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let mut state = self.load_hub_state_raw(&space_id)?;
        let mut paths = self.load_private_paths(&space_id)?;
        let Some(pos) = state.library_items.iter().position(|i| i.id == item_id) else {
            return Err(Error::Query { code: "NOT_FOUND" });
        };
        let removed = state.library_items.remove(pos);
        let key = format!("lib:{item_id}");
        if let Some(stored) = paths.remove(&key) {
            // 仅清理织档托管副本，绝不触碰用户原件。
            if removed.storage_mode == "managed_copy"
                && stored.starts_with(self.hub_library_dir(&space_id))
            {
                let _ = fs::remove_file(&stored);
            }
        }
        self.save_private_paths(&space_id, &paths)?;
        self.persist_hub_state(&state)?;
        Ok(self.hydrate_state(state, &paths))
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
            let dest = lib_dir.join(format!("{}-{safe_name}", sanitize_space_id(item_id)));
            let bytes = fs::read(file_path).map_err(|_| WorkspaceError::StorageError)?;
            atomic_write_bytes(&dest, &bytes)?;
            dest
        } else {
            file_path.to_path_buf()
        };

        item.storage_mode = mode;
        item.attached_file_name = Some(raw_name);
        item.updated_at = now_ms();
        paths.insert(format!("lib:{item_id}"), stored_path);
        self.save_private_paths(&space_id, &paths)?;
        self.persist_hub_state(&state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_seed_samples(&self, session: &str) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let mut state = self.load_hub_state_raw(&space_id)?;
        let paths = self.load_private_paths(&space_id)?;
        let now = now_ms();

        if !state.projects.iter().any(|p| p.id == "sample-proj-design") {
            state.projects.push(HubProject {
                id: "sample-proj-design".to_owned(),
                name: "滨江办公楼方案整理".to_owned(),
                notes: "示例项目：包含前期计划、图纸归档与汇报节点，可随时编辑或删除。".to_owned(),
                department: "方案一部".to_owned(),
                code: "FW-2026-001".to_owned(),
                project_type: "日常工作".to_owned(),
                stage_id: "stage-progress".to_owned(),
                progress: 50,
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

        if !state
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

        if !state.todos.iter().any(|t| t.id == "sample-todo-1") {
            state.todos.push(HubTodo {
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

        self.persist_hub_state(&state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_prefs_save(&self, session: &str, prefs: HubPrefs) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let mut state = self.load_hub_state_raw(&space_id)?;
        let paths = self.load_private_paths(&space_id)?;
        state.prefs = normalize_prefs(prefs);
        self.persist_hub_state(&state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_backup_create(&self, session: &str, label: Option<&str>) -> Result<HubBackupRecord> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let state = self.load_hub_state_raw(&space_id)?;
        self.create_backup_internal(&space_id, &state, label)
    }

    pub fn hub_backup_restore(&self, session: &str, backup_id: &str) -> Result<HubState> {
        validate_safe_backup_id(backup_id)?;
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let paths = self.load_private_paths(&space_id)?;
        let dir = self.hub_backups_dir(&space_id);
        let Ok(entries) = fs::read_dir(&dir) else {
            return Err(Error::Query { code: "NOT_FOUND" });
        };

        let mut matched: Option<HubState> = None;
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
                    matched = Some(doc.state);
                    break;
                }
            }
        }

        let mut restored = matched.ok_or(Error::Query { code: "NOT_FOUND" })?;
        restored.version = HUB_PROTOCOL_VERSION;
        restored.space_id = space_id;
        restored.prefs = normalize_prefs(restored.prefs);
        self.persist_hub_state(&restored)?;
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
        let paths = self.load_private_paths(&space_id)?;
        if !dest.exists() || !dest.is_dir() {
            return Err(BrowseError::VolumeOffline.into());
        }

        let now = now_ms();
        let existing_manifest_path = dest.join("folderweave-package.json");
        let (target_dir, incremental) = if existing_manifest_path.exists() {
            let raw = fs::read_to_string(&existing_manifest_path).map_err(|_| Error::Query {
                code: "NOT_A_PACKAGE",
            })?;
            let existing: HubPackageManifest =
                serde_json::from_str(&raw).map_err(|_| Error::Query {
                    code: "NOT_A_PACKAGE",
                })?;
            if existing.format != PACKAGE_FORMAT_ID {
                return Err(Error::Query {
                    code: "NOT_A_PACKAGE",
                });
            }
            (dest.to_path_buf(), true)
        } else {
            let dir = dest.join(format!("织档数据包-{}", yyyymmdd_from_ms(now)));
            fs::create_dir_all(&dir).map_err(|_| WorkspaceError::StorageError)?;
            (dir, false)
        };

        if !options.include_knowledge_history {
            for page in &mut state.knowledge_pages {
                page.versions.clear();
            }
        }

        let canonical_target = fs::canonicalize(&target_dir).unwrap_or_else(|_| target_dir.clone());

        let mut bundled_knowledge_files = 0usize;
        if options.include_knowledge_attachments {
            let knowledge_dir = self.hub_knowledge_dir(&space_id);
            if fs::symlink_metadata(&knowledge_dir).is_ok_and(|m| m.file_type().is_dir()) {
                let mut copied_bytes = 0u64;
                copy_project_dir_recursive(
                    &knowledge_dir,
                    &target_dir.join("knowledge-attachments"),
                    &canonical_target,
                    0,
                    &mut bundled_knowledge_files,
                    &mut copied_bytes,
                )?;
            }
        }

        let mut bundled_library_files = 0usize;
        if options.include_library_files {
            for item in &state.library_items {
                let Some(src_path) = paths.get(&format!("lib:{}", item.id)) else {
                    continue;
                };
                let Ok(src_meta) = fs::symlink_metadata(src_path) else {
                    continue;
                };
                if !src_meta.file_type().is_file() {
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
                copy_regular_file_incremental(src_path, &src_meta, &dst_path)?;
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
                    let Some(folder_path) = paths.get(&folder.id) else {
                        continue;
                    };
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

        let data = HubPackageData {
            version: HUB_PROTOCOL_VERSION,
            projects: state.projects,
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
        // 清理增量切换加密模式时残留的另一数据文件
        let stale_file = if encrypted {
            "data.json"
        } else {
            "data.enc.json"
        };
        let stale_path = target_dir.join(stale_file);
        if stale_path.exists() {
            let _ = fs::remove_file(&stale_path);
        }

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
            incremental,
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

        let incoming: HubPackageData =
            serde_json::from_slice(&plain_bytes).map_err(|_| Error::Query {
                code: "CORRUPTED_PACKAGE",
            })?;
        if incoming.version > HUB_PROTOCOL_VERSION {
            return Err(WorkspaceError::NewerFormat.into());
        }
        let counts = package_counts(&incoming);

        let mut state = self.load_hub_state_raw(&space_id)?;
        let paths = self.load_private_paths(&space_id)?;

        // 合并前自动创建本地备份，确保任何导入均可无损回退。
        let backup = self.create_backup_internal(&space_id, &state, Some("导入前自动备份"))?;

        // 非破坏性合并：新增缺失 ID，已存在 ID 按 updated_at 较新者更新，绝不清空本地既有数据。
        for mut proj in incoming.projects {
            if let Some(existing) = state.projects.iter_mut().find(|p| p.id == proj.id) {
                if proj.updated_at > existing.updated_at {
                    let local_folders = existing.folders.clone();
                    for f in proj.folders {
                        if !local_folders.iter().any(|lf| lf.id == f.id) {
                            existing.folders.push(f);
                        }
                    }
                    proj.folders = existing.folders.clone();
                    *existing = proj;
                }
            } else {
                state.projects.push(proj);
            }
        }

        for todo in incoming.todos {
            if let Some(existing) = state.todos.iter_mut().find(|t| t.id == todo.id) {
                if todo.updated_at > existing.updated_at {
                    *existing = todo;
                }
            } else {
                state.todos.push(todo);
            }
        }

        for note in incoming.notes {
            if let Some(existing) = state.notes.iter_mut().find(|n| n.id == note.id) {
                if note.updated_at > existing.updated_at {
                    *existing = note;
                }
            } else {
                state.notes.push(note);
            }
        }

        for page in incoming.knowledge_pages {
            if let Some(existing) = state.knowledge_pages.iter_mut().find(|p| p.id == page.id) {
                if page.updated_at > existing.updated_at {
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

        for item in incoming.library_items {
            if let Some(existing) = state.library_items.iter_mut().find(|i| i.id == item.id) {
                if item.updated_at > existing.updated_at {
                    *existing = item;
                }
            } else {
                state.library_items.push(item);
            }
        }

        self.persist_hub_state(&state)?;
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
            manual_progress: false,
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
        state.projects.push(project);
        paths.insert(folder_id, dir.to_path_buf());
        self.save_private_paths(&space_id, &paths)?;
        self.persist_hub_state(&state)?;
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
    ) -> Result<HubFolderEntriesReply> {
        let (abs_root, file_display) = {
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
            let abs_root = paths
                .get(folder_id)
                .cloned()
                .ok_or(BrowseError::VolumeOffline)?;
            (abs_root, state.prefs.file_display)
        };

        let target_dir = resolve_bound_rel_path(&abs_root, &rel_path)?;
        if !target_dir.is_dir() {
            return Err(BrowseError::VolumeOffline.into());
        }

        let mut raw_entries: Vec<HubDirEntry> = Vec::new();
        let read_dir = fs::read_dir(&target_dir).map_err(|_| BrowseError::ReadFailed)?;
        for entry_res in read_dir {
            let Ok(entry) = entry_res else { continue };
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(meta) = entry.metadata() else { continue };
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let is_dir = ft.is_dir();
            if !show_hidden && should_hide_entry(&name, is_dir, &file_display) {
                continue;
            }
            let mut child_rel = rel_path.clone();
            child_rel.push(name.clone());
            let ext = if is_dir {
                String::new()
            } else {
                Path::new(&name)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase())
                    .unwrap_or_default()
            };
            let child_count = if is_dir {
                fs::read_dir(entry.path()).ok().map(|rd| {
                    rd.filter_map(|e| e.ok())
                        .filter(|e| {
                            let n = e.file_name().to_string_lossy().into_owned();
                            let d = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
                            show_hidden || !should_hide_entry(&n, d, &file_display)
                        })
                        .count()
                })
            } else {
                None
            };
            let modified_at = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs());
            raw_entries.push(HubDirEntry {
                name,
                kind: if is_dir {
                    "folder".to_owned()
                } else {
                    "file".to_owned()
                },
                ext,
                size_bytes: if is_dir { None } else { Some(meta.len()) },
                child_count,
                modified_at,
                rel_path: child_rel,
            });
        }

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
            raw_entries.truncate(MAX_CANVAS_ENTRIES);
        }

        Ok(HubFolderEntriesReply {
            folder_id: folder_id.to_owned(),
            rel_path,
            total_count,
            truncated,
            entries: raw_entries,
        })
    }

    pub fn hub_project_folder_reveal(
        &self,
        session: &str,
        project_id: &str,
        folder_id: &str,
        rel_path: Vec<String>,
        action: &str,
    ) -> Result<()> {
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
            paths
                .get(folder_id)
                .cloned()
                .ok_or(BrowseError::VolumeOffline)?
        };

        let target = resolve_bound_rel_path(&abs_root, &rel_path)?;
        if !target.exists() {
            return Err(BrowseError::VolumeOffline.into());
        }
        #[cfg(target_os = "macos")]
        {
            let mut cmd = std::process::Command::new("/usr/bin/open");
            if action == "reveal" {
                cmd.arg("-R");
            }
            cmd.arg(&target)
                .spawn()
                .map_err(|_| BrowseError::ReadFailed)?;
            Ok(())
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
        use base64::Engine as _;
        use std::io::Read as _;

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
            paths
                .get(folder_id)
                .cloned()
                .ok_or(BrowseError::VolumeOffline)?
        };

        let target = resolve_bound_rel_path(&abs_root, &rel_path)?;
        let meta = fs::symlink_metadata(&target).map_err(|_| BrowseError::VolumeOffline)?;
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
        let modified_at = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs());

        let base = |kind: &str| HubFilePreviewReply {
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
            reply.stream_url = Some(self.mint_preview_url(target.clone(), mime));
            if size_bytes <= 2 * 1024 * 1024 {
                if let Ok(bytes) = fs::read(&target) {
                    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                    reply.data_url = Some(format!("data:{mime};base64,{b64}"));
                }
            }
            return Ok(reply);
        }

        if ext == "pdf" {
            // 直接签发流式预览地址交给系统原生 PDF 引擎渲染（零整文件读盘与全字节扫描，避免大扫描件卡顿数十秒）。
            let mut reply = base("pdf");
            reply.mime_type = Some("application/pdf".to_owned());
            reply.stream_url = Some(self.mint_preview_url(target.clone(), "application/pdf"));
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
            reply.stream_url = Some(self.mint_preview_url(target.clone(), mime));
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
            reply.stream_url = Some(self.mint_preview_url(target.clone(), mime));
            return Ok(reply);
        }

        if ext == "zip" {
            if let Some((entries, total)) =
                weave_preview::documents::list_zip_entries_from_path(&target)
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

        if ext == "dxf" {
            if size_bytes > MAX_CAD_BYTES {
                let mut reply = base("unsupported");
                reply.summary = Some("图纸超过 10 MB，请点击上方「打开」查看。".to_owned());
                return Ok(reply);
            }
            let raw = fs::read_to_string(&target).map_err(|_| BrowseError::ReadFailed)?;
            if let Ok(doc) = weave_preview::cad::parse_dxf(&raw) {
                let svg = doc.render_svg();
                let b64 = base64::engine::general_purpose::STANDARD.encode(svg.as_bytes());
                let mut reply = base("cad");
                reply.mime_type = Some("image/svg+xml".to_owned());
                reply.data_url = Some(format!("data:image/svg+xml;base64,{b64}"));
                reply.summary = Some(format!(
                    "{} 个图层 · {} 个图元",
                    doc.layers.len(),
                    doc.entities.len()
                ));
                return Ok(reply);
            }
        }

        if matches!(ext.as_str(), "doc" | "rtf") {
            if size_bytes <= MAX_OFFICE_BYTES {
                #[cfg(target_os = "macos")]
                {
                    if let Ok(output) = std::process::Command::new("/usr/bin/textutil")
                        .args(["-convert", "txt", "-stdout", "--"])
                        .arg(&target)
                        .output()
                    {
                        if output.status.success() {
                            let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
                            if !text.is_empty() {
                                let mut reply = base("document");
                                reply.page_count = Some(1);
                                reply.pages = vec![HubPreviewDocPage { page: 1, text }];
                                reply.warnings =
                                    vec![weave_preview::documents::OFFICE_LAYOUT_DIFF_WARNING
                                        .to_owned()];
                                return Ok(reply);
                            }
                        }
                    }
                }
                if let Ok(bytes) = fs::read(&target) {
                    if let Some(parsed) =
                        weave_preview::documents::extract_legacy_doc_preview(&bytes)
                    {
                        if !parsed.pages.is_empty() {
                            let mut reply = base("document");
                            reply.page_count = Some(parsed.pages.len());
                            reply.pages = parsed
                                .pages
                                .into_iter()
                                .map(|p| HubPreviewDocPage {
                                    page: p.page,
                                    text: p.text,
                                })
                                .collect();
                            reply.warnings = parsed.warnings;
                            return Ok(reply);
                        }
                    }
                }
            }
            let mut reply = base("unsupported");
            reply.summary = Some(
                "当前旧版文档无法提取静态文本或体积较大，请点击上方「打开」使用桌面办公软件查看。"
                    .to_owned(),
            );
            return Ok(reply);
        }

        if matches!(ext.as_str(), "docx" | "xlsx" | "xlsm" | "pptx" | "ofd") {
            if size_bytes <= MAX_OFFICE_BYTES {
                if let Ok(bytes) = fs::read(&target) {
                    if let Some(parsed) =
                        weave_preview::documents::extract_office_zip_preview(&ext, &bytes)
                    {
                        if !parsed.rows.is_empty() || !parsed.sheets.is_empty() {
                            let mut reply = base("table");
                            reply.total_rows = Some(parsed.total_rows);
                            reply.truncated = parsed.total_rows > parsed.rows.len();
                            reply.rows = parsed.rows;
                            reply.default_sheet_index = parsed.default_sheet_index;
                            reply.sheets = parsed
                                .sheets
                                .into_iter()
                                .map(|sheet| {
                                    let truncated = sheet.total_rows > sheet.rows.len();
                                    HubPreviewSheet {
                                        name: sheet.name,
                                        rows: sheet.rows,
                                        total_rows: sheet.total_rows,
                                        truncated,
                                    }
                                })
                                .collect();
                            reply.warnings = parsed.warnings;
                            return Ok(reply);
                        }
                        if !parsed.pages.is_empty() {
                            let mut reply = base("document");
                            reply.page_count = Some(parsed.pages.len());
                            reply.pages = parsed
                                .pages
                                .into_iter()
                                .map(|p| HubPreviewDocPage {
                                    page: p.page,
                                    text: p.text,
                                })
                                .collect();
                            reply.warnings = parsed.warnings;
                            return Ok(reply);
                        }
                    }
                }
            }
            let mut reply = base("unsupported");
            reply.summary = Some(
                "当前文档无法提取静态文本或体积较大，请点击上方「打开」使用桌面办公软件查看。"
                    .to_owned(),
            );
            return Ok(reply);
        }

        if matches!(ext.as_str(), "csv" | "tsv") {
            let file = fs::File::open(&target).map_err(|_| BrowseError::ReadFailed)?;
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
            let file = fs::File::open(&target).map_err(|_| BrowseError::ReadFailed)?;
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

    /// 文件夹预览摘要：直接子项统计、按类型分类计数、14 天内改动与有界递归文件总计。
    pub fn hub_project_folder_summary(
        &self,
        session: &str,
        project_id: &str,
        folder_id: &str,
        rel_path: Vec<String>,
        show_hidden: bool,
    ) -> Result<HubFolderSummaryReply> {
        let (abs_root, folder_name, file_display) = {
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
            let abs_root = paths
                .get(folder_id)
                .cloned()
                .ok_or(BrowseError::VolumeOffline)?;
            (abs_root, folder.name.clone(), state.prefs.file_display)
        };

        let target_dir = resolve_bound_rel_path(&abs_root, &rel_path)?;
        let dir_meta = fs::symlink_metadata(&target_dir).map_err(|_| BrowseError::VolumeOffline)?;
        if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
            return Err(BrowseError::AccessDenied.into());
        }

        let name = rel_path.last().cloned().unwrap_or(folder_name);
        let dir_modified_at = dir_meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs());

        let entries_reply = self.hub_project_folder_entries(
            session,
            project_id,
            folder_id,
            rel_path.clone(),
            show_hidden,
        )?;

        let mut direct_folder_count = 0usize;
        let mut direct_file_count = 0usize;
        for entry in &entries_reply.entries {
            if entry.kind == "folder" {
                direct_folder_count += 1;
            } else {
                direct_file_count += 1;
            }
        }

        // 有界递归统计（上限 5000 项、深度 8，不跟随符号链接）
        const MAX_WALK_NODES: usize = 5000;
        const MAX_WALK_DEPTH: usize = 8;
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let fourteen_days_ago = now_secs.saturating_sub(14 * 24 * 3600);

        let mut recursive_file_count = 0usize;
        let mut recursive_total_bytes = 0u64;
        let mut recent_14d_count = 0usize;
        let mut latest_modified_at = dir_modified_at;
        let mut walked = 0usize;
        let mut recursive_truncated = false;
        let mut cat_counts: std::collections::BTreeMap<&'static str, usize> =
            std::collections::BTreeMap::new();

        let mut stack: Vec<(PathBuf, usize)> = vec![(target_dir, 0)];
        while let Some((dir, depth)) = stack.pop() {
            let Ok(rd) = fs::read_dir(&dir) else { continue };
            for item in rd.flatten() {
                walked += 1;
                if walked > MAX_WALK_NODES {
                    recursive_truncated = true;
                    break;
                }
                let Ok(ft) = item.file_type() else { continue };
                if ft.is_symlink() {
                    continue;
                }
                let entry_name = item.file_name().to_string_lossy().into_owned();
                let is_dir = ft.is_dir();
                if !show_hidden && should_hide_entry(&entry_name, is_dir, &file_display) {
                    continue;
                }
                if is_dir {
                    if depth < MAX_WALK_DEPTH {
                        stack.push((item.path(), depth + 1));
                    } else {
                        recursive_truncated = true;
                    }
                    continue;
                }
                if let Ok(m) = item.metadata() {
                    recursive_file_count += 1;
                    recursive_total_bytes = recursive_total_bytes.saturating_add(m.len());
                    if let Ok(mod_t) = m.modified() {
                        if let Ok(dur) = mod_t.duration_since(UNIX_EPOCH) {
                            let secs = dur.as_secs();
                            if secs >= fourteen_days_ago {
                                recent_14d_count += 1;
                            }
                            if latest_modified_at.is_none_or(|prev| secs > prev) {
                                latest_modified_at = Some(secs);
                            }
                        }
                    }
                    let ext = Path::new(&entry_name)
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.to_ascii_lowercase())
                        .unwrap_or_default();
                    let cat = classify_preview_category(&ext);
                    *cat_counts.entry(cat).or_insert(0) += 1;
                }
            }
            if recursive_truncated {
                break;
            }
        }

        let order = [
            "image",
            "pdf",
            "document",
            "spreadsheet",
            "presentation",
            "cad",
            "video",
            "audio",
            "archive",
            "code",
            "other",
        ];
        let mut type_counts = Vec::new();
        for cat in order {
            if let Some(&count) = cat_counts.get(cat) {
                if count > 0 {
                    type_counts.push(HubFolderTypeCount {
                        category: cat.to_owned(),
                        count,
                    });
                }
            }
        }

        Ok(HubFolderSummaryReply {
            folder_id: folder_id.to_owned(),
            rel_path,
            name,
            modified_at: latest_modified_at,
            direct_folder_count,
            direct_file_count,
            recursive_file_count,
            recursive_total_bytes,
            recursive_truncated,
            recent_14d_count,
            type_counts,
            entries: entries_reply.entries,
            total_count: entries_reply.total_count,
            truncated: entries_reply.truncated,
        })
    }

    pub fn hub_project_canvas_meta_save(
        &self,
        session: &str,
        project_id: &str,
        canvas_meta: HubProjectCanvasMeta,
    ) -> Result<HubState> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let mut state = self.load_hub_state_raw(&space_id)?;
        let paths = self.load_private_paths(&space_id)?;
        let project = state
            .projects
            .iter_mut()
            .find(|p| p.id == project_id)
            .ok_or(Error::Query { code: "NOT_FOUND" })?;
        project.canvas_meta = canvas_meta;
        project.updated_at = now_ms();
        self.persist_hub_state(&state)?;
        Ok(self.hydrate_state(state, &paths))
    }

    pub fn hub_project_folder_create_item(
        &self,
        session: &str,
        project_id: &str,
        folder_id: &str,
        parent_rel_path: Vec<String>,
        kind: &str,
        raw_name: &str,
    ) -> Result<HubDirEntry> {
        let (_inner, space_id) = self.active_space_for_write(session)?;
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
            paths
                .get(folder_id)
                .cloned()
                .ok_or(BrowseError::VolumeOffline)?
        };

        let trimmed = raw_name.trim();
        if trimmed.is_empty()
            || trimmed == "."
            || trimmed == ".."
            || trimmed.contains('/')
            || trimmed.contains('\\')
            || trimmed.chars().any(|c| c.is_control())
        {
            return Err(Error::Query {
                code: "INVALID_INPUT",
            });
        }

        let parent_dir = resolve_bound_rel_path(&abs_root, &parent_rel_path)?;
        if !parent_dir.is_dir() {
            return Err(BrowseError::VolumeOffline.into());
        }

        let final_name = match kind {
            "folder" => trimmed.to_owned(),
            "txt" => ensure_extension(trimmed, "txt"),
            "md" => ensure_extension(trimmed, "md"),
            "csv" => ensure_extension(trimmed, "csv"),
            _ => {
                return Err(Error::Query {
                    code: "INVALID_INPUT",
                })
            }
        };

        let target = parent_dir.join(&final_name);
        if target.exists() {
            return Err(Error::Query {
                code: "TARGET_EXISTS",
            });
        }

        if kind == "folder" {
            fs::create_dir(&target).map_err(|_| BrowseError::ReadFailed)?;
        } else {
            let initial_bytes: &[u8] = match kind {
                "md" => b"# \n",
                "csv" => b"\xEF\xBB\xBF",
                _ => b"",
            };
            fs::write(&target, initial_bytes).map_err(|_| BrowseError::ReadFailed)?;
        }

        let meta = fs::metadata(&target).map_err(|_| BrowseError::ReadFailed)?;
        let modified_at = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs());
        let mut rel_path = parent_rel_path;
        rel_path.push(final_name.clone());
        let ext = if kind == "folder" {
            String::new()
        } else {
            Path::new(&final_name)
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default()
        };

        Ok(HubDirEntry {
            name: final_name,
            kind: if kind == "folder" {
                "folder".to_owned()
            } else {
                "file".to_owned()
            },
            ext,
            size_bytes: if kind == "folder" {
                None
            } else {
                Some(meta.len())
            },
            child_count: if kind == "folder" { Some(0) } else { None },
            modified_at,
            rel_path,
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
            let abs = paths
                .get(folder_id)
                .cloned()
                .ok_or(BrowseError::VolumeOffline)?;
            (abs, folder.name.clone())
        };
        let target = resolve_bound_rel_path(&abs_root, &rel_path)?;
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
            "fullPath" => Ok(target.to_string_lossy().into_owned()),
            _ => Err(Error::Query {
                code: "INVALID_INPUT",
            }),
        }
    }

    pub fn hub_project_item_move(
        &self,
        session: &str,
        project_id: &str,
        src_folder_id: &str,
        src_rel_path: Vec<String>,
        dst_folder_id: &str,
        dst_rel_path: Vec<String>,
    ) -> Result<()> {
        if src_rel_path.is_empty() {
            return Err(Error::Query {
                code: "INVALID_INPUT",
            });
        }
        let (_inner, space_id) = self.active_space_for_write(session)?;
        let (src_root, dst_root) = {
            let state = self.load_hub_state_raw(&space_id)?;
            let project = state
                .projects
                .iter()
                .find(|p| p.id == project_id)
                .ok_or(Error::Query { code: "NOT_FOUND" })?;
            if !project.folders.iter().any(|f| f.id == src_folder_id)
                || !project.folders.iter().any(|f| f.id == dst_folder_id)
            {
                return Err(Error::Query { code: "NOT_FOUND" });
            }
            let paths = self.load_private_paths(&space_id)?;
            let s = paths
                .get(src_folder_id)
                .cloned()
                .ok_or(BrowseError::VolumeOffline)?;
            let d = paths
                .get(dst_folder_id)
                .cloned()
                .ok_or(BrowseError::VolumeOffline)?;
            (s, d)
        };

        let src_path = resolve_bound_rel_path(&src_root, &src_rel_path)?;
        let dst_dir = resolve_bound_rel_path(&dst_root, &dst_rel_path)?;
        let src_meta = fs::symlink_metadata(&src_path).map_err(|_| BrowseError::VolumeOffline)?;
        if src_meta.file_type().is_symlink() || !dst_dir.is_dir() {
            return Err(BrowseError::AccessDenied.into());
        }
        if dst_dir == src_path || dst_dir.starts_with(&src_path) {
            return Err(Error::Query {
                code: "INVALID_INPUT",
            });
        }
        let file_name = src_path.file_name().ok_or(Error::Query {
            code: "INVALID_INPUT",
        })?;
        let target = dst_dir.join(file_name);
        if target.exists() {
            return Err(Error::Query {
                code: "TARGET_EXISTS",
            });
        }
        fs::rename(&src_path, &target).map_err(|_| BrowseError::ReadFailed)?;
        Ok(())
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
        let (_inner, space_id) = self.active_space_for_write(session)?;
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
            paths
                .get(folder_id)
                .cloned()
                .ok_or(BrowseError::VolumeOffline)?
        };

        let target = resolve_bound_rel_path(&abs_root, &rel_path)?;
        let meta = fs::symlink_metadata(&target).map_err(|_| BrowseError::VolumeOffline)?;
        if meta.file_type().is_symlink() {
            return Err(BrowseError::AccessDenied.into());
        }

        #[cfg(target_os = "macos")]
        {
            let home = std::env::var_os("HOME").ok_or(BrowseError::AccessDenied)?;
            let trash_dir = PathBuf::from(home).join(".Trash");
            if !trash_dir.is_dir() {
                return Err(BrowseError::AccessDenied.into());
            }
            let base_name = target
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "item".to_owned());
            let mut dest = trash_dir.join(&base_name);
            if dest.exists() {
                let ts = now_ms();
                dest = trash_dir.join(format!("{base_name}-{ts}"));
            }
            fs::rename(&target, &dest).map_err(|_| BrowseError::ReadFailed)?;
            Ok(())
        }
        #[cfg(target_os = "windows")]
        {
            windows_move_to_recycle_bin(&target)?;
            Ok(())
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = target;
            Err(BrowseError::AccessDenied.into())
        }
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
        let abs_root = paths
            .get(folder_id)
            .cloned()
            .ok_or(BrowseError::VolumeOffline)?;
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
        self.persist_hub_state(&state)?;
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

#[cfg(target_os = "windows")]
fn windows_move_to_recycle_bin(target: &Path) -> Result<()> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    #[repr(C)]
    struct ShFileOpStructW {
        hwnd: *mut c_void,
        w_func: u32,
        p_from: *const u16,
        p_to: *const u16,
        f_flags: u16,
        f_any_operations_aborted: i32,
        h_name_mappings: *mut c_void,
        lpsz_progress_title: *const u16,
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHFileOperationW(lp_file_op: *mut ShFileOpStructW) -> i32;
    }

    const FO_DELETE: u32 = 3;
    const FOF_SILENT: u16 = 0x0004;
    const FOF_NOCONFIRMATION: u16 = 0x0010;
    const FOF_ALLOWUNDO: u16 = 0x0040;
    const FOF_NOERRORUI: u16 = 0x0400;

    let raw = target.to_string_lossy();
    let clean = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    let mut wide: Vec<u16> = std::ffi::OsStr::new(clean).encode_wide().collect();
    wide.push(0);
    wide.push(0);

    let mut op = ShFileOpStructW {
        hwnd: std::ptr::null_mut(),
        w_func: FO_DELETE,
        p_from: wide.as_ptr(),
        p_to: std::ptr::null(),
        f_flags: FOF_SILENT | FOF_NOCONFIRMATION | FOF_ALLOWUNDO | FOF_NOERRORUI,
        f_any_operations_aborted: 0,
        h_name_mappings: std::ptr::null_mut(),
        lpsz_progress_title: std::ptr::null(),
    };
    let rc = unsafe { SHFileOperationW(&mut op) };
    if rc != 0 || op.f_any_operations_aborted != 0 {
        return Err(BrowseError::ReadFailed.into());
    }
    Ok(())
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HubPreviewDocPage {
    pub page: usize,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HubPreviewSheet {
    pub name: String,
    pub rows: Vec<Vec<String>>,
    pub total_rows: usize,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HubFilePreviewReply {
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

fn resolve_bound_rel_path(root: &Path, rel_path: &[String]) -> Result<PathBuf> {
    let root_meta = fs::symlink_metadata(root).map_err(|_| BrowseError::VolumeOffline)?;
    if !root_meta.is_dir() {
        return Err(BrowseError::VolumeOffline.into());
    }
    let mut current = root.to_path_buf();
    for seg in rel_path {
        let valid = validate_folder_segment(seg)?;
        current.push(&valid);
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

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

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
        let s = host.current().unwrap().session;

        let state = host
            .hub_project_create(
                &s,
                HubProjectCreateInput {
                    name: "阶段进度项目".to_owned(),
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
            )
            .unwrap();
        let note_id = state.notes[0].id.clone();

        let state = host
            .hub_note_to_todo(&s, &note_id, None, Some("2026-06-01"), Some("high"))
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

        // 增量导出直接更新已有包目录
        let inc_res = host_a
            .hub_package_export_to(&sa, &pkg_dir, &enc_opts)
            .unwrap();
        assert!(inc_res.incremental);
        assert!(inc_res.encrypted);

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

            let _ = host.hub_project_touch(&s, &proj_id).unwrap();

            // 待办完成状态与删除
            let state = host
                .hub_todo_upsert(
                    &s,
                    HubTodoUpsertInput {
                        title: Some("关联待办".to_owned()),
                        project_id: Some(Some(proj_id.clone())),
                        ..Default::default()
                    },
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
            let state = host.hub_knowledge_delete(&s, &parent_page_id).unwrap();
            assert_eq!(state.knowledge_pages.len(), 1);
            assert!(state.knowledge_pages[0].parent_id.is_none());

            // 删除项目级联清理待办 project_id
            let state = host.hub_project_delete(&s, &proj_id).unwrap();
            assert!(state.projects.is_empty());
            assert!(state.todos[0].project_id.is_none());
            let state = host.hub_todo_delete(&s, &todo_id).unwrap();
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

        // 增量二次导出到同一包目录仍正确计数并安全更新
        let inc_res = host
            .hub_package_export_to(&s, &full_pkg, &full_opts)
            .unwrap();
        assert!(inc_res.incremental);
        assert_eq!(inc_res.bundled_library_files, 1);
        assert_eq!(inc_res.bundled_project_files, 2);
        assert_eq!(inc_res.bundled_files, 3);
    }
}
