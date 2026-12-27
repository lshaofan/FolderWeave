//! D15/D16 非侵入批注、精确来源截取与跨格式回跳（Q53、Q54）。
//!
//! 所有批注仅保存为项目管理数据，绝不修改原件；原件内容变更或失联时保留原截取文本与历史锚点，
//! 并标记 `needs_review = true` 交由用户人工复核。

use crate::project::ProjectError;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub const ANNOTATION_VERSION: u32 = 1;
const MAX_TEXT_CHARS: usize = 8192;
const MAX_COLOR_CHARS: usize = 32;

/// 11 种非侵入批注类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AnnotationKind {
    Highlight,
    Underline,
    Strikethrough,
    Rectangle,
    Circle,
    Arrow,
    Freehand,
    Text,
    Note,
    Region,
    Numbered,
}

/// 8 类跨格式精确来源锚点。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SourceAnchor {
    PdfPageRect {
        page: u32,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    SheetCellRange {
        sheet: String,
        start_cell: String,
        end_cell: String,
    },
    SlideIndex {
        slide: u32,
    },
    CadCoordLayer {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        space: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hidden_layers: Option<Vec<String>>,
        layer: String,
        x: f64,
        y: f64,
        zoom: f64,
    },
    ImageRect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    MediaTimeRange {
        start_ms: u64,
        end_ms: u64,
    },
    CodeLineRange {
        start_line: u32,
        end_line: u32,
    },
    MarkdownHeading {
        heading: String,
        paragraph_index: u32,
    },
}

fn is_zero(v: &u64) -> bool {
    *v == 0
}

/// 单条非侵入批注记录（严格对齐 `tests/pro-preview-v1.json#annotation`）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationRecord {
    pub version: u32,
    pub id: String,
    pub record_id: String,
    pub kind: AnnotationKind,
    pub text: String,
    pub source_sha256: String,
    pub needs_review: bool,
    pub anchor: SourceAnchor,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excerpt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub created_at_ms: u64,
}

/// 回跳匹配状态。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JumpStatus {
    ExactMatch,
    SourceModified,
    SourceMissing,
}

/// 批注回跳目标结果。原件变化或失联时保留原锚点与原截取文本，仅置 `needs_review = true`。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JumpTarget {
    pub annotation_id: String,
    pub record_id: String,
    pub kind: AnnotationKind,
    pub anchor: SourceAnchor,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excerpt: Option<String>,
    pub source_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_sha256: Option<String>,
    pub needs_review: bool,
    pub status: JumpStatus,
}

fn valid_uuid(value: &str) -> bool {
    Uuid::try_parse(value).is_ok_and(|u| !u.is_nil() && u.to_string() == value)
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn valid_multiline_text(value: &str, max_chars: usize) -> bool {
    value.chars().count() <= max_chars
        && !value
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
}

fn valid_singleline_label(value: &str, max_chars: usize) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty()
        && trimmed.chars().count() <= max_chars
        && !value.chars().any(char::is_control)
}

fn valid_cell_ref(cell: &str) -> bool {
    let bytes = cell.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
        i += 1;
    }
    if i == 0 || i > 3 || i >= bytes.len() {
        return false;
    }
    let digits = &bytes[i..];
    digits.len() <= 7 && matches!(digits[0], b'1'..=b'9') && digits.iter().all(u8::is_ascii_digit)
}

/// 校验来源锚点合法性（坐标有限且非负、页码/行号有效、时间与行区间有序等）。
pub fn validate_anchor(anchor: &SourceAnchor) -> Result<(), ProjectError> {
    let ok = match anchor {
        SourceAnchor::PdfPageRect {
            page,
            x,
            y,
            width,
            height,
        } => {
            *page >= 1
                && x.is_finite()
                && y.is_finite()
                && width.is_finite()
                && height.is_finite()
                && *x >= 0.0
                && *y >= 0.0
                && *width > 0.0
                && *height > 0.0
        }
        SourceAnchor::SheetCellRange {
            sheet,
            start_cell,
            end_cell,
        } => {
            valid_singleline_label(sheet, 128)
                && valid_cell_ref(start_cell)
                && valid_cell_ref(end_cell)
        }
        SourceAnchor::SlideIndex { slide } => *slide >= 1,
        SourceAnchor::CadCoordLayer {
            space,
            hidden_layers,
            layer,
            x,
            y,
            zoom,
        } => {
            let mut seen = HashSet::new();
            hidden_layers.as_ref().is_none_or(|names| {
                names.len() <= 1024
                    && names.iter().all(|name| {
                        name != layer
                            && name.chars().count() <= 128
                            && valid_singleline_label(name, 128)
                            && seen.insert(name)
                    })
            }) && matches!(space.as_deref(), None | Some("model" | "layout"))
                && valid_singleline_label(layer, 128)
                && x.is_finite()
                && y.is_finite()
                && zoom.is_finite()
                && *zoom > 0.0
        }
        SourceAnchor::ImageRect {
            x,
            y,
            width,
            height,
        } => {
            x.is_finite()
                && y.is_finite()
                && width.is_finite()
                && height.is_finite()
                && *x >= 0.0
                && *y >= 0.0
                && *width > 0.0
                && *height > 0.0
        }
        SourceAnchor::MediaTimeRange { start_ms, end_ms } => end_ms >= start_ms,
        SourceAnchor::CodeLineRange {
            start_line,
            end_line,
        } => *start_line >= 1 && end_line >= start_line,
        SourceAnchor::MarkdownHeading { heading, .. } => valid_singleline_label(heading, 256),
    };
    if ok {
        Ok(())
    } else {
        Err(ProjectError::InvalidMetadata)
    }
}

/// 校验单条批注记录的字段完整性与锚点合法性。
pub fn validate_annotation(record: &AnnotationRecord) -> Result<(), ProjectError> {
    if record.version > ANNOTATION_VERSION {
        return Err(ProjectError::NewerFormat);
    }
    if record.version != ANNOTATION_VERSION
        || !valid_uuid(&record.id)
        || !valid_uuid(&record.record_id)
        || !valid_sha256(&record.source_sha256)
        || !valid_multiline_text(&record.text, MAX_TEXT_CHARS)
    {
        return Err(ProjectError::InvalidMetadata);
    }
    if let Some(excerpt) = &record.excerpt {
        if !valid_multiline_text(excerpt, MAX_TEXT_CHARS) {
            return Err(ProjectError::InvalidMetadata);
        }
    }
    if let Some(color) = &record.color {
        if !valid_singleline_label(color, MAX_COLOR_CHARS) {
            return Err(ProjectError::InvalidMetadata);
        }
    }
    validate_anchor(&record.anchor)
}

/// 项目级非侵入批注存储（纯项目数据，绝不改写原件）。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationStore {
    records: Vec<AnnotationRecord>,
}

impl AnnotationStore {
    pub fn new() -> Self {
        Self {
            records: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// 新增非侵入批注，校验 ID、SHA-256、文本与锚点合法性并拒绝重复 ID。
    pub fn add_annotation(&mut self, record: AnnotationRecord) -> Result<(), ProjectError> {
        validate_annotation(&record)?;
        if self.records.iter().any(|existing| existing.id == record.id) {
            return Err(ProjectError::AlreadyExists);
        }
        self.records.push(record);
        Ok(())
    }

    pub fn get(&self, annotation_id: &str) -> Option<&AnnotationRecord> {
        self.records.iter().find(|item| item.id == annotation_id)
    }

    pub fn remove(&mut self, annotation_id: &str) -> Option<AnnotationRecord> {
        let idx = self
            .records
            .iter()
            .position(|item| item.id == annotation_id)?;
        Some(self.records.remove(idx))
    }

    /// 按单条原件 `record_id` 列出关联批注。
    pub fn list_by_record(&self, record_id: &str) -> Vec<&AnnotationRecord> {
        self.records
            .iter()
            .filter(|item| item.record_id == record_id)
            .collect()
    }

    /// 跨格式批量按多个 `record_id` 查询批注。
    pub fn list_by_records(&self, record_ids: &[&str]) -> Vec<&AnnotationRecord> {
        let wanted: HashSet<&str> = record_ids.iter().copied().collect();
        self.records
            .iter()
            .filter(|item| wanted.contains(item.record_id.as_str()))
            .collect()
    }

    /// 按批注类型筛选。
    pub fn list_by_kind(&self, kind: AnnotationKind) -> Vec<&AnnotationRecord> {
        self.records
            .iter()
            .filter(|item| item.kind == kind)
            .collect()
    }

    pub fn list_all(&self) -> &[AnnotationRecord] {
        &self.records
    }

    /// 精确来源回跳校验：
    /// - `current_record_sha256 == Some(record.source_sha256)`：精确回跳高亮，`needs_review = false`；
    /// - 原件已变化或失联（`None`）：保留原截取文本与历史锚点不修改原坐标，返回 `needs_review = true`。
    pub fn jump_back(
        &self,
        annotation_id: &str,
        current_record_sha256: Option<&str>,
    ) -> Result<JumpTarget, ProjectError> {
        let record = self
            .get(annotation_id)
            .ok_or(ProjectError::InvalidMetadata)?;
        if let Some(current_sha) = current_record_sha256 {
            if !valid_sha256(current_sha) {
                return Err(ProjectError::InvalidMetadata);
            }
        }
        let (status, needs_review) = match current_record_sha256 {
            Some(current_sha) if current_sha == record.source_sha256 => {
                (JumpStatus::ExactMatch, false)
            }
            Some(_) => (JumpStatus::SourceModified, true),
            None => (JumpStatus::SourceMissing, true),
        };
        Ok(JumpTarget {
            annotation_id: record.id.clone(),
            record_id: record.record_id.clone(),
            kind: record.kind,
            anchor: record.anchor.clone(),
            text: record.text.clone(),
            excerpt: record.excerpt.clone(),
            source_sha256: record.source_sha256.clone(),
            current_sha256: current_record_sha256.map(str::to_owned),
            needs_review,
            status,
        })
    }

    /// 跨格式批量回跳检查：根据 `record_id -> Option<current_sha256>` 映射生成全部批注回跳状态。
    pub fn jump_back_batch(
        &self,
        current_hashes: &HashMap<String, Option<String>>,
    ) -> Result<Vec<JumpTarget>, ProjectError> {
        let mut results = Vec::with_capacity(self.records.len());
        for record in &self.records {
            let current = current_hashes
                .get(&record.record_id)
                .and_then(|opt| opt.as_deref());
            results.push(self.jump_back(&record.id, current)?);
        }
        Ok(results)
    }

    /// 根据最新原件指纹同步 `needs_review` 标记，绝不修改历史锚点、摘录或原指纹。
    pub fn sync_review_state(
        &mut self,
        record_id: &str,
        current_record_sha256: Option<&str>,
    ) -> Result<usize, ProjectError> {
        if let Some(sha) = current_record_sha256 {
            if !valid_sha256(sha) {
                return Err(ProjectError::InvalidMetadata);
            }
        }
        let mut updated = 0usize;
        for record in &mut self.records {
            if record.record_id != record_id {
                continue;
            }
            let next_flag = match current_record_sha256 {
                Some(sha) => sha != record.source_sha256,
                None => true,
            };
            if record.needs_review != next_flag {
                record.needs_review = next_flag;
                updated += 1;
            }
        }
        Ok(updated)
    }
}

/// 只从调用方已核验的读取句柄计算原件摘要。分块响应授权撤销，不缓存大媒体正文。
pub fn source_digest(
    mut source: impl std::io::Read,
    mut authorized: impl FnMut() -> bool,
) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 128 * 1024];
    while authorized() {
        let n = source.read(&mut buffer)?;
        if n == 0 {
            return Ok(crate::file_ops::hex_lower(&hash.finalize()));
        }
        hash.update(&buffer[..n]);
    }
    Err(std::io::ErrorKind::PermissionDenied.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const SHA_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const ID_1: &str = "11111111-1111-4111-8111-111111111111";
    const ID_2: &str = "22222222-2222-4222-8222-222222222222";
    const ID_3: &str = "33333333-3333-4333-8333-333333333333";
    const REC_PDF: &str = "22222222-2222-4222-8222-222222222222";
    const REC_CAD: &str = "44444444-4444-4444-8444-444444444444";

    fn sample_pdf_annotation() -> AnnotationRecord {
        AnnotationRecord {
            version: ANNOTATION_VERSION,
            id: ID_1.into(),
            record_id: REC_PDF.into(),
            kind: AnnotationKind::Highlight,
            text: "关键尺寸复核".into(),
            source_sha256: SHA_A.into(),
            needs_review: false,
            anchor: SourceAnchor::PdfPageRect {
                page: 1,
                x: 10.0,
                y: 20.0,
                width: 100.0,
                height: 30.0,
            },
            excerpt: None,
            color: None,
            created_at_ms: 0,
        }
    }

    #[test]
    fn matches_pro_preview_v1_annotation_contract() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../tests/pro-preview-v1.json")).unwrap();
        let parsed: AnnotationRecord =
            serde_json::from_value(fixture["annotation"].clone()).unwrap();
        assert_eq!(parsed, sample_pdf_annotation());

        let serialized = serde_json::to_value(&parsed).unwrap();
        assert_eq!(serialized["version"], 1);
        assert_eq!(serialized["id"], ID_1);
        assert_eq!(serialized["recordId"], REC_PDF);
        assert_eq!(serialized["kind"], "highlight");
        assert_eq!(serialized["text"], "关键尺寸复核");
        assert_eq!(serialized["sourceSha256"], SHA_A);
        assert_eq!(serialized["needsReview"], false);
        assert_eq!(serialized["anchor"]["type"], "pdfPageRect");
        assert_eq!(serialized["anchor"]["page"], 1);
        assert!(serialized.get("excerpt").is_none());
        assert!(serialized.get("color").is_none());
        assert!(serialized.get("createdAtMs").is_none());
    }

    #[test]
    fn supports_all_11_kinds_and_all_8_anchors_roundtrip() {
        let all_kinds = [
            (AnnotationKind::Highlight, "\"highlight\""),
            (AnnotationKind::Underline, "\"underline\""),
            (AnnotationKind::Strikethrough, "\"strikethrough\""),
            (AnnotationKind::Rectangle, "\"rectangle\""),
            (AnnotationKind::Circle, "\"circle\""),
            (AnnotationKind::Arrow, "\"arrow\""),
            (AnnotationKind::Freehand, "\"freehand\""),
            (AnnotationKind::Text, "\"text\""),
            (AnnotationKind::Note, "\"note\""),
            (AnnotationKind::Region, "\"region\""),
            (AnnotationKind::Numbered, "\"numbered\""),
        ];
        for (kind, expected_json) in all_kinds {
            assert_eq!(serde_json::to_string(&kind).unwrap(), expected_json);
            let back: AnnotationKind = serde_json::from_str(expected_json).unwrap();
            assert_eq!(back, kind);
        }

        let anchors = [
            SourceAnchor::PdfPageRect {
                page: 2,
                x: 12.5,
                y: 24.0,
                width: 80.0,
                height: 16.0,
            },
            SourceAnchor::SheetCellRange {
                sheet: "预算表".into(),
                start_cell: "B2".into(),
                end_cell: "D12".into(),
            },
            SourceAnchor::SlideIndex { slide: 5 },
            SourceAnchor::CadCoordLayer {
                space: None,
                hidden_layers: None,
                layer: "墙体".into(),
                x: -120.5,
                y: 450.25,
                zoom: 2.0,
            },
            SourceAnchor::ImageRect {
                x: 0.0,
                y: 10.0,
                width: 64.0,
                height: 64.0,
            },
            SourceAnchor::MediaTimeRange {
                start_ms: 1_500,
                end_ms: 4_200,
            },
            SourceAnchor::CodeLineRange {
                start_line: 10,
                end_line: 25,
            },
            SourceAnchor::MarkdownHeading {
                heading: "结构总说明".into(),
                paragraph_index: 3,
            },
        ];

        for anchor in anchors {
            validate_anchor(&anchor).unwrap();
            let raw = serde_json::to_string(&anchor).unwrap();
            let decoded: SourceAnchor = serde_json::from_str(&raw).unwrap();
            assert_eq!(decoded, anchor);
        }
    }

    #[test]
    fn rejects_invalid_ids_hashes_and_anchors() {
        let mut store = AnnotationStore::new();

        // 非法时间区间 end_ms < start_ms
        let mut bad_media = sample_pdf_annotation();
        bad_media.anchor = SourceAnchor::MediaTimeRange {
            start_ms: 500,
            end_ms: 100,
        };
        assert_eq!(
            store.add_annotation(bad_media).unwrap_err(),
            ProjectError::InvalidMetadata
        );

        // 非法代码行区间 end_line < start_line 或 start_line == 0
        let mut bad_code = sample_pdf_annotation();
        bad_code.anchor = SourceAnchor::CodeLineRange {
            start_line: 20,
            end_line: 10,
        };
        assert_eq!(
            store.add_annotation(bad_code).unwrap_err(),
            ProjectError::InvalidMetadata
        );

        // 非法 SHA-256
        let mut bad_sha = sample_pdf_annotation();
        bad_sha.source_sha256 = "not-a-sha256".into();
        assert_eq!(
            store.add_annotation(bad_sha).unwrap_err(),
            ProjectError::InvalidMetadata
        );

        // 非法 UUID
        let mut bad_id = sample_pdf_annotation();
        bad_id.id = "bad-uuid".into();
        assert_eq!(
            store.add_annotation(bad_id).unwrap_err(),
            ProjectError::InvalidMetadata
        );

        // 非法单元格
        let mut bad_cell = sample_pdf_annotation();
        bad_cell.anchor = SourceAnchor::SheetCellRange {
            sheet: "Sheet1".into(),
            start_cell: "0A".into(),
            end_cell: "B2".into(),
        };
        assert_eq!(
            store.add_annotation(bad_cell).unwrap_err(),
            ProjectError::InvalidMetadata
        );
    }

    #[test]
    fn jump_back_preserves_anchor_and_flags_review_when_source_changes_or_missing() {
        let mut store = AnnotationStore::new();
        let mut ann = sample_pdf_annotation();
        ann.excerpt = Some("承重墙厚度 240mm".into());
        ann.color = Some("#f59e0b".into());
        ann.created_at_ms = 1_766_200_000_000;
        let original_anchor = ann.anchor.clone();
        store.add_annotation(ann).unwrap();

        // 1. 原件指纹一致 -> 精确回跳，不需要人工复核
        let exact = store.jump_back(ID_1, Some(SHA_A)).unwrap();
        assert!(!exact.needs_review);
        assert_eq!(exact.status, JumpStatus::ExactMatch);
        assert_eq!(exact.anchor, original_anchor);
        assert_eq!(exact.excerpt.as_deref(), Some("承重墙厚度 240mm"));

        // 2. 原件内容变更 -> 保留原坐标与原摘录不丢失，提示人工复核
        let modified = store.jump_back(ID_1, Some(SHA_B)).unwrap();
        assert!(modified.needs_review);
        assert_eq!(modified.status, JumpStatus::SourceModified);
        assert_eq!(modified.anchor, original_anchor);
        assert_eq!(modified.excerpt.as_deref(), Some("承重墙厚度 240mm"));
        assert_eq!(modified.source_sha256, SHA_A);
        assert_eq!(modified.current_sha256.as_deref(), Some(SHA_B));

        // 3. 原件失联（None）-> 保留原坐标与原摘录，提示人工复核
        let missing = store.jump_back(ID_1, None).unwrap();
        assert!(missing.needs_review);
        assert_eq!(missing.status, JumpStatus::SourceMissing);
        assert_eq!(missing.anchor, original_anchor);
        assert_eq!(missing.excerpt.as_deref(), Some("承重墙厚度 240mm"));

        // 4. 确保存储内原始坐标与摘录纹丝未动
        let stored = store.get(ID_1).unwrap();
        assert_eq!(stored.anchor, original_anchor);
        assert_eq!(stored.source_sha256, SHA_A);
        assert_eq!(stored.excerpt.as_deref(), Some("承重墙厚度 240mm"));
    }

    #[test]
    fn lists_by_record_and_cross_format_batch_queries() {
        let mut store = AnnotationStore::new();
        store.add_annotation(sample_pdf_annotation()).unwrap();
        store
            .add_annotation(AnnotationRecord {
                version: ANNOTATION_VERSION,
                id: ID_2.into(),
                record_id: REC_CAD.into(),
                kind: AnnotationKind::Numbered,
                text: "轴网坐标复核".into(),
                source_sha256: SHA_B.into(),
                needs_review: false,
                anchor: SourceAnchor::CadCoordLayer {
                    space: None,
                    hidden_layers: None,
                    layer: "轴网".into(),
                    x: 1200.0,
                    y: -300.0,
                    zoom: 1.5,
                },
                excerpt: Some("A-1 轴".into()),
                color: None,
                created_at_ms: 100,
            })
            .unwrap();
        store
            .add_annotation(AnnotationRecord {
                version: ANNOTATION_VERSION,
                id: ID_3.into(),
                record_id: REC_PDF.into(),
                kind: AnnotationKind::Note,
                text: "第二条说明".into(),
                source_sha256: SHA_A.into(),
                needs_review: false,
                anchor: SourceAnchor::MarkdownHeading {
                    heading: "变更记录".into(),
                    paragraph_index: 0,
                },
                excerpt: None,
                color: None,
                created_at_ms: 200,
            })
            .unwrap();

        assert_eq!(store.list_by_record(REC_PDF).len(), 2);
        assert_eq!(store.list_by_record(REC_CAD).len(), 1);
        assert_eq!(store.list_by_records(&[REC_PDF, REC_CAD]).len(), 3);
        assert_eq!(store.list_by_kind(AnnotationKind::Numbered).len(), 1);

        let mut hashes = HashMap::new();
        hashes.insert(REC_PDF.to_owned(), Some(SHA_A.to_owned()));
        hashes.insert(REC_CAD.to_owned(), None);
        let batch = store.jump_back_batch(&hashes).unwrap();
        assert_eq!(batch.len(), 3);
        assert_eq!(batch.iter().filter(|item| item.needs_review).count(), 1);

        assert_eq!(store.sync_review_state(REC_CAD, None).unwrap(), 1);
        assert!(store.get(ID_2).unwrap().needs_review);
    }
}
