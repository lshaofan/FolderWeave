//! G05 知识页历史、命名版本比较、恢复前留底、回收站检索恢复与异常草稿恢复（Q78）。
//!
//! 硬性红线：
//! - 当前内容自动保存默认开启（`auto_save_current = true`）；
//! - 周期自动备份默认关闭（`auto_backup_enabled = false`）；
//! - 恢复旧版前必须先把当前最新内容另存留底为一个新历史版本，再用旧版正文创建新版本，绝不丢新稿。

use crate::knowledge::blocks::{validate_page, Block, KnowledgePage};
use crate::project::ProjectError;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub const KNOWLEDGE_HISTORY_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VersionKind {
    AutoSave,
    Named,
    PreRestoreBackup,
    Restored,
    CrashRecovered,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeVersion {
    pub id: String,
    pub page_id: String,
    pub seq: u64,
    pub kind: VersionKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub title: String,
    pub blocks: Vec<Block>,
    pub created_at_ms: u64,
    pub content_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restored_from_version_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BlockDiffKind {
    Added,
    Removed,
    Modified,
    Unchanged,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockDiff {
    pub block_id: String,
    pub kind: BlockDiffKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionComparison {
    pub from_version_id: String,
    pub to_version_id: String,
    pub title_changed: bool,
    pub from_title: String,
    pub to_title: String,
    pub added_count: usize,
    pub removed_count: usize,
    pub modified_count: usize,
    pub unchanged_count: usize,
    pub block_diffs: Vec<BlockDiff>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreOutcome {
    pub page: KnowledgePage,
    /// 恢复前自动留底的当前最新稿件版本。
    pub backup_version: KnowledgeVersion,
    /// 使用目标旧版正文（或草稿）新建的当前版本。
    pub restored_version: KnowledgeVersion,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashDraft {
    pub draft_id: String,
    pub page_id: String,
    pub title: String,
    pub blocks: Vec<Block>,
    pub saved_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_version_id: Option<String>,
    pub dirty: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashedPage {
    pub page: KnowledgePage,
    pub deleted_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_parent_id: Option<String>,
}

/// 知识页历史、回收站与异常退出草稿管理器。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeHistoryStore {
    pub version: u32,
    pub auto_save_current: bool,
    pub auto_backup_enabled: bool,
    pages: BTreeMap<String, KnowledgePage>,
    versions: BTreeMap<String, Vec<KnowledgeVersion>>,
    trash: BTreeMap<String, TrashedPage>,
    crash_drafts: BTreeMap<String, CrashDraft>,
    next_seq: u64,
}

impl Default for KnowledgeHistoryStore {
    fn default() -> Self {
        Self::new()
    }
}

impl KnowledgeHistoryStore {
    /// 创建默认历史库：当前内容自动保存默认开，周期自动备份默认关（Q78）。
    pub fn new() -> Self {
        Self {
            version: KNOWLEDGE_HISTORY_VERSION,
            auto_save_current: true,
            auto_backup_enabled: false,
            pages: BTreeMap::new(),
            versions: BTreeMap::new(),
            trash: BTreeMap::new(),
            crash_drafts: BTreeMap::new(),
            next_seq: 1,
        }
    }

    /// 登记新知识页并记录初始历史快照。
    pub fn register_page(
        &mut self,
        mut page: KnowledgePage,
        now_ms: u64,
    ) -> Result<KnowledgePage, ProjectError> {
        validate_page(&page)?;
        if self.pages.contains_key(&page.id) {
            return Err(ProjectError::AlreadyExists);
        }
        page.auto_save_current = self.auto_save_current;
        page.auto_backup_enabled = self.auto_backup_enabled;
        page.refresh_outgoing_links();
        page.updated_at_ms = Some(now_ms);

        let initial = self.build_version(
            &page.id,
            VersionKind::AutoSave,
            None,
            page.title.clone(),
            page.blocks.clone(),
            now_ms,
            None,
        )?;
        self.versions.insert(page.id.clone(), vec![initial]);
        page.history_count = 1;
        self.pages.insert(page.id.clone(), page.clone());
        Ok(page)
    }

    pub fn get_page(&self, page_id: &str) -> Option<&KnowledgePage> {
        self.pages.get(page_id)
    }

    pub fn list_versions(&self, page_id: &str) -> Vec<&KnowledgeVersion> {
        self.versions
            .get(page_id)
            .map(|list| list.iter().collect())
            .unwrap_or_default()
    }

    /// 自动保存当前内容（默认开启）；内容未变化时不产生重复版本。
    pub fn auto_save_page(
        &mut self,
        page_id: &str,
        title: String,
        blocks: Vec<Block>,
        now_ms: u64,
    ) -> Result<Option<KnowledgeVersion>, ProjectError> {
        if !self.auto_save_current {
            return Ok(None);
        }
        let mut candidate = self
            .pages
            .get(page_id)
            .cloned()
            .ok_or(ProjectError::InvalidMetadata)?;
        candidate.title = title;
        candidate.blocks = blocks;
        validate_page(&candidate)?;

        let new_hash = compute_content_sha256(&candidate.title, &candidate.blocks)?;
        let unchanged = self
            .versions
            .get(page_id)
            .and_then(|list| list.last())
            .is_some_and(|last| last.content_sha256 == new_hash);
        if unchanged {
            return Ok(None);
        }

        let ver = self.build_version(
            page_id,
            VersionKind::AutoSave,
            None,
            candidate.title.clone(),
            candidate.blocks.clone(),
            now_ms,
            None,
        )?;
        let history = self.versions.entry(page_id.to_owned()).or_default();
        history.push(ver.clone());

        candidate.refresh_outgoing_links();
        candidate.history_count = history.len();
        candidate.updated_at_ms = Some(now_ms);
        self.pages.insert(page_id.to_owned(), candidate);
        Ok(Some(ver))
    }

    /// 手动更新当前页面最新稿件（未立即落历史版本，用于模拟恢复前存在未命名新稿的场景）。
    pub fn update_live_draft(
        &mut self,
        page_id: &str,
        title: String,
        blocks: Vec<Block>,
        now_ms: u64,
    ) -> Result<&KnowledgePage, ProjectError> {
        let mut candidate = self
            .pages
            .get(page_id)
            .cloned()
            .ok_or(ProjectError::InvalidMetadata)?;
        candidate.title = title;
        candidate.blocks = blocks;
        validate_page(&candidate)?;
        candidate.refresh_outgoing_links();
        candidate.updated_at_ms = Some(now_ms);
        self.pages.insert(page_id.to_owned(), candidate);
        Ok(&self.pages[page_id])
    }

    /// 创建命名版本快照。
    pub fn save_named_version(
        &mut self,
        page_id: &str,
        name: &str,
        now_ms: u64,
    ) -> Result<KnowledgeVersion, ProjectError> {
        let trimmed = name.trim();
        if trimmed.is_empty() || name.chars().any(char::is_control) {
            return Err(ProjectError::InvalidName);
        }
        let page = self
            .pages
            .get(page_id)
            .cloned()
            .ok_or(ProjectError::InvalidMetadata)?;
        let ver = self.build_version(
            page_id,
            VersionKind::Named,
            Some(trimmed.to_owned()),
            page.title.clone(),
            page.blocks.clone(),
            now_ms,
            None,
        )?;
        let history = self.versions.entry(page_id.to_owned()).or_default();
        history.push(ver.clone());
        let total = history.len();
        if let Some(live) = self.pages.get_mut(page_id) {
            live.history_count = total;
            live.updated_at_ms = Some(now_ms);
        }
        Ok(ver)
    }

    /// 比较指定页面的任意两个历史版本差异。
    pub fn compare_versions(
        &self,
        page_id: &str,
        from_version_id: &str,
        to_version_id: &str,
    ) -> Result<VersionComparison, ProjectError> {
        let history = self.versions.get(page_id).ok_or(ProjectError::NoRecovery)?;
        let from = history
            .iter()
            .find(|v| v.id == from_version_id)
            .ok_or(ProjectError::NoRecovery)?;
        let to = history
            .iter()
            .find(|v| v.id == to_version_id)
            .ok_or(ProjectError::NoRecovery)?;
        Ok(compare_version_snapshots(from, to))
    }

    /// 无损恢复指定历史版本：
    /// 1. 先自动把当前最新内容另存留底为一个 `PreRestoreBackup` 新历史版本；
    /// 2. 再用目标旧版正文创建一个 `Restored` 新历史版本并更新页面；
    /// 3. 绝不丢失当前新稿，且不改变 `auto_backup_enabled` 默认关闭状态。
    pub fn restore_version(
        &mut self,
        page_id: &str,
        version_id: &str,
        now_ms: u64,
    ) -> Result<RestoreOutcome, ProjectError> {
        let current_page = self
            .pages
            .get(page_id)
            .cloned()
            .ok_or(ProjectError::NoRecovery)?;
        let target_version = self
            .versions
            .get(page_id)
            .and_then(|list| list.iter().find(|v| v.id == version_id))
            .cloned()
            .ok_or(ProjectError::NoRecovery)?;

        // 步骤 1：先将当前最新稿件另存留底
        let backup_version = self.build_version(
            page_id,
            VersionKind::PreRestoreBackup,
            Some("恢复前自动留底".to_owned()),
            current_page.title.clone(),
            current_page.blocks.clone(),
            now_ms,
            None,
        )?;

        // 步骤 2：用旧版正文创建新的历史版本（绝不覆写历史链）
        let restored_version = self.build_version(
            page_id,
            VersionKind::Restored,
            Some(format!(
                "恢复自版本 {}",
                target_version.name.as_deref().unwrap_or(&target_version.id)
            )),
            target_version.title.clone(),
            target_version.blocks.clone(),
            now_ms.saturating_add(1),
            Some(target_version.id.clone()),
        )?;

        let history = self.versions.entry(page_id.to_owned()).or_default();
        history.push(backup_version.clone());
        history.push(restored_version.clone());
        let total = history.len();

        let mut updated_page = current_page;
        updated_page.title = target_version.title;
        updated_page.blocks = target_version.blocks;
        updated_page.refresh_outgoing_links();
        updated_page.history_count = total;
        updated_page.updated_at_ms = Some(now_ms.saturating_add(1));
        self.pages.insert(page_id.to_owned(), updated_page.clone());

        Ok(RestoreOutcome {
            page: updated_page,
            backup_version,
            restored_version,
        })
    }

    /// 将知识页移入回收站，完整保留其历史版本与原父节点信息。
    pub fn move_to_trash(
        &mut self,
        page_id: &str,
        now_ms: u64,
    ) -> Result<TrashedPage, ProjectError> {
        let mut page = self
            .pages
            .remove(page_id)
            .ok_or(ProjectError::InvalidMetadata)?;
        let original_parent_id = page.parent_id.clone();
        page.deleted_at_ms = Some(now_ms);
        let trashed = TrashedPage {
            page,
            deleted_at_ms: now_ms,
            original_parent_id,
        };
        self.trash.insert(page_id.to_owned(), trashed.clone());
        Ok(trashed)
    }

    /// 检索知识页面回收站（按标题与块正文不区分大小写匹配；空查询返回全部回收项）。
    pub fn search_trash(&self, query: &str) -> Vec<&TrashedPage> {
        let needle = query.trim().to_lowercase();
        self.trash
            .values()
            .filter(|entry| {
                if needle.is_empty() {
                    return true;
                }
                entry.page.title.to_lowercase().contains(&needle)
                    || entry.page.plain_text().to_lowercase().contains(&needle)
            })
            .collect()
    }

    /// 从回收站恢复知识页：保留全部历史版本；若原父节点已不存在则按 `fallback_to_root` 决定回退至根级或报错。
    pub fn restore_from_trash(
        &mut self,
        page_id: &str,
        fallback_to_root: bool,
    ) -> Result<KnowledgePage, ProjectError> {
        let trashed = self.trash.remove(page_id).ok_or(ProjectError::NoRecovery)?;
        let mut page = trashed.page;
        page.deleted_at_ms = None;
        if let Some(pid) = &trashed.original_parent_id {
            if self.pages.contains_key(pid) {
                page.parent_id = Some(pid.clone());
            } else if fallback_to_root {
                page.parent_id = None;
            } else {
                self.trash.insert(
                    page_id.to_owned(),
                    TrashedPage {
                        page,
                        deleted_at_ms: trashed.deleted_at_ms,
                        original_parent_id: trashed.original_parent_id,
                    },
                );
                return Err(ProjectError::MissingAncestor);
            }
        }
        page.history_count = self.versions.get(page_id).map_or(0, Vec::len);
        self.pages.insert(page_id.to_owned(), page.clone());
        Ok(page)
    }

    /// 写入异常退出前的未提交草稿（供崩溃重开后无损恢复）。
    pub fn write_crash_draft(
        &mut self,
        page_id: &str,
        title: String,
        blocks: Vec<Block>,
        now_ms: u64,
    ) -> Result<CrashDraft, ProjectError> {
        if !self.pages.contains_key(page_id) {
            return Err(ProjectError::InvalidMetadata);
        }
        let trimmed = title.trim();
        if trimmed.is_empty() || title.chars().any(char::is_control) {
            return Err(ProjectError::InvalidName);
        }
        let base_version_id = self
            .versions
            .get(page_id)
            .and_then(|list| list.last())
            .map(|v| v.id.clone());
        let draft = CrashDraft {
            draft_id: Uuid::new_v4().to_string(),
            page_id: page_id.to_owned(),
            title,
            blocks,
            saved_at_ms: now_ms,
            base_version_id,
            dirty: true,
        };
        self.crash_drafts.insert(page_id.to_owned(), draft.clone());
        Ok(draft)
    }

    pub fn pending_crash_draft(&self, page_id: &str) -> Option<&CrashDraft> {
        self.crash_drafts.get(page_id).filter(|d| d.dirty)
    }

    /// 恢复异常退出未提交草稿：同样先为已落盘当前版本留底，再用草稿创建新版本并清理已恢复草稿。
    pub fn recover_crash_draft(
        &mut self,
        page_id: &str,
        now_ms: u64,
    ) -> Result<RestoreOutcome, ProjectError> {
        let current_page = self
            .pages
            .get(page_id)
            .cloned()
            .ok_or(ProjectError::NoRecovery)?;
        let draft = self
            .crash_drafts
            .get(page_id)
            .filter(|d| d.dirty)
            .cloned()
            .ok_or(ProjectError::NoRecovery)?;

        let backup_version = self.build_version(
            page_id,
            VersionKind::PreRestoreBackup,
            Some("草稿恢复前留底".to_owned()),
            current_page.title.clone(),
            current_page.blocks.clone(),
            now_ms,
            None,
        )?;
        let restored_version = self.build_version(
            page_id,
            VersionKind::CrashRecovered,
            Some("异常退出草稿恢复".to_owned()),
            draft.title.clone(),
            draft.blocks.clone(),
            now_ms.saturating_add(1),
            draft.base_version_id.clone(),
        )?;

        let history = self.versions.entry(page_id.to_owned()).or_default();
        history.push(backup_version.clone());
        history.push(restored_version.clone());
        let total = history.len();

        let mut updated_page = current_page;
        updated_page.title = draft.title;
        updated_page.blocks = draft.blocks;
        updated_page.refresh_outgoing_links();
        updated_page.history_count = total;
        updated_page.updated_at_ms = Some(now_ms.saturating_add(1));
        self.pages.insert(page_id.to_owned(), updated_page.clone());
        self.crash_drafts.remove(page_id);

        Ok(RestoreOutcome {
            page: updated_page,
            backup_version,
            restored_version,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn build_version(
        &mut self,
        page_id: &str,
        kind: VersionKind,
        name: Option<String>,
        title: String,
        blocks: Vec<Block>,
        created_at_ms: u64,
        restored_from_version_id: Option<String>,
    ) -> Result<KnowledgeVersion, ProjectError> {
        let seq = self.next_seq;
        self.next_seq += 1;
        let content_sha256 = compute_content_sha256(&title, &blocks)?;
        Ok(KnowledgeVersion {
            id: format!("ver-{seq}-{}", Uuid::new_v4()),
            page_id: page_id.to_owned(),
            seq,
            kind,
            name,
            title,
            blocks,
            created_at_ms,
            content_sha256,
            restored_from_version_id,
        })
    }
}

/// 比较两份版本快照的标题与块级增删改差异。
pub fn compare_version_snapshots(
    from: &KnowledgeVersion,
    to: &KnowledgeVersion,
) -> VersionComparison {
    let to_map: HashMap<&str, &Block> = to.blocks.iter().map(|b| (b.id.as_str(), b)).collect();

    let mut block_diffs = Vec::new();
    let mut seen = HashSet::new();
    let mut added_count = 0usize;
    let mut removed_count = 0usize;
    let mut modified_count = 0usize;
    let mut unchanged_count = 0usize;

    for before in &from.blocks {
        seen.insert(before.id.as_str());
        match to_map.get(before.id.as_str()) {
            None => {
                removed_count += 1;
                block_diffs.push(BlockDiff {
                    block_id: before.id.clone(),
                    kind: BlockDiffKind::Removed,
                    before_text: Some(block_summary(before)),
                    after_text: None,
                });
            }
            Some(&after) if after == before => {
                unchanged_count += 1;
                block_diffs.push(BlockDiff {
                    block_id: before.id.clone(),
                    kind: BlockDiffKind::Unchanged,
                    before_text: Some(block_summary(before)),
                    after_text: Some(block_summary(after)),
                });
            }
            Some(&after) => {
                modified_count += 1;
                block_diffs.push(BlockDiff {
                    block_id: before.id.clone(),
                    kind: BlockDiffKind::Modified,
                    before_text: Some(block_summary(before)),
                    after_text: Some(block_summary(after)),
                });
            }
        }
    }

    for after in &to.blocks {
        if !seen.contains(after.id.as_str()) {
            added_count += 1;
            block_diffs.push(BlockDiff {
                block_id: after.id.clone(),
                kind: BlockDiffKind::Added,
                before_text: None,
                after_text: Some(block_summary(after)),
            });
        }
    }

    VersionComparison {
        from_version_id: from.id.clone(),
        to_version_id: to.id.clone(),
        title_changed: from.title != to.title,
        from_title: from.title.clone(),
        to_title: to.title.clone(),
        added_count,
        removed_count,
        modified_count,
        unchanged_count,
        block_diffs,
    }
}

fn block_summary(block: &Block) -> String {
    let mut parts = Vec::new();
    block.collect_plain_text(&mut parts);
    parts.join(" ")
}

fn compute_content_sha256(title: &str, blocks: &[Block]) -> Result<String, ProjectError> {
    let payload = serde_json::to_vec(&(title, blocks)).map_err(|_| ProjectError::StorageError)?;
    let digest = Sha256::digest(&payload);
    Ok(bytes_to_lower_hex(&digest))
}

fn bytes_to_lower_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn safe_draft_filename(page_id: &str) -> Result<String, ProjectError> {
    if page_id.is_empty()
        || page_id.len() > 128
        || !page_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err(ProjectError::InvalidName);
    }
    Ok(format!("draft-{page_id}.json"))
}

/// 将未提交草稿原子落盘到本地草稿目录（用于真实异常退出后重启恢复）。
pub fn persist_crash_draft_to_dir(
    draft_dir: &Path,
    draft: &CrashDraft,
) -> Result<PathBuf, ProjectError> {
    let meta = fs::symlink_metadata(draft_dir)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(ProjectError::InvalidProject);
    }
    let filename = safe_draft_filename(&draft.page_id)?;
    let final_path = draft_dir.join(&filename);
    let tmp_path = draft_dir.join(format!(".tmp-{}-{filename}", Uuid::new_v4()));
    let bytes = serde_json::to_vec_pretty(draft).map_err(|_| ProjectError::StorageError)?;

    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp_path)?;
    if let Err(err) = file.write_all(&bytes).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&tmp_path);
        return Err(err.into());
    }
    drop(file);
    fs::rename(&tmp_path, &final_path)?;
    Ok(final_path)
}

/// 从本地草稿目录读取异常退出留下的草稿文件。
pub fn load_crash_draft_from_dir(
    draft_dir: &Path,
    page_id: &str,
) -> Result<Option<CrashDraft>, ProjectError> {
    let filename = safe_draft_filename(page_id)?;
    let path = draft_dir.join(filename);
    if !path.exists() {
        return Ok(None);
    }
    let meta = fs::symlink_metadata(&path)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(ProjectError::InvalidProject);
    }
    let bytes = fs::read(&path)?;
    let draft: CrashDraft =
        serde_json::from_slice(&bytes).map_err(|_| ProjectError::InvalidProject)?;
    Ok(Some(draft))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::knowledge::blocks::KnowledgeScope;

    #[test]
    fn defaults_auto_save_on_and_auto_backup_off() {
        let store = KnowledgeHistoryStore::new();
        assert!(store.auto_save_current);
        assert!(!store.auto_backup_enabled);
    }

    #[test]
    fn lossless_restore_preserves_current_draft_before_applying_old_version() {
        let mut store = KnowledgeHistoryStore::new();
        let page = KnowledgePage::new(
            "page-1",
            KnowledgeScope::Project,
            "消防规范笔记",
            vec![Block::paragraph("b1", "初稿内容 v1")],
        );
        store.register_page(page, 1_000).unwrap();

        let v1_named = store
            .save_named_version("page-1", "一审基线", 2_000)
            .unwrap();

        // 自动保存与最新未命名新稿
        store
            .auto_save_page(
                "page-1",
                "消防规范笔记（修订）".into(),
                vec![
                    Block::paragraph("b1", "已修订正文 v2"),
                    Block::paragraph("b2", "新增补充条款"),
                ],
                3_000,
            )
            .unwrap();
        store
            .update_live_draft(
                "page-1",
                "消防规范笔记（最新未命名新稿）".into(),
                vec![
                    Block::paragraph("b1", "最新新稿正文 v3"),
                    Block::paragraph("b2", "新增补充条款"),
                    Block::paragraph("b3", "重要待确认结论"),
                ],
                4_000,
            )
            .unwrap();

        // 比较版本差异
        let versions_before = store.list_versions("page-1");
        let cmp = store
            .compare_versions("page-1", &v1_named.id, &versions_before.last().unwrap().id)
            .unwrap();
        assert!(cmp.title_changed);
        assert_eq!(cmp.modified_count, 1);
        assert_eq!(cmp.added_count, 1);

        // 恢复至 v1_named -> 必须先留底 v3 新稿，再用 v1 正文创建新版本
        let outcome = store
            .restore_version("page-1", &v1_named.id, 5_000)
            .unwrap();
        assert_eq!(outcome.backup_version.kind, VersionKind::PreRestoreBackup);
        assert_eq!(
            outcome.backup_version.title,
            "消防规范笔记（最新未命名新稿）"
        );
        assert_eq!(outcome.backup_version.blocks.len(), 3);
        assert_eq!(outcome.backup_version.blocks[2].text, "重要待确认结论");

        assert_eq!(outcome.restored_version.kind, VersionKind::Restored);
        assert_eq!(
            outcome.restored_version.restored_from_version_id.as_deref(),
            Some(v1_named.id.as_str())
        );
        assert_eq!(outcome.page.title, "消防规范笔记");
        assert_eq!(outcome.page.blocks[0].text, "初稿内容 v1");
        assert!(!outcome.page.auto_backup_enabled);
        assert!(outcome.page.auto_save_current);

        // 历史版本里可以再次找回刚被留底的 v3 新稿并无损恢复回来
        let back_to_v3 = store
            .restore_version("page-1", &outcome.backup_version.id, 6_000)
            .unwrap();
        assert_eq!(back_to_v3.page.blocks[2].text, "重要待确认结论");
    }

    #[test]
    fn trash_search_restore_and_crash_draft_recovery_preserve_history() {
        let mut store = KnowledgeHistoryStore::new();
        let page = KnowledgePage::new(
            "page-trash",
            KnowledgeScope::Project,
            "暖通设计备忘",
            vec![Block::paragraph("b1", "风管防火阀设置要求")],
        );
        store.register_page(page, 1_000).unwrap();
        store
            .save_named_version("page-trash", "归档前快照", 2_000)
            .unwrap();

        // 移入回收站 -> 检索命中 -> 恢复后历史仍在
        store.move_to_trash("page-trash", 3_000).unwrap();
        assert!(store.get_page("page-trash").is_none());
        let hits = store.search_trash("防火阀");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page.id, "page-trash");

        let restored_page = store.restore_from_trash("page-trash", true).unwrap();
        assert_eq!(restored_page.history_count, 2);
        assert!(restored_page.deleted_at_ms.is_none());

        // 异常退出草稿落盘 + 重开恢复（先留底再恢复）
        let dir = tempfile::tempdir().unwrap();
        let draft = store
            .write_crash_draft(
                "page-trash",
                "暖通设计备忘（断电前草稿）".into(),
                vec![Block::paragraph("b1", "断电前新增的防排烟条款")],
                4_000,
            )
            .unwrap();
        persist_crash_draft_to_dir(dir.path(), &draft).unwrap();
        let reloaded = load_crash_draft_from_dir(dir.path(), "page-trash")
            .unwrap()
            .unwrap();
        assert_eq!(reloaded.draft_id, draft.draft_id);

        let recovered = store.recover_crash_draft("page-trash", 5_000).unwrap();
        assert_eq!(recovered.backup_version.kind, VersionKind::PreRestoreBackup);
        assert_eq!(
            recovered.backup_version.blocks[0].text,
            "风管防火阀设置要求"
        );
        assert_eq!(recovered.restored_version.kind, VersionKind::CrashRecovered);
        assert_eq!(recovered.page.blocks[0].text, "断电前新增的防排烟条款");
        assert!(store.pending_crash_draft("page-trash").is_none());
    }
}
