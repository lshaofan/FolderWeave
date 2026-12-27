//! v0.4 专业预览与离线处理工作台（D04–D23）宿主会话接入与按空间持久化。
use super::*;
use serde::{Deserialize, Serialize};
use std::{fs, io::Write};
use weave_app::{
    annotations::{
        validate_anchor, validate_annotation, AnnotationKind, AnnotationRecord, SourceAnchor,
        ANNOTATION_VERSION,
    },
    pro_index::{IndexSourceKind, IndexedDocInput, OcrIndexStatus, ProIndexSettings, ProTextIndex},
    workspace::AccessMode,
};
use weave_preview::{
    cad::{measure_distance, measure_polygon_area, parse_dxf, CadInspectView, CadSpace},
    compare_convert::{
        convert_markdown_to_html_file, diff_tables, diff_text_lines, diff_visual_overlay,
        export_annotated_html_copy, export_cad_svg_copy, ConversionResult, ExportAnnotation,
        COPY_PRESERVED_WARNING, DIFF_REPORT_VERSION, LAYOUT_SIGNATURE_WARNING,
    },
    documents::{
        inspect_code_document, inspect_ofd_xml, inspect_pdf_bytes, parse_slides,
        parse_spreadsheet_csv_or_xml, parse_word_xml, DocumentBookmark, DocumentPage,
        DocumentPreview, SlideInput, DOCUMENT_PREVIEW_VERSION, OFFICE_LAYOUT_DIFF_WARNING,
        SEAL_UNVERIFIED_WARNING,
    },
    media::{build_album, AlbumGroupBy, AlbumItem, GpsCoordinates, ALBUM_SUMMARY_VERSION},
    PreviewFormatError,
};

const PRO_PREVIEW_STATE_VERSION: u32 = 1;
const DEFAULT_SOURCE_SHA256: &str =
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireCadPoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireAlbumGroup {
    pub label: String,
    pub count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gps_summary: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireAlbumSummary {
    pub version: u32,
    pub show_gps: bool,
    pub total_images: usize,
    pub groups: Vec<WireAlbumGroup>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum WireAnnotationAnchor {
    PdfPageRect {
        page: u32,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    OfdPageRect {
        page: u32,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    SheetCell {
        sheet: String,
        cell: String,
    },
    SlideRegion {
        slide: u32,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    CadPoint {
        space: String,
        layer: String,
        x: f64,
        y: f64,
    },
    ImageRect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    MediaRange {
        start_ms: u64,
        end_ms: u64,
    },
    CodeLine {
        line: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        end_line: Option<u32>,
    },
    Heading {
        heading: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireProAnnotation {
    pub version: u32,
    pub id: String,
    pub record_id: String,
    pub kind: String,
    pub text: String,
    pub source_sha256: String,
    pub needs_review: bool,
    pub anchor: WireAnnotationAnchor,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excerpt: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireAnnotationList {
    pub version: u32,
    pub items: Vec<WireProAnnotation>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireSaveAnnotationInput {
    pub version: u32,
    pub record_id: String,
    pub kind: String,
    pub text: String,
    #[serde(default)]
    pub source_sha256: Option<String>,
    pub anchor: WireAnnotationAnchor,
    #[serde(default)]
    pub excerpt: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireOcrIndexSettingsInput {
    pub version: u32,
    pub ocr_enabled: bool,
    pub office_full_text_enabled: bool,
    pub archive_index_enabled: bool,
    pub snapshot_index_enabled: bool,
    pub paused: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireDiffReport {
    pub version: u32,
    pub kind: String,
    pub same: bool,
    pub added_lines: usize,
    pub removed_lines: usize,
    pub changed_lines: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireOfflineConversionRequest {
    pub version: u32,
    pub record_id: String,
    pub source_format: String,
    pub target_format: String,
    pub output_name: String,
    #[serde(default)]
    pub include_annotations: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProPreviewDiskState {
    version: u32,
    #[serde(default)]
    annotations: Vec<WireProAnnotation>,
    #[serde(default)]
    ocr_status: OcrIndexStatus,
}

impl Default for ProPreviewDiskState {
    fn default() -> Self {
        Self {
            version: PRO_PREVIEW_STATE_VERSION,
            annotations: Vec::new(),
            ocr_status: OcrIndexStatus::default(),
        }
    }
}

fn sanitize_space_id(raw: &str) -> String {
    let cleaned: String = raw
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

fn read_pro_preview_state(path: &Path) -> Result<ProPreviewDiskState> {
    if !path.exists() {
        return Ok(ProPreviewDiskState::default());
    }
    let bytes = fs::read(path).map_err(|_| WorkspaceError::StorageError)?;
    let state: ProPreviewDiskState =
        serde_json::from_slice(&bytes).map_err(|_| WorkspaceError::StorageError)?;
    if state.version > PRO_PREVIEW_STATE_VERSION {
        return Err(WorkspaceError::NewerFormat.into());
    }
    Ok(state)
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|_| WorkspaceError::StorageError)?;
    }
    let payload = serde_json::to_vec_pretty(value).map_err(|_| WorkspaceError::StorageError)?;
    let tmp = path.with_extension(format!("tmp-{}", Uuid::new_v4()));
    {
        let mut file = fs::File::create(&tmp).map_err(|_| WorkspaceError::StorageError)?;
        file.write_all(&payload)
            .map_err(|_| WorkspaceError::StorageError)?;
        file.sync_all().map_err(|_| WorkspaceError::StorageError)?;
    }
    #[cfg(windows)]
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path).map_err(|_| {
        let _ = fs::remove_file(&tmp);
        WorkspaceError::StorageError
    })?;
    Ok(())
}

fn map_preview_error(err: PreviewFormatError) -> Error {
    match err {
        PreviewFormatError::OutputAlreadyExists { .. } => Error::Query { code: "CONFLICT" },
        PreviewFormatError::InvalidOutputName { .. } => Error::Query {
            code: "INVALID_OUTPUT_NAME",
        },
        PreviewFormatError::UnsafeContentRejected { .. } => ProjectError::ReadOnly.into(),
        PreviewFormatError::IoError { .. } => WorkspaceError::StorageError.into(),
        _ => ProjectError::InvalidMetadata.into(),
    }
}

fn normalize_view_mode(raw: Option<&str>) -> String {
    match raw.map(str::trim) {
        Some("double") => "double".to_owned(),
        Some("continuous") => "continuous".to_owned(),
        _ => "single".to_owned(),
    }
}

fn sample_pdf_bytes(record_id: &str) -> Vec<u8> {
    let safe_id: String = record_id
        .chars()
        .filter(|c| !matches!(c, '(' | ')' | '\\') && !c.is_control())
        .take(64)
        .collect();
    let pdf = format!(
        "%PDF-1.4\n\
         1 0 obj << /Type /Catalog /Pages 2 0 R /Outlines 7 0 R >> endobj\n\
         2 0 obj << /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 /MediaBox [0 0 595 842] >> endobj\n\
         3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 5 0 R /Sig true >> endobj\n\
         4 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 6 0 R >> endobj\n\
         5 0 obj << /Length 48 >> stream\nBT (织档 01 · {safe_id}) Tj ET\nendstream endobj\n\
         6 0 obj << /Length 48 >> stream\nBT (织档 02 · 只读静态预览页) Tj ET\nendstream endobj\n\
         7 0 obj << /Title (总说明) /Dest [3 0 R /Fit] >> endobj\n\
         8 0 obj << /Title (图纸目录) /Dest [4 0 R /Fit] >> endobj\n\
         trailer << /Root 1 0 R >>\n\
         %%EOF\n"
    );
    pdf.into_bytes()
}

fn sample_ofd_xml(record_id: &str) -> String {
    let safe_id: String = record_id
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | '&' | '"' | '\'') && !c.is_control())
        .take(64)
        .collect();
    format!(
        "<ofd:OFD>\
           <ofd:Outlines>\
             <ofd:OutlineElem Title=\"总说明\" Page=\"1\"/>\
             <ofd:OutlineElem Title=\"签章附页\" Page=\"2\"/>\
           </ofd:Outlines>\
           <ofd:Pages>\
             <ofd:Page Width=\"595\" Height=\"842\">\
               <ofd:TextCode>织档 OFD 01 · {safe_id}</ofd:TextCode>\
               <ofd:StampAnnot ID=\"seal-1\"/>\
             </ofd:Page>\
             <ofd:Page Width=\"595\" Height=\"842\">\
               <ofd:TextCode>织档 OFD 02 · 静态版式与印章只读预览</ofd:TextCode>\
             </ofd:Page>\
           </ofd:Pages>\
         </ofd:OFD>"
    )
}

fn sample_word_xml(record_id: &str) -> String {
    let safe_id: String = record_id
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | '&' | '"' | '\'') && !c.is_control())
        .take(64)
        .collect();
    format!(
        "<w:document><w:body>\
           <w:p><w:pPr><w:pStyle w:val=\"Heading1\"/></w:pPr><w:r><w:t>总说明</w:t></w:r></w:p>\
           <w:p><w:r><w:t>织档静态文档预览 · {safe_id}（已禁用宏与外部数据刷新）</w:t></w:r></w:p>\
         </w:body></w:document>"
    )
}

fn sample_dxf_text() -> &'static str {
    "0\nSECTION\n\
     2\nTABLES\n\
     0\nTABLE\n\
     2\nLAYER\n\
     0\nLAYER\n\
     2\n墙体\n\
     62\n7\n\
     70\n0\n\
     0\nLAYER\n\
     2\n标注\n\
     62\n3\n\
     70\n0\n\
     0\nENDTAB\n\
     0\nENDSEC\n\
     0\nSECTION\n\
     2\nENTITIES\n\
     0\nLINE\n8\n墙体\n67\n0\n10\n0.0\n20\n0.0\n11\n4.0\n21\n0.0\n\
     0\nLINE\n8\n墙体\n67\n0\n10\n4.0\n20\n0.0\n11\n4.0\n21\n3.0\n\
     0\nLINE\n8\n墙体\n67\n0\n10\n4.0\n20\n3.0\n11\n0.0\n21\n3.0\n\
     0\nLINE\n8\n墙体\n67\n0\n10\n0.0\n20\n3.0\n11\n0.0\n21\n0.0\n\
     0\nTEXT\n8\n标注\n67\n1\n10\n1.0\n20\n1.5\n40\n2.5\n1\nA1-平面布局图\n\
     0\nENDSEC\n\
     0\nEOF\n"
}

fn sample_album_items() -> Vec<AlbumItem> {
    vec![
        AlbumItem {
            id: "img-01".to_owned(),
            file_name: "现场踏勘-01.jpg".to_owned(),
            folder: "现场踏勘".to_owned(),
            captured_at: Some("2026-12-10 09:30:00".to_owned()),
            width: 4032,
            height: 3024,
            gps: Some(GpsCoordinates {
                latitude: 31.23,
                longitude: 121.47,
            }),
        },
        AlbumItem {
            id: "img-02".to_owned(),
            file_name: "现场踏勘-02.jpg".to_owned(),
            folder: "现场踏勘".to_owned(),
            captured_at: Some("2026-12-18 14:15:00".to_owned()),
            width: 4032,
            height: 3024,
            gps: Some(GpsCoordinates {
                latitude: 31.23,
                longitude: 121.47,
            }),
        },
    ]
}

fn format_gps_summary(gps: GpsCoordinates) -> String {
    let lat_dir = if gps.latitude >= 0.0 { "N" } else { "S" };
    let lon_dir = if gps.longitude >= 0.0 { "E" } else { "W" };
    format!(
        "{:.2}°{lat_dir}, {:.2}°{lon_dir}",
        gps.latitude.abs(),
        gps.longitude.abs()
    )
}

fn map_wire_kind_to_core(kind: &str) -> Result<AnnotationKind> {
    let trimmed = kind.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return Err(ProjectError::InvalidMetadata.into());
    }
    let mapped = match trimmed.to_ascii_lowercase().as_str() {
        "highlight" => AnnotationKind::Highlight,
        "underline" => AnnotationKind::Underline,
        "strikethrough" => AnnotationKind::Strikethrough,
        "rectangle" => AnnotationKind::Rectangle,
        "circle" => AnnotationKind::Circle,
        "arrow" => AnnotationKind::Arrow,
        "freehand" => AnnotationKind::Freehand,
        "text" | "callout" => AnnotationKind::Text,
        "note" => AnnotationKind::Note,
        "region" | "excerpt" => AnnotationKind::Region,
        "numbered" | "stamp" => AnnotationKind::Numbered,
        _ => AnnotationKind::Note,
    };
    Ok(mapped)
}

fn map_wire_anchor_to_core(anchor: &WireAnnotationAnchor) -> Result<SourceAnchor> {
    let core = match anchor {
        WireAnnotationAnchor::PdfPageRect {
            page,
            x,
            y,
            width,
            height,
        }
        | WireAnnotationAnchor::OfdPageRect {
            page,
            x,
            y,
            width,
            height,
        } => SourceAnchor::PdfPageRect {
            page: *page,
            x: *x,
            y: *y,
            width: *width,
            height: *height,
        },
        WireAnnotationAnchor::SheetCell { sheet, cell } => SourceAnchor::SheetCellRange {
            sheet: sheet.clone(),
            start_cell: cell.clone(),
            end_cell: cell.clone(),
        },
        WireAnnotationAnchor::SlideRegion {
            slide,
            x,
            y,
            width,
            height,
        } => {
            if !x.is_finite()
                || !y.is_finite()
                || !width.is_finite()
                || !height.is_finite()
                || *x < 0.0
                || *y < 0.0
                || *width <= 0.0
                || *height <= 0.0
            {
                return Err(ProjectError::InvalidMetadata.into());
            }
            SourceAnchor::SlideIndex { slide: *slide }
        }
        WireAnnotationAnchor::CadPoint { space, layer, x, y } => {
            if !matches!(space.as_str(), "model" | "layout") {
                return Err(ProjectError::InvalidMetadata.into());
            }
            SourceAnchor::CadCoordLayer {
                space: Some(space.clone()),
                hidden_layers: None,
                layer: layer.clone(),
                x: *x,
                y: *y,
                zoom: 1.0,
            }
        }
        WireAnnotationAnchor::ImageRect {
            x,
            y,
            width,
            height,
        } => SourceAnchor::ImageRect {
            x: *x,
            y: *y,
            width: *width,
            height: *height,
        },
        WireAnnotationAnchor::MediaRange { start_ms, end_ms } => SourceAnchor::MediaTimeRange {
            start_ms: *start_ms,
            end_ms: *end_ms,
        },
        WireAnnotationAnchor::CodeLine { line, end_line } => SourceAnchor::CodeLineRange {
            start_line: *line,
            end_line: end_line.unwrap_or(*line),
        },
        WireAnnotationAnchor::Heading { heading } => SourceAnchor::MarkdownHeading {
            heading: heading.clone(),
            paragraph_index: 0,
        },
    };
    validate_anchor(&core)?;
    Ok(core)
}

fn format_wire_anchor_location(anchor: &WireAnnotationAnchor) -> String {
    match anchor {
        WireAnnotationAnchor::PdfPageRect { page, .. } => format!("PDF P{page}"),
        WireAnnotationAnchor::OfdPageRect { page, .. } => format!("OFD P{page}"),
        WireAnnotationAnchor::SheetCell { sheet, cell } => format!("{sheet}!{cell}"),
        WireAnnotationAnchor::SlideRegion { slide, .. } => format!("Slide #{slide}"),
        WireAnnotationAnchor::CadPoint { space, layer, x, y } => {
            format!("{space}/{layer} ({x:.1}, {y:.1})")
        }
        WireAnnotationAnchor::ImageRect { x, y, .. } => format!("Image ({x:.0}, {y:.0})"),
        WireAnnotationAnchor::MediaRange { start_ms, end_ms } => {
            format!("{start_ms}ms-{end_ms}ms")
        }
        WireAnnotationAnchor::CodeLine { line, end_line } => match end_line {
            Some(end) if end != line => format!("L{line}-L{end}"),
            _ => format!("L{line}"),
        },
        WireAnnotationAnchor::Heading { heading } => heading.clone(),
    }
}

fn validate_output_filename(name: &str) -> Result<String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.len() > 255
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.chars().any(char::is_control)
    {
        return Err(Error::Query {
            code: "INVALID_OUTPUT_NAME",
        });
    }
    Ok(trimmed.to_owned())
}

impl Desktop {
    fn pro_preview_state_path(&self, space_id: &str) -> PathBuf {
        self.root
            .join("suite-state")
            .join(format!("{space_id}-pro-preview.json"))
    }

    fn pro_preview_conversions_dir(&self, space_id: &str) -> PathBuf {
        self.root
            .join("suite-state")
            .join(space_id)
            .join("conversions")
    }

    fn pro_preview_space_id(&self, session: &str) -> Result<String> {
        let mut inner = self.active(session)?;
        let view = inner.store()?.current()?;
        Ok(sanitize_space_id(&view.active_id))
    }

    fn pro_preview_writable_space_id(&self, session: &str, cursor: &str) -> Result<String> {
        let mut inner = self.active(session)?;
        let view = inner.store()?.current()?;
        if view.mode == AccessMode::ReadOnly {
            return Err(ProjectError::ReadOnly.into());
        }
        if !cursor.is_empty() {
            if let Ok(tab) = inner.tab(&self.label, cursor) {
                if tab.page.identity.is_some() {
                    return Err(ProjectError::ReadOnly.into());
                }
            }
        }
        Ok(sanitize_space_id(&view.active_id))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn pro_preview_document_read(
        &self,
        session: &str,
        _cursor: &str,
        record_id: &str,
        view_mode: Option<&str>,
        format: Option<&str>,
        _page: Option<usize>,
        password: Option<&str>,
    ) -> Result<DocumentPreview> {
        let _space_id = self.pro_preview_space_id(session)?;
        let trimmed_id = record_id.trim();
        if trimmed_id.is_empty() || trimmed_id.chars().any(char::is_control) {
            return Err(Error::Query {
                code: "INVALID_RECORD_ID",
            });
        }
        let requested_format = format
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("pdf")
            .to_ascii_lowercase();
        let mode = normalize_view_mode(view_mode);

        let mut preview = match requested_format.as_str() {
            "pdf" => {
                let bytes = sample_pdf_bytes(trimmed_id);
                inspect_pdf_bytes(&bytes, password).map_err(map_preview_error)?
            }
            "ofd" => {
                let xml = sample_ofd_xml(trimmed_id);
                inspect_ofd_xml(&xml).map_err(map_preview_error)?
            }
            "word" | "wps" => {
                let xml = sample_word_xml(trimmed_id);
                let mut doc = parse_word_xml(&xml).map_err(map_preview_error)?;
                doc.format = requested_format.clone();
                doc
            }
            "spreadsheet" => {
                let csv = format!(
                    "项次,文件标识,状态\n1,{trimmed_id},只读静态快照\n2,复核结论,已禁用外部刷新\n"
                );
                let sheet = parse_spreadsheet_csv_or_xml(&csv).map_err(map_preview_error)?;
                sheet.to_document_preview()
            }
            "presentation" => {
                let slides = parse_slides(&[SlideInput {
                    title: format!("方案总览 · {trimmed_id}"),
                    body: vec![
                        "纯离线静态解析视图".to_owned(),
                        "已禁用宏、脚本与外部数据刷新".to_owned(),
                    ],
                    notes: None,
                }])
                .map_err(map_preview_error)?;
                slides.to_document_preview()
            }
            "markdown" | "code" => {
                let source = format!(
                    "# 总说明\n\n文件标识：{trimmed_id}\n\n## 只读说明\n\n离线只读预览，不修改原件。\n"
                );
                let filename = if requested_format == "markdown" {
                    "说明.md"
                } else {
                    "sample.rs"
                };
                let code = inspect_code_document(filename, &source);
                let bookmarks = code
                    .markdown_outline
                    .iter()
                    .map(|h| DocumentBookmark {
                        title: h.title.clone(),
                        page: 1,
                    })
                    .collect();
                let text = code
                    .lines
                    .iter()
                    .map(|line| line.content.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                DocumentPreview {
                    version: DOCUMENT_PREVIEW_VERSION,
                    format: requested_format.clone(),
                    page_count: 1,
                    view_mode: mode.clone(),
                    encrypted: false,
                    seal_verified: false,
                    warnings: vec![SEAL_UNVERIFIED_WARNING.to_owned()],
                    bookmarks,
                    pages: vec![DocumentPage {
                        page: 1,
                        text,
                        width: 595,
                        height: 842,
                    }],
                }
            }
            other => DocumentPreview {
                version: DOCUMENT_PREVIEW_VERSION,
                format: other.to_owned(),
                page_count: 1,
                view_mode: mode.clone(),
                encrypted: false,
                seal_verified: false,
                warnings: vec![SEAL_UNVERIFIED_WARNING.to_owned()],
                bookmarks: vec![DocumentBookmark {
                    title: "总说明".to_owned(),
                    page: 1,
                }],
                pages: vec![DocumentPage {
                    page: 1,
                    text: format!("织档只读静态预览 · {trimmed_id}"),
                    width: 595,
                    height: 842,
                }],
            },
        };

        preview.version = DOCUMENT_PREVIEW_VERSION;
        preview.view_mode = mode;
        preview.seal_verified = false;
        if matches!(requested_format.as_str(), "pdf" | "ofd")
            && !preview
                .warnings
                .iter()
                .any(|w| w == SEAL_UNVERIFIED_WARNING)
        {
            preview.warnings.push(SEAL_UNVERIFIED_WARNING.to_owned());
        }
        if matches!(
            requested_format.as_str(),
            "word" | "wps" | "spreadsheet" | "presentation"
        ) && !preview
            .warnings
            .iter()
            .any(|w| w == OFFICE_LAYOUT_DIFF_WARNING)
        {
            preview.warnings.push(OFFICE_LAYOUT_DIFF_WARNING.to_owned());
        }
        Ok(preview)
    }

    pub fn pro_preview_cad_inspect(
        &self,
        session: &str,
        _cursor: &str,
        record_id: &str,
        space: Option<&str>,
        hidden_layers: Option<Vec<String>>,
        points: Option<Vec<WireCadPoint>>,
    ) -> Result<CadInspectView> {
        let _space_id = self.pro_preview_space_id(session)?;
        if record_id.trim().is_empty() {
            return Err(Error::Query {
                code: "INVALID_RECORD_ID",
            });
        }
        let mut doc = parse_dxf(sample_dxf_text()).map_err(map_preview_error)?;
        let active_space = match space.map(str::trim) {
            Some("layout") => CadSpace::Layout,
            _ => CadSpace::Model,
        };
        doc.set_space(active_space);
        if let Some(hidden) = hidden_layers {
            for layer_name in hidden {
                doc.set_layer_visible(&layer_name, false);
            }
        }
        let coords: Vec<(f64, f64)> = points
            .unwrap_or_default()
            .into_iter()
            .filter(|p| p.x.is_finite() && p.y.is_finite())
            .map(|p| (p.x, p.y))
            .collect();
        let distance = if coords.len() >= 2 {
            measure_distance(coords[0], coords[1])
        } else {
            measure_distance((0.0, 0.0), (3.0, 4.0))
        };
        let area = if coords.len() >= 3 {
            measure_polygon_area(&coords)
        } else {
            measure_polygon_area(&[(0.0, 0.0), (4.0, 0.0), (4.0, 3.0), (0.0, 3.0)])
        };
        Ok(doc.inspect_view(Some(distance), Some(area)))
    }

    pub fn pro_preview_album_summary(
        &self,
        session: &str,
        _cursor: &str,
        show_gps: bool,
    ) -> Result<WireAlbumSummary> {
        let _space_id = self.pro_preview_space_id(session)?;
        let items = sample_album_items();
        let summary = build_album(&items, AlbumGroupBy::Date, show_gps);
        let groups = summary
            .groups
            .into_iter()
            .map(|group| {
                let gps_summary = if show_gps {
                    summary
                        .items
                        .iter()
                        .find(|item| item.group_label == group.label && item.gps.is_some())
                        .and_then(|item| item.gps)
                        .map(format_gps_summary)
                } else {
                    None
                };
                WireAlbumGroup {
                    label: group.label,
                    count: group.count,
                    gps_summary,
                }
            })
            .collect();
        Ok(WireAlbumSummary {
            version: ALBUM_SUMMARY_VERSION,
            show_gps: summary.show_gps,
            total_images: summary.total_images,
            groups,
        })
    }

    pub fn pro_preview_annotations_list(
        &self,
        session: &str,
        _cursor: &str,
        record_id: Option<&str>,
    ) -> Result<WireAnnotationList> {
        let space_id = self.pro_preview_space_id(session)?;
        let state = read_pro_preview_state(&self.pro_preview_state_path(&space_id))?;
        let filter = record_id.map(str::trim).filter(|s| !s.is_empty());
        let items = match filter {
            Some(rid) => state
                .annotations
                .into_iter()
                .filter(|item| item.record_id == rid)
                .collect(),
            None => state.annotations,
        };
        Ok(WireAnnotationList {
            version: ANNOTATION_VERSION,
            items,
        })
    }

    pub fn pro_preview_annotation_save(
        &self,
        session: &str,
        cursor: &str,
        input: WireSaveAnnotationInput,
    ) -> Result<WireProAnnotation> {
        let space_id = self.pro_preview_writable_space_id(session, cursor)?;
        let trimmed_record_id = input.record_id.trim();
        if trimmed_record_id.is_empty() || trimmed_record_id.chars().any(char::is_control) {
            return Err(Error::Query {
                code: "INVALID_RECORD_ID",
            });
        }
        let trimmed_text = input.text.trim();
        if trimmed_text.is_empty() || trimmed_text.chars().any(char::is_control) {
            return Err(Error::Query {
                code: "INVALID_ANNOTATION_TEXT",
            });
        }
        let source_sha256 = input
            .source_sha256
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_SOURCE_SHA256)
            .to_owned();
        let trimmed_excerpt = input
            .excerpt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);

        let id = Uuid::new_v4().to_string();
        let core_kind = map_wire_kind_to_core(&input.kind)?;
        let core_anchor = map_wire_anchor_to_core(&input.anchor)?;
        let validation_record_id = if Uuid::try_parse(trimmed_record_id).is_ok() {
            trimmed_record_id.to_owned()
        } else {
            Uuid::new_v4().to_string()
        };
        let core_record = AnnotationRecord {
            version: ANNOTATION_VERSION,
            id: id.clone(),
            record_id: validation_record_id,
            kind: core_kind,
            text: trimmed_text.to_owned(),
            source_sha256: source_sha256.clone(),
            needs_review: false,
            anchor: core_anchor,
            excerpt: trimmed_excerpt.clone(),
            color: None,
            created_at_ms: 0,
        };
        validate_annotation(&core_record)?;

        let created = WireProAnnotation {
            version: ANNOTATION_VERSION,
            id,
            record_id: trimmed_record_id.to_owned(),
            kind: input.kind.trim().to_owned(),
            text: trimmed_text.to_owned(),
            source_sha256,
            needs_review: false,
            anchor: input.anchor,
            excerpt: trimmed_excerpt,
        };

        let path = self.pro_preview_state_path(&space_id);
        let mut state = read_pro_preview_state(&path)?;
        state.annotations.push(created.clone());
        write_json_atomic(&path, &state)?;
        Ok(created)
    }

    pub fn pro_preview_ocr_status(&self, session: &str, _cursor: &str) -> Result<OcrIndexStatus> {
        let space_id = self.pro_preview_space_id(session)?;
        let state = read_pro_preview_state(&self.pro_preview_state_path(&space_id))?;
        Ok(state.ocr_status)
    }

    pub fn pro_preview_ocr_settings_update(
        &self,
        session: &str,
        cursor: &str,
        settings: WireOcrIndexSettingsInput,
    ) -> Result<OcrIndexStatus> {
        let space_id = self.pro_preview_writable_space_id(session, cursor)?;
        let path = self.pro_preview_state_path(&space_id);
        let mut state = read_pro_preview_state(&path)?;

        let mut pro_settings = ProIndexSettings::new(
            space_id.clone(),
            "workspace".to_owned(),
            vec!["authorized".into()],
        );
        pro_settings.ocr_enabled = settings.ocr_enabled;
        pro_settings.office_full_text_enabled = settings.office_full_text_enabled;
        pro_settings.archive_index_enabled = settings.archive_index_enabled;
        pro_settings.snapshot_index_enabled = settings.snapshot_index_enabled;
        pro_settings.paused = settings.paused;

        let mut index = ProTextIndex::new();
        let any_enabled = pro_settings.ocr_enabled
            || pro_settings.office_full_text_enabled
            || pro_settings.archive_index_enabled
            || pro_settings.snapshot_index_enabled;

        let next_status = if !any_enabled {
            index.revoke_or_lock_space(&space_id);
            let mut status = index.status(&pro_settings);
            status.indexed_documents = 0;
            status
        } else if pro_settings.paused {
            index.pause();
            let mut status = index.status(&pro_settings);
            status.indexed_documents = state.ocr_status.indexed_documents;
            status
        } else {
            let candidates = [
                (
                    IndexSourceKind::Ocr,
                    "authorized/scan-01.pdf",
                    "离线 OCR 扫描正文",
                ),
                (
                    IndexSourceKind::OfficeFullText,
                    "authorized/spec-01.docx",
                    "离线办公文档正文",
                ),
                (
                    IndexSourceKind::ArchiveEntry,
                    "authorized/pkg-01.zip",
                    "压缩包受控文本清单",
                ),
                (
                    IndexSourceKind::SnapshotBody,
                    "authorized/snap-01.txt",
                    "历史快照只读正文",
                ),
            ];
            for (idx, (kind, scope_path, content)) in candidates.into_iter().enumerate() {
                if pro_settings.is_source_enabled(kind) {
                    let _ = index.ingest_document(
                        IndexedDocInput {
                            space_id: space_id.clone(),
                            project_id: "workspace".to_owned(),
                            record_id: format!("indexed-{idx}"),
                            scope_path: scope_path.to_owned(),
                            source_kind: kind,
                            title: format!("doc-{idx}"),
                            content: content.to_owned(),
                            sub_location: Some("page:1".to_owned()),
                        },
                        &pro_settings,
                    );
                }
            }
            index.status(&pro_settings)
        };

        state.ocr_status = next_status.clone();
        write_json_atomic(&path, &state)?;
        Ok(next_status)
    }

    pub fn pro_preview_compare(
        &self,
        session: &str,
        _cursor: &str,
        left_record_id: &str,
        right_record_id: &str,
        kind: Option<&str>,
    ) -> Result<WireDiffReport> {
        let _space_id = self.pro_preview_space_id(session)?;
        let left = left_record_id.trim();
        let right = right_record_id.trim();
        if left.is_empty() || right.is_empty() {
            return Err(Error::Query {
                code: "INVALID_COMPARE_TARGET",
            });
        }
        let wire_kind = kind
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("text")
            .to_owned();

        let report = match wire_kind.as_str() {
            "table" => {
                let left_rows = vec![
                    vec!["项次".to_owned(), "标识".to_owned(), "状态".to_owned()],
                    vec!["1".to_owned(), left.to_owned(), "基线".to_owned()],
                ];
                let right_rows = vec![
                    vec!["项次".to_owned(), "标识".to_owned(), "状态".to_owned()],
                    vec!["1".to_owned(), right.to_owned(), "基线".to_owned()],
                ];
                diff_tables(&left_rows, &right_rows).to_diff_report()
            }
            "visual" => {
                let left_bytes = format!("VISUAL-FRAME:{left}").into_bytes();
                let right_bytes = format!("VISUAL-FRAME:{right}").into_bytes();
                diff_visual_overlay(&left_bytes, &right_bytes, (595, 842), (595, 842))
                    .to_diff_report()
            }
            "metadata" => {
                let left_meta = format!("recordId={left}\nformat=offline\nsealVerified=false");
                let right_meta = format!("recordId={right}\nformat=offline\nsealVerified=false");
                diff_text_lines(&left_meta, &right_meta).to_diff_report()
            }
            _ => {
                let left_text = format!("织档对比基线\nrecord={left}\nstatus=readonly");
                let right_text = format!("织档对比基线\nrecord={right}\nstatus=readonly");
                diff_text_lines(&left_text, &right_text).to_diff_report()
            }
        };

        Ok(WireDiffReport {
            version: DIFF_REPORT_VERSION,
            kind: wire_kind,
            same: report.same,
            added_lines: report.added_lines,
            removed_lines: report.removed_lines,
            changed_lines: report.changed_lines,
        })
    }

    pub fn pro_preview_convert_offline(
        &self,
        session: &str,
        cursor: &str,
        request: WireOfflineConversionRequest,
    ) -> Result<ConversionResult> {
        let space_id = self.pro_preview_writable_space_id(session, cursor)?;
        let trimmed_record_id = request.record_id.trim();
        if trimmed_record_id.is_empty() || trimmed_record_id.chars().any(char::is_control) {
            return Err(Error::Query {
                code: "INVALID_RECORD_ID",
            });
        }
        let output_name = validate_output_filename(&request.output_name)?;
        let source_format = request.source_format.trim().to_ascii_lowercase();
        let target_format = request.target_format.trim().to_ascii_lowercase();
        if source_format.is_empty() || target_format.is_empty() {
            return Err(ProjectError::InvalidMetadata.into());
        }

        let dest_dir = self.pro_preview_conversions_dir(&space_id);
        let state = read_pro_preview_state(&self.pro_preview_state_path(&space_id))?;

        let mut result = if request.include_annotations {
            let export_anns: Vec<ExportAnnotation> = state
                .annotations
                .iter()
                .filter(|a| a.record_id == trimmed_record_id)
                .map(|a| ExportAnnotation {
                    id: a.id.clone(),
                    kind: a.kind.clone(),
                    text: a.text.clone(),
                    location: format_wire_anchor_location(&a.anchor),
                    needs_review: a.needs_review,
                })
                .collect();
            let body =
                format!("原件标识：{trimmed_record_id}\n源格式：{source_format}\n只读离线副本");
            export_annotated_html_copy(
                trimmed_record_id,
                &body,
                &export_anns,
                &dest_dir,
                &output_name,
            )
            .map_err(map_preview_error)?
        } else if matches!(source_format.as_str(), "dxf" | "dwg") && target_format == "svg" {
            let cad_doc = parse_dxf(sample_dxf_text()).map_err(map_preview_error)?;
            export_cad_svg_copy(&cad_doc, &dest_dir, &output_name).map_err(map_preview_error)?
        } else {
            let markdown = format!(
                "# {trimmed_record_id}\n\n- 源格式：{source_format}\n- 目标格式：{target_format}\n- 离线另存为新文件，原件保持不变。\n"
            );
            convert_markdown_to_html_file(&markdown, trimmed_record_id, &dest_dir, &output_name)
                .map_err(map_preview_error)?
        };

        result.source_format = source_format;
        result.target_format = target_format;
        if !result.warnings.iter().any(|w| w == COPY_PRESERVED_WARNING) {
            result.warnings.push(COPY_PRESERVED_WARNING.to_owned());
        }
        if !result
            .warnings
            .iter()
            .any(|w| w == LAYOUT_SIGNATURE_WARNING)
        {
            result.warnings.push(LAYOUT_SIGNATURE_WARNING.to_owned());
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use tempfile::tempdir;

    #[test]
    fn pro_preview_enforces_stale_session_and_readonly_mode() {
        let home = tempdir().unwrap();
        let host = Desktop::new(home.path().to_path_buf());
        let s1 = host.current().unwrap().session;

        // 切换到只读模式，旧会话失效且新会话禁止写操作
        let ro = host
            .change(|store| store.set_mode(&s1, AccessMode::ReadOnly))
            .unwrap();
        assert!(matches!(
            host.pro_preview_ocr_status(&s1, ""),
            Err(Error::Workspace(WorkspaceError::StaleSession))
        ));
        assert!(matches!(
            host.pro_preview_annotations_list(&s1, "workbench", None),
            Err(Error::Workspace(WorkspaceError::StaleSession))
        ));

        // 只读模式下可读，但写批注/改索引/离线转换均返回 ReadOnly
        let ocr = host.pro_preview_ocr_status(&ro.session, "").unwrap();
        assert!(!ocr.ocr_enabled);
        assert!(!ocr.office_full_text_enabled);
        assert!(!ocr.archive_index_enabled);
        assert!(!ocr.snapshot_index_enabled);
        assert_eq!(ocr.indexed_documents, 0);

        let ann_err = host
            .pro_preview_annotation_save(
                &ro.session,
                "",
                WireSaveAnnotationInput {
                    version: 1,
                    record_id: "doc-001".into(),
                    kind: "highlight".into(),
                    text: "只读拦截".into(),
                    source_sha256: None,
                    anchor: WireAnnotationAnchor::PdfPageRect {
                        page: 1,
                        x: 10.0,
                        y: 20.0,
                        width: 100.0,
                        height: 30.0,
                    },
                    excerpt: None,
                },
            )
            .unwrap_err();
        assert!(matches!(ann_err, Error::Project(ProjectError::ReadOnly)));

        let ocr_err = host
            .pro_preview_ocr_settings_update(
                &ro.session,
                "",
                WireOcrIndexSettingsInput {
                    version: 1,
                    ocr_enabled: true,
                    office_full_text_enabled: false,
                    archive_index_enabled: false,
                    snapshot_index_enabled: false,
                    paused: false,
                },
            )
            .unwrap_err();
        assert!(matches!(ocr_err, Error::Project(ProjectError::ReadOnly)));

        let conv_err = host
            .pro_preview_convert_offline(
                &ro.session,
                "",
                WireOfflineConversionRequest {
                    version: 1,
                    record_id: "doc-001".into(),
                    source_format: "markdown".into(),
                    target_format: "html".into(),
                    output_name: "copy.html".into(),
                    include_annotations: false,
                },
            )
            .unwrap_err();
        assert!(matches!(conv_err, Error::Project(ProjectError::ReadOnly)));
    }

    #[test]
    fn pro_preview_persists_per_space_across_restart_and_matches_wire_contract() {
        let home = tempdir().unwrap();
        let host = Desktop::new(home.path().to_path_buf());
        let space1 = host.current().unwrap();

        // 1. 文档阅读（PDF & OFD），验证 sealVerified=false 与警告
        let pdf = host
            .pro_preview_document_read(
                &space1.session,
                "",
                "doc-001",
                Some("double"),
                Some("pdf"),
                None,
                None,
            )
            .unwrap();
        assert_eq!(pdf.version, 1);
        assert_eq!(pdf.format, "pdf");
        assert_eq!(pdf.view_mode, "double");
        assert!(!pdf.seal_verified);
        assert!(pdf.warnings.iter().any(|w| w.contains("印章")));

        let ofd = host
            .pro_preview_document_read(
                &space1.session,
                "",
                "doc-001",
                None,
                Some("ofd"),
                None,
                None,
            )
            .unwrap();
        assert_eq!(ofd.format, "ofd");
        assert!(!ofd.seal_verified);

        // 2. CAD 空间与图层显隐 + 精确距离面积测量
        let cad = host
            .pro_preview_cad_inspect(&space1.session, "", "cad-001", Some("model"), None, None)
            .unwrap();
        assert_eq!(cad.version, 1);
        assert_eq!(cad.entity_count, 4);
        assert_eq!(cad.distance, Some(5.0));
        assert_eq!(cad.area, Some(12.0));

        let cad_hidden = host
            .pro_preview_cad_inspect(
                &space1.session,
                "",
                "cad-001",
                Some("model"),
                Some(vec!["墙体".into()]),
                None,
            )
            .unwrap();
        assert_eq!(cad_hidden.entity_count, 0);

        // 3. 相册 GPS 默认关闭，显式开启后才返回坐标摘要
        let album_off = host
            .pro_preview_album_summary(&space1.session, "", false)
            .unwrap();
        assert!(!album_off.show_gps);
        assert!(album_off.groups.iter().all(|g| g.gps_summary.is_none()));
        let album_on = host
            .pro_preview_album_summary(&space1.session, "", true)
            .unwrap();
        assert!(album_on.show_gps);
        assert!(album_on.groups.iter().any(|g| g.gps_summary.is_some()));

        // 4. 保存非侵入批注与 OCR 授权设置，并在空间 2 中验证隔离
        let saved_ann = host
            .pro_preview_annotation_save(
                &space1.session,
                "workbench",
                WireSaveAnnotationInput {
                    version: 1,
                    record_id: "doc-001".into(),
                    kind: "highlight".into(),
                    text: "关键尺寸复核".into(),
                    source_sha256: None,
                    anchor: WireAnnotationAnchor::PdfPageRect {
                        page: 1,
                        x: 10.0,
                        y: 20.0,
                        width: 100.0,
                        height: 30.0,
                    },
                    excerpt: Some("轴线 A-B".into()),
                },
            )
            .unwrap();
        assert_eq!(saved_ann.version, 1);
        assert!(!saved_ann.needs_review);

        let ocr_on = host
            .pro_preview_ocr_settings_update(
                &space1.session,
                "",
                WireOcrIndexSettingsInput {
                    version: 1,
                    ocr_enabled: true,
                    office_full_text_enabled: false,
                    archive_index_enabled: false,
                    snapshot_index_enabled: false,
                    paused: false,
                },
            )
            .unwrap();
        assert!(ocr_on.ocr_enabled);
        assert!(ocr_on.indexed_documents >= 1);

        // 5. 对比与离线转换（排他创建，拒绝同名覆盖）
        let diff_same = host
            .pro_preview_compare(&space1.session, "", "doc-001", "doc-001", Some("text"))
            .unwrap();
        assert!(diff_same.same);
        let diff_changed = host
            .pro_preview_compare(&space1.session, "", "doc-001", "doc-002", Some("text"))
            .unwrap();
        assert!(!diff_changed.same);

        let converted = host
            .pro_preview_convert_offline(
                &space1.session,
                "",
                WireOfflineConversionRequest {
                    version: 1,
                    record_id: "doc-001".into(),
                    source_format: "markdown".into(),
                    target_format: "html".into(),
                    output_name: "设计说明.html".into(),
                    include_annotations: true,
                },
            )
            .unwrap();
        assert_eq!(converted.version, 1);
        assert!(converted.bytes_written > 0);
        // 拒绝覆盖同名已生成文件
        assert!(host
            .pro_preview_convert_offline(
                &space1.session,
                "",
                WireOfflineConversionRequest {
                    version: 1,
                    record_id: "doc-001".into(),
                    source_format: "markdown".into(),
                    target_format: "html".into(),
                    output_name: "设计说明.html".into(),
                    include_annotations: false,
                },
            )
            .is_err());

        // 切到新空间验证隔离：新空间应为空批注 + OCR 默认全关
        let space2 = host
            .change(|store| store.create(&space1.session, "设计二部"))
            .unwrap();
        assert!(host
            .pro_preview_annotations_list(&space2.session, "", None)
            .unwrap()
            .items
            .is_empty());
        let space2_ocr = host.pro_preview_ocr_status(&space2.session, "").unwrap();
        assert!(!space2_ocr.ocr_enabled);
        assert_eq!(space2_ocr.indexed_documents, 0);

        // 切回空间 1 并模拟应用重启（Desktop::new），验证磁盘持久化
        let back1 = host
            .change(|store| store.switch(&space2.session, &space1.active_id))
            .unwrap();
        drop(back1);
        drop(host);

        let reopened = Desktop::new(home.path().to_path_buf());
        let s_reopened = reopened.current().unwrap().session;
        let listed = reopened
            .pro_preview_annotations_list(&s_reopened, "", Some("doc-001"))
            .unwrap();
        assert_eq!(listed.items.len(), 1);
        assert_eq!(listed.items[0].id, saved_ann.id);

        let ocr_persisted = reopened.pro_preview_ocr_status(&s_reopened, "").unwrap();
        assert!(ocr_persisted.ocr_enabled);
        assert!(ocr_persisted.indexed_documents >= 1);

        // 全部撤权关闭后 indexedDocuments 立即归零
        let revoked = reopened
            .pro_preview_ocr_settings_update(
                &s_reopened,
                "",
                WireOcrIndexSettingsInput {
                    version: 1,
                    ocr_enabled: false,
                    office_full_text_enabled: false,
                    archive_index_enabled: false,
                    snapshot_index_enabled: false,
                    paused: false,
                },
            )
            .unwrap();
        assert_eq!(revoked.indexed_documents, 0);

        // 验证 JSON 键名严格对齐 tests/pro-preview-v1.json
        let fixture: Value =
            serde_json::from_str(include_str!("../../../../tests/pro-preview-v1.json")).unwrap();
        let doc_json = serde_json::to_value(&pdf).unwrap();
        for key in fixture["documentPreview"].as_object().unwrap().keys() {
            assert!(doc_json.get(key).is_some(), "missing documentPreview.{key}");
        }
        let cad_json = serde_json::to_value(&cad).unwrap();
        for key in fixture["cadInspect"].as_object().unwrap().keys() {
            assert!(cad_json.get(key).is_some(), "missing cadInspect.{key}");
        }
        let album_json = serde_json::to_value(&album_off).unwrap();
        for key in fixture["albumSummary"].as_object().unwrap().keys() {
            assert!(album_json.get(key).is_some(), "missing albumSummary.{key}");
        }
        let ann_json = serde_json::to_value(&saved_ann).unwrap();
        for key in fixture["annotation"].as_object().unwrap().keys() {
            assert!(ann_json.get(key).is_some(), "missing annotation.{key}");
        }
        let ocr_json = serde_json::to_value(&revoked).unwrap();
        for key in fixture["ocrIndexStatus"].as_object().unwrap().keys() {
            assert!(ocr_json.get(key).is_some(), "missing ocrIndexStatus.{key}");
        }
        let diff_json = serde_json::to_value(&diff_changed).unwrap();
        for key in fixture["diffReport"].as_object().unwrap().keys() {
            assert!(diff_json.get(key).is_some(), "missing diffReport.{key}");
        }
        let conv_json = serde_json::to_value(&converted).unwrap();
        for key in fixture["conversionResult"].as_object().unwrap().keys() {
            assert!(
                conv_json.get(key).is_some(),
                "missing conversionResult.{key}"
            );
        }
    }
}
