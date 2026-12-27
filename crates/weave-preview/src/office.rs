//! Office 与 OFD 的静态投影。只解析给定字节，既不解析外部地址也不执行嵌入内容。
#[cfg(any(test, target_os = "macos"))]
use crate::documents::{OFFICE_LAYOUT_DIFF_WARNING, SEAL_UNVERIFIED_WARNING};
use serde::{Deserialize, Serialize};
#[cfg(any(test, target_os = "macos"))]
mod ole;
#[cfg(test)]
mod tests;
#[cfg(any(test, target_os = "macos"))]
mod xml;

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub page: usize,
    pub text: String,
    pub width: u32,
    pub height: u32,
    pub elements: Vec<Element>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Element {
    pub kind: String,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub image_data_url: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub align: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub color: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub fill: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<String>>,
    pub total_rows: usize,
    pub truncated: bool,
    pub frozen_rows: usize,
    pub frozen_columns: usize,
    pub charts: Vec<Chart>,
}
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq, Default)]
pub struct Chart {
    pub kind: String,
    pub title: String,
    pub categories: Vec<String>,
    pub series: Vec<Series>,
}
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq, Default)]
pub struct Series {
    pub name: String,
    pub values: Vec<Option<serde_json::Number>>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq, Default)]
pub struct Document {
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub page_count: Option<usize>,
    pub pages: Vec<Page>,
    pub sheets: Vec<Sheet>,
    pub default_sheet_index: usize,
    pub warnings: Vec<String>,
}

#[cfg(any(test, target_os = "macos"))]
impl Document {
    fn pages(pages: Vec<Page>) -> Option<Self> {
        (!pages.is_empty()).then_some(Self {
            pages,
            ..Self::default()
        })
    }
}
#[cfg(any(test, target_os = "macos"))]
fn parse(ext: &str, data: &[u8]) -> Option<Document> {
    if data.len() > 20 * 1024 * 1024 {
        return None;
    }
    let mut d = if data.starts_with(b"PK\x03\x04") {
        xml::parse(ext, data)?
    } else if data.starts_with(br"{\rtf") && matches!(ext, "rtf" | "doc" | "wps" | "wpt") {
        let quick = crate::documents::extract_legacy_doc_preview(data)?;
        Document {
            pages: quick
                .pages
                .into_iter()
                .map(|p| Page {
                    page: p.page,
                    text: p.text,
                    width: p.width,
                    height: p.height,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    } else {
        ole::parse(ext, data)?
    };
    if let Some(total) = d.page_count.filter(|&n| n > d.pages.len()) {
        d.truncated = true;
        d.warnings
            .push(format!("共 {total} 页，仅显示前 {} 页。", d.pages.len()));
    }
    if d.truncated && !d.sheets.is_empty() {
        d.warnings.push("仅显示前 32 张可见工作表。".into());
    }
    if d.sheets.iter().any(|s| s.truncated) {
        d.truncated = true;
        let (rows, cols) = if data.starts_with(b"PK") {
            (300, 60)
        } else {
            (1000, 128)
        };
        d.warnings
            .push(format!("工作表仅显示前 {rows} 行、{cols} 列范围内的内容。"));
    }
    d.warnings.push(
        if ext == "ofd" {
            SEAL_UNVERIFIED_WARNING
        } else {
            OFFICE_LAYOUT_DIFF_WARNING
        }
        .into(),
    );
    if d.pages.iter().any(|p| p.elements.is_empty()) {
        d.warnings
            .push("部分页面仅提取文字，未还原原始版式。".into());
    }
    Some(d)
}

#[cfg(target_os = "macos")]
pub(crate) mod sandbox;
#[cfg(target_os = "macos")]
pub use sandbox::{isolated, worker, worker_with_filter};

#[cfg(not(target_os = "macos"))]
pub fn isolated(
    _ext: &str,
    _data: &[u8],
    _active: impl Fn() -> bool,
    _test: bool,
) -> std::io::Result<Document> {
    Err(std::io::ErrorKind::Unsupported.into())
}
