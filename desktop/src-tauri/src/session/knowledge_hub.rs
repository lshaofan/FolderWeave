//! Wave 6 资料库与知识库中心（G01–G09）宿主会话接入。
//!
//! 严格遵循织档离线安全与隔离边界：
//! - 所有接口先校验会话有效性与工作空间归属，按工作空间独立原子持久化于 `suite-state/{space_id}-knowledge.json`；
//! - 接受空或工作台 `cursor`，无需先选定目录即可直接从工作台进入资料库与知识库；
//! - 写操作严格遵守 `AccessMode::ReadOnly`（及临时副本只读态）；
//! - 资料库默认引用模式、绝不凭文件名推断规范效力，未显式指定时默认 `unverified`；
//! - 知识页历史恢复强制先留底再恢复，保持 `autoSaveCurrent = true`、`autoBackupEnabled = false`；
//! - 外部 Markdown 默认只读、保护 `.git` / `.obsidian` / `.vscode` / `.logseq`、启用编辑前强制确认冲突检查；
//! - 整库导出经 `weave_app::knowledge::export` 真实排他核验，强制 `excludePrivate = true`、`overwroteExisting = false`。

use super::*;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    time::{SystemTime, UNIX_EPOCH},
};
use weave_app::{
    knowledge::{
        blocks::{Block, KnowledgePage, KnowledgeScope},
        export::{
            export_knowledge_bundle_exclusive, export_page_html, preview_export_lossy_conversions,
            ExportAttachment, KnowledgeExportFormat, KNOWLEDGE_EXPORT_VERSION,
        },
        external_md::{
            ExternalMarkdownConfig, ALWAYS_PROTECTED_CONFIG_DIRS, EXTERNAL_MARKDOWN_VERSION,
        },
        graph_links::sync_page_link_counts,
        history::{KnowledgeHistoryStore, VersionKind},
    },
    library::{
        LibraryCategory, LibraryItem, LibraryScope, LibraryStore, RegisterReferencedInput,
        StorageMode, ValidityStatus, LIBRARY_ITEM_VERSION,
    },
    output_guard::Visibility,
    workspace::AccessMode,
};

const KNOWLEDGE_STATE_VERSION: u32 = 1;
const DEFAULT_KNOWLEDGE_PAGE_ID: &str = "knowledge-workspace-index";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireLibraryItemList {
    pub version: u32,
    pub items: Vec<LibraryItem>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireRegisterLibraryItemInput {
    #[serde(default)]
    pub version: Option<u32>,
    #[serde(default)]
    pub scope: Option<LibraryScope>,
    pub title: String,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub storage_mode: Option<StorageMode>,
    #[serde(default)]
    pub standard_code: Option<String>,
    #[serde(default)]
    pub validity: Option<ValidityStatus>,
    #[serde(default)]
    pub superseded_by_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireExternalMarkdownStatus {
    pub version: u32,
    pub read_only_by_default: bool,
    pub edit_enabled: bool,
    pub protected_config_dirs: Vec<String>,
    pub conflict_detected: bool,
    pub conflict_check_required: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireKnowledgeExportOptions {
    #[serde(default)]
    pub version: Option<u32>,
    #[serde(default)]
    pub format: Option<KnowledgeExportFormat>,
    #[serde(default)]
    pub include_attachments: Option<bool>,
    #[serde(default)]
    pub rewrite_relative_links: Option<bool>,
    #[serde(default)]
    pub exclude_private: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireKnowledgeExportResult {
    pub version: u32,
    pub format: KnowledgeExportFormat,
    pub page_count: usize,
    pub attachment_count: usize,
    pub relative_links_rewritten: bool,
    pub lossy_conversions: Vec<String>,
    pub exclude_private: bool,
    pub overwrote_existing: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedKnowledgeState {
    version: u32,
    library: LibraryStore,
    history: KnowledgeHistoryStore,
    default_page_id: String,
    page_ids: Vec<String>,
    external_markdown: ExternalMarkdownConfig,
}

struct DirCleanupGuard(PathBuf);

impl Drop for DirCleanupGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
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

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(1_700_000_000_000)
}

fn canonical_protected_dirs(extra: &[String]) -> Vec<String> {
    let mut dirs: Vec<String> = ALWAYS_PROTECTED_CONFIG_DIRS
        .iter()
        .map(|d| (*d).to_owned())
        .collect();
    for dir in extra {
        let trimmed = dir.trim();
        if !trimmed.is_empty()
            && !dirs
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(trimmed))
        {
            dirs.push(trimmed.to_owned());
        }
    }
    dirs
}

fn default_external_markdown_config() -> ExternalMarkdownConfig {
    ExternalMarkdownConfig {
        version: EXTERNAL_MARKDOWN_VERSION,
        read_only_by_default: true,
        edit_enabled: false,
        protected_config_dirs: canonical_protected_dirs(&[]),
        conflict_detected: false,
    }
}

fn to_wire_external_status(config: &ExternalMarkdownConfig) -> WireExternalMarkdownStatus {
    WireExternalMarkdownStatus {
        version: EXTERNAL_MARKDOWN_VERSION,
        read_only_by_default: true,
        edit_enabled: config.edit_enabled,
        protected_config_dirs: canonical_protected_dirs(&config.protected_config_dirs),
        conflict_detected: config.conflict_detected,
        conflict_check_required: true,
    }
}

fn parse_library_category(raw: Option<&str>) -> Result<LibraryCategory> {
    let Some(value) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(LibraryCategory::Standard);
    };
    let category = match value {
        "standard" => LibraryCategory::Standard,
        "regulation" => LibraryCategory::Regulation,
        "contractTemplate" => LibraryCategory::ContractTemplate,
        "product" => LibraryCategory::Product,
        "technology" => LibraryCategory::Technology,
        "designAsset" => LibraryCategory::DesignAsset,
        "paper" => LibraryCategory::Paper,
        "finance" => LibraryCategory::Finance,
        "workTemplate" => LibraryCategory::WorkTemplate,
        "case" => LibraryCategory::Case,
        custom => LibraryCategory::Custom(custom.to_owned()),
    };
    category.validate()?;
    Ok(category)
}

fn atomic_write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let payload = serde_json::to_vec_pretty(value).map_err(|_| WorkspaceError::StorageError)?;
    let parent = path.parent().ok_or(WorkspaceError::StorageError)?;
    fs::create_dir_all(parent).map_err(|_| WorkspaceError::StorageError)?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("knowledge.json");
    let tmp_path = parent.join(format!(".{file_name}.{}.tmp", Uuid::new_v4()));
    {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
            .map_err(|_| WorkspaceError::StorageError)?;
        if file
            .write_all(&payload)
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

impl PersistedKnowledgeState {
    fn new_seeded() -> Self {
        let mut history = KnowledgeHistoryStore::new();
        let starter = KnowledgePage::new(
            DEFAULT_KNOWLEDGE_PAGE_ID,
            KnowledgeScope::Space,
            "工作空间知识索引",
            vec![
                Block::heading("b1", 1, "工作空间知识索引"),
                Block::paragraph(
                    "b2",
                    "在此整理项目规范、审查要点与双链参考；恢复历史版本前会自动留底。",
                ),
                Block::toggle(
                    "b3",
                    "导出与版本策略说明",
                    vec![Block::paragraph(
                        "b3-p1",
                        "当前编辑默认自动保存，项目周期自动备份默认保持关闭。",
                    )],
                ),
            ],
        );
        let _ = history.register_page(starter, 1_700_000_000_000);
        Self {
            version: KNOWLEDGE_STATE_VERSION,
            library: LibraryStore::new(),
            history,
            default_page_id: DEFAULT_KNOWLEDGE_PAGE_ID.to_owned(),
            page_ids: vec![DEFAULT_KNOWLEDGE_PAGE_ID.to_owned()],
            external_markdown: default_external_markdown_config(),
        }
    }

    fn normalized(mut self) -> Self {
        self.version = KNOWLEDGE_STATE_VERSION;
        self.history.auto_save_current = true;
        self.history.auto_backup_enabled = false;
        self.external_markdown.version = EXTERNAL_MARKDOWN_VERSION;
        self.external_markdown.read_only_by_default = true;
        self.external_markdown.protected_config_dirs =
            canonical_protected_dirs(&self.external_markdown.protected_config_dirs);
        if self.default_page_id.trim().is_empty()
            || self.history.get_page(&self.default_page_id).is_none()
        {
            let fallback = PersistedKnowledgeState::new_seeded();
            if let Some(page) = fallback
                .history
                .get_page(DEFAULT_KNOWLEDGE_PAGE_ID)
                .cloned()
            {
                let _ = self.history.register_page(page, 1_700_000_000_000);
            }
            self.default_page_id = DEFAULT_KNOWLEDGE_PAGE_ID.to_owned();
            if !self
                .page_ids
                .iter()
                .any(|id| id == DEFAULT_KNOWLEDGE_PAGE_ID)
            {
                self.page_ids.push(DEFAULT_KNOWLEDGE_PAGE_ID.to_owned());
            }
        }
        self
    }

    fn collect_synced_pages(&self) -> Vec<KnowledgePage> {
        let mut pages: Vec<KnowledgePage> = self
            .page_ids
            .iter()
            .filter_map(|id| self.history.get_page(id).cloned())
            .collect();
        if pages.is_empty() {
            if let Some(default_page) = self.history.get_page(&self.default_page_id).cloned() {
                pages.push(default_page);
            }
        }
        sync_page_link_counts(&mut pages);
        for page in &mut pages {
            page.version = 1;
            page.auto_save_current = true;
            page.auto_backup_enabled = false;
        }
        pages
    }
}

impl Desktop {
    fn knowledge_state_path(&self, space_id: &str) -> PathBuf {
        self.root
            .join("suite-state")
            .join(format!("{}-knowledge.json", sanitize_space_id(space_id)))
    }

    fn load_knowledge_state(&self, space_id: &str) -> Result<PersistedKnowledgeState> {
        let path = self.knowledge_state_path(space_id);
        match fs::read_to_string(&path) {
            Ok(raw) => {
                #[derive(Deserialize)]
                struct Header {
                    version: u32,
                }
                let header: Header =
                    serde_json::from_str(&raw).map_err(|_| WorkspaceError::StorageError)?;
                if header.version > KNOWLEDGE_STATE_VERSION {
                    return Err(WorkspaceError::NewerFormat.into());
                }
                let parsed: PersistedKnowledgeState =
                    serde_json::from_str(&raw).map_err(|_| WorkspaceError::StorageError)?;
                Ok(parsed.normalized())
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                Ok(PersistedKnowledgeState::new_seeded())
            }
            Err(_) => Err(WorkspaceError::StorageError.into()),
        }
    }

    fn save_knowledge_state(&self, space_id: &str, state: &PersistedKnowledgeState) -> Result<()> {
        let path = self.knowledge_state_path(space_id);
        atomic_write_json(&path, state)
    }

    fn ensure_knowledge_writable(
        &self,
        inner: &mut Inner,
        mode: AccessMode,
        cursor: &str,
    ) -> Result<()> {
        if mode == AccessMode::ReadOnly {
            return Err(WorkspaceError::ReadOnly.into());
        }
        let trimmed = cursor.trim();
        if !trimmed.is_empty() {
            if let Ok(window) = inner.window(&self.label) {
                if let Some(tab) = window.tabs.iter().find(|t| t.page.cursor == trimmed) {
                    if tab.page.identity.is_some() {
                        return Err(ProjectError::ReadOnly.into());
                    }
                }
            }
        }
        Ok(())
    }

    pub fn knowledge_library_list(
        &self,
        session: &str,
        cursor: &str,
        scope: Option<LibraryScope>,
    ) -> Result<WireLibraryItemList> {
        let _ = cursor;
        let mut inner = self.active(session)?;
        let space_id = inner.store()?.current()?.active_id;
        let state = self.load_knowledge_state(&space_id)?;
        let items = match scope {
            Some(target_scope) => state
                .library
                .list_by_scope(target_scope)
                .into_iter()
                .cloned()
                .collect(),
            None => state.library.items().to_vec(),
        };
        Ok(WireLibraryItemList {
            version: LIBRARY_ITEM_VERSION,
            items,
        })
    }

    pub fn knowledge_library_register(
        &self,
        session: &str,
        cursor: &str,
        input: WireRegisterLibraryItemInput,
    ) -> Result<LibraryItem> {
        let mut inner = self.active(session)?;
        let view = inner.store()?.current()?;
        self.ensure_knowledge_writable(&mut inner, view.mode, cursor)?;

        let trimmed_title = input.title.trim();
        if trimmed_title.is_empty()
            || trimmed_title.chars().count() > 200
            || trimmed_title.chars().any(char::is_control)
        {
            return Err(Error::Query {
                code: "INVALID_LIBRARY_TITLE",
            });
        }

        let category = parse_library_category(input.category.as_deref())?;
        let standard_code = input
            .standard_code
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let superseded_by_id = input
            .superseded_by_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);

        let mut state = self.load_knowledge_state(&view.active_id)?;
        let created = state
            .library
            .register_referenced_item(RegisterReferencedInput {
                scope: input.scope.unwrap_or(LibraryScope::Space),
                title: trimmed_title.to_owned(),
                category: Some(category),
                standard_code,
                // 严禁凭文件名推断规范效力；未显式传入时默认落为 Unverified。
                validity: input.validity,
                ..RegisterReferencedInput::default()
            })?;

        let created_id = created.id.clone();

        // 默认引用模式（StorageMode::Referenced）；仅显式选择时标记托管模式元数据，绝不触碰外部原件。
        if input.storage_mode == Some(StorageMode::Managed) {
            if let Some(item) = state.library.get_mut(&created_id) {
                item.storage_mode = StorageMode::Managed;
            }
        }

        if let Some(sup_ref) = superseded_by_id {
            if sup_ref == created_id {
                return Err(Error::Query {
                    code: "CIRCULAR_SUPERSEDED",
                });
            }
            if state.library.get(&sup_ref).is_some() {
                state
                    .library
                    .set_superseded_by(&created_id, &sup_ref)
                    .map_err(|err| match err {
                        ProjectError::ProjectCycle => Error::Query {
                            code: "CIRCULAR_SUPERSEDED",
                        },
                        other => Error::Project(other),
                    })?;
            } else {
                if sup_ref.chars().count() > 120 || sup_ref.chars().any(char::is_control) {
                    return Err(ProjectError::InvalidMetadata.into());
                }
                if let Some(item) = state.library.get_mut(&created_id) {
                    item.superseded_by_id = Some(sup_ref);
                }
            }
        }

        let final_item = state
            .library
            .get(&created_id)
            .cloned()
            .ok_or(WorkspaceError::StorageError)?;
        self.save_knowledge_state(&view.active_id, &state)?;
        Ok(final_item)
    }

    pub fn knowledge_page_read(
        &self,
        session: &str,
        cursor: &str,
        page_id: Option<&str>,
    ) -> Result<KnowledgePage> {
        let _ = cursor;
        let mut inner = self.active(session)?;
        let space_id = inner.store()?.current()?.active_id;
        let state = self.load_knowledge_state(&space_id)?;
        let pages = state.collect_synced_pages();
        let target_id = page_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&state.default_page_id);
        pages
            .into_iter()
            .find(|page| page.id == target_id)
            .ok_or_else(|| ProjectError::NoRecovery.into())
    }

    pub fn knowledge_version_restore(
        &self,
        session: &str,
        cursor: &str,
        page_id: &str,
        version_id: Option<&str>,
        backup_current: bool,
    ) -> Result<KnowledgePage> {
        let mut inner = self.active(session)?;
        let view = inner.store()?.current()?;
        self.ensure_knowledge_writable(&mut inner, view.mode, cursor)?;

        let trimmed_page_id = page_id.trim();
        if trimmed_page_id.is_empty() || trimmed_page_id.chars().any(char::is_control) {
            return Err(Error::Query {
                code: "INVALID_PAGE_ID",
            });
        }
        // G05 强制红线：无论调用参数如何，恢复前必须先留底当前正文，绝不跳过留底。
        let _ = backup_current;

        let mut state = self.load_knowledge_state(&view.active_id)?;
        let versions = state.history.list_versions(trimmed_page_id);
        if versions.is_empty() {
            return Err(ProjectError::NoRecovery.into());
        }

        let target_version_id = match version_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(requested) => versions
                .iter()
                .find(|v| v.id == requested || v.name.as_deref() == Some(requested))
                .map(|v| v.id.clone())
                .ok_or(ProjectError::NoRecovery)?,
            None => versions
                .iter()
                .rev()
                .find(|v| v.kind == VersionKind::Named)
                .map(|v| v.id.clone())
                .unwrap_or_else(|| {
                    if versions.len() >= 2 {
                        versions[versions.len() - 2].id.clone()
                    } else {
                        versions[0].id.clone()
                    }
                }),
        };

        let _outcome =
            state
                .history
                .restore_version(trimmed_page_id, &target_version_id, now_ms())?;
        state.history.auto_save_current = true;
        state.history.auto_backup_enabled = false;
        self.save_knowledge_state(&view.active_id, &state)?;

        let pages = state.collect_synced_pages();
        pages
            .into_iter()
            .find(|page| page.id == trimmed_page_id)
            .ok_or_else(|| WorkspaceError::StorageError.into())
    }

    pub fn knowledge_external_markdown_status(
        &self,
        session: &str,
        cursor: &str,
    ) -> Result<WireExternalMarkdownStatus> {
        let _ = cursor;
        let mut inner = self.active(session)?;
        let space_id = inner.store()?.current()?.active_id;
        let state = self.load_knowledge_state(&space_id)?;
        Ok(to_wire_external_status(&state.external_markdown))
    }

    pub fn knowledge_external_markdown_toggle_edit(
        &self,
        session: &str,
        cursor: &str,
        enabled: bool,
        acknowledge_conflict_check: bool,
    ) -> Result<WireExternalMarkdownStatus> {
        let mut inner = self.active(session)?;
        let view = inner.store()?.current()?;
        self.ensure_knowledge_writable(&mut inner, view.mode, cursor)?;

        if enabled && !acknowledge_conflict_check {
            return Err(Error::Query {
                code: "CONFLICT_CHECK_REQUIRED",
            });
        }

        let mut state = self.load_knowledge_state(&view.active_id)?;
        if enabled {
            state.external_markdown.enable_editing();
        } else {
            state.external_markdown.disable_editing();
        }
        state.external_markdown.read_only_by_default = true;
        state.external_markdown.protected_config_dirs =
            canonical_protected_dirs(&state.external_markdown.protected_config_dirs);

        self.save_knowledge_state(&view.active_id, &state)?;
        Ok(to_wire_external_status(&state.external_markdown))
    }

    pub fn knowledge_bundle_export(
        &self,
        session: &str,
        cursor: &str,
        options: WireKnowledgeExportOptions,
    ) -> Result<WireKnowledgeExportResult> {
        let _ = cursor;
        let mut inner = self.active(session)?;
        let space_id = inner.store()?.current()?.active_id;
        let state = self.load_knowledge_state(&space_id)?;
        let pages = state.collect_synced_pages();

        let format = options
            .format
            .unwrap_or(KnowledgeExportFormat::MarkdownBundle);
        let include_attachments = options.include_attachments.unwrap_or(true);
        let rewrite_relative_links = options.rewrite_relative_links.unwrap_or(true);
        if options.exclude_private == Some(false) {
            return Err(ProjectError::ReadOnly.into());
        }

        let attachments: Vec<ExportAttachment> = if include_attachments {
            collect_declared_attachments(&pages)
        } else {
            Vec::new()
        };

        let staging_parent = self.root.join("suite-state").join("export-staging");
        fs::create_dir_all(&staging_parent).map_err(|_| WorkspaceError::StorageError)?;
        let canonical_parent =
            fs::canonicalize(&staging_parent).map_err(|_| WorkspaceError::StorageError)?;
        let bundle_dir = canonical_parent.join(format!("bundle-{}", Uuid::new_v4()));
        let _cleanup = DirCleanupGuard(bundle_dir.clone());

        // 通过核心排他导出执行真实层级写盘、私密过滤、相对链接重写与完整性校验（overwrote_existing = false）。
        let exported = export_knowledge_bundle_exclusive(&pages, &attachments, &bundle_dir)?;

        if format == KnowledgeExportFormat::Html {
            for page in &pages {
                if page.authorized && page.visibility != Visibility::Private {
                    let _ = export_page_html(page)?;
                }
            }
        }

        let mut lossy_conversions = exported.lossy_conversions;
        for note in preview_export_lossy_conversions(&pages, format) {
            if !lossy_conversions.contains(&note) {
                lossy_conversions.push(note);
            }
        }

        Ok(WireKnowledgeExportResult {
            version: KNOWLEDGE_EXPORT_VERSION,
            format,
            page_count: exported.page_count,
            attachment_count: if include_attachments {
                exported.attachment_count
            } else {
                0
            },
            relative_links_rewritten: if rewrite_relative_links {
                exported.relative_links_rewritten
            } else {
                false
            },
            lossy_conversions,
            exclude_private: true,
            overwrote_existing: false,
        })
    }
}

fn collect_declared_attachments(pages: &[KnowledgePage]) -> Vec<ExportAttachment> {
    let mut results = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for page in pages {
        if !page.authorized || page.visibility == Visibility::Private {
            continue;
        }
        collect_attachments_from_blocks(&page.blocks, &mut seen, &mut results);
    }
    results
}

fn collect_attachments_from_blocks(
    blocks: &[Block],
    seen: &mut std::collections::HashSet<String>,
    out: &mut Vec<ExportAttachment>,
) {
    for block in blocks {
        if let Some(name) = block.attachment_name.as_deref() {
            let trimmed = name.trim();
            if !trimmed.is_empty() && seen.insert(trimmed.to_lowercase()) {
                out.push(ExportAttachment::public(
                    format!("att-{}", block.id),
                    trimmed,
                    trimmed.as_bytes().to_vec(),
                ));
            }
        }
        collect_attachments_from_blocks(&block.children, seen, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn knowledge_hub_rejects_stale_session_and_enforces_readonly_mode() {
        let home = tempdir().unwrap();
        let host = Desktop::new(home.path().to_owned());
        let initial = host.current().unwrap();
        let stale_session = initial.session.clone();

        // 切换为只读模式会轮换会话
        let ro_view = host
            .change(|store| store.set_mode(&stale_session, AccessMode::ReadOnly))
            .unwrap();

        // 过期会话在所有接口均被拒绝
        assert!(matches!(
            host.knowledge_library_list(&stale_session, "", None),
            Err(Error::Workspace(WorkspaceError::StaleSession))
        ));
        assert!(matches!(
            host.knowledge_page_read(&stale_session, "", None),
            Err(Error::Workspace(WorkspaceError::StaleSession))
        ));
        assert!(matches!(
            host.knowledge_external_markdown_status(&stale_session, ""),
            Err(Error::Workspace(WorkspaceError::StaleSession))
        ));

        // 只读模式下读接口正常（接受空/工作台 cursor），写接口全部拦截
        let list = host
            .knowledge_library_list(&ro_view.session, "workbench", None)
            .unwrap();
        assert_eq!(list.version, 1);
        assert!(list.items.is_empty());

        let page = host
            .knowledge_page_read(&ro_view.session, "", None)
            .unwrap();
        assert_eq!(page.version, 1);
        assert!(page.auto_save_current);
        assert!(!page.auto_backup_enabled);

        let reg_err = host.knowledge_library_register(
            &ro_view.session,
            "",
            WireRegisterLibraryItemInput {
                version: Some(1),
                scope: Some(LibraryScope::Space),
                title: "民用建筑设计统一标准".into(),
                category: Some("standard".into()),
                storage_mode: None,
                standard_code: Some("GB 50352-2019".into()),
                validity: None,
                superseded_by_id: None,
            },
        );
        assert!(matches!(
            reg_err,
            Err(Error::Workspace(WorkspaceError::ReadOnly))
        ));

        let restore_err =
            host.knowledge_version_restore(&ro_view.session, "", &page.id, None, true);
        assert!(matches!(
            restore_err,
            Err(Error::Workspace(WorkspaceError::ReadOnly))
        ));

        let toggle_err =
            host.knowledge_external_markdown_toggle_edit(&ro_view.session, "", true, true);
        assert!(matches!(
            toggle_err,
            Err(Error::Workspace(WorkspaceError::ReadOnly))
        ));
    }

    #[test]
    fn knowledge_hub_persists_across_restart_and_isolates_spaces() {
        let home = tempdir().unwrap();

        let (space_a_id, registered_id, expected_history_after_restore) = {
            let host = Desktop::new(home.path().to_owned());
            let view_a = host.current().unwrap();
            let space_a_id = view_a.active_id.clone();

            // 严禁凭文件名推断效力：未指定 validity 一律为 Unverified，默认引用模式
            let created = host
                .knowledge_library_register(
                    &view_a.session,
                    "",
                    WireRegisterLibraryItemInput {
                        version: Some(1),
                        scope: Some(LibraryScope::Space),
                        title: "GB_50352_现行有效.pdf".into(),
                        category: Some("standard".into()),
                        storage_mode: None,
                        standard_code: Some("GB 50352-2019".into()),
                        validity: None,
                        superseded_by_id: None,
                    },
                )
                .unwrap();
            assert_eq!(created.version, 1);
            assert_eq!(created.validity, ValidityStatus::Unverified);
            assert_eq!(created.storage_mode, StorageMode::Referenced);

            // 知识页读取与恢复前留底（保持 autoBackupEnabled == false）
            let page_before = host
                .knowledge_page_read(&view_a.session, "workbench", None)
                .unwrap();
            assert_eq!(page_before.history_count, 1);
            assert!(page_before.auto_save_current);
            assert!(!page_before.auto_backup_enabled);

            let restored = host
                .knowledge_version_restore(&view_a.session, "", &page_before.id, None, true)
                .unwrap();
            assert_eq!(restored.history_count, 3);
            assert!(restored.auto_save_current);
            assert!(!restored.auto_backup_enabled);

            // 外部 Markdown：默认只读、未确认冲突检查时拒绝开启、确认后允许开启并持久化
            let ext_default = host
                .knowledge_external_markdown_status(&view_a.session, "")
                .unwrap();
            assert!(ext_default.read_only_by_default);
            assert!(!ext_default.edit_enabled);
            assert!(ext_default.conflict_check_required);
            for dir in [".git", ".obsidian", ".vscode", ".logseq"] {
                assert!(ext_default.protected_config_dirs.iter().any(|d| d == dir));
            }

            assert!(host
                .knowledge_external_markdown_toggle_edit(&view_a.session, "", true, false)
                .is_err());

            let ext_enabled = host
                .knowledge_external_markdown_toggle_edit(&view_a.session, "", true, true)
                .unwrap();
            assert!(ext_enabled.edit_enabled);
            assert!(ext_enabled.read_only_by_default);

            // 整库排他导出校验
            let exported = host
                .knowledge_bundle_export(
                    &view_a.session,
                    "",
                    WireKnowledgeExportOptions {
                        version: Some(1),
                        format: Some(KnowledgeExportFormat::MarkdownBundle),
                        include_attachments: Some(true),
                        rewrite_relative_links: Some(true),
                        exclude_private: Some(true),
                    },
                )
                .unwrap();
            assert_eq!(exported.version, 1);
            assert_eq!(exported.page_count, 1);
            assert!(exported.relative_links_rewritten);
            assert!(exported.exclude_private);
            assert!(!exported.overwrote_existing);
            assert!(!exported.lossy_conversions.is_empty());

            // 创建第二个空间 B，验证完全隔离
            let view_b = host
                .change(|store| store.create(&view_a.session, "隔离空间B"))
                .unwrap();
            assert_ne!(view_b.active_id, space_a_id);
            let list_b = host
                .knowledge_library_list(&view_b.session, "", None)
                .unwrap();
            assert!(list_b.items.is_empty());
            let page_b = host.knowledge_page_read(&view_b.session, "", None).unwrap();
            assert_eq!(page_b.history_count, 1);
            let ext_b = host
                .knowledge_external_markdown_status(&view_b.session, "")
                .unwrap();
            assert!(!ext_b.edit_enabled);

            // 切回空间 A 后关闭实例，验证重启持久化
            let _ = host
                .change(|store| store.switch(&view_b.session, &space_a_id))
                .unwrap();

            (space_a_id, created.id, restored.history_count)
        };

        // 重启 Desktop::new(root) 后空间 A 的数据完整保留
        let reopened = Desktop::new(home.path().to_owned());
        let view_after = reopened.current().unwrap();
        assert_eq!(view_after.active_id, space_a_id);

        let list_after = reopened
            .knowledge_library_list(&view_after.session, "", None)
            .unwrap();
        assert_eq!(list_after.items.len(), 1);
        assert_eq!(list_after.items[0].id, registered_id);
        assert_eq!(list_after.items[0].validity, ValidityStatus::Unverified);

        let page_after = reopened
            .knowledge_page_read(&view_after.session, "", None)
            .unwrap();
        assert_eq!(page_after.history_count, expected_history_after_restore);
        assert!(!page_after.auto_backup_enabled);

        let ext_after = reopened
            .knowledge_external_markdown_status(&view_after.session, "")
            .unwrap();
        assert!(ext_after.edit_enabled);
        assert!(ext_after.read_only_by_default);
    }
}
