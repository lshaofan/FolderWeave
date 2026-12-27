//! v0.7 资料库管理与规范有效性追踪（G01、G02：Q20、Q71、Q72、Q73）。
//!
//! 本模块纯本地离线运行，遵循织档核心保护边界：
//! - 双作用域（项目级 `Project` / 工作空间级 `Space`），支持跨范围引用与溯源；
//! - 资料归属默认采用引用模式（`StorageMode::Referenced`），绝不自动移动、复制或修改来源文件；
//! - 托管副本须显式调用 `copy_to_managed_dir` 以 `create_new(true)` 排他落盘并计算 SHA-256；
//! - 移除记录与删除托管副本严格分离，即使请求删除托管副本，也只允许删除受控托管目录内的常规副本文件，绝不触碰外部来源文件；
//! - 严禁凭文件名或标题自动推断规范效力，新建条目未显式指定状态时默认 `ValidityStatus::Unverified`；
//! - 替代链设置强制校验自环与间接环，影响反查只读列出受影响项目与记录，绝不擅自改写项目历史依据。

use crate::project::ProjectError;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
};
use uuid::Uuid;

pub const LIBRARY_ITEM_VERSION: u32 = 1;
pub const LIBRARY_CATALOG_VERSION: u32 = 1;
pub const STANDARDS_CATALOG_VERSION: u32 = 1;

const MAX_TITLE_CHARS: usize = 200;
const MAX_CATEGORY_CHARS: usize = 80;
const MAX_CODE_CHARS: usize = 120;
const MAX_NOTE_CHARS: usize = 2000;
const MAX_MANAGED_FILENAME_BYTES: usize = 240;
const COPY_BUFFER_SIZE: usize = 64 * 1024;

/// 资料库双作用域（Q20）。
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "camelCase")]
pub enum LibraryScope {
    #[default]
    Project,
    Space,
}

/// 资料分类：10 类预设 + 自定义类型（Q72）。
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LibraryCategory {
    Standard,
    Regulation,
    ContractTemplate,
    Product,
    Technology,
    DesignAsset,
    Paper,
    Finance,
    WorkTemplate,
    Case,
    Custom(String),
}

impl LibraryCategory {
    /// 返回全部 10 类预设分类（按产品冻结顺序）。
    pub fn presets() -> [LibraryCategory; 10] {
        [
            Self::Standard,
            Self::Regulation,
            Self::ContractTemplate,
            Self::Product,
            Self::Technology,
            Self::DesignAsset,
            Self::Paper,
            Self::Finance,
            Self::WorkTemplate,
            Self::Case,
        ]
    }

    /// 校验分类合法性（自定义分类不允许空白、控制字符或超长）。
    pub fn validate(&self) -> Result<(), ProjectError> {
        if let Self::Custom(name) = self {
            validate_bounded_text(name, MAX_CATEGORY_CHARS)?;
        }
        Ok(())
    }
}

/// 资料存储归属模式（Q71）：默认引用模式，不移动或复制来源文件。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StorageMode {
    #[default]
    Referenced,
    Managed,
}

/// 规范/资料效力状态（Q73）：新建未显式声明时默认 `Unverified`，严禁凭文件名推断。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ValidityStatus {
    Active,
    Repealed,
    Superseded,
    Upcoming,
    #[default]
    Unverified,
}

/// 项目对资料条目的历史引用记录（用于跨范围溯源与废止/替代影响反查）。
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectReference {
    pub project_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_name: Option<String>,
    pub record_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis_note: Option<String>,
}

/// 资料附件描述（Q72）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryAttachment {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relative_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

/// 资料库核心条目（精确对齐 `tests/library-knowledge-v1.json#libraryItem`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryItem {
    pub version: u32,
    pub id: String,
    pub scope: LibraryScope,
    pub title: String,
    pub category: LibraryCategory,
    pub storage_mode: StorageMode,
    #[serde(default)]
    pub standard_code: Option<String>,
    pub validity: ValidityStatus,
    #[serde(default)]
    pub superseded_by_id: Option<String>,
    pub referenced_project_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issuer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expiry_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub managed_copy_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub managed_copy_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub project_refs: Vec<ProjectReference>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<LibraryAttachment>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub custom_fields: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_project_id: Option<String>,
}

/// 登记引用资料的入参（未提供 `validity` 时强制落为 `ValidityStatus::Unverified`）。
#[derive(Clone, Debug, Default)]
pub struct RegisterReferencedInput {
    pub id: Option<String>,
    pub scope: LibraryScope,
    pub title: String,
    pub category: Option<LibraryCategory>,
    pub standard_code: Option<String>,
    /// 仅当人工或可信结构化源显式给出时才采用；否则一律默认 `Unverified`。
    pub validity: Option<ValidityStatus>,
    pub issuer: Option<String>,
    pub published_date: Option<String>,
    pub effective_date: Option<String>,
    pub expiry_date: Option<String>,
    pub source_path: Option<String>,
    pub tags: Vec<String>,
    pub notes: Option<String>,
    pub attachments: Vec<LibraryAttachment>,
    pub custom_fields: BTreeMap<String, String>,
    pub version_label: Option<String>,
}

/// 人工维护规范效力与日期字段的更新入参。
#[derive(Clone, Debug, Default)]
pub struct ValidityMetadataUpdate {
    pub standard_code: Option<Option<String>>,
    pub issuer: Option<Option<String>>,
    pub published_date: Option<Option<String>>,
    pub effective_date: Option<Option<String>>,
    pub expiry_date: Option<Option<String>>,
    pub validity: Option<ValidityStatus>,
    pub notes: Option<Option<String>>,
}

/// 复制托管副本的回执。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedCopyReceipt {
    pub item_id: String,
    pub managed_copy_path: String,
    pub absolute_managed_path: PathBuf,
    pub sha256: String,
    pub size_bytes: u64,
}

/// 移除资料记录的回执（明确区分记录移除、托管副本删除与来源文件零触碰）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoveRecordReceipt {
    pub removed_item: LibraryItem,
    pub deleted_managed_copy: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted_managed_copy_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retained_managed_copy_path: Option<String>,
    pub source_file_untouched: bool,
}

/// 受废止/被替代规范影响的项目记录明细。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImpactedProjectRecord {
    pub project_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_name: Option<String>,
    pub record_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis_note: Option<String>,
}

/// 规范废止/替代影响反查报告（只读分析，不修改项目历史依据）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImpactReport {
    pub item_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard_code: Option<String>,
    pub title: String,
    pub validity: ValidityStatus,
    pub requires_review: bool,
    pub replacement_chain: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_replacement_id: Option<String>,
    pub affected_project_ids: Vec<String>,
    pub impacted_records: Vec<ImpactedProjectRecord>,
    pub historical_basis_preserved: bool,
}

/// 临期规范提醒条目。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpirationReminder {
    pub item_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard_code: Option<String>,
    pub title: String,
    pub scope: LibraryScope,
    pub validity: ValidityStatus,
    pub expiry_date: String,
    pub days_until_expiry: i64,
    pub referenced_project_count: usize,
}

/// 离线规范目录 JSON 导入文档格式（Q73 / Q118 零主动联网）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StandardsCatalogDocument {
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_name: Option<String>,
    pub entries: Vec<StandardCatalogEntry>,
}

/// 离线规范目录单条记录。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StandardCatalogEntry {
    #[serde(default)]
    pub id: Option<String>,
    pub standard_code: String,
    pub title: String,
    #[serde(default)]
    pub category: Option<LibraryCategory>,
    #[serde(default)]
    pub issuer: Option<String>,
    #[serde(default)]
    pub published_date: Option<String>,
    #[serde(default)]
    pub effective_date: Option<String>,
    #[serde(default)]
    pub expiry_date: Option<String>,
    #[serde(default)]
    pub validity: Option<ValidityStatus>,
    #[serde(default)]
    pub superseded_by_id: Option<String>,
    #[serde(default)]
    pub superseded_by_code: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

/// 离线目录导入汇总报告。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogImportReport {
    pub created_count: usize,
    pub updated_count: usize,
    pub linked_supersessions: usize,
    pub imported_ids: Vec<String>,
}

/// 资料库本地存储容器，管理双作用域资料、分类显示配置、替代链及影响反查。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryStore {
    pub version: u32,
    pub items: Vec<LibraryItem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_categories: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_categories: Vec<LibraryCategory>,
    #[serde(skip)]
    managed_root: Option<PathBuf>,
}

impl Default for LibraryStore {
    fn default() -> Self {
        Self::new()
    }
}

/// 独立入口：构建一条引用模式资料记录（默认 `StorageMode::Referenced` 与 `ValidityStatus::Unverified`）。
///
/// 绝不读取、移动、复制或修改来源文件，也绝不从标题或文件名推断规范效力。
pub fn register_referenced_item(
    scope: LibraryScope,
    title: impl Into<String>,
    category: LibraryCategory,
    source_path: Option<String>,
) -> Result<LibraryItem, ProjectError> {
    build_referenced_item(RegisterReferencedInput {
        scope,
        title: title.into(),
        category: Some(category),
        source_path,
        ..RegisterReferencedInput::default()
    })
}

/// 独立入口：将外部来源文件显式复制为受控托管目录内的副本。
///
/// - 使用 `OpenOptions::new().write(true).create_new(true)` 排他落盘，目标已存在时返回 `AlreadyExists` 且不覆盖；
/// - 流式写入并同步计算 SHA-256，中途失败自动清理半成品且保持 `item` 未被修改；
/// - 仅以只读方式读取 `source_file`，绝不移动、改名或修改来源文件。
pub fn copy_to_managed_dir(
    item: &mut LibraryItem,
    source_file: &Path,
    managed_root: &Path,
) -> Result<ManagedCopyReceipt, ProjectError> {
    validate_item_id(&item.id)?;
    let canon_root = validate_managed_root(managed_root)?;
    let source_meta = fs::symlink_metadata(source_file)?;
    if source_meta.file_type().is_symlink() || !source_meta.is_file() {
        return Err(ProjectError::InvalidMetadata);
    }

    let managed_name = build_managed_filename(&item.id, source_file)?;
    let target_path = canon_root.join(&managed_name);

    let mut src_options = OpenOptions::new();
    src_options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        src_options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut src_file = src_options.open(source_file)?;
    let opened_meta = src_file.metadata()?;
    if !opened_meta.is_file() {
        return Err(ProjectError::InvalidMetadata);
    }

    let mut dst_options = OpenOptions::new();
    dst_options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        dst_options.custom_flags(libc::O_NOFOLLOW);
    }
    let mut dst_file = dst_options.open(&target_path).map_err(|err| {
        if err.kind() == io::ErrorKind::AlreadyExists {
            ProjectError::AlreadyExists
        } else {
            err.into()
        }
    })?;

    let copy_result = stream_copy_with_sha256(&mut src_file, &mut dst_file);
    let (size_bytes, sha256) = match copy_result {
        Ok(res) => res,
        Err(err) => {
            drop(dst_file);
            let _ = fs::remove_file(&target_path);
            return Err(err.into());
        }
    };

    item.storage_mode = StorageMode::Managed;
    item.managed_copy_path = Some(managed_name.clone());
    item.managed_copy_sha256 = Some(sha256.clone());

    Ok(ManagedCopyReceipt {
        item_id: item.id.clone(),
        managed_copy_path: managed_name,
        absolute_managed_path: target_path,
        sha256,
        size_bytes,
    })
}

/// 校验托管副本的 SHA-256 完整性（仅在托管目录内安全读取，不跟随符号链接）。
pub fn verify_managed_copy(item: &LibraryItem, managed_root: &Path) -> Result<bool, ProjectError> {
    if item.storage_mode != StorageMode::Managed {
        return Ok(false);
    }
    let Some(rel_path) = item.managed_copy_path.as_deref() else {
        return Ok(false);
    };
    let Some(expected_sha) = item.managed_copy_sha256.as_deref() else {
        return Ok(false);
    };
    let target =
        resolve_confined_managed_file(managed_root, rel_path, item.source_path.as_deref())?;
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut file = match opts.open(&target) {
        Ok(f) => f,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err.into()),
    };
    let actual_sha = hash_reader_sha256(&mut file)?;
    Ok(actual_sha == expected_sha)
}

impl LibraryStore {
    pub fn new() -> Self {
        Self {
            version: LIBRARY_CATALOG_VERSION,
            items: Vec::new(),
            custom_categories: Vec::new(),
            hidden_categories: Vec::new(),
            managed_root: None,
        }
    }

    pub fn with_managed_root(managed_root: PathBuf) -> Self {
        let mut store = Self::new();
        store.managed_root = Some(managed_root);
        store
    }

    pub fn set_managed_root(&mut self, managed_root: Option<PathBuf>) {
        self.managed_root = managed_root;
    }

    pub fn managed_root(&self) -> Option<&Path> {
        self.managed_root.as_deref()
    }

    pub fn items(&self) -> &[LibraryItem] {
        &self.items
    }

    pub fn get(&self, id: &str) -> Option<&LibraryItem> {
        self.items.iter().find(|item| item.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut LibraryItem> {
        self.items.iter_mut().find(|item| item.id == id)
    }

    /// 序列化资料库元数据为 JSON。
    pub fn to_json(&self) -> Result<String, ProjectError> {
        serde_json::to_string_pretty(self).map_err(|_| ProjectError::StorageError)
    }

    /// 从 JSON 离线反序列化资料库，拒绝更高不兼容版本并校验全部条目。
    pub fn from_json(json: &str) -> Result<Self, ProjectError> {
        #[derive(Deserialize)]
        struct VersionHeader {
            version: u32,
        }
        let header: VersionHeader =
            serde_json::from_str(json).map_err(|_| ProjectError::InvalidMetadata)?;
        if header.version > LIBRARY_CATALOG_VERSION {
            return Err(ProjectError::NewerFormat);
        }
        if header.version == 0 {
            return Err(ProjectError::InvalidMetadata);
        }
        let store: Self = serde_json::from_str(json).map_err(|_| ProjectError::InvalidMetadata)?;
        let mut seen_ids = HashSet::new();
        for item in &store.items {
            validate_library_item(item)?;
            if !seen_ids.insert(item.id.as_str()) {
                return Err(ProjectError::AlreadyExists);
            }
        }
        validate_no_supersession_cycles(&store.items)?;
        Ok(store)
    }

    /// 登记一条引用模式资料记录（默认 `StorageMode::Referenced` 与 `ValidityStatus::Unverified`）。
    ///
    /// 绝不触碰来源文件，绝不凭文件名推断效力。
    pub fn register_referenced_item(
        &mut self,
        input: RegisterReferencedInput,
    ) -> Result<LibraryItem, ProjectError> {
        let item = build_referenced_item(input)?;
        self.insert_item(item.clone())?;
        Ok(item)
    }

    /// 插入一条已构造的资料条目（用于恢复或自定义导入），执行完整性校验并防 ID 冲突。
    pub fn insert_item(&mut self, item: LibraryItem) -> Result<(), ProjectError> {
        validate_library_item(&item)?;
        if self.items.iter().any(|existing| existing.id == item.id) {
            return Err(ProjectError::AlreadyExists);
        }
        self.items.push(item);
        Ok(())
    }

    /// 将资料条目对应的来源文件显式复制至受控托管目录（`create_new(true)` + SHA-256）。
    pub fn copy_to_managed_dir(
        &mut self,
        id: &str,
        source_file: &Path,
        managed_root: &Path,
    ) -> Result<ManagedCopyReceipt, ProjectError> {
        let idx = self
            .items
            .iter()
            .position(|item| item.id == id)
            .ok_or(ProjectError::InvalidMetadata)?;
        let receipt = copy_to_managed_dir(&mut self.items[idx], source_file, managed_root)?;
        if self.managed_root.is_none() {
            self.managed_root = Some(managed_root.to_path_buf());
        }
        Ok(receipt)
    }

    /// 移除资料记录；与删除托管副本严格分离。
    ///
    /// - `delete_managed_copy == false`：仅移除记录，托管副本与来源文件均保留；
    /// - `delete_managed_copy == true`：若条目为 `Managed` 且存在托管副本，仅允许删除位于
    ///   `self.managed_root` 内的常规副本文件；任何越界路径、符号链接或外部来源文件一律拒绝删除。
    pub fn remove_record(
        &mut self,
        id: &str,
        delete_managed_copy: bool,
    ) -> Result<RemoveRecordReceipt, ProjectError> {
        let root = self.managed_root.clone();
        self.remove_record_with_root(id, delete_managed_copy, root.as_deref())
    }

    /// 移除资料记录并显式指定托管目录边界进行校验。
    pub fn remove_record_with_root(
        &mut self,
        id: &str,
        delete_managed_copy: bool,
        managed_root: Option<&Path>,
    ) -> Result<RemoveRecordReceipt, ProjectError> {
        let idx = self
            .items
            .iter()
            .position(|item| item.id == id)
            .ok_or(ProjectError::InvalidMetadata)?;

        let item_snapshot = &self.items[idx];
        let mut deleted_managed_copy = false;
        let mut deleted_managed_copy_path = None;
        let mut retained_managed_copy_path = None;

        if item_snapshot.storage_mode == StorageMode::Managed {
            if let Some(copy_rel_path) = item_snapshot.managed_copy_path.as_deref() {
                if delete_managed_copy {
                    let root = managed_root.ok_or(ProjectError::ReadOnly)?;
                    let confined_target = resolve_confined_managed_file(
                        root,
                        copy_rel_path,
                        item_snapshot.source_path.as_deref(),
                    )?;
                    match fs::symlink_metadata(&confined_target) {
                        Ok(meta) => {
                            if meta.file_type().is_symlink() || !meta.is_file() {
                                return Err(ProjectError::ReadOnly);
                            }
                            fs::remove_file(&confined_target)?;
                            deleted_managed_copy = true;
                            deleted_managed_copy_path = Some(copy_rel_path.to_owned());
                        }
                        Err(err) if err.kind() == io::ErrorKind::NotFound => {
                            deleted_managed_copy = false;
                        }
                        Err(err) => return Err(err.into()),
                    }
                } else {
                    retained_managed_copy_path = Some(copy_rel_path.to_owned());
                }
            }
        }

        let removed_item = self.items.remove(idx);
        Ok(RemoveRecordReceipt {
            removed_item,
            deleted_managed_copy,
            deleted_managed_copy_path,
            retained_managed_copy_path,
            source_file_untouched: true,
        })
    }

    /// 为资料添加一条项目引用记录，自动去重并刷新去重项目计数 `referenced_project_count`。
    pub fn add_project_ref(
        &mut self,
        item_id: &str,
        project_ref: ProjectReference,
    ) -> Result<&LibraryItem, ProjectError> {
        validate_project_ref(&project_ref)?;
        let item = self
            .items
            .iter_mut()
            .find(|item| item.id == item_id)
            .ok_or(ProjectError::InvalidMetadata)?;
        if let Some(existing) = item.project_refs.iter_mut().find(|r| {
            r.project_id == project_ref.project_id && r.record_id == project_ref.record_id
        }) {
            *existing = project_ref;
        } else {
            item.project_refs.push(project_ref);
        }
        recompute_referenced_project_count(item);
        Ok(item)
    }

    /// 移除指定项目记录的引用关联，并刷新 `referenced_project_count`。
    pub fn remove_project_ref(
        &mut self,
        item_id: &str,
        project_id: &str,
        record_id: &str,
    ) -> Result<&LibraryItem, ProjectError> {
        let item = self
            .items
            .iter_mut()
            .find(|item| item.id == item_id)
            .ok_or(ProjectError::InvalidMetadata)?;
        item.project_refs
            .retain(|r| !(r.project_id == project_id && r.record_id == record_id));
        recompute_referenced_project_count(item);
        Ok(item)
    }

    /// 将项目级资料提升至工作空间级公共资料库，保留原始项目溯源、标签、附件与全部引用（Q20）。
    pub fn promote_to_space(
        &mut self,
        id: &str,
        origin_project_id: Option<String>,
    ) -> Result<&LibraryItem, ProjectError> {
        if let Some(ref origin) = origin_project_id {
            validate_bounded_text(origin, MAX_CODE_CHARS)?;
        }
        let item = self
            .items
            .iter_mut()
            .find(|item| item.id == id)
            .ok_or(ProjectError::InvalidMetadata)?;
        item.scope = LibraryScope::Space;
        if item.origin_project_id.is_none() {
            item.origin_project_id = origin_project_id;
        }
        Ok(item)
    }

    /// 列出某项目引用的全部工作空间级外部公共资料（用于项目迁移前提示外部依赖，Q20）。
    pub fn list_external_space_dependencies(&self, project_id: &str) -> Vec<&LibraryItem> {
        self.items
            .iter()
            .filter(|item| {
                item.scope == LibraryScope::Space
                    && item.project_refs.iter().any(|r| r.project_id == project_id)
            })
            .collect()
    }

    pub fn list_by_scope(&self, scope: LibraryScope) -> Vec<&LibraryItem> {
        self.items
            .iter()
            .filter(|item| item.scope == scope)
            .collect()
    }

    pub fn list_by_category(&self, category: &LibraryCategory) -> Vec<&LibraryItem> {
        self.items
            .iter()
            .filter(|item| &item.category == category)
            .collect()
    }

    /// 分类管理（Q72）：新增自定义分类。
    pub fn add_custom_category(
        &mut self,
        name: impl Into<String>,
    ) -> Result<LibraryCategory, ProjectError> {
        let trimmed = validate_bounded_text(&name.into(), MAX_CATEGORY_CHARS)?.to_owned();
        if !self.custom_categories.iter().any(|c| c == &trimmed) {
            self.custom_categories.push(trimmed.clone());
        }
        Ok(LibraryCategory::Custom(trimmed))
    }

    /// 分类管理（Q72）：隐藏指定分类（不删除已有条目）。
    pub fn hide_category(&mut self, category: LibraryCategory) -> Result<(), ProjectError> {
        category.validate()?;
        if !self.hidden_categories.contains(&category) {
            self.hidden_categories.push(category);
        }
        Ok(())
    }

    /// 分类管理（Q72）：恢复显示已隐藏分类。
    pub fn unhide_category(&mut self, category: &LibraryCategory) {
        self.hidden_categories.retain(|c| c != category);
    }

    /// 分类管理（Q72）：列出当前全部可见分类（预设 + 自定义，排除隐藏项）。
    pub fn visible_categories(&self) -> Vec<LibraryCategory> {
        let mut all: Vec<LibraryCategory> = LibraryCategory::presets().into_iter().collect();
        for name in &self.custom_categories {
            all.push(LibraryCategory::Custom(name.clone()));
        }
        all.into_iter()
            .filter(|c| !self.hidden_categories.contains(c))
            .collect()
    }

    /// 人工显式维护规范效力状态（Q73）。
    pub fn set_validity(
        &mut self,
        id: &str,
        status: ValidityStatus,
    ) -> Result<&LibraryItem, ProjectError> {
        let item = self
            .items
            .iter_mut()
            .find(|item| item.id == id)
            .ok_or(ProjectError::InvalidMetadata)?;
        item.validity = status;
        if status != ValidityStatus::Superseded {
            item.superseded_by_id = None;
        }
        Ok(item)
    }

    /// 人工维护规范编号、发布单位、发布/实施/失效日期与效力状态（Q73）。
    pub fn update_validity_metadata(
        &mut self,
        id: &str,
        update: ValidityMetadataUpdate,
    ) -> Result<&LibraryItem, ProjectError> {
        let standard_code = match update.standard_code {
            Some(Some(val)) => Some(Some(
                validate_bounded_text(&val, MAX_CODE_CHARS)?.to_owned(),
            )),
            Some(None) => Some(None),
            None => None,
        };
        let issuer = match update.issuer {
            Some(Some(val)) => Some(Some(
                validate_bounded_text(&val, MAX_TITLE_CHARS)?.to_owned(),
            )),
            Some(None) => Some(None),
            None => None,
        };
        let published_date = match update.published_date {
            Some(Some(val)) => Some(Some(normalize_date_iso(&val)?)),
            Some(None) => Some(None),
            None => None,
        };
        let effective_date = match update.effective_date {
            Some(Some(val)) => Some(Some(normalize_date_iso(&val)?)),
            Some(None) => Some(None),
            None => None,
        };
        let expiry_date = match update.expiry_date {
            Some(Some(val)) => Some(Some(normalize_date_iso(&val)?)),
            Some(None) => Some(None),
            None => None,
        };
        let notes = match update.notes {
            Some(Some(val)) => Some(Some(validate_note_text(&val)?)),
            Some(None) => Some(None),
            None => None,
        };

        let item = self
            .items
            .iter_mut()
            .find(|item| item.id == id)
            .ok_or(ProjectError::InvalidMetadata)?;

        if let Some(code) = standard_code {
            item.standard_code = code;
        }
        if let Some(iss) = issuer {
            item.issuer = iss;
        }
        if let Some(dt) = published_date {
            item.published_date = dt;
        }
        if let Some(dt) = effective_date {
            item.effective_date = dt;
        }
        if let Some(dt) = expiry_date {
            item.expiry_date = dt;
        }
        if let Some(status) = update.validity {
            item.validity = status;
            if status != ValidityStatus::Superseded {
                item.superseded_by_id = None;
            }
        }
        if let Some(note) = notes {
            item.notes = note;
        }
        Ok(item)
    }

    /// 设置规范替代关系 `old_id -> new_id`（G02 / Q73）。
    ///
    /// - 严格检测自环（`old_id == new_id`）与任意长度间接环（如 `A -> B -> C -> A`），
    ///   发现环时返回 `Err(ProjectError::ProjectCycle)` 且不修改任何数据；
    /// - 合法时将 `old_id` 标为 `ValidityStatus::Superseded` 并挂接 `superseded_by_id = Some(new_id)`；
    /// - 绝不修改任何项目的既有历史引用依据。
    pub fn set_superseded_by(&mut self, old_id: &str, new_id: &str) -> Result<(), ProjectError> {
        if old_id == new_id {
            return Err(ProjectError::ProjectCycle);
        }
        if !self.items.iter().any(|item| item.id == old_id)
            || !self.items.iter().any(|item| item.id == new_id)
        {
            return Err(ProjectError::InvalidMetadata);
        }

        // 从 new_id 沿既有替代链向后探测，若能回到 old_id（或遇到已有环）则阻断。
        let next_map: HashMap<&str, Option<&str>> = self
            .items
            .iter()
            .map(|item| (item.id.as_str(), item.superseded_by_id.as_deref()))
            .collect();

        let mut cursor = Some(new_id);
        let mut visited: HashSet<&str> = HashSet::new();
        while let Some(curr) = cursor {
            if curr == old_id {
                return Err(ProjectError::ProjectCycle);
            }
            if !visited.insert(curr) {
                return Err(ProjectError::ProjectCycle);
            }
            cursor = next_map.get(curr).copied().flatten();
        }

        let old_item = self
            .items
            .iter_mut()
            .find(|item| item.id == old_id)
            .ok_or(ProjectError::InvalidMetadata)?;
        old_item.validity = ValidityStatus::Superseded;
        old_item.superseded_by_id = Some(new_id.to_owned());
        Ok(())
    }

    /// 沿替代链从 `id` 追踪至最新标准，返回按替代先后排列的 ID 链（首项为 `id`，末项为最新标准）。
    ///
    /// 若 `id` 不存在返回空列表；遍历自带防环保护。
    pub fn resolve_replacement_chain(&self, id: &str) -> Vec<String> {
        let index: HashMap<&str, &LibraryItem> = self
            .items
            .iter()
            .map(|item| (item.id.as_str(), item))
            .collect();

        let mut chain = Vec::new();
        let mut visited: HashSet<&str> = HashSet::new();
        let mut cursor = Some(id);

        while let Some(curr) = cursor {
            let Some(&item) = index.get(curr) else {
                break;
            };
            if !visited.insert(curr) {
                break;
            }
            chain.push(item.id.clone());
            cursor = item.superseded_by_id.as_deref();
        }
        chain
    }

    /// 返回替代链末端的最新标准条目。
    pub fn latest_replacement(&self, id: &str) -> Option<&LibraryItem> {
        let chain = self.resolve_replacement_chain(id);
        let latest_id = chain.last()?;
        self.get(latest_id)
    }

    /// 规范废止/被替代影响反查（只读查询，绝不擅自修改项目已有历史依据）。
    pub fn impact_analysis(&self, id: &str) -> Result<ImpactReport, ProjectError> {
        let item = self.get(id).ok_or(ProjectError::InvalidMetadata)?;
        let replacement_chain = self.resolve_replacement_chain(id);
        let latest_replacement_id = replacement_chain
            .last()
            .filter(|last| last.as_str() != id)
            .cloned();

        let mut project_set = BTreeSet::new();
        let mut impacted_records = Vec::with_capacity(item.project_refs.len());
        for pref in &item.project_refs {
            project_set.insert(pref.project_id.clone());
            impacted_records.push(ImpactedProjectRecord {
                project_id: pref.project_id.clone(),
                project_name: pref.project_name.clone(),
                record_id: pref.record_id.clone(),
                basis_note: pref.basis_note.clone(),
            });
        }
        impacted_records.sort_by(|a, b| {
            a.project_id
                .cmp(&b.project_id)
                .then_with(|| a.record_id.cmp(&b.record_id))
        });

        let requires_review = matches!(
            item.validity,
            ValidityStatus::Repealed | ValidityStatus::Superseded
        );

        Ok(ImpactReport {
            item_id: item.id.clone(),
            standard_code: item.standard_code.clone(),
            title: item.title.clone(),
            validity: item.validity,
            requires_review,
            replacement_chain,
            latest_replacement_id,
            affected_project_ids: project_set.into_iter().collect(),
            impacted_records,
            historical_basis_preserved: true,
        })
    }

    /// 输出临期规范提醒清单：筛选距离到期在 `[0, within_days]` 天内的未废止/未被替代规范。
    ///
    /// `today_yyyymmdd` 同时兼容紧凑格式 `YYYYMMDD` 与 ISO 格式 `YYYY-MM-DD`。
    pub fn upcoming_expirations(
        &self,
        today_yyyymmdd: &str,
        within_days: u32,
    ) -> Result<Vec<ExpirationReminder>, ProjectError> {
        let today_days = parse_flexible_date_days(today_yyyymmdd)?;
        let window = i64::from(within_days);
        let mut reminders = Vec::new();

        for item in &self.items {
            if matches!(
                item.validity,
                ValidityStatus::Repealed | ValidityStatus::Superseded
            ) {
                continue;
            }
            let Some(expiry_str) = item.expiry_date.as_deref() else {
                continue;
            };
            let expiry_days = parse_flexible_date_days(expiry_str)?;
            let days_until_expiry = expiry_days - today_days;
            if (0..=window).contains(&days_until_expiry) {
                reminders.push(ExpirationReminder {
                    item_id: item.id.clone(),
                    standard_code: item.standard_code.clone(),
                    title: item.title.clone(),
                    scope: item.scope,
                    validity: item.validity,
                    expiry_date: normalize_date_iso(expiry_str)?,
                    days_until_expiry,
                    referenced_project_count: item.referenced_project_count,
                });
            }
        }

        reminders.sort_by(|a, b| {
            a.days_until_expiry
                .cmp(&b.days_until_expiry)
                .then_with(|| a.expiry_date.cmp(&b.expiry_date))
                .then_with(|| a.item_id.cmp(&b.item_id))
        });
        Ok(reminders)
    }

    /// 列出已超过失效日期但状态仍未更新为废止/被替代的规范清单（辅助核查）。
    pub fn overdue_expirations(
        &self,
        today_yyyymmdd: &str,
    ) -> Result<Vec<ExpirationReminder>, ProjectError> {
        let today_days = parse_flexible_date_days(today_yyyymmdd)?;
        let mut reminders = Vec::new();

        for item in &self.items {
            if matches!(
                item.validity,
                ValidityStatus::Repealed | ValidityStatus::Superseded
            ) {
                continue;
            }
            let Some(expiry_str) = item.expiry_date.as_deref() else {
                continue;
            };
            let expiry_days = parse_flexible_date_days(expiry_str)?;
            let days_until_expiry = expiry_days - today_days;
            if days_until_expiry < 0 {
                reminders.push(ExpirationReminder {
                    item_id: item.id.clone(),
                    standard_code: item.standard_code.clone(),
                    title: item.title.clone(),
                    scope: item.scope,
                    validity: item.validity,
                    expiry_date: normalize_date_iso(expiry_str)?,
                    days_until_expiry,
                    referenced_project_count: item.referenced_project_count,
                });
            }
        }

        reminders.sort_by(|a, b| {
            a.days_until_expiry
                .cmp(&b.days_until_expiry)
                .then_with(|| a.expiry_date.cmp(&b.expiry_date))
                .then_with(|| a.item_id.cmp(&b.item_id))
        });
        Ok(reminders)
    }

    /// 离线导入本地结构化规范目录 JSON（Q73）。
    ///
    /// - 整批校验与暂存，任意条目非法或包含替代环时整批回滚（原子语义）；
    /// - 缺失 `validity` 的记录严格默认为 `ValidityStatus::Unverified`，绝不凭名称猜测；
    /// - 更新已有条目时保留其存储模式、来源路径、托管副本与全部项目历史引用。
    pub fn import_standards_catalog_json(
        &mut self,
        json: &str,
        default_scope: LibraryScope,
    ) -> Result<CatalogImportReport, ProjectError> {
        #[derive(Deserialize)]
        struct VersionHeader {
            version: u32,
        }
        let header: VersionHeader =
            serde_json::from_str(json).map_err(|_| ProjectError::InvalidMetadata)?;
        if header.version > STANDARDS_CATALOG_VERSION {
            return Err(ProjectError::NewerFormat);
        }
        if header.version == 0 {
            return Err(ProjectError::InvalidMetadata);
        }

        let doc: StandardsCatalogDocument =
            serde_json::from_str(json).map_err(|_| ProjectError::InvalidMetadata)?;

        let mut staged = self.clone();
        let mut created_count = 0usize;
        let mut updated_count = 0usize;
        let mut imported_ids = Vec::with_capacity(doc.entries.len());
        let mut pending_links: Vec<(String, Option<String>, Option<String>)> = Vec::new();

        for entry in doc.entries {
            let code = validate_bounded_text(&entry.standard_code, MAX_CODE_CHARS)?.to_owned();
            let title = validate_bounded_text(&entry.title, MAX_TITLE_CHARS)?.to_owned();
            let category = entry.category.unwrap_or(LibraryCategory::Standard);
            category.validate()?;
            let issuer = entry
                .issuer
                .as_deref()
                .map(|s| validate_bounded_text(s, MAX_TITLE_CHARS).map(str::to_owned))
                .transpose()?;
            let published_date = entry
                .published_date
                .as_deref()
                .map(normalize_date_iso)
                .transpose()?;
            let effective_date = entry
                .effective_date
                .as_deref()
                .map(normalize_date_iso)
                .transpose()?;
            let expiry_date = entry
                .expiry_date
                .as_deref()
                .map(normalize_date_iso)
                .transpose()?;
            let notes = entry.notes.as_deref().map(validate_note_text).transpose()?;
            let tags = normalize_tags(entry.tags)?;

            // 未显式指定状态一律默认 Unverified，绝不凭标题或编号推断。
            let explicit_validity = entry.validity;

            let existing_idx = if let Some(ref explicit_id) = entry.id {
                validate_item_id(explicit_id)?;
                staged.items.iter().position(|item| item.id == *explicit_id)
            } else {
                staged.items.iter().position(|item| {
                    item.scope == default_scope && item.standard_code.as_deref() == Some(&code)
                })
            };

            let item_id = if let Some(idx) = existing_idx {
                let item = &mut staged.items[idx];
                item.title = title;
                item.category = category;
                item.standard_code = Some(code);
                if let Some(status) = explicit_validity {
                    item.validity = status;
                    if status != ValidityStatus::Superseded {
                        item.superseded_by_id = None;
                    }
                }
                if issuer.is_some() {
                    item.issuer = issuer;
                }
                if published_date.is_some() {
                    item.published_date = published_date;
                }
                if effective_date.is_some() {
                    item.effective_date = effective_date;
                }
                if expiry_date.is_some() {
                    item.expiry_date = expiry_date;
                }
                if notes.is_some() {
                    item.notes = notes;
                }
                if !tags.is_empty() {
                    item.tags = tags;
                }
                updated_count += 1;
                item.id.clone()
            } else {
                let id = match entry.id {
                    Some(explicit_id) => {
                        validate_item_id(&explicit_id)?;
                        explicit_id
                    }
                    None => Uuid::new_v4().to_string(),
                };
                let new_item = LibraryItem {
                    version: LIBRARY_ITEM_VERSION,
                    id: id.clone(),
                    scope: default_scope,
                    title,
                    category,
                    storage_mode: StorageMode::Referenced,
                    standard_code: Some(code),
                    validity: explicit_validity.unwrap_or(ValidityStatus::Unverified),
                    superseded_by_id: None,
                    referenced_project_count: 0,
                    issuer,
                    published_date,
                    effective_date,
                    expiry_date,
                    managed_copy_path: None,
                    managed_copy_sha256: None,
                    source_path: None,
                    tags,
                    notes,
                    project_refs: Vec::new(),
                    attachments: Vec::new(),
                    custom_fields: BTreeMap::new(),
                    version_label: None,
                    origin_project_id: None,
                };
                staged.insert_item(new_item)?;
                created_count += 1;
                id
            };

            imported_ids.push(item_id.clone());
            if entry.superseded_by_id.is_some() || entry.superseded_by_code.is_some() {
                pending_links.push((item_id, entry.superseded_by_id, entry.superseded_by_code));
            }
        }

        let mut linked_supersessions = 0usize;
        for (old_id, target_id, target_code) in pending_links {
            let resolved_new_id = if let Some(tid) = target_id {
                validate_item_id(&tid)?;
                tid
            } else if let Some(tcode) = target_code {
                let trimmed_code = validate_bounded_text(&tcode, MAX_CODE_CHARS)?;
                staged
                    .items
                    .iter()
                    .find(|item| {
                        item.scope == default_scope
                            && item.standard_code.as_deref() == Some(trimmed_code)
                    })
                    .or_else(|| {
                        staged
                            .items
                            .iter()
                            .find(|item| item.standard_code.as_deref() == Some(trimmed_code))
                    })
                    .map(|item| item.id.clone())
                    .ok_or(ProjectError::InvalidMetadata)?
            } else {
                continue;
            };
            staged.set_superseded_by(&old_id, &resolved_new_id)?;
            linked_supersessions += 1;
        }

        *self = staged;
        Ok(CatalogImportReport {
            created_count,
            updated_count,
            linked_supersessions,
            imported_ids,
        })
    }
}

// ============================================================================
// 内部校验、文件安全与日期换算辅助函数
// ============================================================================

fn build_referenced_item(input: RegisterReferencedInput) -> Result<LibraryItem, ProjectError> {
    let id = match input.id {
        Some(explicit) => {
            validate_item_id(&explicit)?;
            explicit
        }
        None => Uuid::new_v4().to_string(),
    };
    let title = validate_bounded_text(&input.title, MAX_TITLE_CHARS)?.to_owned();
    let category = input.category.unwrap_or(LibraryCategory::Standard);
    category.validate()?;

    let standard_code = input
        .standard_code
        .as_deref()
        .map(|s| validate_bounded_text(s, MAX_CODE_CHARS).map(str::to_owned))
        .transpose()?;
    let issuer = input
        .issuer
        .as_deref()
        .map(|s| validate_bounded_text(s, MAX_TITLE_CHARS).map(str::to_owned))
        .transpose()?;
    let published_date = input
        .published_date
        .as_deref()
        .map(normalize_date_iso)
        .transpose()?;
    let effective_date = input
        .effective_date
        .as_deref()
        .map(normalize_date_iso)
        .transpose()?;
    let expiry_date = input
        .expiry_date
        .as_deref()
        .map(normalize_date_iso)
        .transpose()?;
    let source_path = input
        .source_path
        .as_deref()
        .map(validate_non_empty_path_str)
        .transpose()?;
    let notes = input.notes.as_deref().map(validate_note_text).transpose()?;
    let version_label = input
        .version_label
        .as_deref()
        .map(|s| validate_bounded_text(s, MAX_CODE_CHARS).map(str::to_owned))
        .transpose()?;
    let tags = normalize_tags(input.tags)?;

    for att in &input.attachments {
        validate_item_id(&att.id)?;
        validate_bounded_text(&att.name, MAX_TITLE_CHARS)?;
    }
    for (k, v) in &input.custom_fields {
        validate_bounded_text(k, MAX_CATEGORY_CHARS)?;
        if v.chars().any(char::is_control) {
            return Err(ProjectError::InvalidMetadata);
        }
    }

    // 关键不变式：新建记录绝不凭文件名/标题猜测效力，未显式声明时一律 Unverified。
    let validity = input.validity.unwrap_or(ValidityStatus::Unverified);

    Ok(LibraryItem {
        version: LIBRARY_ITEM_VERSION,
        id,
        scope: input.scope,
        title,
        category,
        storage_mode: StorageMode::Referenced,
        standard_code,
        validity,
        superseded_by_id: None,
        referenced_project_count: 0,
        issuer,
        published_date,
        effective_date,
        expiry_date,
        managed_copy_path: None,
        managed_copy_sha256: None,
        source_path,
        tags,
        notes,
        project_refs: Vec::new(),
        attachments: input.attachments,
        custom_fields: input.custom_fields,
        version_label,
        origin_project_id: None,
    })
}

fn validate_library_item(item: &LibraryItem) -> Result<(), ProjectError> {
    if item.version > LIBRARY_ITEM_VERSION {
        return Err(ProjectError::NewerFormat);
    }
    if item.version == 0 {
        return Err(ProjectError::InvalidMetadata);
    }
    validate_item_id(&item.id)?;
    validate_bounded_text(&item.title, MAX_TITLE_CHARS)?;
    item.category.validate()?;
    if let Some(ref code) = item.standard_code {
        validate_bounded_text(code, MAX_CODE_CHARS)?;
    }
    if let Some(ref sup) = item.superseded_by_id {
        validate_item_id(sup)?;
        if sup == &item.id {
            return Err(ProjectError::ProjectCycle);
        }
    }
    if let Some(ref dt) = item.published_date {
        let _ = parse_flexible_date_days(dt)?;
    }
    if let Some(ref dt) = item.effective_date {
        let _ = parse_flexible_date_days(dt)?;
    }
    if let Some(ref dt) = item.expiry_date {
        let _ = parse_flexible_date_days(dt)?;
    }
    for pref in &item.project_refs {
        validate_project_ref(pref)?;
    }
    Ok(())
}

fn validate_no_supersession_cycles(items: &[LibraryItem]) -> Result<(), ProjectError> {
    let next_map: HashMap<&str, Option<&str>> = items
        .iter()
        .map(|item| (item.id.as_str(), item.superseded_by_id.as_deref()))
        .collect();
    for item in items {
        let mut visited: HashSet<&str> = HashSet::new();
        let mut cursor = Some(item.id.as_str());
        while let Some(curr) = cursor {
            if !visited.insert(curr) {
                return Err(ProjectError::ProjectCycle);
            }
            cursor = next_map.get(curr).copied().flatten();
        }
    }
    Ok(())
}

fn validate_item_id(id: &str) -> Result<(), ProjectError> {
    if id.is_empty()
        || id.len() > 128
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(ProjectError::InvalidMetadata);
    }
    Ok(())
}

fn validate_bounded_text(value: &str, max_chars: usize) -> Result<&str, ProjectError> {
    let trimmed = value.trim();
    if value.chars().any(char::is_control)
        || trimmed.is_empty()
        || trimmed.chars().count() > max_chars
    {
        return Err(ProjectError::InvalidMetadata);
    }
    Ok(trimmed)
}

fn validate_note_text(value: &str) -> Result<String, ProjectError> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_NOTE_CHARS
        || value
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t')
    {
        return Err(ProjectError::InvalidMetadata);
    }
    Ok(trimmed.to_owned())
}

fn validate_non_empty_path_str(value: &str) -> Result<String, ProjectError> {
    let trimmed = value.trim();
    if trimmed.is_empty() || value.chars().any(char::is_control) {
        return Err(ProjectError::InvalidMetadata);
    }
    Ok(trimmed.to_owned())
}

fn validate_project_ref(pref: &ProjectReference) -> Result<(), ProjectError> {
    validate_bounded_text(&pref.project_id, MAX_CODE_CHARS)?;
    validate_bounded_text(&pref.record_id, MAX_CODE_CHARS)?;
    if let Some(ref name) = pref.project_name {
        validate_bounded_text(name, MAX_TITLE_CHARS)?;
    }
    if let Some(ref note) = pref.basis_note {
        validate_note_text(note)?;
    }
    Ok(())
}

fn normalize_tags(tags: Vec<String>) -> Result<Vec<String>, ProjectError> {
    let mut out = Vec::new();
    for tag in tags {
        let trimmed = validate_bounded_text(&tag, MAX_CATEGORY_CHARS)?.to_owned();
        if !out.contains(&trimmed) {
            out.push(trimmed);
        }
    }
    Ok(out)
}

fn recompute_referenced_project_count(item: &mut LibraryItem) {
    let distinct: HashSet<&str> = item
        .project_refs
        .iter()
        .map(|r| r.project_id.as_str())
        .collect();
    item.referenced_project_count = distinct.len();
}

fn validate_managed_root(managed_root: &Path) -> Result<PathBuf, ProjectError> {
    let meta = fs::symlink_metadata(managed_root)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(ProjectError::InvalidProject);
    }
    Ok(fs::canonicalize(managed_root)?)
}

fn build_managed_filename(item_id: &str, source_file: &Path) -> Result<String, ProjectError> {
    let raw_name = source_file
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or(ProjectError::InvalidName)?;
    validate_single_filename(raw_name)?;

    let prefix = format!("{item_id}__");
    let full = format!("{prefix}{raw_name}");
    let managed_name = if full.len() <= MAX_MANAGED_FILENAME_BYTES {
        full
    } else {
        // 保持扩展名并在 UTF-8 字符边界截断，避免超出文件系统 255 字节上限。
        let ext = Path::new(raw_name)
            .extension()
            .and_then(|e| e.to_str())
            .filter(|e| !e.is_empty() && e.len() <= 24)
            .map(|e| format!(".{e}"))
            .unwrap_or_default();
        let budget = MAX_MANAGED_FILENAME_BYTES.saturating_sub(prefix.len() + ext.len());
        let stem = Path::new(raw_name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("file");
        let mut truncated = String::new();
        for ch in stem.chars() {
            if truncated.len() + ch.len_utf8() > budget {
                break;
            }
            truncated.push(ch);
        }
        if truncated.is_empty() {
            truncated.push_str("file");
        }
        format!("{prefix}{truncated}{ext}")
    };

    validate_single_filename(&managed_name)?;
    Ok(managed_name)
}

fn validate_single_filename(name: &str) -> Result<(), ProjectError> {
    if name.is_empty()
        || name.len() > 255
        || name == "."
        || name == ".."
        || name.ends_with(' ')
        || name.ends_with('.')
        || name.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
    {
        return Err(ProjectError::InvalidName);
    }
    let mut components = Path::new(name).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(_)), None) => Ok(()),
        _ => Err(ProjectError::InvalidName),
    }
}

/// 严格校验 `managed_copy_path` 必须落在 `managed_root` 内部、无路径穿越、无符号链接逃逸，
/// 且绝不与 `source_path` 指向同一文件（防止硬链接或篡改路径误删来源文件）。
fn resolve_confined_managed_file(
    managed_root: &Path,
    managed_copy_path: &str,
    source_path: Option<&str>,
) -> Result<PathBuf, ProjectError> {
    if managed_copy_path.is_empty() || managed_copy_path.chars().any(char::is_control) {
        return Err(ProjectError::ReadOnly);
    }
    let canon_root = validate_managed_root(managed_root).map_err(|_| ProjectError::ReadOnly)?;
    let raw_path = Path::new(managed_copy_path);

    let relative_suffix: PathBuf = if raw_path.is_absolute() {
        if let Ok(stripped) = raw_path.strip_prefix(&canon_root) {
            stripped.to_path_buf()
        } else if let Ok(stripped) = raw_path.strip_prefix(managed_root) {
            stripped.to_path_buf()
        } else {
            return Err(ProjectError::ReadOnly);
        }
    } else {
        raw_path.to_path_buf()
    };

    let mut segments = Vec::new();
    for comp in relative_suffix.components() {
        match comp {
            Component::Normal(seg) => segments.push(seg.to_os_string()),
            Component::ParentDir
            | Component::RootDir
            | Component::Prefix(_)
            | Component::CurDir => {
                return Err(ProjectError::ReadOnly);
            }
        }
    }
    if segments.is_empty() {
        return Err(ProjectError::ReadOnly);
    }

    // 逐段验证父目录与目标文件均不含符号链接。
    let mut current = canon_root.clone();
    for (idx, seg) in segments.iter().enumerate() {
        current.push(seg);
        let is_last = idx + 1 == segments.len();
        match fs::symlink_metadata(&current) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(ProjectError::ReadOnly);
                }
                if !is_last && !meta.is_dir() {
                    return Err(ProjectError::ReadOnly);
                }
                if is_last && !meta.is_file() {
                    return Err(ProjectError::ReadOnly);
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound && is_last => {
                // 目标文件已缺失时仍确保父目录严格受控在 canon_root 内。
            }
            Err(_) => return Err(ProjectError::ReadOnly),
        }
    }

    let parent = current.parent().ok_or(ProjectError::ReadOnly)?;
    let canon_parent = fs::canonicalize(parent).map_err(|_| ProjectError::ReadOnly)?;
    if !canon_parent.starts_with(&canon_root) {
        return Err(ProjectError::ReadOnly);
    }

    // 额外防线：若目标与登记的 source_path 指向同一路径或同一底层文件，一律拒绝。
    if let Some(src_str) = source_path {
        let src_path = Path::new(src_str);
        if src_path == current {
            return Err(ProjectError::ReadOnly);
        }
        if let (Ok(canon_src), Ok(canon_cur)) =
            (fs::canonicalize(src_path), fs::canonicalize(&current))
        {
            if canon_src == canon_cur {
                return Err(ProjectError::ReadOnly);
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if let (Ok(src_meta), Ok(cur_meta)) = (
                    fs::symlink_metadata(&canon_src),
                    fs::symlink_metadata(&canon_cur),
                ) {
                    if src_meta.dev() == cur_meta.dev() && src_meta.ino() == cur_meta.ino() {
                        return Err(ProjectError::ReadOnly);
                    }
                }
            }
        }
    }

    Ok(current)
}

fn stream_copy_with_sha256(src: &mut File, dst: &mut File) -> io::Result<(u64, String)> {
    let mut hasher = Sha256::new();
    let mut buf = [0u8; COPY_BUFFER_SIZE];
    let mut total = 0u64;
    loop {
        let n = src.read(&mut buf)?;
        if n == 0 {
            break;
        }
        let chunk = &buf[..n];
        hasher.update(chunk);
        dst.write_all(chunk)?;
        total = total.saturating_add(n as u64);
    }
    dst.sync_all()?;
    Ok((total, hex_lower(&hasher.finalize())))
}

fn hash_reader_sha256(reader: &mut impl Read) -> io::Result<String> {
    let mut hasher = Sha256::new();
    let mut buf = [0u8; COPY_BUFFER_SIZE];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex_lower(&hasher.finalize()))
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

// --- 公历日期解析与换算（Howard Hinnant 算法，零外部依赖） ---

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

fn validate_ymd(year: i32, month: u32, day: u32) -> Result<(), ProjectError> {
    if !(1900..=9999).contains(&year) || !(1..=12).contains(&month) {
        return Err(ProjectError::InvalidMetadata);
    }
    let max_day = days_in_month(year, month);
    if day == 0 || day > max_day {
        return Err(ProjectError::InvalidMetadata);
    }
    Ok(())
}

fn parse_flexible_ymd(input: &str) -> Result<(i32, u32, u32), ProjectError> {
    let trimmed = input.trim();
    let bytes = trimmed.as_bytes();
    let (year, month, day) = if bytes.len() == 10 && bytes[4] == b'-' && bytes[7] == b'-' {
        (
            trimmed[0..4]
                .parse::<i32>()
                .map_err(|_| ProjectError::InvalidMetadata)?,
            trimmed[5..7]
                .parse::<u32>()
                .map_err(|_| ProjectError::InvalidMetadata)?,
            trimmed[8..10]
                .parse::<u32>()
                .map_err(|_| ProjectError::InvalidMetadata)?,
        )
    } else if bytes.len() == 8 && bytes.iter().all(u8::is_ascii_digit) {
        (
            trimmed[0..4]
                .parse::<i32>()
                .map_err(|_| ProjectError::InvalidMetadata)?,
            trimmed[4..6]
                .parse::<u32>()
                .map_err(|_| ProjectError::InvalidMetadata)?,
            trimmed[6..8]
                .parse::<u32>()
                .map_err(|_| ProjectError::InvalidMetadata)?,
        )
    } else {
        return Err(ProjectError::InvalidMetadata);
    };
    validate_ymd(year, month, day)?;
    Ok((year, month, day))
}

fn normalize_date_iso(input: &str) -> Result<String, ProjectError> {
    let (y, m, d) = parse_flexible_ymd(input)?;
    Ok(format!("{y:04}-{m:02}-{d:02}"))
}

fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - if month <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let d = i64::from(day);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn parse_flexible_date_days(input: &str) -> Result<i64, ProjectError> {
    let (y, m, d) = parse_flexible_ymd(input)?;
    Ok(days_from_civil(y, m, d))
}

/// 本机日历日，按查询时的时区取得，不把距纪元毫秒直接按 UTC 天数截断。
pub fn standards_today() -> Option<String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    local_date_ms(now.as_millis().try_into().ok()?)
}

/// Unix 毫秒对应的本机日历日，按事件所在日应用本地时区和夏令时。
pub fn local_date_ms(ms: u64) -> Option<String> {
    #[cfg(unix)]
    let (year, month, day) = {
        let now: libc::time_t = (ms / 1000).try_into().ok()?;
        let mut out = std::mem::MaybeUninit::<libc::tm>::uninit();
        // SAFETY: 栈上输入和输出在调用期间有效，仅在成功后读取已初始化的 tm。
        let tm = unsafe {
            if libc::localtime_r(&now, out.as_mut_ptr()).is_null() {
                return None;
            }
            out.assume_init()
        };
        (tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday)
    };
    #[cfg(windows)]
    let (year, month, day) = {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn FileTimeToSystemTime(time: *const u64, utc: *mut [u16; 8]) -> i32;
            fn SystemTimeToTzSpecificLocalTime(
                zone: *const std::ffi::c_void,
                utc: *const [u16; 8],
                local: *mut [u16; 8],
            ) -> i32;
        }
        let ticks = ms.checked_add(11_644_473_600_000)?.checked_mul(10_000)?;
        let mut utc = [0u16; 8];
        let mut out = [0u16; 8];
        // SAFETY: FILETIME 在 Windows 为两个小端 DWORD，SYSTEMTIME 为八个 WORD。
        unsafe {
            if FileTimeToSystemTime(&ticks, &mut utc) == 0
                || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut out) == 0
            {
                return None;
            }
        }
        (out[0], out[1], out[3])
    };
    #[cfg(any(unix, windows))]
    return Some(format!("{year:04}-{month:02}-{day:02}"));
    #[cfg(not(any(unix, windows)))]
    None
}

/// 工作台保存的规范日期为 ISO 格式，日期范围及日差沿用 G02 的公历换算。
pub fn standard_day(date: &str) -> Option<i64> {
    if date.len() != 10
        || !date.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        })
    {
        return None;
    }
    parse_flexible_date_days(date).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn fixture_library_item() -> Value {
        let doc: Value =
            serde_json::from_str(include_str!("../../../tests/library-knowledge-v1.json")).unwrap();
        doc["libraryItem"].clone()
    }

    #[test]
    fn aligns_strictly_with_library_knowledge_v1_contract() {
        let expected = fixture_library_item();
        let item = LibraryItem {
            version: LIBRARY_ITEM_VERSION,
            id: "11111111-1111-4111-8111-111111111111".to_owned(),
            scope: LibraryScope::Space,
            title: "民用建筑设计统一标准".to_owned(),
            category: LibraryCategory::Standard,
            storage_mode: StorageMode::Referenced,
            standard_code: Some("GB 50352-2019".to_owned()),
            validity: ValidityStatus::Active,
            superseded_by_id: None,
            referenced_project_count: 2,
            issuer: None,
            published_date: None,
            effective_date: None,
            expiry_date: None,
            managed_copy_path: None,
            managed_copy_sha256: None,
            source_path: None,
            tags: Vec::new(),
            notes: None,
            project_refs: Vec::new(),
            attachments: Vec::new(),
            custom_fields: BTreeMap::new(),
            version_label: None,
            origin_project_id: None,
        };

        assert_eq!(serde_json::to_value(&item).unwrap(), expected);
        let roundtrip: LibraryItem = serde_json::from_value(expected).unwrap();
        assert_eq!(roundtrip, item);
    }

    #[test]
    fn supports_all_ten_preset_categories_plus_custom_and_visibility() {
        let presets = LibraryCategory::presets();
        assert_eq!(presets.len(), 10);
        let serialized: Vec<Value> = presets
            .iter()
            .map(|c| serde_json::to_value(c).unwrap())
            .collect();
        assert_eq!(
            serialized,
            vec![
                json!("standard"),
                json!("regulation"),
                json!("contractTemplate"),
                json!("product"),
                json!("technology"),
                json!("designAsset"),
                json!("paper"),
                json!("finance"),
                json!("workTemplate"),
                json!("case"),
            ]
        );

        let mut store = LibraryStore::new();
        let custom = store.add_custom_category("幕墙节点图集").unwrap();
        assert_eq!(custom, LibraryCategory::Custom("幕墙节点图集".to_owned()));
        assert_eq!(
            serde_json::to_value(&custom).unwrap(),
            json!({ "custom": "幕墙节点图集" })
        );

        store.hide_category(LibraryCategory::Finance).unwrap();
        let visible = store.visible_categories();
        assert!(!visible.contains(&LibraryCategory::Finance));
        assert!(visible.contains(&custom));
        assert_eq!(visible.len(), 10);

        store.unhide_category(&LibraryCategory::Finance);
        assert_eq!(store.visible_categories().len(), 11);
    }

    #[test]
    fn register_referenced_item_defaults_to_referenced_and_unverified_without_touching_source() {
        let dir = tempfile::tempdir().unwrap();
        // 故意使用带有“现行”“废止”等诱导性关键词的文件名，验证绝不凭文件名推断效力！
        let active_named = dir.path().join("GB 50352-2019-现行有效.pdf");
        let repealed_named = dir.path().join("已废止-旧规范-REPEALED.pdf");
        fs::write(&active_named, b"source-active-bytes").unwrap();
        fs::write(&repealed_named, b"source-repealed-bytes").unwrap();

        let item1 = register_referenced_item(
            LibraryScope::Space,
            "GB 50352-2019-现行有效.pdf",
            LibraryCategory::Standard,
            Some(active_named.to_string_lossy().into_owned()),
        )
        .unwrap();
        let item2 = register_referenced_item(
            LibraryScope::Project,
            "已废止-旧规范-REPEALED.pdf",
            LibraryCategory::Regulation,
            Some(repealed_named.to_string_lossy().into_owned()),
        )
        .unwrap();

        assert_eq!(item1.storage_mode, StorageMode::Referenced);
        assert_eq!(item1.validity, ValidityStatus::Unverified);
        assert_eq!(item2.storage_mode, StorageMode::Referenced);
        assert_eq!(item2.validity, ValidityStatus::Unverified);
        assert_eq!(fs::read(&active_named).unwrap(), b"source-active-bytes");
        assert_eq!(fs::read(&repealed_named).unwrap(), b"source-repealed-bytes");
        // 源目录未多出任何额外文件
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn copy_to_managed_dir_is_exclusive_computes_sha256_and_isolates_from_source_edits() {
        let src_dir = tempfile::tempdir().unwrap();
        let managed_dir = tempfile::tempdir().unwrap();
        let source_file = src_dir.path().join("GB 50352-2019.pdf");
        let original_bytes = b"civil-building-unified-standard-2019-content";
        fs::write(&source_file, original_bytes).unwrap();

        let mut item = register_referenced_item(
            LibraryScope::Space,
            "民用建筑设计统一标准",
            LibraryCategory::Standard,
            Some(source_file.to_string_lossy().into_owned()),
        )
        .unwrap();

        let receipt = copy_to_managed_dir(&mut item, &source_file, managed_dir.path()).unwrap();
        assert_eq!(item.storage_mode, StorageMode::Managed);
        assert_eq!(
            item.managed_copy_path.as_deref(),
            Some(receipt.managed_copy_path.as_str())
        );
        assert_eq!(
            item.managed_copy_sha256.as_deref(),
            Some(receipt.sha256.as_str())
        );
        assert_eq!(receipt.size_bytes, original_bytes.len() as u64);
        assert_eq!(receipt.sha256.len(), 64);
        assert_eq!(fs::read(&source_file).unwrap(), original_bytes);
        assert_eq!(
            fs::read(&receipt.absolute_managed_path).unwrap(),
            original_bytes
        );
        assert!(verify_managed_copy(&item, managed_dir.path()).unwrap());

        // 排他落盘：重复复制到同一目标不得覆盖，必须返回 AlreadyExists
        let dup_err = copy_to_managed_dir(&mut item, &source_file, managed_dir.path()).unwrap_err();
        assert_eq!(dup_err, ProjectError::AlreadyExists);

        // 修改来源文件后，托管副本内容与 SHA-256 纹丝不动（G01：修改源不改托管件）
        fs::write(&source_file, b"externally-modified-source-v2").unwrap();
        assert_eq!(
            fs::read(&receipt.absolute_managed_path).unwrap(),
            original_bytes
        );
        assert!(verify_managed_copy(&item, managed_dir.path()).unwrap());
    }

    #[test]
    fn remove_record_separates_record_deletion_from_managed_copy_and_never_touches_source() {
        let src_dir = tempfile::tempdir().unwrap();
        let managed_dir = tempfile::tempdir().unwrap();
        let src_ref = src_dir.path().join("referenced.pdf");
        let src_keep = src_dir.path().join("managed_keep.pdf");
        let src_del = src_dir.path().join("managed_delete.pdf");
        fs::write(&src_ref, b"ref-source").unwrap();
        fs::write(&src_keep, b"keep-source").unwrap();
        fs::write(&src_del, b"delete-source").unwrap();

        let mut store = LibraryStore::with_managed_root(managed_dir.path().to_path_buf());

        // 1. 引用条目：即使传入 delete_managed_copy = true，也绝不删除来源文件
        let ref_item = store
            .register_referenced_item(RegisterReferencedInput {
                scope: LibraryScope::Project,
                title: "引用合同范本".to_owned(),
                category: Some(LibraryCategory::ContractTemplate),
                source_path: Some(src_ref.to_string_lossy().into_owned()),
                ..RegisterReferencedInput::default()
            })
            .unwrap();
        let r1 = store.remove_record(&ref_item.id, true).unwrap();
        assert!(!r1.deleted_managed_copy);
        assert!(r1.source_file_untouched);
        assert!(src_ref.exists());
        assert_eq!(fs::read(&src_ref).unwrap(), b"ref-source");

        // 2. 托管条目 + delete_managed_copy = false：移除记录但保留托管副本与来源文件
        let keep_item = store
            .register_referenced_item(RegisterReferencedInput {
                scope: LibraryScope::Space,
                title: "保留副本规范".to_owned(),
                category: Some(LibraryCategory::Standard),
                source_path: Some(src_keep.to_string_lossy().into_owned()),
                ..RegisterReferencedInput::default()
            })
            .unwrap();
        let keep_receipt = store
            .copy_to_managed_dir(&keep_item.id, &src_keep, managed_dir.path())
            .unwrap();
        let r2 = store.remove_record(&keep_item.id, false).unwrap();
        assert!(!r2.deleted_managed_copy);
        assert_eq!(
            r2.retained_managed_copy_path.as_deref(),
            Some(keep_receipt.managed_copy_path.as_str())
        );
        assert!(keep_receipt.absolute_managed_path.exists());
        assert!(src_keep.exists());

        // 3. 托管条目 + delete_managed_copy = true：仅删除托管目录内副本，来源文件纹丝不动
        let del_item = store
            .register_referenced_item(RegisterReferencedInput {
                scope: LibraryScope::Space,
                title: "删除副本规范".to_owned(),
                category: Some(LibraryCategory::Standard),
                source_path: Some(src_del.to_string_lossy().into_owned()),
                ..RegisterReferencedInput::default()
            })
            .unwrap();
        let del_receipt = store
            .copy_to_managed_dir(&del_item.id, &src_del, managed_dir.path())
            .unwrap();
        let r3 = store.remove_record(&del_item.id, true).unwrap();
        assert!(r3.deleted_managed_copy);
        assert!(r3.source_file_untouched);
        assert!(!del_receipt.absolute_managed_path.exists());
        assert!(src_del.exists());
        assert_eq!(fs::read(&src_del).unwrap(), b"delete-source");
    }

    #[test]
    fn remove_record_blocks_path_traversal_external_path_and_symlink_escape() {
        let external_dir = tempfile::tempdir().unwrap();
        let managed_dir = tempfile::tempdir().unwrap();
        let outside_file = external_dir.path().join("important_source.pdf");
        fs::write(&outside_file, b"must-never-be-deleted").unwrap();

        let mut store = LibraryStore::with_managed_root(managed_dir.path().to_path_buf());

        // 攻击样例 A：managed_copy_path 被篡改为指向外部绝对路径
        let mut item_abs = register_referenced_item(
            LibraryScope::Space,
            "越界绝对路径",
            LibraryCategory::Standard,
            Some(outside_file.to_string_lossy().into_owned()),
        )
        .unwrap();
        item_abs.storage_mode = StorageMode::Managed;
        item_abs.managed_copy_path = Some(outside_file.to_string_lossy().into_owned());
        let id_abs = item_abs.id.clone();
        store.insert_item(item_abs).unwrap();

        assert_eq!(
            store.remove_record(&id_abs, true).unwrap_err(),
            ProjectError::ReadOnly
        );
        assert!(outside_file.exists());
        assert!(store.get(&id_abs).is_some());

        // 攻击样例 B：managed_copy_path 含 .. 路径穿越
        let mut item_trav = register_referenced_item(
            LibraryScope::Space,
            "越界相对穿越",
            LibraryCategory::Standard,
            None,
        )
        .unwrap();
        item_trav.storage_mode = StorageMode::Managed;
        item_trav.managed_copy_path = Some("../important_source.pdf".to_owned());
        let id_trav = item_trav.id.clone();
        store.insert_item(item_trav).unwrap();

        assert_eq!(
            store.remove_record(&id_trav, true).unwrap_err(),
            ProjectError::ReadOnly
        );
        assert!(outside_file.exists());

        // 攻击样例 C：托管目录内符号链接指向外部文件
        #[cfg(unix)]
        {
            let link_name = "escape_link.pdf";
            let link_path = managed_dir.path().join(link_name);
            std::os::unix::fs::symlink(&outside_file, &link_path).unwrap();

            let mut item_sym = register_referenced_item(
                LibraryScope::Space,
                "符号链接逃逸",
                LibraryCategory::Standard,
                None,
            )
            .unwrap();
            item_sym.storage_mode = StorageMode::Managed;
            item_sym.managed_copy_path = Some(link_name.to_owned());
            let id_sym = item_sym.id.clone();
            store.insert_item(item_sym).unwrap();

            assert_eq!(
                store.remove_record(&id_sym, true).unwrap_err(),
                ProjectError::ReadOnly
            );
            assert!(outside_file.exists());
            assert!(link_path.symlink_metadata().is_ok());
        }
    }

    #[test]
    fn supersession_detects_self_and_indirect_cycles_and_resolves_chain() {
        let mut store = LibraryStore::new();
        let a = store
            .register_referenced_item(RegisterReferencedInput {
                scope: LibraryScope::Space,
                title: "标准 2005 版".to_owned(),
                standard_code: Some("GB 50352-2005".to_owned()),
                ..RegisterReferencedInput::default()
            })
            .unwrap();
        let b = store
            .register_referenced_item(RegisterReferencedInput {
                scope: LibraryScope::Space,
                title: "标准 2015 版".to_owned(),
                standard_code: Some("GB 50352-2015".to_owned()),
                ..RegisterReferencedInput::default()
            })
            .unwrap();
        let c = store
            .register_referenced_item(RegisterReferencedInput {
                scope: LibraryScope::Space,
                title: "标准 2019 版".to_owned(),
                standard_code: Some("GB 50352-2019".to_owned()),
                validity: Some(ValidityStatus::Active),
                ..RegisterReferencedInput::default()
            })
            .unwrap();

        // 自环阻断
        assert_eq!(
            store.set_superseded_by(&a.id, &a.id).unwrap_err(),
            ProjectError::ProjectCycle
        );

        // 正常多跳替代链 A -> B -> C
        store.set_superseded_by(&a.id, &b.id).unwrap();
        store.set_superseded_by(&b.id, &c.id).unwrap();

        assert_eq!(
            store.get(&a.id).unwrap().validity,
            ValidityStatus::Superseded
        );
        assert_eq!(
            store.get(&a.id).unwrap().superseded_by_id.as_deref(),
            Some(b.id.as_str())
        );
        assert_eq!(
            store.get(&b.id).unwrap().validity,
            ValidityStatus::Superseded
        );
        assert_eq!(store.get(&c.id).unwrap().validity, ValidityStatus::Active);

        // 直接环 B -> A 与间接环 C -> A 均返回 ProjectCycle 且不破坏已有链
        assert_eq!(
            store.set_superseded_by(&b.id, &a.id).unwrap_err(),
            ProjectError::ProjectCycle
        );
        assert_eq!(
            store.set_superseded_by(&c.id, &a.id).unwrap_err(),
            ProjectError::ProjectCycle
        );
        assert_eq!(store.get(&c.id).unwrap().validity, ValidityStatus::Active);
        assert_eq!(store.get(&c.id).unwrap().superseded_by_id, None);

        // 追踪完整替代链至最新现行标准
        assert_eq!(
            store.resolve_replacement_chain(&a.id),
            vec![a.id.clone(), b.id.clone(), c.id.clone()]
        );
        assert_eq!(
            store.resolve_replacement_chain(&b.id),
            vec![b.id.clone(), c.id.clone()]
        );
        assert_eq!(store.resolve_replacement_chain(&c.id), vec![c.id.clone()]);
        assert_eq!(store.latest_replacement(&a.id).unwrap().id, c.id);
    }

    #[test]
    fn impact_analysis_lists_projects_and_records_without_modifying_historical_basis() {
        let mut store = LibraryStore::new();
        let old_std = store
            .register_referenced_item(RegisterReferencedInput {
                scope: LibraryScope::Space,
                title: "民用建筑设计通则 2005".to_owned(),
                standard_code: Some("GB 50352-2005".to_owned()),
                validity: Some(ValidityStatus::Active),
                ..RegisterReferencedInput::default()
            })
            .unwrap();
        let new_std = store
            .register_referenced_item(RegisterReferencedInput {
                scope: LibraryScope::Space,
                title: "民用建筑设计统一标准 2019".to_owned(),
                standard_code: Some("GB 50352-2019".to_owned()),
                validity: Some(ValidityStatus::Active),
                ..RegisterReferencedInput::default()
            })
            .unwrap();

        let ref1 = ProjectReference {
            project_id: "proj-alpha".to_owned(),
            project_name: Some("一号住宅楼".to_owned()),
            record_id: "rec-plan-01".to_owned(),
            basis_note: Some("2018年报建依据".to_owned()),
        };
        let ref2 = ProjectReference {
            project_id: "proj-alpha".to_owned(),
            project_name: Some("一号住宅楼".to_owned()),
            record_id: "rec-plan-02".to_owned(),
            basis_note: Some("楼梯疏散核对".to_owned()),
        };
        let ref3 = ProjectReference {
            project_id: "proj-beta".to_owned(),
            project_name: Some("二号办公楼".to_owned()),
            record_id: "rec-review-09".to_owned(),
            basis_note: Some("一审设计说明".to_owned()),
        };

        store.add_project_ref(&old_std.id, ref1.clone()).unwrap();
        store.add_project_ref(&old_std.id, ref2.clone()).unwrap();
        store.add_project_ref(&old_std.id, ref3.clone()).unwrap();
        assert_eq!(store.get(&old_std.id).unwrap().referenced_project_count, 2);

        // 外部依赖检查（Q20）
        let deps = store.list_external_space_dependencies("proj-alpha");
        assert_eq!(deps.len(), 1);
        assert_eq!(deps[0].id, old_std.id);

        // 标为被替代
        store.set_superseded_by(&old_std.id, &new_std.id).unwrap();
        let report = store.impact_analysis(&old_std.id).unwrap();

        assert!(report.requires_review);
        assert!(report.historical_basis_preserved);
        assert_eq!(report.validity, ValidityStatus::Superseded);
        assert_eq!(
            report.latest_replacement_id.as_deref(),
            Some(new_std.id.as_str())
        );
        assert_eq!(report.affected_project_ids, vec!["proj-alpha", "proj-beta"]);
        assert_eq!(report.impacted_records.len(), 3);
        assert_eq!(report.impacted_records[0].record_id, "rec-plan-01");
        assert_eq!(report.impacted_records[1].record_id, "rec-plan-02");
        assert_eq!(report.impacted_records[2].record_id, "rec-review-09");

        // 严格核验：旧规范仍保有原有项目历史依据，新规范不会被擅自写入历史项目引用！
        assert_eq!(
            store.get(&old_std.id).unwrap().project_refs,
            vec![ref1, ref2, ref3]
        );
        assert!(store.get(&new_std.id).unwrap().project_refs.is_empty());
        assert_eq!(store.get(&new_std.id).unwrap().referenced_project_count, 0);
    }

    #[test]
    fn import_standards_catalog_json_updates_offline_preserves_refs_and_rejects_cycles() {
        let mut store = LibraryStore::new();
        let existing = store
            .register_referenced_item(RegisterReferencedInput {
                scope: LibraryScope::Space,
                title: "旧版消防规范".to_owned(),
                standard_code: Some("GB 50016-2006".to_owned()),
                ..RegisterReferencedInput::default()
            })
            .unwrap();
        store
            .add_project_ref(
                &existing.id,
                ProjectReference {
                    project_id: "proj-legacy".to_owned(),
                    project_name: None,
                    record_id: "rec-fire-1".to_owned(),
                    basis_note: Some("历史报建".to_owned()),
                },
            )
            .unwrap();

        let catalog_json = r#"{
            "version": 1,
            "sourceName": "2026离线国标目录",
            "entries": [
                {
                    "standardCode": "GB 50016-2006",
                    "title": "建筑设计防火规范（2006版）",
                    "issuer": "住房和城乡建设部",
                    "publishedDate": "2006-07-12",
                    "supersededByCode": "GB 50016-2014"
                },
                {
                    "standardCode": "GB 50016-2014",
                    "title": "建筑设计防火规范（2018年版）",
                    "issuer": "住房和城乡建设部",
                    "effectiveDate": "20181001",
                    "validity": "active"
                },
                {
                    "standardCode": "JGJ 99-2015",
                    "title": "高层民用建筑钢结构技术规程-现行有效"
                }
            ]
        }"#;

        let report = store
            .import_standards_catalog_json(catalog_json, LibraryScope::Space)
            .unwrap();
        assert_eq!(report.created_count, 2);
        assert_eq!(report.updated_count, 1);
        assert_eq!(report.linked_supersessions, 1);

        // 旧记录保留项目引用，且自动挂接替代链
        let updated_old = store.get(&existing.id).unwrap();
        assert_eq!(updated_old.validity, ValidityStatus::Superseded);
        assert_eq!(updated_old.referenced_project_count, 1);
        assert_eq!(updated_old.project_refs[0].record_id, "rec-fire-1");

        let latest = store.latest_replacement(&existing.id).unwrap();
        assert_eq!(latest.standard_code.as_deref(), Some("GB 50016-2014"));
        assert_eq!(latest.validity, ValidityStatus::Active);
        assert_eq!(latest.effective_date.as_deref(), Some("2018-10-01"));

        // 未显式声明 validity 的条目即便标题含“现行有效”也必须为 Unverified
        let jgj = store
            .items()
            .iter()
            .find(|i| i.standard_code.as_deref() == Some("JGJ 99-2015"))
            .unwrap();
        assert_eq!(jgj.validity, ValidityStatus::Unverified);

        // 含循环替代的离线目录必须整批拒绝（原子回滚）
        let before = store.clone();
        let cyclic_json = r#"{
            "version": 1,
            "entries": [
                { "standardCode": "CYC-1", "title": "环1", "supersededByCode": "CYC-2" },
                { "standardCode": "CYC-2", "title": "环2", "supersededByCode": "CYC-1" }
            ]
        }"#;
        assert_eq!(
            store
                .import_standards_catalog_json(cyclic_json, LibraryScope::Space)
                .unwrap_err(),
            ProjectError::ProjectCycle
        );
        assert_eq!(store, before);
    }

    #[test]
    fn upcoming_expirations_filters_window_boundaries_and_excludes_retired() {
        let mut store = LibraryStore::new();

        let exp_today = store
            .register_referenced_item(RegisterReferencedInput {
                scope: LibraryScope::Space,
                title: "今日到期规范".to_owned(),
                standard_code: Some("STD-TODAY".to_owned()),
                validity: Some(ValidityStatus::Active),
                expiry_date: Some("2026-12-01".to_owned()),
                ..RegisterReferencedInput::default()
            })
            .unwrap();
        let exp_mid = store
            .register_referenced_item(RegisterReferencedInput {
                scope: LibraryScope::Space,
                title: "半月到期规范".to_owned(),
                standard_code: Some("STD-15D".to_owned()),
                validity: Some(ValidityStatus::Active),
                expiry_date: Some("2026-12-16".to_owned()),
                ..RegisterReferencedInput::default()
            })
            .unwrap();
        let exp_edge = store
            .register_referenced_item(RegisterReferencedInput {
                scope: LibraryScope::Project,
                title: "边界30天到期".to_owned(),
                standard_code: Some("STD-30D".to_owned()),
                validity: Some(ValidityStatus::Unverified),
                expiry_date: Some("2026-12-31".to_owned()),
                ..RegisterReferencedInput::default()
            })
            .unwrap();
        // 超出窗口（31天）
        store
            .register_referenced_item(RegisterReferencedInput {
                scope: LibraryScope::Space,
                title: "明年到期".to_owned(),
                validity: Some(ValidityStatus::Active),
                expiry_date: Some("2027-01-01".to_owned()),
                ..RegisterReferencedInput::default()
            })
            .unwrap();
        // 已废止不进入临期提醒
        store
            .register_referenced_item(RegisterReferencedInput {
                scope: LibraryScope::Space,
                title: "已废止规范".to_owned(),
                validity: Some(ValidityStatus::Repealed),
                expiry_date: Some("2026-12-10".to_owned()),
                ..RegisterReferencedInput::default()
            })
            .unwrap();
        // 已过期但仍标为 Active（进入 overdue_expirations 而非 upcoming）
        let overdue = store
            .register_referenced_item(RegisterReferencedInput {
                scope: LibraryScope::Space,
                title: "逾期未核销规范".to_owned(),
                validity: Some(ValidityStatus::Active),
                expiry_date: Some("2026-11-20".to_owned()),
                ..RegisterReferencedInput::default()
            })
            .unwrap();

        let reminders = store.upcoming_expirations("20261201", 30).unwrap();
        assert_eq!(reminders.len(), 3);
        assert_eq!(reminders[0].item_id, exp_today.id);
        assert_eq!(reminders[0].days_until_expiry, 0);
        assert_eq!(reminders[1].item_id, exp_mid.id);
        assert_eq!(reminders[1].days_until_expiry, 15);
        assert_eq!(reminders[2].item_id, exp_edge.id);
        assert_eq!(reminders[2].days_until_expiry, 30);

        // 也兼容 ISO 日期格式输入
        assert_eq!(
            store.upcoming_expirations("2026-12-01", 30).unwrap(),
            reminders
        );

        let overdue_list = store.overdue_expirations("20261201").unwrap();
        assert_eq!(overdue_list.len(), 1);
        assert_eq!(overdue_list[0].item_id, overdue.id);
        assert_eq!(overdue_list[0].days_until_expiry, -11);

        // 非法日期被拒绝
        assert_eq!(
            store.upcoming_expirations("20260229", 30).unwrap_err(),
            ProjectError::InvalidMetadata
        );
    }

    #[test]
    fn promote_to_space_and_store_json_roundtrip_preserve_provenance_and_reject_newer_version() {
        let mut store = LibraryStore::new();
        let item = store
            .register_referenced_item(RegisterReferencedInput {
                scope: LibraryScope::Project,
                title: "项目沉淀技术标准".to_owned(),
                category: Some(LibraryCategory::Technology),
                tags: vec!["抗震".to_owned(), "高层".to_owned()],
                ..RegisterReferencedInput::default()
            })
            .unwrap();

        store
            .promote_to_space(&item.id, Some("proj-origin".to_owned()))
            .unwrap();
        let promoted = store.get(&item.id).unwrap();
        assert_eq!(promoted.scope, LibraryScope::Space);
        assert_eq!(promoted.origin_project_id.as_deref(), Some("proj-origin"));
        assert_eq!(promoted.tags, vec!["抗震", "高层"]);

        let encoded = store.to_json().unwrap();
        let decoded = LibraryStore::from_json(&encoded).unwrap();
        assert_eq!(decoded, store);

        assert_eq!(
            LibraryStore::from_json(r#"{"version": 99, "items": []}"#).unwrap_err(),
            ProjectError::NewerFormat
        );

        // 反序列化含间接替代环的 JSON 时必须拦截
        let cyclic_store_json = r#"{
            "version": 1,
            "items": [
                {
                    "version": 1, "id": "std-a", "scope": "space", "title": "A",
                    "category": "standard", "storageMode": "referenced",
                    "standardCode": "A-1", "validity": "superseded",
                    "supersededById": "std-b", "referencedProjectCount": 0
                },
                {
                    "version": 1, "id": "std-b", "scope": "space", "title": "B",
                    "category": "standard", "storageMode": "referenced",
                    "standardCode": "B-1", "validity": "superseded",
                    "supersededById": "std-a", "referencedProjectCount": 0
                }
            ]
        }"#;
        assert_eq!(
            LibraryStore::from_json(cyclic_store_json).unwrap_err(),
            ProjectError::ProjectCycle
        );
    }

    #[test]
    fn rejects_symlink_source_missing_managed_root_and_hardlink_deletion() {
        let external_dir = tempfile::tempdir().unwrap();
        let managed_dir = tempfile::tempdir().unwrap();
        let real_source = external_dir.path().join("origin.pdf");
        fs::write(&real_source, b"origin-data").unwrap();

        #[cfg(unix)]
        {
            // 拒绝复制符号链接来源文件
            let sym_source = external_dir.path().join("link_origin.pdf");
            std::os::unix::fs::symlink(&real_source, &sym_source).unwrap();
            let mut item = register_referenced_item(
                LibraryScope::Space,
                "符号链接测试",
                LibraryCategory::Standard,
                None,
            )
            .unwrap();
            assert_eq!(
                copy_to_managed_dir(&mut item, &sym_source, managed_dir.path()).unwrap_err(),
                ProjectError::InvalidMetadata
            );
            assert_eq!(item.storage_mode, StorageMode::Referenced);

            // 若托管目录内伪造了指向来源文件的硬链接，删除托管副本必须拒绝以保护来源文件
            let hardlink_name = "hl_copy.pdf";
            let hardlink_path = managed_dir.path().join(hardlink_name);
            if fs::hard_link(&real_source, &hardlink_path).is_ok() {
                let mut store = LibraryStore::with_managed_root(managed_dir.path().to_path_buf());
                let mut hl_item = register_referenced_item(
                    LibraryScope::Space,
                    "硬链接防误删",
                    LibraryCategory::Standard,
                    Some(real_source.to_string_lossy().into_owned()),
                )
                .unwrap();
                hl_item.storage_mode = StorageMode::Managed;
                hl_item.managed_copy_path = Some(hardlink_name.to_owned());
                let hl_id = hl_item.id.clone();
                store.insert_item(hl_item).unwrap();

                assert_eq!(
                    store.remove_record(&hl_id, true).unwrap_err(),
                    ProjectError::ReadOnly
                );
                assert!(real_source.exists());
            }
        }

        // 未配置 managed_root 时拒绝删除托管副本（不静默删记录）
        let mut no_root_store = LibraryStore::new();
        let mut managed_item = register_referenced_item(
            LibraryScope::Space,
            "无托管根目录校验",
            LibraryCategory::Standard,
            None,
        )
        .unwrap();
        let _ = copy_to_managed_dir(&mut managed_item, &real_source, managed_dir.path()).unwrap();
        let mid = managed_item.id.clone();
        no_root_store.insert_item(managed_item).unwrap();
        assert_eq!(
            no_root_store.remove_record(&mid, true).unwrap_err(),
            ProjectError::ReadOnly
        );
        assert!(no_root_store.get(&mid).is_some());
    }

    #[test]
    fn manual_validity_metadata_update_validates_dates_and_status_transitions() {
        let mut store = LibraryStore::new();
        let item = store
            .register_referenced_item(RegisterReferencedInput {
                scope: LibraryScope::Space,
                title: "结构荷载规范".to_owned(),
                ..RegisterReferencedInput::default()
            })
            .unwrap();
        assert_eq!(item.validity, ValidityStatus::Unverified);

        let updated = store
            .update_validity_metadata(
                &item.id,
                ValidityMetadataUpdate {
                    standard_code: Some(Some("GB 50009-2012".to_owned())),
                    issuer: Some(Some("住房和城乡建设部".to_owned())),
                    published_date: Some(Some("20120528".to_owned())),
                    effective_date: Some(Some("2012-10-01".to_owned())),
                    expiry_date: Some(Some("2028-02-29".to_owned())),
                    validity: Some(ValidityStatus::Active),
                    notes: Some(Some("人工核验现行有效".to_owned())),
                },
            )
            .unwrap();
        assert_eq!(updated.standard_code.as_deref(), Some("GB 50009-2012"));
        assert_eq!(updated.published_date.as_deref(), Some("2012-05-28"));
        assert_eq!(updated.effective_date.as_deref(), Some("2012-10-01"));
        assert_eq!(updated.expiry_date.as_deref(), Some("2028-02-29"));
        assert_eq!(updated.validity, ValidityStatus::Active);

        // 非法日期被拒绝且不污染原值
        assert_eq!(
            store
                .update_validity_metadata(
                    &item.id,
                    ValidityMetadataUpdate {
                        expiry_date: Some(Some("2027-02-29".to_owned())),
                        ..ValidityMetadataUpdate::default()
                    },
                )
                .unwrap_err(),
            ProjectError::InvalidMetadata
        );
        assert_eq!(
            store.get(&item.id).unwrap().expiry_date.as_deref(),
            Some("2028-02-29")
        );
    }
}
