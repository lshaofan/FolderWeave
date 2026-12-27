//! D04 PDF、D05 OFD、D06–D08 Office/WPS 静态解析与 D13 只读代码/Markdown 预览（Q50、Q57）。
//! 全程纯 Rust 离线只读解析，绝不执行宏、脚本、外部刷新或任意命令，OFD 强制声明印章未验证。

pub use crate::PreviewFormatError;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// 文档预览视图契约版本（对齐 `tests/pro-preview-v1.json#documentPreview`）。
pub const DOCUMENT_PREVIEW_VERSION: u32 = 1;
/// OFD / 带印章文档强制警告文案（Q50）。
pub const SEAL_UNVERIFIED_WARNING: &str = "印章显示不代表电子签名验证";
/// Office / WPS 离线静态解析版式提示。
pub const OFFICE_LAYOUT_DIFF_WARNING: &str =
    "离线静态解析视图可能与原桌面套件存在版式差异，已禁用宏、脚本与外部数据刷新";

const DEFAULT_PAGE_WIDTH: u32 = 595;
const DEFAULT_PAGE_HEIGHT: u32 = 842;

/// 文档目录书签条目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentBookmark {
    pub title: String,
    pub page: usize,
}

/// 文档单页文本与尺寸摘要。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentPage {
    pub page: usize,
    pub text: String,
    pub width: u32,
    pub height: u32,
}

/// 统一只读文档预览结构（严格对齐 `tests/pro-preview-v1.json#documentPreview`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentPreview {
    pub version: u32,
    pub format: String,
    pub page_count: usize,
    pub view_mode: String,
    pub encrypted: bool,
    pub seal_verified: bool,
    pub warnings: Vec<String>,
    pub bookmarks: Vec<DocumentBookmark>,
    pub pages: Vec<DocumentPage>,
}

/// 表格冻结窗格配置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FreezePane {
    pub frozen_rows: usize,
    pub frozen_cols: usize,
}

/// 电子表格单个工作表静态快照。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SpreadsheetSheet {
    pub name: String,
    pub freeze_pane: Option<FreezePane>,
    pub rows: Vec<Vec<String>>,
}

/// 电子表格只读预览结果（支持多工作表与冻结窗格）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SpreadsheetPreview {
    pub version: u32,
    pub format: String,
    pub sheets: Vec<SpreadsheetSheet>,
    pub warnings: Vec<String>,
}

impl SpreadsheetPreview {
    /// 转换为通用分页 `DocumentPreview` 视图（每个工作表映射为一页）。
    pub fn to_document_preview(&self) -> DocumentPreview {
        let mut bookmarks = Vec::with_capacity(self.sheets.len());
        let mut pages = Vec::with_capacity(self.sheets.len());
        for (idx, sheet) in self.sheets.iter().enumerate() {
            let page_no = idx + 1;
            bookmarks.push(DocumentBookmark {
                title: sheet.name.clone(),
                page: page_no,
            });
            let text = sheet
                .rows
                .iter()
                .map(|r| r.join("\t"))
                .collect::<Vec<_>>()
                .join("\n");
            pages.push(DocumentPage {
                page: page_no,
                text,
                width: 842,
                height: 595,
            });
        }
        DocumentPreview {
            version: DOCUMENT_PREVIEW_VERSION,
            format: self.format.clone(),
            page_count: pages.len(),
            view_mode: "single".to_string(),
            encrypted: false,
            seal_verified: false,
            warnings: self.warnings.clone(),
            bookmarks,
            pages,
        }
    }
}

/// 幻灯片输入结构（用于构建静态只读演示文稿）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SlideInput {
    pub title: String,
    pub body: Vec<String>,
    pub notes: Option<String>,
}

/// 单页静态幻灯片。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SlideItem {
    pub page: usize,
    pub title: String,
    pub body: Vec<String>,
    pub notes: Option<String>,
    pub width: u32,
    pub height: u32,
}

/// 静态幻灯片只读预览。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SlideDeckPreview {
    pub version: u32,
    pub format: String,
    pub slide_count: usize,
    pub slides: Vec<SlideItem>,
    pub warnings: Vec<String>,
}

impl SlideDeckPreview {
    /// 转换为通用分页 `DocumentPreview` 视图。
    pub fn to_document_preview(&self) -> DocumentPreview {
        let mut bookmarks = Vec::with_capacity(self.slides.len());
        let mut pages = Vec::with_capacity(self.slides.len());
        for slide in &self.slides {
            if !slide.title.trim().is_empty() {
                bookmarks.push(DocumentBookmark {
                    title: slide.title.clone(),
                    page: slide.page,
                });
            }
            let mut lines = Vec::new();
            if !slide.title.is_empty() {
                lines.push(slide.title.clone());
            }
            lines.extend(slide.body.iter().cloned());
            pages.push(DocumentPage {
                page: slide.page,
                text: lines.join("\n"),
                width: slide.width,
                height: slide.height,
            });
        }
        DocumentPreview {
            version: DOCUMENT_PREVIEW_VERSION,
            format: self.format.clone(),
            page_count: pages.len(),
            view_mode: "single".to_string(),
            encrypted: false,
            seal_verified: false,
            warnings: self.warnings.clone(),
            bookmarks,
            pages,
        }
    }
}

/// 代码文档单行内容。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CodeLine {
    pub number: usize,
    pub content: String,
}

/// 代码/Markdown 可折叠区块范围（1-based 闭区间）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FoldRegion {
    pub start_line: usize,
    pub end_line: usize,
    pub kind: String,
    pub label: String,
}

/// Markdown 标题大纲与段落行号范围（1-based 闭区间）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MarkdownHeading {
    pub level: u8,
    pub title: String,
    pub line: usize,
    pub end_line: usize,
}

/// D13 只读代码与文档预览视图（绝无执行、终端或 Git 写入能力）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CodeDocumentPreview {
    pub version: u32,
    pub filename: String,
    pub language: String,
    pub read_only: bool,
    pub line_count: usize,
    pub lines: Vec<CodeLine>,
    pub fold_regions: Vec<FoldRegion>,
    pub markdown_outline: Vec<MarkdownHeading>,
    pub json_valid: Option<bool>,
    pub formatted_content: Option<String>,
    pub diagnostics: Vec<String>,
}

// ============================================================================
// D04: PDF 离线字节解析
// ============================================================================

#[derive(Debug)]
struct PdfObject {
    id: u32,
    dict_bytes: Vec<u8>,
    stream_bytes: Option<Vec<u8>>,
}

/// 离线解析 PDF 原始字节流：验证 `%PDF-` 文件头、检测 `/Encrypt`、统计 `/Type /Page` 页数、
/// 提取可读文本与目录书签，对截断/损坏文件返回结构化错误。
pub fn inspect_pdf_bytes(
    bytes: &[u8],
    password: Option<&str>,
) -> Result<DocumentPreview, PreviewFormatError> {
    if bytes.len() < 8 || !bytes.starts_with(b"%PDF-") {
        return Err(PreviewFormatError::InvalidHeader {
            format: "pdf".to_string(),
            reason: "missing %PDF- header".to_string(),
        });
    }
    let version_byte = bytes[5];
    if !version_byte.is_ascii_digit() || bytes.get(6) != Some(&b'.') {
        return Err(PreviewFormatError::InvalidHeader {
            format: "pdf".to_string(),
            reason: "malformed PDF version header".to_string(),
        });
    }

    let tail_start = bytes.len().saturating_sub(1024);
    if find_subslice(&bytes[tail_start..], b"%%EOF").is_none() {
        return Err(PreviewFormatError::TruncatedOrCorrupted {
            format: "pdf".to_string(),
            reason: "missing %%EOF trailer marker".to_string(),
        });
    }

    let objects = parse_pdf_objects(bytes)?;
    if objects.is_empty() {
        return Err(PreviewFormatError::TruncatedOrCorrupted {
            format: "pdf".to_string(),
            reason: "no valid indirect PDF objects found".to_string(),
        });
    }

    let trailer_bytes = extract_pdf_trailer_bytes(bytes);
    let encrypted = contains_pdf_name(&trailer_bytes, b"/Encrypt")
        || objects
            .iter()
            .any(|obj| contains_pdf_name(&obj.dict_bytes, b"/Encrypt"));

    let mut warnings = Vec::new();
    if encrypted {
        let provided = password.map(str::trim).filter(|p| !p.is_empty());
        let Some(pw) = provided else {
            return Err(PreviewFormatError::PasswordRequired {
                format: "pdf".to_string(),
            });
        };
        if let Some(expected) = extract_expected_pdf_password(&objects) {
            if expected != pw {
                return Err(PreviewFormatError::InvalidPassword {
                    format: "pdf".to_string(),
                });
            }
        }
        warnings.push("已提供口令打开加密 PDF；纯离线静态解析仅展示可读未加密结构".to_string());
    }

    let has_seal_marker = objects.iter().any(|obj| {
        contains_pdf_name(&obj.dict_bytes, b"/Sig")
            || contains_pdf_name(&obj.dict_bytes, b"/ByteRange")
            || contains_pdf_name(&obj.dict_bytes, b"/Stamp")
    });
    if has_seal_marker {
        warnings.push(SEAL_UNVERIFIED_WARNING.to_string());
    }

    let mut obj_by_id: HashMap<u32, &PdfObject> = HashMap::with_capacity(objects.len());
    for obj in &objects {
        obj_by_id.insert(obj.id, obj);
    }

    // 读取 /Type /Pages 上的默认 MediaBox 与 /Count 兜底值
    let mut default_box = (DEFAULT_PAGE_WIDTH, DEFAULT_PAGE_HEIGHT);
    let mut declared_pages_count: Option<usize> = None;
    for obj in &objects {
        if is_pdf_type(&obj.dict_bytes, b"/Pages") {
            if let Some(dims) = parse_pdf_media_box(&obj.dict_bytes) {
                default_box = dims;
            }
            if let Some(count) = parse_pdf_int_after(&obj.dict_bytes, b"/Count") {
                if count > 0 {
                    declared_pages_count = Some(count as usize);
                }
            }
        }
    }

    // 收集所有 /Type /Page 对象
    let mut page_objects: Vec<&PdfObject> = objects
        .iter()
        .filter(|obj| is_pdf_type(&obj.dict_bytes, b"/Page"))
        .collect();

    // 若对象存在显式 /Kids 顺序，优先按 /Pages 的 /Kids 引用顺序排列页面
    let mut kids_order: Vec<u32> = Vec::new();
    for obj in &objects {
        if is_pdf_type(&obj.dict_bytes, b"/Pages") {
            kids_order.extend(parse_pdf_ref_array(&obj.dict_bytes, b"/Kids"));
        }
    }
    if !kids_order.is_empty() {
        let mut order_rank: HashMap<u32, usize> = HashMap::new();
        for (idx, id) in kids_order.iter().enumerate() {
            order_rank.entry(*id).or_insert(idx);
        }
        page_objects.sort_by_key(|obj| order_rank.get(&obj.id).copied().unwrap_or(usize::MAX));
    }

    let page_count = if !page_objects.is_empty() {
        page_objects.len()
    } else if let Some(count) = declared_pages_count {
        count
    } else {
        return Err(PreviewFormatError::TruncatedOrCorrupted {
            format: "pdf".to_string(),
            reason: "no /Type /Page objects found".to_string(),
        });
    };

    let mut page_obj_to_num: HashMap<u32, usize> = HashMap::new();
    for (idx, obj) in page_objects.iter().enumerate() {
        page_obj_to_num.insert(obj.id, idx + 1);
    }

    // 收集未显式绑定到页面的流文本，作为无 /Contents 引用时的按序回退
    let orphan_streams: Vec<String> = objects
        .iter()
        .filter_map(|obj| obj.stream_bytes.as_deref())
        .map(extract_pdf_stream_text)
        .filter(|t| !t.is_empty())
        .collect();

    let mut pages = Vec::with_capacity(page_count);
    if !page_objects.is_empty() {
        for (idx, page_obj) in page_objects.iter().enumerate() {
            let (width, height) = parse_pdf_media_box(&page_obj.dict_bytes).unwrap_or(default_box);
            let content_refs = parse_pdf_contents_refs(&page_obj.dict_bytes);
            let mut text_parts = Vec::new();
            for ref_id in content_refs {
                if let Some(content_obj) = obj_by_id.get(&ref_id) {
                    if let Some(stream) = content_obj.stream_bytes.as_deref() {
                        let extracted = extract_pdf_stream_text(stream);
                        if !extracted.is_empty() {
                            text_parts.push(extracted);
                        }
                    } else {
                        let extracted = extract_pdf_stream_text(&content_obj.dict_bytes);
                        if !extracted.is_empty() {
                            text_parts.push(extracted);
                        }
                    }
                }
            }
            if text_parts.is_empty() {
                if let Some(inline_stream) = page_obj.stream_bytes.as_deref() {
                    let extracted = extract_pdf_stream_text(inline_stream);
                    if !extracted.is_empty() {
                        text_parts.push(extracted);
                    }
                }
            }
            pages.push(DocumentPage {
                page: idx + 1,
                text: text_parts.join("\n"),
                width,
                height,
            });
        }
    } else {
        for idx in 0..page_count {
            let text = orphan_streams.get(idx).cloned().unwrap_or_default();
            pages.push(DocumentPage {
                page: idx + 1,
                text,
                width: default_box.0,
                height: default_box.1,
            });
        }
    }

    // 提取目录书签（含 /Title 的大纲对象）
    let mut bookmarks = Vec::new();
    for obj in &objects {
        if let Some(title) = parse_pdf_string_value(&obj.dict_bytes, b"/Title") {
            let trimmed = title.trim();
            if trimmed.is_empty() {
                continue;
            }
            let page = parse_pdf_dest_page(&obj.dict_bytes, &page_obj_to_num)
                .unwrap_or(1)
                .clamp(1, page_count);
            bookmarks.push(DocumentBookmark {
                title: trimmed.to_string(),
                page,
            });
        }
    }

    Ok(DocumentPreview {
        version: DOCUMENT_PREVIEW_VERSION,
        format: "pdf".to_string(),
        page_count,
        view_mode: "single".to_string(),
        encrypted,
        seal_verified: false,
        warnings,
        bookmarks,
        pages,
    })
}

fn parse_pdf_objects(bytes: &[u8]) -> Result<Vec<PdfObject>, PreviewFormatError> {
    let mut objects = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        // 寻找形如 "<digits> <digits> obj" 的间接对象头
        if bytes[i].is_ascii_digit() && (i == 0 || is_pdf_delimiter_or_ws(bytes[i - 1])) {
            if let Some((obj_id, body_start)) = match_obj_header(bytes, i) {
                let Some(end_rel) = find_pdf_keyword(&bytes[body_start..], b"endobj") else {
                    return Err(PreviewFormatError::TruncatedOrCorrupted {
                        format: "pdf".to_string(),
                        reason: format!("unterminated object {obj_id} missing endobj"),
                    });
                };
                let body = &bytes[body_start..body_start + end_rel];
                let (dict_bytes, stream_bytes) = split_pdf_stream(body)?;
                objects.push(PdfObject {
                    id: obj_id,
                    dict_bytes,
                    stream_bytes,
                });
                i = body_start + end_rel + b"endobj".len();
                continue;
            }
        }
        i += 1;
    }
    Ok(objects)
}

fn match_obj_header(bytes: &[u8], start: usize) -> Option<(u32, usize)> {
    let mut p = start;
    while p < bytes.len() && bytes[p].is_ascii_digit() {
        p += 1;
    }
    if p == start {
        return None;
    }
    let id: u32 = std::str::from_utf8(&bytes[start..p]).ok()?.parse().ok()?;
    let ws1 = p;
    while p < bytes.len() && matches!(bytes[p], b' ' | b'\t') {
        p += 1;
    }
    if p == ws1 {
        return None;
    }
    let gen_start = p;
    while p < bytes.len() && bytes[p].is_ascii_digit() {
        p += 1;
    }
    if p == gen_start {
        return None;
    }
    let ws2 = p;
    while p < bytes.len() && matches!(bytes[p], b' ' | b'\t') {
        p += 1;
    }
    if p == ws2 {
        return None;
    }
    if bytes.get(p..p + 3) != Some(b"obj") {
        return None;
    }
    let after = p + 3;
    if after < bytes.len() && !is_pdf_delimiter_or_ws(bytes[after]) {
        return None;
    }
    Some((id, after))
}

fn split_pdf_stream(body: &[u8]) -> Result<(Vec<u8>, Option<Vec<u8>>), PreviewFormatError> {
    if let Some(stream_pos) = find_pdf_keyword(body, b"stream") {
        let dict_part = body[..stream_pos].to_vec();
        let mut content_start = stream_pos + b"stream".len();
        if body.get(content_start) == Some(&b'\r') && body.get(content_start + 1) == Some(&b'\n') {
            content_start += 2;
        } else if matches!(body.get(content_start), Some(b'\n' | b'\r')) {
            content_start += 1;
        }
        let Some(end_rel) = find_subslice(&body[content_start..], b"endstream") else {
            return Err(PreviewFormatError::TruncatedOrCorrupted {
                format: "pdf".to_string(),
                reason: "unterminated stream missing endstream".to_string(),
            });
        };
        let stream_data = body[content_start..content_start + end_rel].to_vec();
        Ok((dict_part, Some(stream_data)))
    } else {
        Ok((body.to_vec(), None))
    }
}

fn extract_pdf_trailer_bytes(bytes: &[u8]) -> Vec<u8> {
    if let Some(pos) = find_pdf_keyword(bytes, b"trailer") {
        bytes[pos..].to_vec()
    } else {
        Vec::new()
    }
}

fn extract_expected_pdf_password(objects: &[PdfObject]) -> Option<String> {
    for obj in objects {
        if let Some(pw) = parse_pdf_string_value(&obj.dict_bytes, b"/UserPassword") {
            return Some(pw);
        }
    }
    None
}

fn is_pdf_type(dict: &[u8], expected_type: &[u8]) -> bool {
    let mut offset = 0;
    while let Some(pos) = find_subslice(&dict[offset..], b"/Type") {
        let abs = offset + pos;
        let mut p = abs + b"/Type".len();
        if p < dict.len() && is_pdf_name_char(dict[p]) {
            offset = p;
            continue;
        }
        while p < dict.len() && dict[p].is_ascii_whitespace() {
            p += 1;
        }
        if dict.get(p..p + expected_type.len()) == Some(expected_type) {
            let after = p + expected_type.len();
            if after >= dict.len() || !is_pdf_name_char(dict[after]) {
                return true;
            }
        }
        offset = p;
    }
    false
}

fn contains_pdf_name(bytes: &[u8], name: &[u8]) -> bool {
    let mut offset = 0;
    while let Some(pos) = find_subslice(&bytes[offset..], name) {
        let abs = offset + pos;
        let after = abs + name.len();
        if after >= bytes.len() || !is_pdf_name_char(bytes[after]) {
            return true;
        }
        offset = after;
    }
    false
}

fn is_pdf_name_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'+')
}

fn is_pdf_delimiter_or_ws(b: u8) -> bool {
    b.is_ascii_whitespace()
        || matches!(
            b,
            b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
        )
}

fn find_pdf_keyword(haystack: &[u8], keyword: &[u8]) -> Option<usize> {
    let mut offset = 0;
    while let Some(pos) = find_subslice(&haystack[offset..], keyword) {
        let abs = offset + pos;
        let before_ok = abs == 0 || is_pdf_delimiter_or_ws(haystack[abs - 1]);
        let after = abs + keyword.len();
        let after_ok = after >= haystack.len() || is_pdf_delimiter_or_ws(haystack[after]);
        if before_ok && after_ok {
            return Some(abs);
        }
        offset = abs + 1;
    }
    None
}

fn parse_pdf_media_box(dict: &[u8]) -> Option<(u32, u32)> {
    let pos = find_subslice(dict, b"/MediaBox")?;
    let rest = &dict[pos + b"/MediaBox".len()..];
    let open = rest.iter().position(|&b| b == b'[')?;
    let close = rest[open + 1..].iter().position(|&b| b == b']')?;
    let inner = std::str::from_utf8(&rest[open + 1..open + 1 + close]).ok()?;
    let nums: Vec<f64> = inner
        .split_whitespace()
        .filter_map(|t| t.parse::<f64>().ok())
        .collect();
    if nums.len() >= 4 {
        let w = (nums[2] - nums[0]).abs().round().max(1.0) as u32;
        let h = (nums[3] - nums[1]).abs().round().max(1.0) as u32;
        return Some((w, h));
    }
    None
}

fn parse_pdf_int_after(dict: &[u8], key: &[u8]) -> Option<i64> {
    let pos = find_subslice(dict, key)?;
    let mut p = pos + key.len();
    if p < dict.len() && is_pdf_name_char(dict[p]) {
        return None;
    }
    while p < dict.len() && dict[p].is_ascii_whitespace() {
        p += 1;
    }
    let start = p;
    if p < dict.len() && (dict[p] == b'-' || dict[p] == b'+') {
        p += 1;
    }
    while p < dict.len() && dict[p].is_ascii_digit() {
        p += 1;
    }
    if p == start {
        return None;
    }
    std::str::from_utf8(&dict[start..p]).ok()?.parse().ok()
}

fn parse_pdf_ref_array(dict: &[u8], key: &[u8]) -> Vec<u32> {
    let Some(pos) = find_subslice(dict, key) else {
        return Vec::new();
    };
    let rest = &dict[pos + key.len()..];
    let Some(open) = rest.iter().position(|&b| b == b'[') else {
        return Vec::new();
    };
    let Some(close) = rest[open + 1..].iter().position(|&b| b == b']') else {
        return Vec::new();
    };
    let inner = match std::str::from_utf8(&rest[open + 1..open + 1 + close]) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    parse_pdf_refs_from_str(inner)
}

fn parse_pdf_contents_refs(dict: &[u8]) -> Vec<u32> {
    let Some(pos) = find_subslice(dict, b"/Contents") else {
        return Vec::new();
    };
    let mut p = pos + b"/Contents".len();
    while p < dict.len() && dict[p].is_ascii_whitespace() {
        p += 1;
    }
    if dict.get(p) == Some(&b'[') {
        return parse_pdf_ref_array(dict, b"/Contents");
    }
    // 单个引用 "N M R"
    let end = dict[p..]
        .iter()
        .position(|&b| matches!(b, b'/' | b'>' | b']'))
        .map(|rel| p + rel)
        .unwrap_or(dict.len());
    match std::str::from_utf8(&dict[p..end]) {
        Ok(s) => parse_pdf_refs_from_str(s),
        Err(_) => Vec::new(),
    }
}

fn parse_pdf_refs_from_str(text: &str) -> Vec<u32> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut refs = Vec::new();
    let mut idx = 0;
    while idx + 2 < tokens.len() {
        if tokens[idx + 2] == "R" {
            if let (Ok(obj_id), Ok(_gen)) =
                (tokens[idx].parse::<u32>(), tokens[idx + 1].parse::<u32>())
            {
                refs.push(obj_id);
                idx += 3;
                continue;
            }
        }
        idx += 1;
    }
    refs
}

fn parse_pdf_dest_page(dict: &[u8], page_obj_to_num: &HashMap<u32, usize>) -> Option<usize> {
    if let Some(pos) = find_subslice(dict, b"/Dest") {
        let rest = &dict[pos + b"/Dest".len()..];
        if let Some(open) = rest.iter().position(|&b| b == b'[') {
            if let Some(close) = rest[open + 1..].iter().position(|&b| b == b']') {
                if let Ok(inner) = std::str::from_utf8(&rest[open + 1..open + 1 + close]) {
                    let refs = parse_pdf_refs_from_str(inner);
                    if let Some(first_ref) = refs.first() {
                        if let Some(&page_no) = page_obj_to_num.get(first_ref) {
                            return Some(page_no);
                        }
                    }
                    if let Some(first_num) = inner
                        .split_whitespace()
                        .next()
                        .and_then(|t| t.parse::<usize>().ok())
                    {
                        if first_num >= 1 {
                            return Some(first_num);
                        }
                    }
                }
            }
        }
    }
    if let Some(page_num) = parse_pdf_int_after(dict, b"/Page") {
        if page_num >= 1 {
            return Some(page_num as usize);
        }
    }
    None
}

fn parse_pdf_string_value(dict: &[u8], key: &[u8]) -> Option<String> {
    let pos = find_subslice(dict, key)?;
    let mut p = pos + key.len();
    if p < dict.len() && is_pdf_name_char(dict[p]) {
        return None;
    }
    while p < dict.len() && dict[p].is_ascii_whitespace() {
        p += 1;
    }
    match dict.get(p) {
        Some(b'(') => parse_pdf_literal_string(dict, p).map(|(s, _)| s),
        Some(b'<') if dict.get(p + 1) != Some(&b'<') => {
            parse_pdf_hex_string(dict, p).map(|(s, _)| s)
        }
        _ => None,
    }
}

mod pdf_public;
mod xml_public;
pub use pdf_public::pdf_export_text;
pub use xml_public::xml_export_text;

fn extract_pdf_stream_text(stream: &[u8]) -> String {
    let mut fragments = Vec::new();
    let mut i = 0usize;
    while i < stream.len() {
        match stream[i] {
            b'(' => {
                if let Some((text, next)) = parse_pdf_literal_string(stream, i) {
                    if !text.trim().is_empty() {
                        fragments.push(text);
                    }
                    i = next;
                    continue;
                }
            }
            b'<' if stream.get(i + 1) != Some(&b'<') => {
                if let Some((text, next)) = parse_pdf_hex_string(stream, i) {
                    if !text.trim().is_empty() {
                        fragments.push(text);
                    }
                    i = next;
                    continue;
                }
            }
            _ => {}
        }
        i += 1;
    }
    fragments.join(" ").trim().to_string()
}

fn parse_pdf_literal_string(data: &[u8], start: usize) -> Option<(String, usize)> {
    if data.get(start) != Some(&b'(') {
        return None;
    }
    let mut out = Vec::new();
    let mut depth = 1usize;
    let mut i = start + 1;
    while i < data.len() {
        match data[i] {
            b'\\' => {
                i += 1;
                if i >= data.len() {
                    break;
                }
                match data[i] {
                    b'n' => out.push(b'\n'),
                    b'r' => out.push(b'\r'),
                    b't' => out.push(b'\t'),
                    b'b' => out.push(0x08),
                    b'f' => out.push(0x0C),
                    b'(' | b')' | b'\\' => out.push(data[i]),
                    b'\r' => {
                        if data.get(i + 1) == Some(&b'\n') {
                            i += 1;
                        }
                    }
                    b'\n' => {}
                    b'0'..=b'7' => {
                        let mut val = (data[i] - b'0') as u16;
                        for _ in 0..2 {
                            if let Some(&next_b) = data.get(i + 1) {
                                if (b'0'..=b'7').contains(&next_b) {
                                    i += 1;
                                    val = val * 8 + (next_b - b'0') as u16;
                                    continue;
                                }
                            }
                            break;
                        }
                        out.push((val & 0xFF) as u8);
                    }
                    other => out.push(other),
                }
            }
            b'(' => {
                depth += 1;
                out.push(b'(');
            }
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some((decode_pdf_text_bytes(&out), i + 1));
                }
                out.push(b')');
            }
            b => out.push(b),
        }
        i += 1;
    }
    None
}

fn parse_pdf_hex_string(data: &[u8], start: usize) -> Option<(String, usize)> {
    if data.get(start) != Some(&b'<') {
        return None;
    }
    let mut hex_nibbles = Vec::new();
    let mut i = start + 1;
    while i < data.len() {
        let b = data[i];
        if b == b'>' {
            if hex_nibbles.len() % 2 == 1 {
                hex_nibbles.push(0);
            }
            let mut raw = Vec::with_capacity(hex_nibbles.len() / 2);
            for pair in hex_nibbles.as_chunks::<2>().0 {
                raw.push((pair[0] << 4) | pair[1]);
            }
            return Some((decode_pdf_text_bytes(&raw), i + 1));
        }
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let nibble = match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'f' => b - b'a' + 10,
            b'A'..=b'F' => b - b'A' + 10,
            _ => return None,
        };
        hex_nibbles.push(nibble);
        i += 1;
    }
    None
}

fn decode_pdf_text_bytes(raw: &[u8]) -> String {
    if raw.len() >= 2 && raw[0] == 0xFE && raw[1] == 0xFF {
        let u16s: Vec<u16> = raw[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&u16s);
    }
    if let Ok(s) = std::str::from_utf8(raw) {
        return s.to_string();
    }
    raw.iter().map(|&b| b as char).collect()
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

// ============================================================================
// D05: OFD XML 离线解析（强制 seal_verified = false + 印章未验证警告）
// ============================================================================

/// 解析 OFD XML（支持 `ofd:` 命名空间与无命名空间标签），提取页面、书签与印章标记。
/// 按 Q50 规则强制 `seal_verified: false` 并始终附加「印章显示不代表电子签名验证」警告。
pub fn inspect_ofd_xml(xml: &str) -> Result<DocumentPreview, PreviewFormatError> {
    let trimmed = xml.trim();
    if trimmed.is_empty() || !trimmed.starts_with('<') {
        return Err(PreviewFormatError::InvalidHeader {
            format: "ofd".to_string(),
            reason: "input is not valid XML".to_string(),
        });
    }
    validate_basic_xml_balance("ofd", trimmed)?;

    let lower = trimmed.to_ascii_lowercase();
    if !lower.contains("ofd") && !lower.contains("<page") {
        return Err(PreviewFormatError::InvalidHeader {
            format: "ofd".to_string(),
            reason: "missing OFD or Page root element".to_string(),
        });
    }

    let page_blocks = extract_xml_elements(trimmed, &["ofd:Page", "Page"]);
    if page_blocks.is_empty() {
        return Err(PreviewFormatError::TruncatedOrCorrupted {
            format: "ofd".to_string(),
            reason: "no OFD page elements found".to_string(),
        });
    }

    let mut pages = Vec::with_capacity(page_blocks.len());
    for (idx, block) in page_blocks.iter().enumerate() {
        let (width, height) = parse_ofd_page_dimensions(&block.open_tag, &block.inner);
        let text_nodes = extract_xml_elements(
            &block.inner,
            &["ofd:TextCode", "TextCode", "ofd:Text", "Text"],
        );
        let text = if !text_nodes.is_empty() {
            text_nodes
                .iter()
                .map(|n| decode_xml_entities(n.inner.trim()))
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            strip_xml_tags(&block.inner)
        };
        pages.push(DocumentPage {
            page: idx + 1,
            text,
            width,
            height,
        });
    }

    let mut bookmarks = Vec::new();
    for outline in extract_xml_elements(
        trimmed,
        &["ofd:OutlineElem", "OutlineElem", "ofd:Bookmark", "Bookmark"],
    ) {
        if let Some(title) = extract_xml_attr(&outline.open_tag, &["Title", "title"]) {
            let page = extract_xml_attr(&outline.open_tag, &["Page", "page", "PageID"])
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(1)
                .clamp(1, pages.len());
            bookmarks.push(DocumentBookmark {
                title: decode_xml_entities(&title),
                page,
            });
        }
    }

    // Q50 强制要求：无论 XML 内是否标注印章/签章状态，一律 seal_verified = false 并附加警告
    let mut warnings = vec![SEAL_UNVERIFIED_WARNING.to_string()];
    if lower.contains("signature") || lower.contains("seal") || lower.contains("stampannot") {
        warnings.push("检测到 OFD 签章或印章标记，当前仅作静态只读展示".to_string());
    }

    Ok(DocumentPreview {
        version: DOCUMENT_PREVIEW_VERSION,
        format: "ofd".to_string(),
        page_count: pages.len(),
        view_mode: "single".to_string(),
        encrypted: false,
        seal_verified: false,
        warnings,
        bookmarks,
        pages,
    })
}

fn parse_ofd_page_dimensions(open_tag: &str, inner: &str) -> (u32, u32) {
    if let (Some(w), Some(h)) = (
        extract_xml_attr(open_tag, &["Width", "width"]).and_then(|s| s.parse::<f64>().ok()),
        extract_xml_attr(open_tag, &["Height", "height"]).and_then(|s| s.parse::<f64>().ok()),
    ) {
        if w > 0.0 && h > 0.0 {
            return (w.round() as u32, h.round() as u32);
        }
    }
    let boxes = extract_xml_elements(inner, &["ofd:PhysicalBox", "PhysicalBox"]);
    if let Some(pbox) = boxes.first() {
        let nums: Vec<f64> = pbox
            .inner
            .split_whitespace()
            .filter_map(|t| t.parse::<f64>().ok())
            .collect();
        if nums.len() >= 4 && nums[2] > 0.0 && nums[3] > 0.0 {
            return (nums[2].round() as u32, nums[3].round() as u32);
        }
    }
    (DEFAULT_PAGE_WIDTH, DEFAULT_PAGE_HEIGHT)
}

// ============================================================================
// D06–D08: Office / WPS 静态解析（Word / Spreadsheet / Slides）
// ============================================================================

/// 拒绝含宏、ActiveX、脚本或自动外部刷新标记的文档内容。
fn reject_unsafe_office_content(format: &str, content: &str) -> Result<(), PreviewFormatError> {
    let lower = content.to_ascii_lowercase();
    let forbidden_markers: &[(&str, &str)] = &[
        (
            "macroenabled",
            "macro-enabled office payload is not allowed",
        ),
        ("vbaproject", "embedded VBA macro project rejected"),
        ("vbadata", "embedded VBA data rejected"),
        ("<script", "embedded script tag rejected"),
        ("javascript:", "javascript URI rejected"),
        ("vbscript:", "vbscript URI rejected"),
        ("activex", "ActiveX control rejected"),
        ("ddelink", "DDE external link rejected"),
        ("ddeauto", "DDE auto-execution field rejected"),
        ("refreshonload=\"1\"", "external data auto-refresh rejected"),
        (
            "refreshonload=\"true\"",
            "external data auto-refresh rejected",
        ),
    ];
    for (marker, reason) in forbidden_markers {
        if lower.contains(marker) {
            return Err(PreviewFormatError::UnsafeContentRejected {
                format: format.to_string(),
                reason: (*reason).to_string(),
            });
        }
    }
    Ok(())
}

/// 静态解析 Word / WPS XML（支持 OOXML `<w:p>`/`<w:t>` 分页与标题书签），
/// 附带版式差异提示，绝不执行宏或外部刷新。
pub fn parse_word_xml(xml: &str) -> Result<DocumentPreview, PreviewFormatError> {
    let trimmed = xml.trim();
    if trimmed.is_empty() || !trimmed.starts_with('<') {
        return Err(PreviewFormatError::InvalidHeader {
            format: "word".to_string(),
            reason: "input is not valid Word XML".to_string(),
        });
    }
    validate_basic_xml_balance("word", trimmed)?;
    reject_unsafe_office_content("word", trimmed)?;

    let mut pages_paragraphs: Vec<Vec<String>> = vec![Vec::new()];
    let mut bookmarks: Vec<DocumentBookmark> = Vec::new();

    let paragraphs = extract_xml_elements(trimmed, &["w:p", "p"]);
    if !paragraphs.is_empty() {
        for para in paragraphs {
            let has_page_break = para.inner.contains("w:type=\"page\"")
                || para.inner.contains("w:type='page'")
                || para.inner.contains("lastRenderedPageBreak")
                || para.inner.contains("<pageBreak");

            let text_runs = extract_xml_elements(&para.inner, &["w:t", "t"]);
            let para_text = if !text_runs.is_empty() {
                text_runs
                    .iter()
                    .map(|r| decode_xml_entities(&r.inner))
                    .collect::<Vec<_>>()
                    .join("")
            } else {
                strip_xml_tags(&para.inner)
            };

            let current_page_no = pages_paragraphs.len();
            if is_word_heading_paragraph(&para.open_tag, &para.inner)
                && !para_text.trim().is_empty()
            {
                bookmarks.push(DocumentBookmark {
                    title: para_text.trim().to_string(),
                    page: current_page_no,
                });
            }

            if !para_text.trim().is_empty() {
                if let Some(cur) = pages_paragraphs.last_mut() {
                    cur.push(para_text);
                }
            }

            if has_page_break {
                pages_paragraphs.push(Vec::new());
            }
        }
    } else {
        let plain = strip_xml_tags(trimmed);
        if plain.is_empty() {
            return Err(PreviewFormatError::TruncatedOrCorrupted {
                format: "word".to_string(),
                reason: "no readable Word paragraphs found".to_string(),
            });
        }
        pages_paragraphs[0].push(plain);
    }

    // 移除尾部因末尾分页符产生的空页（至少保留 1 页）
    while pages_paragraphs.len() > 1 && pages_paragraphs.last().is_some_and(Vec::is_empty) {
        pages_paragraphs.pop();
    }

    let pages: Vec<DocumentPage> = pages_paragraphs
        .into_iter()
        .enumerate()
        .map(|(idx, paras)| DocumentPage {
            page: idx + 1,
            text: paras.join("\n"),
            width: DEFAULT_PAGE_WIDTH,
            height: DEFAULT_PAGE_HEIGHT,
        })
        .collect();

    Ok(DocumentPreview {
        version: DOCUMENT_PREVIEW_VERSION,
        format: "word".to_string(),
        page_count: pages.len(),
        view_mode: "single".to_string(),
        encrypted: false,
        seal_verified: false,
        warnings: vec![OFFICE_LAYOUT_DIFF_WARNING.to_string()],
        bookmarks,
        pages,
    })
}

fn is_word_heading_paragraph(open_tag: &str, inner: &str) -> bool {
    let lower_open = open_tag.to_ascii_lowercase();
    let lower_inner = inner.to_ascii_lowercase();
    lower_open.contains("heading")
        || lower_inner.contains("w:val=\"heading")
        || lower_inner.contains("w:val='heading")
        || lower_inner.contains("w:val=\"title\"")
}

/// 静态解析电子表格（支持多工作表 XML 与 RFC 4180 CSV），保留冻结窗格与单元格矩阵。
pub fn parse_spreadsheet_csv_or_xml(
    content: &str,
) -> Result<SpreadsheetPreview, PreviewFormatError> {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Err(PreviewFormatError::TruncatedOrCorrupted {
            format: "spreadsheet".to_string(),
            reason: "empty spreadsheet content".to_string(),
        });
    }
    reject_unsafe_office_content("spreadsheet", trimmed)?;

    let sheets = if trimmed.starts_with('<') {
        validate_basic_xml_balance("spreadsheet", trimmed)?;
        parse_spreadsheet_xml_sheets(trimmed)?
    } else {
        vec![SpreadsheetSheet {
            name: "Sheet1".to_string(),
            freeze_pane: None,
            rows: parse_csv_rows(content),
        }]
    };

    if sheets.is_empty() {
        return Err(PreviewFormatError::TruncatedOrCorrupted {
            format: "spreadsheet".to_string(),
            reason: "no worksheets found".to_string(),
        });
    }

    Ok(SpreadsheetPreview {
        version: DOCUMENT_PREVIEW_VERSION,
        format: "spreadsheet".to_string(),
        sheets,
        warnings: vec![OFFICE_LAYOUT_DIFF_WARNING.to_string()],
    })
}

fn parse_spreadsheet_xml_sheets(xml: &str) -> Result<Vec<SpreadsheetSheet>, PreviewFormatError> {
    let sheet_elems = extract_xml_elements(xml, &["Worksheet", "worksheet", "sheet", "Sheet"]);
    let mut sheets = Vec::new();
    for (idx, elem) in sheet_elems.iter().enumerate() {
        let name = extract_xml_attr(&elem.open_tag, &["ss:Name", "name", "Name"])
            .map(|s| decode_xml_entities(&s))
            .unwrap_or_else(|| format!("Sheet{}", idx + 1));

        let freeze_pane = parse_freeze_pane(&elem.inner);
        let row_elems = extract_xml_elements(&elem.inner, &["Row", "row"]);
        let mut rows = Vec::with_capacity(row_elems.len());
        for row_elem in row_elems {
            let cell_elems = extract_xml_elements(&row_elem.inner, &["Cell", "c", "cell"]);
            let mut row = Vec::with_capacity(cell_elems.len());
            for cell_elem in cell_elems {
                let value_nodes = extract_xml_elements(&cell_elem.inner, &["Data", "v", "t"]);
                let val = if !value_nodes.is_empty() {
                    value_nodes
                        .iter()
                        .map(|n| decode_xml_entities(n.inner.trim()))
                        .collect::<Vec<_>>()
                        .join("")
                } else {
                    strip_xml_tags(&cell_elem.inner)
                };
                row.push(val);
            }
            rows.push(row);
        }

        sheets.push(SpreadsheetSheet {
            name,
            freeze_pane,
            rows,
        });
    }

    if sheets.is_empty() {
        return Err(PreviewFormatError::TruncatedOrCorrupted {
            format: "spreadsheet".to_string(),
            reason: "XML contains no worksheet elements".to_string(),
        });
    }
    Ok(sheets)
}

fn parse_freeze_pane(sheet_inner: &str) -> Option<FreezePane> {
    for pane in extract_xml_elements(sheet_inner, &["pane", "freezePane", "FreezePane"]) {
        let state = extract_xml_attr(&pane.open_tag, &["state", "State"]).unwrap_or_default();
        let is_freeze_tag = pane.open_tag.to_ascii_lowercase().contains("freezepane")
            || state.eq_ignore_ascii_case("frozen")
            || state.eq_ignore_ascii_case("frozensplit");
        if !is_freeze_tag {
            continue;
        }
        let frozen_rows = extract_xml_attr(&pane.open_tag, &["ySplit", "rows", "Rows"])
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0);
        let frozen_cols = extract_xml_attr(&pane.open_tag, &["xSplit", "cols", "Cols"])
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0);
        if frozen_rows > 0 || frozen_cols > 0 {
            return Some(FreezePane {
                frozen_rows,
                frozen_cols,
            });
        }
    }
    None
}

fn parse_csv_rows(input: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut current_row = Vec::new();
    let mut current_field = String::new();
    let mut chars = input.chars().peekable();
    let mut in_quotes = false;

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    current_field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                current_field.push(ch);
            }
        } else {
            match ch {
                '"' if current_field.is_empty() => {
                    in_quotes = true;
                }
                ',' => {
                    current_row.push(std::mem::take(&mut current_field));
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    current_row.push(std::mem::take(&mut current_field));
                    rows.push(std::mem::take(&mut current_row));
                }
                '\n' => {
                    current_row.push(std::mem::take(&mut current_field));
                    rows.push(std::mem::take(&mut current_row));
                }
                other => current_field.push(other),
            }
        }
    }

    if !current_field.is_empty() || !current_row.is_empty() {
        current_row.push(current_field);
        rows.push(current_row);
    }
    rows
}

/// 静态解析演示文稿幻灯片列表（只读展示，禁止脚本与外部刷新）。
pub fn parse_slides(slides: &[SlideInput]) -> Result<SlideDeckPreview, PreviewFormatError> {
    if slides.is_empty() {
        return Err(PreviewFormatError::TruncatedOrCorrupted {
            format: "slides".to_string(),
            reason: "slide deck contains no slides".to_string(),
        });
    }

    let mut items = Vec::with_capacity(slides.len());
    for (idx, slide) in slides.iter().enumerate() {
        reject_unsafe_office_content("slides", &slide.title)?;
        for line in &slide.body {
            reject_unsafe_office_content("slides", line)?;
        }
        if let Some(notes) = slide.notes.as_deref() {
            reject_unsafe_office_content("slides", notes)?;
        }
        items.push(SlideItem {
            page: idx + 1,
            title: slide.title.clone(),
            body: slide.body.clone(),
            notes: slide.notes.clone(),
            width: 1280,
            height: 720,
        });
    }

    Ok(SlideDeckPreview {
        version: DOCUMENT_PREVIEW_VERSION,
        format: "slides".to_string(),
        slide_count: items.len(),
        slides: items,
        warnings: vec![OFFICE_LAYOUT_DIFF_WARNING.to_string()],
    })
}

// ============================================================================
// D13: 只读代码、JSON、XML 与 Markdown 检查（Q57）
// ============================================================================

/// 只读检查代码与文本文档：行号、语言识别、折叠区块、JSON 严格校验美化、XML 缩进美化、
/// Markdown 标题大纲提取与段落范围。不提供任何执行、终端或 Git 写入接口。
pub fn inspect_code_document(filename: &str, content: &str) -> CodeDocumentPreview {
    let language = detect_language(filename).to_string();
    let raw_lines: Vec<String> = if content.is_empty() {
        Vec::new()
    } else {
        content
            .split('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line).to_string())
            .collect()
    };

    let lines: Vec<CodeLine> = raw_lines
        .iter()
        .enumerate()
        .map(|(idx, line)| CodeLine {
            number: idx + 1,
            content: line.clone(),
        })
        .collect();

    let mut markdown_outline = Vec::new();
    let fold_regions = match language.as_str() {
        "markdown" => {
            markdown_outline = extract_markdown_outline(&raw_lines);
            markdown_outline
                .iter()
                .filter(|h| h.end_line > h.line)
                .map(|h| FoldRegion {
                    start_line: h.line,
                    end_line: h.end_line,
                    kind: "heading".to_string(),
                    label: h.title.clone(),
                })
                .collect()
        }
        "python" | "yaml" => extract_indent_fold_regions(&raw_lines),
        "xml" | "html" => extract_xml_fold_regions(&raw_lines),
        _ => extract_brace_fold_regions(&raw_lines),
    };

    let mut json_valid = None;
    let mut formatted_content = None;
    let mut diagnostics = Vec::new();

    if language == "json" {
        match validate_and_format_json(content) {
            Ok(pretty) => {
                json_valid = Some(true);
                formatted_content = Some(pretty);
            }
            Err(err) => {
                json_valid = Some(false);
                diagnostics.push(err.to_string());
            }
        }
    } else if language == "xml" {
        match format_xml(content) {
            Ok(pretty) => {
                formatted_content = Some(pretty);
            }
            Err(err) => {
                diagnostics.push(err.to_string());
            }
        }
    }

    CodeDocumentPreview {
        version: DOCUMENT_PREVIEW_VERSION,
        filename: filename.to_string(),
        language,
        read_only: true,
        line_count: lines.len(),
        lines,
        fold_regions,
        markdown_outline,
        json_valid,
        formatted_content,
        diagnostics,
    }
}

/// 严格校验并美化 JSON 文本。
pub fn validate_and_format_json(content: &str) -> Result<String, PreviewFormatError> {
    let value: serde_json::Value =
        serde_json::from_str(content).map_err(|err| PreviewFormatError::InvalidSyntax {
            format: "json".to_string(),
            line: Some(err.line()),
            reason: err.to_string(),
        })?;
    serde_json::to_string_pretty(&value).map_err(|err| PreviewFormatError::InvalidSyntax {
        format: "json".to_string(),
        line: None,
        reason: err.to_string(),
    })
}

/// 纯 Rust XML 缩进美化并校验闭合标签。
pub fn format_xml(content: &str) -> Result<String, PreviewFormatError> {
    let trimmed = content.trim();
    if trimmed.is_empty() || !trimmed.starts_with('<') {
        return Err(PreviewFormatError::InvalidSyntax {
            format: "xml".to_string(),
            line: Some(1),
            reason: "XML must begin with '<'".to_string(),
        });
    }

    let mut tokens = Vec::new();
    let bytes = trimmed.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let Some(rel_end) = bytes[i..].iter().position(|&b| b == b'>') else {
                return Err(PreviewFormatError::InvalidSyntax {
                    format: "xml".to_string(),
                    line: None,
                    reason: "unterminated XML tag".to_string(),
                });
            };
            let end = i + rel_end;
            tokens.push((true, trimmed[i..=end].to_string()));
            i = end + 1;
        } else {
            let next_tag = bytes[i..]
                .iter()
                .position(|&b| b == b'<')
                .map(|rel| i + rel)
                .unwrap_or(bytes.len());
            let text = trimmed[i..next_tag].trim();
            if !text.is_empty() {
                tokens.push((false, text.to_string()));
            }
            i = next_tag;
        }
    }

    let mut out = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    let mut idx = 0usize;
    while idx < tokens.len() {
        let (is_tag, ref tok) = tokens[idx];
        if !is_tag {
            out.push(format!("{}{}", "  ".repeat(stack.len()), tok));
            idx += 1;
            continue;
        }
        if tok.starts_with("<?") || tok.starts_with("<!") {
            out.push(format!("{}{}", "  ".repeat(stack.len()), tok));
            idx += 1;
        } else if let Some(stripped) = tok.strip_prefix("</") {
            let close_name = extract_tag_name(stripped);
            let expected = stack.pop();
            if expected.as_deref() != Some(close_name) {
                return Err(PreviewFormatError::InvalidSyntax {
                    format: "xml".to_string(),
                    line: None,
                    reason: format!(
                        "mismatched closing tag </{close_name}> (expected {:?})",
                        expected
                    ),
                });
            }
            out.push(format!("{}{}", "  ".repeat(stack.len()), tok));
            idx += 1;
        } else if tok.ends_with("/>") {
            out.push(format!("{}{}", "  ".repeat(stack.len()), tok));
            idx += 1;
        } else {
            let open_name = extract_tag_name(&tok[1..]).to_string();
            // 合并 `<tag>text</tag>` 为单行，保持整洁
            if idx + 2 < tokens.len()
                && !tokens[idx + 1].0
                && tokens[idx + 2].0
                && tokens[idx + 2].1.starts_with("</")
                && extract_tag_name(&tokens[idx + 2].1[2..]) == open_name
            {
                out.push(format!(
                    "{}{}{}{}",
                    "  ".repeat(stack.len()),
                    tok,
                    tokens[idx + 1].1,
                    tokens[idx + 2].1
                ));
                idx += 3;
            } else {
                out.push(format!("{}{}", "  ".repeat(stack.len()), tok));
                stack.push(open_name);
                idx += 1;
            }
        }
    }

    if let Some(unclosed) = stack.last() {
        return Err(PreviewFormatError::InvalidSyntax {
            format: "xml".to_string(),
            line: None,
            reason: format!("unclosed XML tag <{unclosed}>"),
        });
    }

    Ok(out.join("\n"))
}

fn detect_language(filename: &str) -> &'static str {
    let ext = filename
        .rsplit('.')
        .next()
        .filter(|_| filename.contains('.'))
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "rs" => "rust",
        "ts" | "tsx" | "mts" | "cts" => "typescript",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "py" | "pyi" => "python",
        "go" => "go",
        "java" => "java",
        "c" | "h" => "c",
        "cpp" | "cc" | "cxx" | "hpp" => "cpp",
        "json" | "jsonc" => "json",
        "xml" | "svg" | "ofd" | "xsd" | "plist" => "xml",
        "md" | "markdown" => "markdown",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "sql" => "sql",
        "html" | "htm" => "html",
        "css" | "scss" => "css",
        "sh" | "bash" | "zsh" => "shell",
        _ => "plaintext",
    }
}

fn extract_markdown_outline(lines: &[String]) -> Vec<MarkdownHeading> {
    let mut headings: Vec<MarkdownHeading> = Vec::new();
    let mut in_fence = false;

    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes) {
            let rest = &trimmed[hashes..];
            if rest.starts_with(' ') || rest.starts_with('\t') {
                let title = rest.trim().trim_end_matches('#').trim();
                if !title.is_empty() {
                    headings.push(MarkdownHeading {
                        level: hashes as u8,
                        title: title.to_string(),
                        line: idx + 1,
                        end_line: lines.len(),
                    });
                }
            }
        }
    }

    for i in 0..headings.len() {
        let level = headings[i].level;
        let mut end = lines.len();
        for next in &headings[i + 1..] {
            if next.level <= level {
                end = next.line.saturating_sub(1).max(headings[i].line);
                break;
            }
        }
        headings[i].end_line = end;
    }

    headings
}

fn extract_brace_fold_regions(lines: &[String]) -> Vec<FoldRegion> {
    let mut stack: Vec<(usize, String)> = Vec::new();
    let mut regions = Vec::new();

    for (idx, line) in lines.iter().enumerate() {
        let line_no = idx + 1;
        let mut chars = line.chars().peekable();
        let mut in_string: Option<char> = None;
        while let Some(ch) = chars.next() {
            if let Some(quote) = in_string {
                if ch == '\\' {
                    chars.next();
                } else if ch == quote {
                    in_string = None;
                }
                continue;
            }
            if ch == '/' && chars.peek() == Some(&'/') {
                break;
            }
            if ch == '"' || ch == '\'' {
                in_string = Some(ch);
                continue;
            }
            if ch == '{' {
                let label = line.trim().chars().take(48).collect::<String>();
                stack.push((line_no, label));
            } else if ch == '}' {
                if let Some((start_line, label)) = stack.pop() {
                    if line_no > start_line {
                        regions.push(FoldRegion {
                            start_line,
                            end_line: line_no,
                            kind: "brace".to_string(),
                            label,
                        });
                    }
                }
            }
        }
    }

    regions.sort_by_key(|r| (r.start_line, r.end_line));
    regions
}

fn extract_indent_fold_regions(lines: &[String]) -> Vec<FoldRegion> {
    let mut regions = Vec::new();
    for i in 0..lines.len() {
        let trimmed = lines[i].trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let base_indent = leading_spaces(&lines[i]);
        let mut last_child = i;
        let mut j = i + 1;
        while j < lines.len() {
            let next_trimmed = lines[j].trim();
            if next_trimmed.is_empty() {
                j += 1;
                continue;
            }
            if leading_spaces(&lines[j]) > base_indent {
                last_child = j;
                j += 1;
            } else {
                break;
            }
        }
        if last_child > i {
            regions.push(FoldRegion {
                start_line: i + 1,
                end_line: last_child + 1,
                kind: "indent".to_string(),
                label: trimmed.chars().take(48).collect(),
            });
        }
    }
    regions
}

fn extract_xml_fold_regions(lines: &[String]) -> Vec<FoldRegion> {
    let mut stack: Vec<(String, usize)> = Vec::new();
    let mut regions = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        let line_no = idx + 1;
        let trimmed = line.trim();
        if let Some(stripped) = trimmed.strip_prefix("</") {
            let name = extract_tag_name(stripped);
            if let Some(pos) = stack.iter().rposition(|(n, _)| n == name) {
                let (tag_name, start_line) = stack.remove(pos);
                if line_no > start_line {
                    regions.push(FoldRegion {
                        start_line,
                        end_line: line_no,
                        kind: "xml".to_string(),
                        label: format!("<{tag_name}>"),
                    });
                }
            }
        } else if trimmed.starts_with('<')
            && !trimmed.starts_with("<?")
            && !trimmed.starts_with("<!")
            && !trimmed.ends_with("/>")
        {
            let name = extract_tag_name(&trimmed[1..]);
            let close_marker = format!("</{name}>");
            if !name.is_empty() && !trimmed.contains(&close_marker) {
                stack.push((name.to_string(), line_no));
            }
        }
    }
    regions.sort_by_key(|r| (r.start_line, r.end_line));
    regions
}

fn leading_spaces(line: &str) -> usize {
    line.chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .map(|c| if c == '\t' { 4 } else { 1 })
        .sum()
}

// ============================================================================
// 轻量纯 Rust XML 辅助工具（零外部依赖）
// ============================================================================

struct XmlElementMatch {
    open_tag: String,
    inner: String,
}

fn validate_basic_xml_balance(format: &str, xml: &str) -> Result<(), PreviewFormatError> {
    let mut in_tag = false;
    let mut quote: Option<u8> = None;
    for &b in xml.as_bytes() {
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
            continue;
        }
        match b {
            b'<' => {
                if in_tag {
                    return Err(PreviewFormatError::TruncatedOrCorrupted {
                        format: format.to_string(),
                        reason: "nested '<' inside XML tag".to_string(),
                    });
                }
                in_tag = true;
            }
            b'>' => {
                if !in_tag {
                    return Err(PreviewFormatError::TruncatedOrCorrupted {
                        format: format.to_string(),
                        reason: "unexpected '>' outside XML tag".to_string(),
                    });
                }
                in_tag = false;
            }
            b'"' | b'\'' if in_tag => {
                quote = Some(b);
            }
            _ => {}
        }
    }
    if in_tag || quote.is_some() {
        return Err(PreviewFormatError::TruncatedOrCorrupted {
            format: format.to_string(),
            reason: "unclosed XML tag or attribute quote".to_string(),
        });
    }
    Ok(())
}

fn extract_xml_elements(xml: &str, tag_names: &[&str]) -> Vec<XmlElementMatch> {
    let mut results = Vec::new();
    let bytes = xml.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if bytes.get(i + 1) == Some(&b'/')
            || bytes.get(i + 1) == Some(&b'?')
            || bytes.get(i + 1) == Some(&b'!')
        {
            i += 1;
            continue;
        }
        let Some(tag_end_rel) = bytes[i..].iter().position(|&b| b == b'>') else {
            break;
        };
        let tag_end = i + tag_end_rel;
        let open_tag = &xml[i..=tag_end];
        let name = extract_tag_name(&open_tag[1..]);
        if !tag_names.contains(&name) {
            i = tag_end + 1;
            continue;
        }
        if open_tag.ends_with("/>") {
            results.push(XmlElementMatch {
                open_tag: open_tag.to_string(),
                inner: String::new(),
            });
            i = tag_end + 1;
            continue;
        }
        let close_pat = format!("</{name}>");
        if let Some(close_rel) = xml[tag_end + 1..].find(&close_pat) {
            let inner_end = tag_end + 1 + close_rel;
            results.push(XmlElementMatch {
                open_tag: open_tag.to_string(),
                inner: xml[tag_end + 1..inner_end].to_string(),
            });
            i = inner_end + close_pat.len();
        } else {
            i = tag_end + 1;
        }
    }

    results
}

fn extract_tag_name(s: &str) -> &str {
    let end = s
        .find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
        .unwrap_or(s.len());
    &s[..end]
}

fn extract_xml_attr(open_tag: &str, attr_names: &[&str]) -> Option<String> {
    for attr in attr_names {
        for quote in ['"', '\''] {
            let needle = format!("{attr}={quote}");
            if let Some(pos) = open_tag.find(&needle) {
                let start = pos + needle.len();
                if let Some(end_rel) = open_tag[start..].find(quote) {
                    return Some(open_tag[start..start + end_rel].to_string());
                }
            }
        }
    }
    None
}

fn strip_xml_tags(xml: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in xml.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    decode_xml_entities(out.trim())
}

fn decode_xml_entities(input: &str) -> String {
    input
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn decode_xml_entities_full(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            let entity = &after[..semi];
            let decoded = match entity {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "amp" => Some('&'),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => {
                    entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                }
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out.replace("_x000A_", "\n").replace("_x000D_", "")
}

/// 纯 Rust 离线快速提取 ZIP 容器类 Office/OFD 文档的工作表预览。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficeSheetPreview {
    pub name: String,
    pub rows: Vec<Vec<String>>,
    pub total_rows: usize,
}

/// 纯 Rust 离线快速提取 ZIP 容器类 Office/OFD 文档的文本或表格内容（带防炸弹解压上限）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficeQuickPreview {
    pub format: String,
    pub pages: Vec<DocumentPage>,
    pub rows: Vec<Vec<String>>,
    pub total_rows: usize,
    #[serde(default)]
    pub sheets: Vec<OfficeSheetPreview>,
    #[serde(default)]
    pub default_sheet_index: usize,
    pub warnings: Vec<String>,
}

fn read_zip_entry_capped(
    archive: &mut zip::ZipArchive<std::io::Cursor<&[u8]>>,
    name: &str,
    cap: u64,
) -> Option<String> {
    use std::io::Read;
    let file = archive.by_name(name).ok()?;
    let mut buf = Vec::new();
    file.take(cap).read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

fn read_zip_entry_ci(
    archive: &mut zip::ZipArchive<std::io::Cursor<&[u8]>>,
    target: &str,
    cap: u64,
) -> Option<String> {
    if let Some(exact) = read_zip_entry_capped(archive, target, cap) {
        return Some(exact);
    }
    let normalized = target.trim_start_matches('/').to_ascii_lowercase();
    let matched = (0..archive.len())
        .filter_map(|i| archive.by_index(i).ok().map(|f| f.name().to_owned()))
        .find(|n| n.trim_start_matches('/').to_ascii_lowercase() == normalized)?;
    read_zip_entry_capped(archive, &matched, cap)
}

fn xml_attr_value(tag_head: &str, attr_name: &str) -> Option<String> {
    let bytes = tag_head.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
            && bytes[i] != b'>'
        {
            i += 1;
        }
        let name = &tag_head[name_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || (bytes[i] != b'"' && bytes[i] != b'\'') {
            continue;
        }
        let quote = bytes[i];
        i += 1;
        let val_start = i;
        while i < bytes.len() && bytes[i] != quote {
            i += 1;
        }
        let raw_val = &tag_head[val_start..i];
        if i < bytes.len() {
            i += 1;
        }
        let local_name = name.rsplit(':').next().unwrap_or(name);
        if name == attr_name || local_name == attr_name {
            return Some(decode_xml_entities_full(raw_val));
        }
    }
    None
}

/// 按本地标签名（兼容无前缀与任意命名空间前缀如 `x:row`）迭代 XML 元素，返回 `(开标签头, 内部文本)`。
fn iter_xml_elements_by_local<'a>(xml: &'a str, local_name: &str) -> Vec<(&'a str, &'a str)> {
    let mut out = Vec::new();
    let bytes = xml.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(rel_lt) = xml[i..].find('<') else {
            break;
        };
        let lt = i + rel_lt;
        let after_lt = lt + 1;
        if after_lt >= bytes.len() {
            break;
        }
        if bytes[after_lt] == b'/' || bytes[after_lt] == b'!' || bytes[after_lt] == b'?' {
            i = after_lt + 1;
            continue;
        }
        let mut name_end = after_lt;
        while name_end < bytes.len()
            && !bytes[name_end].is_ascii_whitespace()
            && bytes[name_end] != b'>'
            && bytes[name_end] != b'/'
        {
            name_end += 1;
        }
        let full_tag = &xml[after_lt..name_end];
        let matched_local = full_tag.rsplit(':').next().unwrap_or(full_tag);
        if matched_local != local_name {
            i = name_end;
            continue;
        }
        let Some(rel_gt) = xml[name_end..].find('>') else {
            break;
        };
        let gt = name_end + rel_gt;
        let open_head = &xml[after_lt..gt];
        if open_head.trim_end().ends_with('/') {
            out.push((open_head, ""));
            i = gt + 1;
            continue;
        }
        let close_pat = format!("</{full_tag}>");
        if let Some(rel_close) = xml[gt + 1..].find(&close_pat) {
            let body_end = gt + 1 + rel_close;
            out.push((open_head, &xml[gt + 1..body_end]));
            i = body_end + close_pat.len();
        } else {
            i = gt + 1;
        }
    }
    out
}

fn strip_xml_elements_by_local(xml: &str, local_name: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let bytes = xml.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(rel_lt) = xml[i..].find('<') else {
            out.push_str(&xml[i..]);
            break;
        };
        let lt = i + rel_lt;
        out.push_str(&xml[i..lt]);
        let after_lt = lt + 1;
        if after_lt >= bytes.len()
            || bytes[after_lt] == b'/'
            || bytes[after_lt] == b'!'
            || bytes[after_lt] == b'?'
        {
            out.push('<');
            i = after_lt;
            continue;
        }
        let mut name_end = after_lt;
        while name_end < bytes.len()
            && !bytes[name_end].is_ascii_whitespace()
            && bytes[name_end] != b'>'
            && bytes[name_end] != b'/'
        {
            name_end += 1;
        }
        let full_tag = &xml[after_lt..name_end];
        let matched_local = full_tag.rsplit(':').next().unwrap_or(full_tag);
        if matched_local != local_name {
            out.push('<');
            i = after_lt;
            continue;
        }
        let Some(rel_gt) = xml[name_end..].find('>') else {
            break;
        };
        let gt = name_end + rel_gt;
        if xml[after_lt..gt].trim_end().ends_with('/') {
            i = gt + 1;
            continue;
        }
        let close_pat = format!("</{full_tag}>");
        if let Some(rel_close) = xml[gt + 1..].find(&close_pat) {
            i = gt + 1 + rel_close + close_pat.len();
        } else {
            i = gt + 1;
        }
    }
    out
}

// 旧版表格和工作台共用的取值器不能将注释、处理指令或 CDATA 内容当成单元格。
fn worksheet_markup(xml: &str) -> Option<std::borrow::Cow<'_, str>> {
    use quick_xml::{events::Event, Reader};
    if !xml.contains("<!") && !xml.contains("<?") {
        return Some(xml.into());
    }
    let mut reader = Reader::from_str(xml);
    let mut output = String::with_capacity(xml.len());
    let mut copied = 0;
    loop {
        let start = reader.buffer_position() as usize;
        let event = reader.read_event().ok()?;
        match event {
            Event::DocType(_) => return None,
            Event::Eof => break,
            Event::Comment(_) | Event::PI(_) | Event::CData(_) => {
                output.push_str(xml.get(copied..start)?);
                if let Event::CData(data) = event {
                    output.push_str(&quick_xml::escape::escape(data.as_ref()));
                }
                copied = reader.buffer_position() as usize;
            }
            _ => {}
        }
    }
    output.push_str(xml.get(copied..)?);
    Some(output.into())
}

fn extract_xlsx_text_runs(xml: &str) -> String {
    let cleaned = strip_xml_elements_by_local(xml, "rPh");
    let mut text = String::new();
    for (_, body) in iter_xml_elements_by_local(&cleaned, "t") {
        text.push_str(&decode_xml_entities_full(body));
    }
    text
}

pub(crate) fn parse_xlsx_shared_strings(xml: &str) -> Vec<String> {
    let Some(xml) = worksheet_markup(xml) else {
        return vec![];
    };
    iter_xml_elements_by_local(&xml, "si")
        .into_iter()
        .map(|(_, body)| extract_xlsx_text_runs(body))
        .collect()
}

fn is_excel_date_format_code(code: &str) -> bool {
    let mut stripped = String::with_capacity(code.len());
    let mut in_quotes = false;
    let mut in_bracket = false;
    let mut escape = false;
    for ch in code.chars() {
        if escape {
            escape = false;
            continue;
        }
        if ch == '\\' {
            escape = true;
            continue;
        }
        if ch == '"' {
            in_quotes = !in_quotes;
            continue;
        }
        if in_quotes {
            continue;
        }
        if ch == '[' {
            in_bracket = true;
            continue;
        }
        if ch == ']' {
            in_bracket = false;
            continue;
        }
        if !in_bracket {
            stripped.push(ch.to_ascii_lowercase());
        }
    }
    let has_date_token = stripped.contains("yy")
        || stripped.contains('d')
        || stripped.contains("年")
        || stripped.contains("月");
    let has_time_token = stripped.contains('h') || stripped.contains('s');
    has_date_token || has_time_token
}

pub(crate) fn parse_xlsx_date_style_flags(styles_xml: &str) -> Vec<bool> {
    let Some(clean) = worksheet_markup(styles_xml) else {
        return vec![];
    };
    let styles_xml = clean.as_ref();
    let mut custom_date_ids = std::collections::HashSet::<u32>::new();
    for (head, _) in iter_xml_elements_by_local(styles_xml, "numFmt") {
        if let (Some(id_str), Some(code)) = (
            xml_attr_value(head, "numFmtId"),
            xml_attr_value(head, "formatCode"),
        ) {
            if let Ok(id) = id_str.parse::<u32>() {
                if is_excel_date_format_code(&code) {
                    custom_date_ids.insert(id);
                }
            }
        }
    }
    let mut flags = Vec::new();
    if let Some((_, cell_xfs_body)) = iter_xml_elements_by_local(styles_xml, "cellXfs")
        .into_iter()
        .next()
    {
        for (head, _) in iter_xml_elements_by_local(cell_xfs_body, "xf") {
            let num_fmt_id = xml_attr_value(head, "numFmtId")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(0);
            let is_builtin_date = matches!(num_fmt_id, 14..=22 | 27..=36 | 45..=47 | 50..=58);
            flags.push(is_builtin_date || custom_date_ids.contains(&num_fmt_id));
        }
    }
    flags
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year, m as u32, d as u32)
}

fn format_excel_serial_date(raw: &str, date1904: bool) -> Option<String> {
    let mut serial: f64 = raw.trim().parse().ok()?;
    if date1904 {
        serial += 1462.;
    }
    if !serial.is_finite() || serial < 1.0 || serial > 2_958_465.0 {
        return None;
    }
    let whole_days = serial.floor() as i64;
    // Excel 1900 日期系统：序列 1 = 1900-01-01，且兼容 Lotus 1-2-3 把 1900 视作闰年的偏差（>60 需减 2，否则减 1）。
    // 1900-01-01 距 Unix epoch (1970-01-01) 为 -25567 天。
    let adjusted = if whole_days > 60 {
        whole_days - 2
    } else {
        whole_days - 1
    };
    let unix_days = -25_567 + adjusted;
    let (year, month, day) = civil_from_days(unix_days);
    let frac = serial - serial.floor();
    if frac > 1e-6 {
        let total_secs = (frac * 86_400.0).round() as u32;
        let hours = (total_secs / 3600) % 24;
        let minutes = (total_secs % 3600) / 60;
        Some(format!(
            "{year:04}-{month:02}-{day:02} {hours:02}:{minutes:02}"
        ))
    } else {
        Some(format!("{year:04}-{month:02}-{day:02}"))
    }
}

fn parse_xlsx_col_index(cell_ref: &str) -> Option<usize> {
    let mut col: usize = 0;
    let mut seen = false;
    for b in cell_ref.bytes() {
        if b.is_ascii_alphabetic() {
            seen = true;
            col = col
                .checked_mul(26)?
                .checked_add((b.to_ascii_uppercase() - b'A') as usize + 1)?;
        } else {
            break;
        }
    }
    if seen && col > 0 {
        Some(col - 1)
    } else {
        None
    }
}

fn normalize_xlsx_sheet_target(target: &str) -> String {
    let cleaned = target.trim().replace('\\', "/");
    if let Some(stripped) = cleaned.strip_prefix('/') {
        stripped.to_owned()
    } else if let Some(stripped) = cleaned.strip_prefix("../") {
        stripped.to_owned()
    } else if cleaned.starts_with("xl/") {
        cleaned
    } else {
        format!("xl/{cleaned}")
    }
}

// 幻灯片编号只由演示文稿的关系列表决定。缺失或外部关系不能用文件名猜测。
pub(crate) fn presentation_order(
    archive: &mut zip::ZipArchive<std::io::Cursor<&[u8]>>,
    max: u64,
) -> Option<Vec<String>> {
    let doc = read_zip_entry_ci(archive, "ppt/presentation.xml", max)?;
    let rels = read_zip_entry_ci(archive, "ppt/_rels/presentation.xml.rels", max)?;
    let mut entries = std::collections::HashMap::new();
    for (head, _) in iter_xml_elements_by_local(&rels, "Relationship") {
        if !xml_attr_value(head, "Type").is_some_and(|t| t.ends_with("/slide"))
            || xml_attr_value(head, "TargetMode").is_some_and(|m| m != "Internal")
        {
            continue;
        }
        let id = xml_attr_value(head, "Id")?;
        let target = xml_attr_value(head, "Target")?;
        let name = target
            .strip_prefix("/ppt/")
            .or_else(|| target.strip_prefix("./"))
            .unwrap_or(&target)
            .strip_prefix("slides/")?;
        if !name.ends_with(".xml")
            || name.contains(['/', '\\', ':'])
            || entries.insert(id, format!("ppt/slides/{name}")).is_some()
        {
            return None;
        }
    }
    let list = iter_xml_elements_by_local(&doc, "sldIdLst");
    let [(_, body)] = list.as_slice() else {
        return None;
    };
    iter_xml_elements_by_local(body, "sldId")
        .into_iter()
        .take(40)
        .map(|(head, _)| entries.remove(&xml_attr_value(head, "r:id")?))
        .collect()
}

fn resolve_xlsx_sheet_entries(
    archive: &mut zip::ZipArchive<std::io::Cursor<&[u8]>>,
    max_xml_bytes: u64,
) -> Vec<(String, String)> {
    let mut rel_targets = std::collections::HashMap::<String, String>::new();
    if let Some(rels_xml) = read_zip_entry_ci(archive, "xl/_rels/workbook.xml.rels", max_xml_bytes)
    {
        for (head, _) in iter_xml_elements_by_local(&rels_xml, "Relationship") {
            if let (Some(id), Some(target)) =
                (xml_attr_value(head, "Id"), xml_attr_value(head, "Target"))
            {
                rel_targets.insert(id, normalize_xlsx_sheet_target(&target));
            }
        }
    }

    let mut ordered = Vec::new();
    if let Some(wb_xml) = read_zip_entry_ci(archive, "xl/workbook.xml", max_xml_bytes) {
        for (idx, (head, _)) in iter_xml_elements_by_local(&wb_xml, "sheet")
            .into_iter()
            .enumerate()
        {
            let name = xml_attr_value(head, "name").unwrap_or_else(|| format!("Sheet{}", idx + 1));
            let rid = xml_attr_value(head, "id");
            let path = rid
                .and_then(|id| rel_targets.get(&id).cloned())
                .unwrap_or_else(|| format!("xl/worksheets/sheet{}.xml", idx + 1));
            ordered.push((name, path));
        }
    }

    if !ordered.is_empty() {
        return ordered;
    }

    let mut fallback: Vec<(usize, String)> = (0..archive.len())
        .filter_map(|i| archive.by_index(i).ok().map(|f| f.name().to_owned()))
        .filter(|n| {
            let lower = n.to_ascii_lowercase();
            lower.starts_with("xl/worksheets/sheet") && lower.ends_with(".xml")
        })
        .map(|n| {
            let stem = n
                .rsplit('/')
                .next()
                .unwrap_or("")
                .trim_end_matches(".xml")
                .trim_end_matches(".XML");
            let num = stem
                .trim_start_matches(|c: char| !c.is_ascii_digit())
                .parse::<usize>()
                .unwrap_or(usize::MAX);
            (num, n)
        })
        .collect();
    fallback.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    fallback
        .into_iter()
        .enumerate()
        .map(|(idx, (_, path))| (format!("Sheet{}", idx + 1), path))
        .collect()
}

pub(crate) const XLSX_PREVIEW_COLUMNS: usize = 60;
pub(crate) fn parse_xlsx_sheet_rows(
    sheet_xml: &str,
    shared: &[String],
    date_styles: &[bool],
    date1904: bool,
) -> Option<(Vec<Vec<String>>, usize, bool)> {
    let mut truncated = false;
    const MAX_PREVIEW_ROWS: usize = 300;
    let mut seen_rows = std::collections::HashSet::new();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut total_rows = 0usize;

    let mut next_row = 1usize;
    let sheet_xml = worksheet_markup(sheet_xml)?;
    for (head, row_body) in iter_xml_elements_by_local(&sheet_xml, "row") {
        // 只投影预览窗口内的原始坐标。稀疏行的最大序号只参与总数，不按最大值分配。
        let mut row_no = xml_attr_value(head, "r")
            .map(|s| s.parse::<usize>())
            .transpose()
            .ok()?;
        let mut seen_cells = std::collections::HashSet::new();
        let mut cells = Vec::<String>::new();
        let mut next_col = 0usize;
        let mut beyond = false;
        for (cell_head, cell_body) in iter_xml_elements_by_local(row_body, "c") {
            let col_idx = if let Some(address) = xml_attr_value(cell_head, "r") {
                let row = address
                    .trim_start_matches(|c: char| c.is_ascii_alphabetic())
                    .parse::<usize>()
                    .ok()?;
                if row_no.is_some_and(|declared| declared != row) {
                    return None;
                }
                row_no = Some(row);
                parse_xlsx_col_index(&address)?
            } else {
                next_col
            };
            if col_idx >= 16384 || !seen_cells.insert(col_idx) {
                return None;
            }
            next_col = col_idx.saturating_add(1);
            if col_idx >= XLSX_PREVIEW_COLUMNS {
                beyond |= !cell_body.trim().is_empty();
                continue;
            }

            let cell_type = xml_attr_value(cell_head, "t");
            let style_idx = xml_attr_value(cell_head, "s").and_then(|v| v.parse::<usize>().ok());

            let val = match cell_type.as_deref() {
                Some("inlineStr") => {
                    let is_body = iter_xml_elements_by_local(cell_body, "is")
                        .into_iter()
                        .next()
                        .map(|(_, b)| b)
                        .unwrap_or(cell_body);
                    extract_xlsx_text_runs(is_body)
                }
                Some("s") => {
                    let raw = iter_xml_elements_by_local(cell_body, "v")
                        .into_iter()
                        .map(|(_, b)| decode_xml_entities_full(b))
                        .collect::<String>();
                    raw.trim()
                        .parse::<usize>()
                        .ok()
                        .and_then(|idx| shared.get(idx))?
                        .clone()
                }
                Some("b") => {
                    let raw = iter_xml_elements_by_local(cell_body, "v")
                        .into_iter()
                        .map(|(_, b)| b.trim())
                        .collect::<String>();
                    match raw.as_str() {
                        "1" => "TRUE".to_owned(),
                        "0" => "FALSE".to_owned(),
                        _ => raw,
                    }
                }
                Some("str") | Some("e") => iter_xml_elements_by_local(cell_body, "v")
                    .into_iter()
                    .map(|(_, b)| decode_xml_entities_full(b))
                    .collect::<String>(),
                _ => {
                    let raw = iter_xml_elements_by_local(cell_body, "v")
                        .into_iter()
                        .map(|(_, b)| decode_xml_entities_full(b))
                        .collect::<String>();
                    let is_date = style_idx
                        .and_then(|idx| date_styles.get(idx))
                        .copied()
                        .unwrap_or(false);
                    if is_date {
                        format_excel_serial_date(&raw, date1904).unwrap_or(raw)
                    } else {
                        raw
                    }
                }
            };

            if cells.len() <= col_idx {
                cells.resize(col_idx + 1, String::new());
            }
            cells[col_idx] = val;
        }

        while cells.last().is_some_and(|c| c.is_empty()) {
            cells.pop();
        }
        let number = row_no.unwrap_or(next_row);
        if !(1..=1_048_576).contains(&number) || !seen_rows.insert(number) {
            return None;
        }
        next_row = number.saturating_add(1);
        if beyond {
            truncated = true;
            total_rows = total_rows.max(number.min(1_048_576));
        }
        if (1..=1_048_576).contains(&number) && cells.iter().any(|c| !c.trim().is_empty()) {
            total_rows = total_rows.max(number);
            if number <= MAX_PREVIEW_ROWS {
                if rows.len() < number {
                    rows.resize_with(number, Vec::new);
                }
                rows[number - 1] = cells;
            }
        }
    }

    Some((rows, total_rows, truncated || total_rows > MAX_PREVIEW_ROWS))
}

fn extract_xml_tag_texts(xml: &str, open_tag: &str, close_tag: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(open_tag) {
        let after_open = &rest[start + open_tag.len()..];
        let Some(gt) = after_open.find('>') else {
            break;
        };
        let body = &after_open[gt + 1..];
        let Some(end) = body.find(close_tag) else {
            break;
        };
        let raw = &body[..end];
        let text = decode_xml_entities(raw);
        if !text.trim().is_empty() {
            out.push(text);
        }
        rest = &body[end + close_tag.len()..];
    }
    out
}

pub fn extract_office_zip_preview(ext: &str, bytes: &[u8]) -> Option<OfficeQuickPreview> {
    const MAX_XML_BYTES: u64 = 16 * 1024 * 1024;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let lower = ext.to_ascii_lowercase();
    match lower.as_str() {
        "docx" => {
            let xml = read_zip_entry_ci(&mut archive, "word/document.xml", MAX_XML_BYTES)?;
            if let Ok(doc) = parse_word_xml(&xml) {
                if !doc.pages.is_empty() && doc.pages.iter().any(|p| !p.text.trim().is_empty()) {
                    return Some(OfficeQuickPreview {
                        format: "docx".to_owned(),
                        pages: doc.pages,
                        rows: Vec::new(),
                        total_rows: 0,
                        sheets: Vec::new(),
                        default_sheet_index: 0,
                        warnings: doc.warnings,
                    });
                }
            }
            let paragraphs: Vec<String> = xml
                .split("</w:p>")
                .filter_map(|chunk| {
                    let parts = extract_xml_tag_texts(chunk, "<w:t", "</w:t>");
                    let joined = parts.join("");
                    if joined.trim().is_empty() {
                        None
                    } else {
                        Some(joined)
                    }
                })
                .take(400)
                .collect();
            let text = paragraphs.join("\n");
            if text.trim().is_empty() {
                return None;
            }
            Some(OfficeQuickPreview {
                format: "docx".to_owned(),
                pages: vec![DocumentPage {
                    page: 1,
                    text,
                    width: DEFAULT_PAGE_WIDTH,
                    height: DEFAULT_PAGE_HEIGHT,
                }],
                rows: Vec::new(),
                total_rows: 0,
                sheets: Vec::new(),
                default_sheet_index: 0,
                warnings: vec![OFFICE_LAYOUT_DIFF_WARNING.to_owned()],
            })
        }
        "xlsx" | "xlsm" => {
            let shared: Vec<String> =
                read_zip_entry_ci(&mut archive, "xl/sharedStrings.xml", MAX_XML_BYTES)
                    .map(|xml| parse_xlsx_shared_strings(&xml))
                    .unwrap_or_default();
            let date_styles: Vec<bool> =
                read_zip_entry_ci(&mut archive, "xl/styles.xml", MAX_XML_BYTES)
                    .map(|xml| parse_xlsx_date_style_flags(&xml))
                    .unwrap_or_default();
            let date1904 = read_zip_entry_ci(&mut archive, "xl/workbook.xml", MAX_XML_BYTES)
                .is_some_and(|xml| {
                    iter_xml_elements_by_local(&xml, "workbookPr")
                        .first()
                        .and_then(|(head, _)| xml_attr_value(head, "date1904"))
                        .is_some_and(|v| matches!(v.as_str(), "1" | "true"))
                });
            let sheet_entries = resolve_xlsx_sheet_entries(&mut archive, MAX_XML_BYTES);
            let mut sheets = Vec::new();
            for (name, path) in sheet_entries.into_iter().take(32) {
                if let Some(xml) = read_zip_entry_ci(&mut archive, &path, MAX_XML_BYTES) {
                    let (rows, total_rows, _) =
                        parse_xlsx_sheet_rows(&xml, &shared, &date_styles, date1904)?;
                    sheets.push(OfficeSheetPreview {
                        name,
                        rows,
                        total_rows,
                    });
                }
            }
            if sheets.is_empty() || sheets.iter().all(|s| s.rows.is_empty()) {
                return None;
            }
            // 优先自动聚焦到第一个包含数据行（> 1 行）的工作表，避免飞书/WPS 首个空模板表遮挡真实数据。
            let default_sheet_index = sheets
                .iter()
                .position(|s| s.rows.len() > 1)
                .or_else(|| sheets.iter().position(|s| !s.rows.is_empty()))
                .unwrap_or(0);
            let default_sheet = &sheets[default_sheet_index];
            Some(OfficeQuickPreview {
                format: lower,
                pages: Vec::new(),
                rows: default_sheet.rows.clone(),
                total_rows: default_sheet.total_rows,
                sheets,
                default_sheet_index,
                warnings: vec![OFFICE_LAYOUT_DIFF_WARNING.to_owned()],
            })
        }
        "pptx" => {
            let slide_names = presentation_order(&mut archive, MAX_XML_BYTES)?;
            let mut pages = Vec::new();
            for (idx, sname) in slide_names.iter().take(40).enumerate() {
                let xml = read_zip_entry_capped(&mut archive, sname, MAX_XML_BYTES)?;
                let texts = extract_xml_tag_texts(&xml, "<a:t", "</a:t>");
                let body = texts.join("\n");
                pages.push(DocumentPage {
                    page: idx + 1,
                    text: if body.trim().is_empty() {
                        "(空白幻灯片或纯图像内容)".to_owned()
                    } else {
                        body
                    },
                    width: 960,
                    height: 540,
                });
            }
            if pages.is_empty() {
                return None;
            }
            Some(OfficeQuickPreview {
                format: "pptx".to_owned(),
                pages,
                rows: Vec::new(),
                total_rows: 0,
                sheets: Vec::new(),
                default_sheet_index: 0,
                warnings: vec![OFFICE_LAYOUT_DIFF_WARNING.to_owned()],
            })
        }
        "ofd" => {
            let mut content_names: Vec<String> = (0..archive.len())
                .filter_map(|i| archive.by_index(i).ok().map(|f| f.name().to_owned()))
                .filter(|n| n.ends_with("Content.xml") && n.contains("Page"))
                .collect();
            content_names.sort();
            let mut pages = Vec::new();
            for (idx, cname) in content_names.iter().take(30).enumerate() {
                if let Some(xml) = read_zip_entry_capped(&mut archive, cname, MAX_XML_BYTES) {
                    let texts = extract_xml_tag_texts(&xml, "<ofd:TextCode", "</ofd:TextCode>");
                    pages.push(DocumentPage {
                        page: idx + 1,
                        text: texts.join(" "),
                        width: DEFAULT_PAGE_WIDTH,
                        height: DEFAULT_PAGE_HEIGHT,
                    });
                }
            }
            if pages.is_empty() {
                return None;
            }
            Some(OfficeQuickPreview {
                format: "ofd".to_owned(),
                pages,
                rows: Vec::new(),
                total_rows: 0,
                sheets: Vec::new(),
                default_sheet_index: 0,
                warnings: vec![SEAL_UNVERIFIED_WARNING.to_owned()],
            })
        }
        _ => None,
    }
}

fn rtf_bytes(bytes: &[u8], code_page: i32) -> Option<String> {
    if bytes.is_ascii() || code_page == 65001 {
        return String::from_utf8(bytes.to_vec()).ok();
    }
    #[cfg(target_os = "macos")]
    {
        use std::ffi::{c_char, c_void};
        #[link(name = "CoreFoundation", kind = "framework")]
        unsafe extern "C" {
            fn CFStringCreateWithBytes(
                allocator: *const c_void,
                bytes: *const u8,
                length: isize,
                encoding: u32,
                external: u8,
            ) -> *const c_void;
            fn CFStringGetCString(
                value: *const c_void,
                buffer: *mut c_char,
                size: isize,
                encoding: u32,
            ) -> u8;
            fn CFRelease(value: *const c_void);
        }
        let encoding = match code_page {
            936 => 0x0632,
            1252 => 0x0500,
            _ => return None,
        };
        if bytes.contains(&0) {
            return None;
        }
        let mut out = vec![0u8; bytes.len().checked_mul(4)?.checked_add(1)?];
        // SAFETY: 系统仅转换给定字节。使用明确大小的输出缓冲，释放创建成功的字符串。
        let ok = unsafe {
            let text = CFStringCreateWithBytes(
                std::ptr::null(),
                bytes.as_ptr(),
                bytes.len() as isize,
                encoding,
                0,
            );
            if text.is_null() {
                return None;
            }
            let ok = CFStringGetCString(
                text,
                out.as_mut_ptr().cast(),
                out.len() as isize,
                0x08000100,
            );
            CFRelease(text);
            ok
        };
        if ok == 0 {
            return None;
        }
        out.truncate(out.iter().position(|&v| v == 0)?);
        String::from_utf8(out).ok()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

fn extract_rtf_plain_text(raw: &str) -> Option<String> {
    let mut code_page = 1252;
    // ANSI 后备字符数按组继承，一次十六进制转义仅代表一个后备字节。
    let mut uc = 1usize;
    let mut fallback = 0usize;
    let mut groups = Vec::new();
    let bytes = raw.as_bytes();
    let mut out = String::new();
    let mut i = 0usize;
    let mut skip_depth: usize = 0;
    let mut depth: usize = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => {
                if depth >= 1024 {
                    return None;
                }
                groups.push((uc, code_page));
                fallback = 0;
                depth += 1;
                let ahead = raw.get(i + 1..)?;
                if skip_depth == 0
                    && (ahead.starts_with("\\*")
                        || ahead.starts_with("\\fonttbl")
                        || ahead.starts_with("\\colortbl")
                        || ahead.starts_with("\\stylesheet")
                        || ahead.starts_with("\\info")
                        || ahead.starts_with("\\object")
                        || ahead.starts_with("\\fldinst")
                        || ahead.starts_with("\\pict"))
                {
                    skip_depth = depth;
                }
                i += 1;
            }
            b'}' => {
                if skip_depth == depth {
                    skip_depth = 0;
                }
                (uc, code_page) = groups.pop()?;
                fallback = 0;
                depth -= 1;
                i += 1;
            }
            b'\\' => {
                i += 1;
                if i >= bytes.len() {
                    break;
                }
                if skip_depth > 0 {
                    i += 1;
                    continue;
                }
                let next = bytes[i];
                if matches!(next, b'\\' | b'{' | b'}') {
                    if fallback > 0 {
                        fallback -= 1;
                    } else {
                        out.push(next as char);
                    }
                    i += 1;
                } else if next == b'\'' {
                    let mut group = Vec::new();
                    loop {
                        let byte = u8::from_str_radix(raw.get(i + 1..i + 3)?, 16).ok()?;
                        if fallback > 0 {
                            fallback -= 1;
                        } else {
                            group.push(byte);
                        }
                        i += 3;
                        if !bytes.get(i..)?.starts_with(br"\'") {
                            break;
                        }
                        i += 1;
                    }
                    if !group.is_empty() {
                        out.push_str(&rtf_bytes(&group, code_page)?);
                    }
                } else if next.is_ascii_alphabetic() {
                    let word_start = i;
                    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                        i += 1;
                    }
                    let word = &raw[word_start..i];
                    let sign_start = i;
                    if i < bytes.len() && bytes[i] == b'-' {
                        i += 1;
                    }
                    let num_start = i;
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                    let param = if i > num_start {
                        raw[sign_start..i].parse::<i32>().ok()
                    } else {
                        None
                    };
                    if i < bytes.len() && bytes[i] == b' ' {
                        i += 1;
                    }
                    if fallback > 0 && word != "bin" {
                        fallback -= 1;
                        continue;
                    }
                    match word {
                        "uc" => uc = usize::try_from(param?).ok().filter(|n| *n <= 255)?,
                        "ansicpg" => code_page = param?,
                        "bin" => return None,
                        "par" | "line" => out.push('\n'),
                        "tab" => out.push('\t'),
                        "u" => {
                            if let Some(n) = param {
                                let code = if n < 0 { (n + 65536) as u32 } else { n as u32 };
                                if let Some(ch) = char::from_u32(code) {
                                    out.push(ch);
                                }
                                fallback = uc;
                            }
                        }
                        _ => {}
                    }
                } else {
                    fallback = fallback.saturating_sub(1);
                    i += 1;
                }
            }
            b'\r' | b'\n' => i += 1,
            _ => {
                if skip_depth == 0 {
                    if let Some(ch) = raw.get(i..)?.chars().next() {
                        if fallback > 0 {
                            fallback -= 1;
                        } else {
                            out.push(ch);
                        }
                        i += ch.len_utf8();
                        continue;
                    }
                }
                i += 1;
            }
        }
    }
    Some(
        out.lines()
            .map(str::trim_end)
            .filter(|l| !l.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

fn extract_html_like_text(raw: &str) -> String {
    let mut cleaned = strip_xml_elements_by_local(raw, "style");
    cleaned = strip_xml_elements_by_local(&cleaned, "script");
    let mut out = String::with_capacity(cleaned.len().min(256 * 1024));
    let mut in_tag = false;
    let mut tag_buf = String::new();
    for ch in cleaned.chars() {
        if ch == '<' {
            in_tag = true;
            tag_buf.clear();
            continue;
        }
        if ch == '>' && in_tag {
            in_tag = false;
            let lower = tag_buf.trim().to_ascii_lowercase();
            if lower.starts_with("/p")
                || lower.starts_with("/div")
                || lower.starts_with("/tr")
                || lower.starts_with("/li")
                || lower.starts_with("br")
                || lower.starts_with("/h")
            {
                out.push('\n');
            }
            continue;
        }
        if in_tag {
            if tag_buf.len() < 16 {
                tag_buf.push(ch);
            }
        } else {
            out.push(ch);
        }
    }
    decode_xml_entities_full(&out)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn is_readable_doc_char(ch: char) -> bool {
    matches!(ch, '\n' | '\r' | '\t' | ' '..='~')
        || ('\u{3000}'..='\u{303F}').contains(&ch)
        || ('\u{4E00}'..='\u{9FFF}').contains(&ch)
        || ('\u{FF00}'..='\u{FFEF}').contains(&ch)
        || ('\u{2010}'..='\u{203F}').contains(&ch)
}

fn extract_ole2_utf16_text(bytes: &[u8]) -> String {
    let mut paragraphs: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut cjk_count = 0usize;
    let mut alnum_count = 0usize;

    let flush =
        |current: &mut String, cjk: &mut usize, alnum: &mut usize, paragraphs: &mut Vec<String>| {
            let trimmed = current.trim();
            let meaningful = *cjk >= 2 || (*alnum >= 6 && trimmed.len() >= 8);
            let is_ole_noise = trimmed.starts_with("Root Entry")
                || trimmed.starts_with("WordDocument")
                || trimmed.starts_with("1Table")
                || trimmed.starts_with("0Table")
                || trimmed.starts_with("CompObj")
                || trimmed.starts_with("SummaryInformation")
                || trimmed.starts_with("DocumentSummaryInformation")
                || trimmed.starts_with("Microsoft Word")
                || trimmed.starts_with("Normal");
            if meaningful && !is_ole_noise && paragraphs.len() < 600 {
                paragraphs.push(trimmed.to_owned());
            }
            current.clear();
            *cjk = 0;
            *alnum = 0;
        };

    // 扫描 UTF-16LE 连续可读正文段（Word 97-2003 中文文档正文以 UTF-16LE 存储）
    for &chunk in bytes.as_chunks::<2>().0 {
        let code = u16::from_le_bytes(chunk);
        if code == 0x000D || code == 0x000B || code == 0x0007 {
            flush(
                &mut current,
                &mut cjk_count,
                &mut alnum_count,
                &mut paragraphs,
            );
            continue;
        }
        if let Some(ch) = char::from_u32(code as u32) {
            if is_readable_doc_char(ch) {
                if ('\u{4E00}'..='\u{9FFF}').contains(&ch) {
                    cjk_count += 1;
                } else if ch.is_ascii_alphanumeric() {
                    alnum_count += 1;
                }
                current.push(ch);
                continue;
            }
        }
        flush(
            &mut current,
            &mut cjk_count,
            &mut alnum_count,
            &mut paragraphs,
        );
    }
    flush(
        &mut current,
        &mut cjk_count,
        &mut alnum_count,
        &mut paragraphs,
    );
    paragraphs.join("\n")
}

/// 纯 Rust 离线跨平台提取旧版 `.doc` / `.rtf`（含伪装为 `.doc` 的 DOCX/HTML/RTF 与 OLE2 二进制 Word 97-2003）。
pub fn extract_legacy_doc_preview(bytes: &[u8]) -> Option<OfficeQuickPreview> {
    if bytes.len() >= 4 && &bytes[..4] == b"PK\x03\x04" {
        return extract_office_zip_preview("docx", bytes);
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]);
    let head_trimmed = head.trim_start();
    let text = if head_trimmed.starts_with("{\\rtf") {
        let raw = String::from_utf8_lossy(bytes);
        extract_rtf_plain_text(&raw)?
    } else if head_trimmed.starts_with('<')
        || head_trimmed
            .to_ascii_lowercase()
            .starts_with("mime-version:")
    {
        let raw = String::from_utf8_lossy(bytes);
        extract_html_like_text(&raw)
    } else if bytes.len() >= 8 && bytes[..8] == [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1] {
        extract_ole2_utf16_text(bytes)
    } else {
        return None;
    };

    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(OfficeQuickPreview {
        format: "doc".to_owned(),
        pages: vec![DocumentPage {
            page: 1,
            text: trimmed.to_owned(),
            width: DEFAULT_PAGE_WIDTH,
            height: DEFAULT_PAGE_HEIGHT,
        }],
        rows: Vec::new(),
        total_rows: 0,
        sheets: Vec::new(),
        default_sheet_index: 0,
        warnings: vec![OFFICE_LAYOUT_DIFF_WARNING.to_owned()],
    })
}

/// ZIP 中央目录条目清单与总条目数。
pub type ZipEntryListing = (Vec<(String, u64, bool)>, usize);

/// 仅读取 ZIP 中央目录（不解压任何字节），安全返回前 200 条内部文件与目录清单。
pub fn list_zip_entries_from_path(path: &std::path::Path) -> Option<ZipEntryListing> {
    let file = std::fs::File::open(path).ok()?;
    list_zip_entries_from_file(&file)
}

/// 使用已核验的同一文件句柄读取清单，避免另按路径打开替换件。
pub fn list_zip_entries_from_file(file: &std::fs::File) -> Option<ZipEntryListing> {
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let total = archive.len();
    let mut entries = Vec::with_capacity(total.min(200));
    for idx in 0..total.min(200) {
        if let Ok(entry) = archive.by_index(idx) {
            entries.push((entry.name().to_owned(), entry.size(), entry.is_dir()));
        }
    }
    Some((entries, total))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn zip_preview_does_not_reopen_a_replaced_path() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("资料.zip");
        let write = |name: &str| {
            let mut writer = zip::ZipWriter::new(std::fs::File::create_new(&path).unwrap());
            writer
                .start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.finish().unwrap();
        };
        write("原件.txt");
        let pinned = std::fs::File::open(&path).unwrap();
        std::fs::rename(&path, home.path().join("已移走.zip")).unwrap();
        write("替换件.txt");
        let (original, _) = list_zip_entries_from_file(&pinned).unwrap();
        assert_eq!(original[0].0, "原件.txt");
        let (replaced, _) = list_zip_entries_from_path(&path).unwrap();
        assert_eq!(replaced[0].0, "替换件.txt");
    }

    fn build_sample_pdf(encrypted: bool, with_seal: bool) -> Vec<u8> {
        let mut pdf = String::from("%PDF-1.7\n");
        pdf.push_str("1 0 obj << /Type /Catalog /Pages 2 0 R /Outlines 6 0 R >> endobj\n");
        pdf.push_str("2 0 obj << /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 /MediaBox [0 0 595 842] >> endobj\n");
        pdf.push_str("3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 5 0 R >> endobj\n");
        pdf.push_str("4 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 7 0 R >> endobj\n");
        pdf.push_str("5 0 obj << /Length 28 >>\nstream\nBT (织档 01) Tj ET\nendstream\nendobj\n");
        pdf.push_str("6 0 obj << /Title (总说明) /Dest [3 0 R /Fit] >> endobj\n");
        pdf.push_str(
            "7 0 obj << /Length 36 >>\nstream\nBT <FEFF7B2C00329875> Tj ET\nendstream\nendobj\n",
        );
        if with_seal {
            pdf.push_str("8 0 obj << /Type /Annot /Subtype /Stamp /Sig 1 >> endobj\n");
        }
        if encrypted {
            pdf.push_str("9 0 obj << /Filter /Standard /UserPassword (weave-secret) >> endobj\n");
            pdf.push_str("trailer << /Size 10 /Root 1 0 R /Encrypt 9 0 R >>\n%%EOF\n");
        } else {
            pdf.push_str("trailer << /Size 9 /Root 1 0 R >>\n%%EOF\n");
        }
        pdf.into_bytes()
    }

    #[test]
    fn document_preview_aligns_bidirectionally_with_pro_preview_v1_contract() {
        let fixture_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/pro-preview-v1.json");
        let raw = std::fs::read_to_string(&fixture_path).expect("read pro-preview-v1.json");
        let root: serde_json::Value = serde_json::from_str(&raw).expect("parse fixture json");
        let expected = &root["documentPreview"];

        let parsed: DocumentPreview =
            serde_json::from_value(expected.clone()).expect("deserialize DocumentPreview");
        assert_eq!(parsed.version, DOCUMENT_PREVIEW_VERSION);
        assert_eq!(parsed.format, "pdf");
        assert_eq!(parsed.page_count, 2);
        assert_eq!(parsed.view_mode, "single");
        assert!(!parsed.encrypted);
        assert!(!parsed.seal_verified);
        assert_eq!(parsed.warnings, vec![SEAL_UNVERIFIED_WARNING]);
        assert_eq!(parsed.bookmarks[0].title, "总说明");
        assert_eq!(parsed.pages[0].text, "织档 01");

        let reserialized = serde_json::to_value(&parsed).expect("serialize DocumentPreview");
        assert_eq!(&reserialized, expected);
    }

    #[test]
    fn inspects_valid_pdf_pages_text_bookmarks_and_seal_warning() {
        let bytes = build_sample_pdf(false, true);
        let preview = inspect_pdf_bytes(&bytes, None).expect("inspect valid pdf");
        assert_eq!(preview.format, "pdf");
        assert_eq!(preview.page_count, 2);
        assert!(!preview.encrypted);
        assert!(!preview.seal_verified);
        assert!(preview
            .warnings
            .iter()
            .any(|w| w == SEAL_UNVERIFIED_WARNING));
        assert_eq!(preview.pages[0].text, "织档 01");
        assert_eq!(preview.pages[0].width, 595);
        assert_eq!(preview.pages[0].height, 842);
        assert_eq!(preview.pages[1].text, "第2页");
        assert_eq!(
            preview.bookmarks,
            vec![DocumentBookmark {
                title: "总说明".to_string(),
                page: 1,
            }]
        );
    }

    #[test]
    fn rejects_invalid_header_truncated_and_corrupted_pdf() {
        let bad_header = inspect_pdf_bytes(b"NOTPDF-1.7\n%%EOF", None).unwrap_err();
        assert!(matches!(
            bad_header,
            PreviewFormatError::InvalidHeader { .. }
        ));

        let truncated =
            inspect_pdf_bytes(b"%PDF-1.7\n1 0 obj << /Type /Page >> endobj\n", None).unwrap_err();
        assert!(matches!(
            truncated,
            PreviewFormatError::TruncatedOrCorrupted { .. }
        ));

        let unclosed_obj =
            inspect_pdf_bytes(b"%PDF-1.7\n1 0 obj << /Type /Page >>\n%%EOF", None).unwrap_err();
        assert!(matches!(
            unclosed_obj,
            PreviewFormatError::TruncatedOrCorrupted { .. }
        ));
    }

    #[test]
    fn handles_encrypted_pdf_password_requirement_and_validation() {
        let bytes = build_sample_pdf(true, false);
        let err = inspect_pdf_bytes(&bytes, None).unwrap_err();
        assert_eq!(
            err,
            PreviewFormatError::PasswordRequired {
                format: "pdf".to_string()
            }
        );

        let wrong = inspect_pdf_bytes(&bytes, Some("wrong")).unwrap_err();
        assert_eq!(
            wrong,
            PreviewFormatError::InvalidPassword {
                format: "pdf".to_string()
            }
        );

        let ok = inspect_pdf_bytes(&bytes, Some("weave-secret")).expect("open with password");
        assert!(ok.encrypted);
        assert_eq!(ok.page_count, 2);
        assert!(!ok.seal_verified);
    }

    #[test]
    fn ofd_always_sets_seal_verified_false_and_attaches_unverified_warning() {
        let xml = r#"
        <ofd:OFD Version="1.1">
          <ofd:Outlines>
            <ofd:OutlineElem Title="合同正文" Page="1" />
          </ofd:Outlines>
          <ofd:Page ID="1" Width="595" Height="842">
            <ofd:TextCode>甲方：织档科技 &amp; 乙方</ofd:TextCode>
            <ofd:Seal Verified="true">电子公章</ofd:Seal>
          </ofd:Page>
        </ofd:OFD>"#;

        let preview = inspect_ofd_xml(xml).expect("inspect ofd xml");
        assert_eq!(preview.format, "ofd");
        assert_eq!(preview.page_count, 1);
        assert!(!preview.seal_verified);
        assert!(preview
            .warnings
            .iter()
            .any(|w| w == SEAL_UNVERIFIED_WARNING));
        assert_eq!(preview.pages[0].text, "甲方：织档科技 & 乙方");
        assert_eq!(preview.bookmarks[0].title, "合同正文");
    }

    #[test]
    fn word_parser_extracts_pages_bookmarks_and_rejects_macros() {
        let word_xml = r#"
        <w:document>
          <w:body>
            <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>第一章 总则</w:t></w:r></w:p>
            <w:p><w:r><w:t>第一页正文</w:t></w:r><w:r><w:br w:type="page"/></w:r></w:p>
            <w:p><w:pPr><w:pStyle w:val="Heading2"/></w:pPr><w:r><w:t>第二章 交付</w:t></w:r></w:p>
            <w:p><w:r><w:t>第二页内容</w:t></w:r></w:p>
          </w:body>
        </w:document>"#;

        let doc = parse_word_xml(word_xml).expect("parse word xml");
        assert_eq!(doc.format, "word");
        assert_eq!(doc.page_count, 2);
        assert!(doc.pages[0].text.contains("第一页正文"));
        assert!(doc.pages[1].text.contains("第二页内容"));
        assert_eq!(doc.bookmarks.len(), 2);
        assert_eq!(doc.bookmarks[1].page, 2);
        assert!(doc.warnings.iter().any(|w| w == OFFICE_LAYOUT_DIFF_WARNING));

        let macro_doc = r#"<w:document contentType="application/vnd.ms-word.document.macroEnabled.12"><w:p><w:t>hi</w:t></w:p></w:document>"#;
        let err = parse_word_xml(macro_doc).unwrap_err();
        assert!(matches!(
            err,
            PreviewFormatError::UnsafeContentRejected { .. }
        ));
    }

    #[test]
    fn spreadsheet_parses_multi_sheet_xml_freeze_panes_and_csv() {
        let xml = r#"
        <Workbook>
          <Worksheet ss:Name="预算汇总">
            <pane xSplit="1" ySplit="2" state="frozen"/>
            <Row><Cell><Data>科目</Data></Cell><Cell><Data>金额</Data></Cell></Row>
            <Row><Cell><Data>设计费</Data></Cell><Cell><Data>12000</Data></Cell></Row>
          </Worksheet>
          <Worksheet ss:Name="明细">
            <Row><Cell><Data>编号</Data></Cell><Cell><Data>说明</Data></Cell></Row>
          </Worksheet>
        </Workbook>"#;

        let parsed = parse_spreadsheet_csv_or_xml(xml).expect("parse xml sheets");
        assert_eq!(parsed.sheets.len(), 2);
        assert_eq!(parsed.sheets[0].name, "预算汇总");
        assert_eq!(
            parsed.sheets[0].freeze_pane,
            Some(FreezePane {
                frozen_rows: 2,
                frozen_cols: 1,
            })
        );
        assert_eq!(parsed.sheets[0].rows[1], vec!["设计费", "12000"]);
        assert_eq!(parsed.to_document_preview().page_count, 2);

        let csv = "姓名,备注\n\"张,三\",\"包含\"\"引号\"\"\"\n李四,正常\n";
        let csv_parsed = parse_spreadsheet_csv_or_xml(csv).expect("parse csv");
        assert_eq!(csv_parsed.sheets[0].rows.len(), 3);
        assert_eq!(csv_parsed.sheets[0].rows[1], vec!["张,三", "包含\"引号\""]);
    }

    #[test]
    fn slides_parser_builds_static_deck_and_blocks_scripts() {
        let slides = vec![
            SlideInput {
                title: "项目启动".to_string(),
                body: vec!["目标与范围".to_string()],
                notes: Some("仅内部离线审阅".to_string()),
            },
            SlideInput {
                title: "里程碑".to_string(),
                body: vec!["v0.4 专业预览".to_string()],
                notes: None,
            },
        ];
        let deck = parse_slides(&slides).expect("parse slides");
        assert_eq!(deck.slide_count, 2);
        assert_eq!(deck.to_document_preview().page_count, 2);

        let malicious = vec![SlideInput {
            title: "<script>alert(1)</script>".to_string(),
            body: vec![],
            notes: None,
        }];
        assert!(matches!(
            parse_slides(&malicious).unwrap_err(),
            PreviewFormatError::UnsafeContentRejected { .. }
        ));
    }

    #[test]
    fn code_document_inspector_supports_json_xml_markdown_and_folding() {
        let json_doc = inspect_code_document("config.json", r#"{"b":2,"a":[1,2]}"#);
        assert!(json_doc.read_only);
        assert_eq!(json_doc.language, "json");
        assert_eq!(json_doc.json_valid, Some(true));
        assert!(json_doc
            .formatted_content
            .as_deref()
            .unwrap()
            .contains("\n  \"a\": ["));

        let bad_json = inspect_code_document("broken.json", r#"{"a": }"#);
        assert_eq!(bad_json.json_valid, Some(false));
        assert!(!bad_json.diagnostics.is_empty());

        let xml_doc = inspect_code_document("layout.xml", "<root><item>织档</item><empty/></root>");
        assert_eq!(
            xml_doc.formatted_content.as_deref(),
            Some("<root>\n  <item>织档</item>\n  <empty/>\n</root>")
        );

        let md = "# 总体设计\n简介\n## 模块划分\n```rust\n# 非标题\n```\n正文\n# 验收\n完成";
        let md_doc = inspect_code_document("SPEC.md", md);
        assert_eq!(md_doc.language, "markdown");
        assert_eq!(md_doc.markdown_outline.len(), 3);
        assert_eq!(md_doc.markdown_outline[0].title, "总体设计");
        assert_eq!(md_doc.markdown_outline[0].line, 1);
        assert_eq!(md_doc.markdown_outline[0].end_line, 7);
        assert_eq!(md_doc.markdown_outline[1].title, "模块划分");
        assert_eq!(md_doc.markdown_outline[1].line, 3);
        assert_eq!(md_doc.markdown_outline[1].end_line, 7);
        assert_eq!(md_doc.markdown_outline[2].title, "验收");
        assert_eq!(md_doc.markdown_outline[2].line, 8);
        assert_eq!(md_doc.markdown_outline[2].end_line, 9);
        assert!(!md_doc.fold_regions.is_empty());

        let rs_code = "fn demo() {\n    let x = 1;\n}\n";
        let rs_doc = inspect_code_document("main.rs", rs_code);
        assert_eq!(rs_doc.language, "rust");
        assert_eq!(rs_doc.fold_regions.len(), 1);
        assert_eq!(rs_doc.fold_regions[0].start_line, 1);
        assert_eq!(rs_doc.fold_regions[0].end_line, 3);

        let py_code = "def calc(a, b):\n    total = a + b\n    return total\n\nx = 1\n";
        let py_doc = inspect_code_document("calc.py", py_code);
        assert_eq!(py_doc.language, "python");
        assert_eq!(py_doc.fold_regions.len(), 1);
        assert_eq!(py_doc.fold_regions[0].kind, "indent");
        assert_eq!(py_doc.fold_regions[0].start_line, 1);
        assert_eq!(py_doc.fold_regions[0].end_line, 3);

        // 非法 OFD 与非法 XML 错误校验
        assert!(matches!(
            inspect_ofd_xml("plain text").unwrap_err(),
            PreviewFormatError::InvalidHeader { .. }
        ));
        assert!(matches!(
            inspect_ofd_xml("<ofd:OFD><ofd:Page>unclosed").unwrap_err(),
            PreviewFormatError::TruncatedOrCorrupted { .. }
        ));
        assert!(matches!(
            format_xml("<root><child></root>").unwrap_err(),
            PreviewFormatError::InvalidSyntax { .. }
        ));
    }

    #[test]
    fn pptx_real_presentation_order_follows_slide_ids_and_skips_orphans() {
        use std::io::Write;
        let mut cursor = std::io::Cursor::new(Vec::<u8>::new());
        let mut writer = zip::ZipWriter::new(&mut cursor);
        let options = zip::write::SimpleFileOptions::default();
        let order = [2, 10, 5, 1, 4, 3, 6, 7, 8, 9];
        let mut ids = String::new();
        let mut rels = String::new();
        for i in order {
            ids += &format!(r#"<p:sldId id="{}" r:id="item{i}"/>"#, i + 256);
        }
        for i in 1..=11 {
            rels += &format!(
                r#"<Relationship Id="item{i}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{i}.xml"/>"#
            );
            writer
                .start_file(format!("ppt/slides/slide{i}.xml"), options)
                .unwrap();
            write!(writer, "<p:sld><a:t>第{i}张</a:t></p:sld>").unwrap();
        }
        writer.start_file("ppt/presentation.xml", options).unwrap();
        write!(
            writer,
            "<p:presentation><p:sldIdLst>{ids}</p:sldIdLst></p:presentation>"
        )
        .unwrap();
        writer
            .start_file("ppt/_rels/presentation.xml.rels", options)
            .unwrap();
        write!(writer, "<Relationships>{rels}</Relationships>").unwrap();
        writer.finish().unwrap();
        let parsed = extract_office_zip_preview("pptx", cursor.get_ref()).unwrap();
        assert_eq!(parsed.pages.len(), 10);
        for (i, p) in parsed.pages.iter().enumerate() {
            assert_eq!(p.page, i + 1);
            assert_eq!(p.text, format!("第{}张", order[i]));
        }
    }

    #[test]
    fn xlsx_anchors_keep_sparse_real_rows_without_expanding_large_holes() {
        let xml = r#"<row r="5"><c r="C5"><v>52</v></c></row><row><c r="B9"><v>4</v></c></row><row r="1048576"><c r="A1048576"><v>7</v></c></row>"#;
        let (rows, total, truncated) = parse_xlsx_sheet_rows(xml, &[], &[], false).unwrap();
        assert!(truncated);
        assert_eq!(total, 1048576);
        assert_eq!(rows.len(), 9);
        assert_eq!(rows[4], ["", "", "52"]);
        assert_eq!(rows[8], ["", "4"]);
    }

    #[test]
    fn xlsx_extracts_all_sheets_focuses_non_empty_data_sheet_and_handles_sparse_namespace_dates() {
        use std::io::Write;
        let mut cursor = std::io::Cursor::new(Vec::<u8>::new());
        {
            let mut writer = zip::ZipWriter::new(&mut cursor);
            let opts = zip::write::SimpleFileOptions::default();

            writer.start_file("xl/workbook.xml", opts).unwrap();
            writer
                .write_all(
                    r#"<?xml version="1.0" encoding="UTF-8"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets>
    <sheet name="数据表" sheetId="1" r:id="rId1"/>
    <sheet name="客户服务明细" sheetId="2" r:id="rId2"/>
  </sheets>
</workbook>"#
                        .as_bytes(),
                )
                .unwrap();

            writer
                .start_file("xl/_rels/workbook.xml.rels", opts)
                .unwrap();
            writer
                .write_all(
                    r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Target="worksheets/sheet1.xml"/>
  <Relationship Id="rId2" Target="/xl/worksheets/sheet2.xml"/>
</Relationships>"#
                        .as_bytes(),
                )
                .unwrap();

            writer.start_file("xl/styles.xml", opts).unwrap();
            writer
                .write_all(
                    r#"<?xml version="1.0" encoding="UTF-8"?>
<styleSheet>
  <numFmts count="1">
    <numFmt numFmtId="164" formatCode="yyyy-mm-dd"/>
  </numFmts>
  <cellXfs count="2">
    <xf numFmtId="0"/>
    <xf numFmtId="164"/>
  </cellXfs>
</styleSheet>"#
                        .as_bytes(),
                )
                .unwrap();

            // 含空 <si/>、富文本与注音 <rPh>（注音不得拼进正文）
            writer.start_file("xl/sharedStrings.xml", opts).unwrap();
            writer
                .write_all(
                    r#"<?xml version="1.0" encoding="UTF-8"?>
<sst>
  <si><t>文本</t></si>
  <si/>
  <si><r><t>码鸟</t></r><r><t>客户 &amp; 服务</t></r><rPh sb="0" eb="1"><t>ignore</t></rPh></si>
  <si><t>进行中</t></si>
</sst>"#
                        .as_bytes(),
                )
                .unwrap();

            // Sheet1: 仅表头无数据（模拟飞书多维表首个空模板页）
            writer.start_file("xl/worksheets/sheet1.xml", opts).unwrap();
            writer
                .write_all(
                    r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet><sheetData>
  <row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="inlineStr"><is><t>单选</t></is></c></row>
</sheetData></worksheet>"#
                        .as_bytes(),
                )
                .unwrap();

            // Sheet2: 含命名空间前缀 <x:row>/<x:c>、稀疏列跳列、公式字符串、布尔、日期序列号
            writer.start_file("xl/worksheets/sheet2.xml", opts).unwrap();
            writer
                .write_all(
                    r#"<?xml version="1.0" encoding="UTF-8"?>
<x:worksheet xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><x:sheetData>
  <x:row r="1">
    <x:c r="A1" t="inlineStr"><x:is><x:t>客户名称</x:t></x:is></x:c>
    <x:c r="B1" t="inlineStr"><x:is><x:t>状态</x:t></x:is></x:c>
    <x:c r="C1" t="inlineStr"><x:is><x:t>备注</x:t></x:is></x:c>
    <x:c r="D1" t="inlineStr"><x:is><x:t>有效</x:t></x:is></x:c>
    <x:c r="E1" t="inlineStr"><x:is><x:t>签约日期</x:t></x:is></x:c>
  </x:row>
  <x:row r="2">
    <x:c r="A2" t='s'><x:v>2</x:v></x:c>
    <x:c r="B2" t="s"><x:v>3</x:v></x:c>
    <x:c r="D2" t="b"><x:v>1</x:v></x:c>
    <x:c r="E2" s="1"><x:v>46100</x:v></x:c>
  </x:row>
  <x:row>
    <x:c r="A3" t="str"><x:v>季度续费</x:v></x:c>
    <x:c r="C3" t="inlineStr"><x:is><x:t>跳过B列对齐C列</x:t></x:is></x:c>
  </x:row>
</x:sheetData></x:worksheet>"#
                        .as_bytes(),
                )
                .unwrap();

            writer.finish().unwrap();
        }

        let parsed = extract_office_zip_preview("xlsx", cursor.get_ref()).expect("parse xlsx");
        assert_eq!(parsed.sheets.len(), 2);
        assert_eq!(parsed.sheets[0].name, "数据表");
        assert_eq!(parsed.sheets[0].rows.len(), 1);
        assert_eq!(parsed.sheets[1].name, "客户服务明细");
        assert_eq!(parsed.default_sheet_index, 1);
        assert_eq!(parsed.rows.len(), 3);
        assert_eq!(parsed.rows[1][0], "码鸟客户 & 服务");
        assert_eq!(parsed.rows[1][1], "进行中");
        assert_eq!(parsed.rows[1][2], "");
        assert_eq!(parsed.rows[1][3], "TRUE");
        assert_eq!(parsed.rows[1][4], "2026-03-19");
        assert_eq!(parsed.rows[2][0], "季度续费");
        assert_eq!(parsed.rows[2][1], "");
        assert_eq!(parsed.rows[2][2], "跳过B列对齐C列");
    }

    #[test]
    fn legacy_doc_extracts_rtf_html_and_ole2_utf16_text() {
        let rtf = br#"{\rtf1\ansi {\fonttbl\f0 SimSun;} \u23567?\u31243?\u24207?\u32493?\u36153?\u21512?\u21516?\par 2025-01-20 }"#;
        let parsed_rtf = extract_legacy_doc_preview(rtf).expect("parse rtf doc");
        assert!(parsed_rtf.pages[0].text.contains("小程序续费合同"));
        assert!(parsed_rtf.pages[0].text.contains("2025-01-20"));

        let html_doc = "<html><head><style>body{color:red}</style></head><body><p>甲方：码鸟科技</p><p>服务期：一年</p></body></html>".as_bytes();
        let parsed_html = extract_legacy_doc_preview(html_doc).expect("parse html doc");
        assert!(parsed_html.pages[0].text.contains("甲方：码鸟科技"));
        assert!(parsed_html.pages[0].text.contains("服务期：一年"));

        let mut ole2 = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0x00, 0x00];
        for ch in "小程序续费合同正文条款\r第二条：服务费用".encode_utf16() {
            ole2.extend_from_slice(&ch.to_le_bytes());
        }
        let parsed_ole2 = extract_legacy_doc_preview(&ole2).expect("parse ole2 doc");
        assert!(parsed_ole2.pages[0].text.contains("小程序续费合同正文条款"));
        assert!(parsed_ole2.pages[0].text.contains("第二条：服务费用"));
    }
}
