//! D17/D18 离线 OCR 与专业正文授权索引（Q55、Q47、Q65）。
//!
//! 所有专业正文索引（OCR、PDF/Office 正文、压缩包内正文、快照正文）均默认关闭，
//! 严格按 `space_id` + `project_id` + `authorized_scope` 隔离；撤权或锁定立即清除索引与摘要，
//! 绝不触碰原件或用户批注。

use crate::project::ProjectError;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use unicode_normalization::UnicodeNormalization;

pub const OCR_INDEX_STATUS_VERSION: u32 = 1;
const MAX_INDEXED_DOC_BYTES: usize = 16 * 1024 * 1024;
const EXCERPT_PREFIX_CHARS: usize = 24;
const EXCERPT_MAX_CHARS: usize = 120;

/// 受控正文索引来源类型（每种来源受独立开关授权控制）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IndexSourceKind {
    Ocr,
    OfficeFullText,
    ArchiveEntry,
    SnapshotBody,
}

/// 专业正文与离线 OCR 索引状态（严格对齐 `tests/pro-preview-v1.json#ocrIndexStatus`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrIndexStatus {
    pub version: u32,
    pub ocr_enabled: bool,
    pub office_full_text_enabled: bool,
    pub archive_index_enabled: bool,
    pub snapshot_index_enabled: bool,
    pub indexed_documents: usize,
    pub paused: bool,
}

impl Default for OcrIndexStatus {
    fn default() -> Self {
        Self {
            version: OCR_INDEX_STATUS_VERSION,
            ocr_enabled: false,
            office_full_text_enabled: false,
            archive_index_enabled: false,
            snapshot_index_enabled: false,
            indexed_documents: 0,
            paused: false,
        }
    }
}

/// 专业正文索引授权配置：默认全部关闭，按空间、项目与授权路径范围严格隔离。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProIndexSettings {
    pub space_id: String,
    pub project_id: String,
    pub authorized_scope: Vec<String>,
    pub ocr_enabled: bool,
    pub office_full_text_enabled: bool,
    pub archive_index_enabled: bool,
    pub snapshot_index_enabled: bool,
    pub paused: bool,
}

impl ProIndexSettings {
    /// 创建面向指定空间、项目与授权路径的默认配置（所有正文索引开关默认关闭）。
    pub fn new(
        space_id: impl Into<String>,
        project_id: impl Into<String>,
        authorized_scope: Vec<String>,
    ) -> Self {
        Self {
            space_id: space_id.into(),
            project_id: project_id.into(),
            authorized_scope,
            ..Self::default()
        }
    }

    pub fn is_source_enabled(&self, kind: IndexSourceKind) -> bool {
        match kind {
            IndexSourceKind::Ocr => self.ocr_enabled,
            IndexSourceKind::OfficeFullText => self.office_full_text_enabled,
            IndexSourceKind::ArchiveEntry => self.archive_index_enabled,
            IndexSourceKind::SnapshotBody => self.snapshot_index_enabled,
        }
    }
}

/// 待入库的正文或 OCR 片段输入。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexedDocInput {
    pub space_id: String,
    pub project_id: String,
    pub record_id: String,
    pub scope_path: String,
    pub source_kind: IndexSourceKind,
    pub title: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub_location: Option<String>,
}

/// 索引命中结果及片段高亮区间（字符索引 `[start, end)`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProIndexHit {
    pub space_id: String,
    pub project_id: String,
    pub record_id: String,
    pub scope_path: String,
    pub source_kind: IndexSourceKind,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub_location: Option<String>,
    pub excerpt: String,
    pub ranges: Vec<[usize; 2]>,
    pub content_ranges: Vec<[usize; 2]>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct DocKey {
    space_id: String,
    project_id: String,
    record_id: String,
    source_kind: IndexSourceKind,
    sub_location: String,
}

struct StoredDoc {
    space_id: String,
    project_id: String,
    record_id: String,
    scope_path: String,
    source_kind: IndexSourceKind,
    title: String,
    sub_location: Option<String>,
    orig_chars: Vec<char>,
    norm_chars: Vec<char>,
    orig_map: Vec<usize>,
    tokens: Vec<String>,
}

fn valid_id(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty() && trimmed.len() <= 256 && !value.chars().any(char::is_control)
}

fn parse_scope_segments(path: &str) -> Option<Vec<&str>> {
    if path.is_empty() || path.contains('\\') || path.chars().any(char::is_control) {
        return None;
    }
    let trimmed = path.trim_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    let mut segs = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return None;
        }
        segs.push(seg);
    }
    Some(segs)
}

fn is_within_scope(doc_path: &str, authorized_scope: &[String]) -> bool {
    let Some(doc_segs) = parse_scope_segments(doc_path) else {
        return false;
    };
    authorized_scope.iter().any(|allowed| {
        parse_scope_segments(allowed)
            .is_some_and(|scope_segs| doc_segs.starts_with(scope_segs.as_slice()))
    })
}

fn normalize_with_map(text: &str) -> (Vec<char>, Vec<char>, Vec<usize>) {
    let orig_chars: Vec<char> = text.chars().collect();
    let mut norm_chars = Vec::with_capacity(orig_chars.len());
    let mut orig_map = Vec::with_capacity(orig_chars.len());
    for (orig_idx, &ch) in orig_chars.iter().enumerate() {
        let single: String = ch.to_string().nfc().collect();
        let normalized = fast2s::convert(&single.to_lowercase());
        for norm_ch in normalized.chars() {
            norm_chars.push(norm_ch);
            orig_map.push(orig_idx);
        }
    }
    (orig_chars, norm_chars, orig_map)
}

fn normalize_term(term: &str) -> Vec<char> {
    let (_, norm_chars, _) = normalize_with_map(term);
    norm_chars
}

fn extract_ngram_tokens(norm_chars: &[char]) -> Vec<String> {
    let mut unique: HashSet<String> = HashSet::new();
    for &ch in norm_chars {
        if !ch.is_whitespace() {
            unique.insert(ch.to_string());
        }
    }
    for pair in norm_chars.windows(2) {
        if !pair[0].is_whitespace() && !pair[1].is_whitespace() {
            let mut gram = String::with_capacity(pair[0].len_utf8() + pair[1].len_utf8());
            gram.push(pair[0]);
            gram.push(pair[1]);
            unique.insert(gram);
        }
    }
    unique.into_iter().collect()
}

fn query_tokens_for_term(term: &[char]) -> Vec<String> {
    if term.is_empty() {
        return Vec::new();
    }
    if term.len() == 1 {
        return vec![term[0].to_string()];
    }
    let mut grams = Vec::with_capacity(term.len() - 1);
    for pair in term.windows(2) {
        let mut gram = String::with_capacity(pair[0].len_utf8() + pair[1].len_utf8());
        gram.push(pair[0]);
        gram.push(pair[1]);
        grams.push(gram);
    }
    grams
}

fn find_term_ranges(norm_chars: &[char], orig_map: &[usize], term: &[char]) -> Vec<[usize; 2]> {
    if term.is_empty() || term.len() > norm_chars.len() {
        return Vec::new();
    }
    let mut ranges = Vec::new();
    let mut idx = 0usize;
    let last = norm_chars.len() - term.len();
    while idx <= last {
        if &norm_chars[idx..idx + term.len()] == term {
            let start = orig_map[idx];
            let end = orig_map[idx + term.len() - 1] + 1;
            ranges.push([start, end]);
            idx += term.len();
        } else {
            idx += 1;
        }
    }
    ranges
}

fn merge_ranges(mut ranges: Vec<[usize; 2]>) -> Vec<[usize; 2]> {
    if ranges.is_empty() {
        return ranges;
    }
    ranges.sort_unstable();
    let mut merged: Vec<[usize; 2]> = Vec::with_capacity(ranges.len());
    for range in ranges {
        if let Some(last) = merged.last_mut() {
            if range[0] <= last[1] {
                last[1] = last[1].max(range[1]);
                continue;
            }
        }
        merged.push(range);
    }
    merged
}

fn build_excerpt(orig_chars: &[char], merged_ranges: &[[usize; 2]]) -> (String, Vec<[usize; 2]>) {
    let Some(&first) = merged_ranges.first() else {
        return (String::new(), Vec::new());
    };
    let win_start = first[0].saturating_sub(EXCERPT_PREFIX_CHARS);
    let win_end = (win_start + EXCERPT_MAX_CHARS)
        .max(first[1])
        .min(orig_chars.len());
    let excerpt: String = orig_chars[win_start..win_end].iter().collect();
    let mut rel_ranges = Vec::new();
    for &[s, e] in merged_ranges {
        if e <= win_start || s >= win_end {
            continue;
        }
        let rs = s.saturating_sub(win_start);
        let re = e.min(win_end) - win_start;
        if rs < re {
            rel_ranges.push([rs, re]);
        }
    }
    (excerpt, rel_ranges)
}

/// 内存可重建的授权专业正文与离线 OCR 倒排索引。
///
/// 索引结果仅驻留本索引实例，撤权或锁定时立即清除所有正文与倒排项，绝不删除原件或用户批注。
#[derive(Default)]
pub struct ProTextIndex {
    documents: BTreeMap<DocKey, StoredDoc>,
    postings: HashMap<String, HashSet<DocKey>>,
    paused: bool,
}

impl ProTextIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn pause(&mut self) {
        self.paused = true;
    }

    pub fn resume(&mut self) {
        self.paused = false;
    }

    pub fn total_documents(&self) -> usize {
        self.documents.len()
    }

    /// 返回指定空间/项目维度的 `OcrIndexStatus` 状态快照。
    pub fn status(&self, settings: &ProIndexSettings) -> OcrIndexStatus {
        let indexed_documents = self
            .documents
            .values()
            .filter(|doc| {
                doc.space_id == settings.space_id && doc.project_id == settings.project_id
            })
            .count();
        OcrIndexStatus {
            version: OCR_INDEX_STATUS_VERSION,
            ocr_enabled: settings.ocr_enabled,
            office_full_text_enabled: settings.office_full_text_enabled,
            archive_index_enabled: settings.archive_index_enabled,
            snapshot_index_enabled: settings.snapshot_index_enabled,
            indexed_documents,
            paused: self.paused || settings.paused,
        }
    }

    fn remove_key_postings(&mut self, key: &DocKey, tokens: &[String]) {
        for token in tokens {
            let remove_entry = if let Some(bucket) = self.postings.get_mut(token) {
                bucket.remove(key);
                bucket.is_empty()
            } else {
                false
            };
            if remove_entry {
                self.postings.remove(token);
            }
        }
    }

    /// 按授权配置入库正文或 OCR 片段：
    /// - 索引已暂停、对应来源开关关闭、空间/项目不匹配或越出 `authorized_scope` 时严格返回 `Err(ProjectError::ReadOnly)`，绝不静默入库。
    pub fn ingest_document(
        &mut self,
        doc: IndexedDocInput,
        settings: &ProIndexSettings,
    ) -> Result<(), ProjectError> {
        if self.paused || settings.paused {
            return Err(ProjectError::ReadOnly);
        }
        if !valid_id(&settings.space_id)
            || !valid_id(&settings.project_id)
            || !valid_id(&doc.space_id)
            || !valid_id(&doc.project_id)
            || !valid_id(&doc.record_id)
        {
            return Err(ProjectError::InvalidMetadata);
        }
        if doc.space_id != settings.space_id || doc.project_id != settings.project_id {
            return Err(ProjectError::ReadOnly);
        }
        if !settings.is_source_enabled(doc.source_kind) {
            return Err(ProjectError::ReadOnly);
        }
        if !is_within_scope(&doc.scope_path, &settings.authorized_scope) {
            return Err(ProjectError::ReadOnly);
        }
        if doc.content.len() > MAX_INDEXED_DOC_BYTES {
            return Err(ProjectError::CatalogLimit);
        }

        let key = DocKey {
            space_id: doc.space_id.clone(),
            project_id: doc.project_id.clone(),
            record_id: doc.record_id.clone(),
            source_kind: doc.source_kind,
            sub_location: doc.sub_location.clone().unwrap_or_default(),
        };

        if let Some(old) = self.documents.remove(&key) {
            self.remove_key_postings(&key, &old.tokens);
        }

        let (orig_chars, norm_chars, orig_map) = normalize_with_map(&doc.content);
        let tokens = extract_ngram_tokens(&norm_chars);
        for token in &tokens {
            self.postings
                .entry(token.clone())
                .or_default()
                .insert(key.clone());
        }

        self.documents.insert(
            key,
            StoredDoc {
                space_id: doc.space_id,
                project_id: doc.project_id,
                record_id: doc.record_id,
                scope_path: doc.scope_path,
                source_kind: doc.source_kind,
                title: doc.title,
                sub_location: doc.sub_location,
                orig_chars,
                norm_chars,
                orig_map,
                tokens,
            },
        );
        Ok(())
    }

    /// 在指定空间/项目与授权配置下执行倒排查询，支持简繁、大小写与多词 AND 查询并返回高亮区间。
    pub fn search(
        &self,
        space_id: &str,
        project_id: &str,
        query: &str,
        settings: &ProIndexSettings,
    ) -> Result<Vec<ProIndexHit>, ProjectError> {
        if space_id != settings.space_id || project_id != settings.project_id {
            return Err(ProjectError::ReadOnly);
        }
        let terms: Vec<Vec<char>> = query
            .split_whitespace()
            .map(normalize_term)
            .filter(|t| !t.is_empty())
            .collect();
        if terms.is_empty() {
            return Ok(Vec::new());
        }

        // 通过倒排表求候选文档交集，加速多词查询
        let mut candidate_keys: Option<HashSet<&DocKey>> = None;
        for term in &terms {
            for gram in query_tokens_for_term(term) {
                let Some(posting) = self.postings.get(&gram) else {
                    return Ok(Vec::new());
                };
                match &mut candidate_keys {
                    None => {
                        candidate_keys = Some(posting.iter().collect());
                    }
                    Some(existing) => {
                        existing.retain(|key| posting.contains(*key));
                        if existing.is_empty() {
                            return Ok(Vec::new());
                        }
                    }
                }
            }
        }

        let Some(candidates) = candidate_keys else {
            return Ok(Vec::new());
        };

        let mut sorted_keys: Vec<&DocKey> = candidates.into_iter().collect();
        sorted_keys.sort();

        let mut hits = Vec::new();
        for key in sorted_keys {
            let Some(doc) = self.documents.get(key) else {
                continue;
            };
            if doc.space_id != space_id
                || doc.project_id != project_id
                || !settings.is_source_enabled(doc.source_kind)
                || !is_within_scope(&doc.scope_path, &settings.authorized_scope)
            {
                continue;
            }

            let mut all_ranges = Vec::new();
            let mut matched_all = true;
            for term in &terms {
                let term_ranges = find_term_ranges(&doc.norm_chars, &doc.orig_map, term);
                if term_ranges.is_empty() {
                    matched_all = false;
                    break;
                }
                all_ranges.extend(term_ranges);
            }
            if !matched_all {
                continue;
            }

            let content_ranges = merge_ranges(all_ranges);
            let (excerpt, ranges) = build_excerpt(&doc.orig_chars, &content_ranges);
            hits.push(ProIndexHit {
                space_id: doc.space_id.clone(),
                project_id: doc.project_id.clone(),
                record_id: doc.record_id.clone(),
                scope_path: doc.scope_path.clone(),
                source_kind: doc.source_kind,
                title: doc.title.clone(),
                sub_location: doc.sub_location.clone(),
                excerpt,
                ranges,
                content_ranges,
            });
        }
        Ok(hits)
    }

    /// 撤权或锁定指定空间：立即清除该空间的全部正文与 OCR 索引及倒排词项，绝不影响其他空间、原件或批注。
    pub fn revoke_or_lock_space(&mut self, space_id: &str) -> usize {
        let keys_to_remove: Vec<DocKey> = self
            .documents
            .keys()
            .filter(|key| key.space_id == space_id)
            .cloned()
            .collect();
        let removed_count = keys_to_remove.len();
        for key in keys_to_remove {
            if let Some(doc) = self.documents.remove(&key) {
                self.remove_key_postings(&key, &doc.tokens);
            }
        }
        removed_count
    }

    /// 清除单个项目在指定空间下的索引。
    pub fn revoke_project(&mut self, space_id: &str, project_id: &str) -> usize {
        let keys_to_remove: Vec<DocKey> = self
            .documents
            .keys()
            .filter(|key| key.space_id == space_id && key.project_id == project_id)
            .cloned()
            .collect();
        let removed_count = keys_to_remove.len();
        for key in keys_to_remove {
            if let Some(doc) = self.documents.remove(&key) {
                self.remove_key_postings(&key, &doc.tokens);
            }
        }
        removed_count
    }

    /// 彻底清空全部正文与 OCR 索引。
    pub fn clear_all(&mut self) -> usize {
        let count = self.documents.len();
        self.documents.clear();
        self.postings.clear();
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn sample_doc(
        space: &str,
        project: &str,
        scope_path: &str,
        source_kind: IndexSourceKind,
        content: &str,
    ) -> IndexedDocInput {
        IndexedDocInput {
            space_id: space.into(),
            project_id: project.into(),
            record_id: "22222222-2222-4222-8222-222222222222".into(),
            scope_path: scope_path.into(),
            source_kind,
            title: "图纸扫描件.pdf".into(),
            content: content.into(),
            sub_location: Some("page:1".into()),
        }
    }

    #[test]
    fn default_status_matches_pro_preview_v1_contract_all_disabled() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../tests/pro-preview-v1.json")).unwrap();
        let default_status = OcrIndexStatus::default();
        assert_eq!(
            serde_json::to_value(&default_status).unwrap(),
            fixture["ocrIndexStatus"]
        );

        let settings = ProIndexSettings::new("space-a", "proj-1", vec!["图纸".into()]);
        assert!(!settings.ocr_enabled);
        assert!(!settings.office_full_text_enabled);
        assert!(!settings.archive_index_enabled);
        assert!(!settings.snapshot_index_enabled);
        assert!(!settings.paused);

        let index = ProTextIndex::new();
        assert_eq!(
            serde_json::to_value(index.status(&settings)).unwrap(),
            fixture["ocrIndexStatus"]
        );
    }

    #[test]
    fn rejects_unauthorized_source_types_paused_and_out_of_scope_without_silent_ingest() {
        let mut index = ProTextIndex::new();
        let settings = ProIndexSettings::new("space-a", "proj-1", vec!["图纸".into()]);

        // 全部默认关闭时，4 类来源均被拒绝
        for kind in [
            IndexSourceKind::Ocr,
            IndexSourceKind::OfficeFullText,
            IndexSourceKind::ArchiveEntry,
            IndexSourceKind::SnapshotBody,
        ] {
            let doc = sample_doc("space-a", "proj-1", "图纸/01.pdf", kind, "承重墙 240mm");
            assert_eq!(
                index.ingest_document(doc, &settings).unwrap_err(),
                ProjectError::ReadOnly
            );
        }
        assert_eq!(index.total_documents(), 0);

        // 仅开启 OCR 后，Office/Archive/Snapshot 仍被拒绝，越界目录也被拒绝
        let mut ocr_only = settings.clone();
        ocr_only.ocr_enabled = true;

        assert_eq!(
            index
                .ingest_document(
                    sample_doc(
                        "space-a",
                        "proj-1",
                        "图纸/01.pdf",
                        IndexSourceKind::OfficeFullText,
                        "正文"
                    ),
                    &ocr_only,
                )
                .unwrap_err(),
            ProjectError::ReadOnly
        );
        // 前缀欺骗路径 "图纸备份/机密.pdf" 不在 "图纸" 范围内
        assert_eq!(
            index
                .ingest_document(
                    sample_doc(
                        "space-a",
                        "proj-1",
                        "图纸备份/机密.pdf",
                        IndexSourceKind::Ocr,
                        "机密"
                    ),
                    &ocr_only,
                )
                .unwrap_err(),
            ProjectError::ReadOnly
        );
        // 跨空间/跨项目也被拒绝
        assert_eq!(
            index
                .ingest_document(
                    sample_doc(
                        "space-b",
                        "proj-1",
                        "图纸/01.pdf",
                        IndexSourceKind::Ocr,
                        "跨空间"
                    ),
                    &ocr_only,
                )
                .unwrap_err(),
            ProjectError::ReadOnly
        );

        // 暂停状态拒绝入库
        index.pause();
        assert_eq!(
            index
                .ingest_document(
                    sample_doc(
                        "space-a",
                        "proj-1",
                        "图纸/01.pdf",
                        IndexSourceKind::Ocr,
                        "暂停中"
                    ),
                    &ocr_only,
                )
                .unwrap_err(),
            ProjectError::ReadOnly
        );
        assert_eq!(index.total_documents(), 0);
    }

    #[test]
    fn searches_simplified_traditional_case_insensitive_multi_term_with_highlight_ranges() {
        let mut index = ProTextIndex::new();
        let mut settings = ProIndexSettings::new("space-a", "proj-1", vec!["图纸".into()]);
        settings.ocr_enabled = true;
        settings.office_full_text_enabled = true;

        index
            .ingest_document(
                sample_doc(
                    "space-a",
                    "proj-1",
                    "图纸/结构总说明.pdf",
                    IndexSourceKind::Ocr,
                    "本層建築圖紙已完成 AutoCAD 複核，關鍵尺寸 240mm。",
                ),
                &settings,
            )
            .unwrap();

        assert_eq!(index.status(&settings).indexed_documents, 1);

        // 使用简体 + 小写多词查询繁体 + 混合大小写原文
        let hits = index
            .search("space-a", "proj-1", "图纸 autocad 复核", &settings)
            .unwrap();
        assert_eq!(hits.len(), 1);
        let hit = &hits[0];
        assert_eq!(hit.ranges.len(), 3);

        let excerpt_chars: Vec<char> = hit.excerpt.chars().collect();
        let highlighted: Vec<String> = hit
            .ranges
            .iter()
            .map(|&[s, e]| excerpt_chars[s..e].iter().collect())
            .collect();
        assert_eq!(highlighted, vec!["圖紙", "AutoCAD", "複核"]);

        // 多词 AND：缺失任意一词则不命中
        let miss = index
            .search("space-a", "proj-1", "图纸 不存在的词", &settings)
            .unwrap();
        assert!(miss.is_empty());
    }

    #[test]
    fn revoke_or_lock_space_purges_only_target_space_and_leaves_no_residue() {
        let mut index = ProTextIndex::new();
        let mut space_a = ProIndexSettings::new("space-a", "proj-1", vec!["合同".into()]);
        space_a.ocr_enabled = true;
        space_a.archive_index_enabled = true;

        let mut space_b = ProIndexSettings::new("space-b", "proj-2", vec!["合同".into()]);
        space_b.ocr_enabled = true;

        index
            .ingest_document(
                sample_doc(
                    "space-a",
                    "proj-1",
                    "合同/总包.pdf",
                    IndexSourceKind::Ocr,
                    "甲方保密条款与付款节点",
                ),
                &space_a,
            )
            .unwrap();
        index
            .ingest_document(
                sample_doc(
                    "space-a",
                    "proj-1",
                    "合同/附件.zip",
                    IndexSourceKind::ArchiveEntry,
                    "附件清单保密说明",
                ),
                &space_a,
            )
            .unwrap();
        index
            .ingest_document(
                sample_doc(
                    "space-b",
                    "proj-2",
                    "合同/公开.pdf",
                    IndexSourceKind::Ocr,
                    "公开采购保密约定",
                ),
                &space_b,
            )
            .unwrap();

        assert_eq!(index.status(&space_a).indexed_documents, 2);
        assert_eq!(index.status(&space_b).indexed_documents, 1);

        // 撤权/锁定 space-a -> 立即清空 space-a 所有正文与 OCR 索引，不再搜到任何摘要
        let purged = index.revoke_or_lock_space("space-a");
        assert_eq!(purged, 2);
        assert_eq!(index.status(&space_a).indexed_documents, 0);
        assert!(index
            .search("space-a", "proj-1", "保密", &space_a)
            .unwrap()
            .is_empty());

        // space-b 严格隔离，不受影响
        assert_eq!(index.status(&space_b).indexed_documents, 1);
        assert_eq!(
            index
                .search("space-b", "proj-2", "保密", &space_b)
                .unwrap()
                .len(),
            1
        );

        // clear_all 彻底清空剩余条目与倒排表
        assert_eq!(index.clear_all(), 1);
        assert_eq!(index.total_documents(), 0);
        assert!(index.postings.is_empty());
    }

    #[test]
    fn pause_and_resume_control_ingestion_state() {
        let mut index = ProTextIndex::new();
        let mut settings = ProIndexSettings::new("space-a", "proj-1", vec!["快照".into()]);
        settings.snapshot_index_enabled = true;

        index.pause();
        assert!(index.is_paused());
        assert!(index.status(&settings).paused);
        assert_eq!(
            index
                .ingest_document(
                    sample_doc(
                        "space-a",
                        "proj-1",
                        "快照/v1.md",
                        IndexSourceKind::SnapshotBody,
                        "历史版本正文"
                    ),
                    &settings,
                )
                .unwrap_err(),
            ProjectError::ReadOnly
        );

        index.resume();
        assert!(!index.is_paused());
        assert!(!index.status(&settings).paused);
        index
            .ingest_document(
                sample_doc(
                    "space-a",
                    "proj-1",
                    "快照/v1.md",
                    IndexSourceKind::SnapshotBody,
                    "历史版本正文",
                ),
                &settings,
            )
            .unwrap();
        assert_eq!(index.status(&settings).indexed_documents, 1);
    }
}
