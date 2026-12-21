//! D19–D23 文件对比（文本 LCS、表格逐单元格、视觉叠加/SHA-256）、离线转换与带批注只读副本导出（Q56、Q61）。
//! 所有导出与转换严格通过 `create_new(true)` 排他创建新文件，绝不覆盖原件或已有文件，并附带版式/印章警告。

use crate::cad::CadDocument;
use crate::hash::sha256_hex;
pub use crate::PreviewFormatError;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path};

/// 对比报告契约版本（对齐 `tests/pro-preview-v1.json#diffReport`）。
pub const DIFF_REPORT_VERSION: u32 = 1;
/// 离线转换结果契约版本（对齐 `tests/pro-preview-v1.json#conversionResult`）。
pub const CONVERSION_RESULT_VERSION: u32 = 1;
/// 转换不覆盖原件提示（对齐 `tests/pro-preview-v1.json#conversionResult.warnings`）。
pub const COPY_PRESERVED_WARNING: &str = "转换另存为新文件，原件保持不变";
/// 版式、印章与电子签名保留提示。
pub const LAYOUT_SIGNATURE_WARNING: &str =
    "离线转换与导出不保留电子签名验证状态，复杂版式与印章请以原件复核";

const MAX_LCS_CELLS: usize = 4_000_000;

/// 对比类型分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DiffKind {
    Text,
    Table,
    Visual,
}

/// 统一对比摘要结构（严格对齐 `tests/pro-preview-v1.json#diffReport`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DiffReport {
    pub version: u32,
    pub kind: DiffKind,
    pub same: bool,
    pub added_lines: usize,
    pub removed_lines: usize,
    pub changed_lines: usize,
}

/// 文本行级变更操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DiffLineOp {
    Equal,
    Added,
    Removed,
}

/// 单行对比记录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DiffLine {
    pub op: DiffLineOp,
    pub left_line: Option<usize>,
    pub right_line: Option<usize>,
    pub content: String,
}

/// 文本行级差异块（hunk）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TextDiffHunk {
    pub left_start: usize,
    pub left_count: usize,
    pub right_start: usize,
    pub right_count: usize,
    pub lines: Vec<DiffLine>,
}

/// 逐行文本 LCS 对比报告（同时兼容 `tests/pro-preview-v1.json#diffReport` 反序列化）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TextDiffReport {
    pub version: u32,
    pub kind: DiffKind,
    pub same: bool,
    pub added_lines: usize,
    pub removed_lines: usize,
    pub changed_lines: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hunks: Vec<TextDiffHunk>,
}

impl TextDiffReport {
    /// 提取与 `tests/pro-preview-v1.json#diffReport` 完全一致的精简摘要。
    pub fn to_diff_report(&self) -> DiffReport {
        DiffReport {
            version: self.version,
            kind: self.kind,
            same: self.same,
            added_lines: self.added_lines,
            removed_lines: self.removed_lines,
            changed_lines: self.changed_lines,
        }
    }
}

/// 单元格差异类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CellDiffKind {
    Added,
    Removed,
    Changed,
}

/// 单个表格单元格差异项（0-based 行列坐标）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TableCellDiff {
    pub row: usize,
    pub col: usize,
    pub kind: CellDiffKind,
    pub left: Option<String>,
    pub right: Option<String>,
}

/// 表格逐单元格对比报告。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableDiffReport {
    pub version: u32,
    pub kind: DiffKind,
    pub same: bool,
    pub left_rows: usize,
    pub right_rows: usize,
    pub added_cells: usize,
    pub removed_cells: usize,
    pub changed_cells: usize,
    pub diffs: Vec<TableCellDiff>,
}

impl TableDiffReport {
    /// 转换为通用 `DiffReport` 摘要。
    pub fn to_diff_report(&self) -> DiffReport {
        DiffReport {
            version: self.version,
            kind: self.kind,
            same: self.same,
            added_lines: self.added_cells,
            removed_lines: self.removed_cells,
            changed_lines: self.changed_cells,
        }
    }
}

/// 图像/二进制视觉叠加与 SHA-256 元数据对比报告。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisualDiffReport {
    pub version: u32,
    pub kind: DiffKind,
    pub same: bool,
    pub left_size: (u32, u32),
    pub right_size: (u32, u32),
    pub dimensions_match: bool,
    pub left_sha256: String,
    pub right_sha256: String,
    pub left_byte_len: usize,
    pub right_byte_len: usize,
    pub compared_bytes: usize,
    pub differing_bytes: usize,
    pub diff_ratio: f64,
}

impl VisualDiffReport {
    /// 转换为通用 `DiffReport` 摘要。
    pub fn to_diff_report(&self) -> DiffReport {
        DiffReport {
            version: self.version,
            kind: self.kind,
            same: self.same,
            added_lines: self.right_byte_len.saturating_sub(self.left_byte_len),
            removed_lines: self.left_byte_len.saturating_sub(self.right_byte_len),
            changed_lines: self.differing_bytes,
        }
    }
}

/// 导出带批注只读副本时使用的非侵入批注条目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExportAnnotation {
    pub id: String,
    pub kind: String,
    pub text: String,
    pub location: String,
    pub needs_review: bool,
}

/// 离线转换与副本导出结果（严格对齐 `tests/pro-preview-v1.json#conversionResult`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConversionResult {
    pub version: u32,
    pub source_format: String,
    pub target_format: String,
    pub output_name: String,
    pub bytes_written: u64,
    pub warnings: Vec<String>,
}

// ============================================================================
// D19 / D21: 文本 LCS / 表格 / 视觉叠加对比
// ============================================================================

/// 对两段文本执行逐行 LCS 对比，统计新增、删除、原地替换行数并生成行级 hunk。
pub fn diff_text_lines(left: &str, right: &str) -> TextDiffReport {
    let left_lines = split_normalized_lines(left);
    let right_lines = split_normalized_lines(right);

    if left_lines == right_lines {
        return TextDiffReport {
            version: DIFF_REPORT_VERSION,
            kind: DiffKind::Text,
            same: true,
            added_lines: 0,
            removed_lines: 0,
            changed_lines: 0,
            hunks: Vec::new(),
        };
    }

    // 裁剪公共前缀和公共后缀以降低 LCS 规模
    let mut prefix = 0usize;
    let min_len = left_lines.len().min(right_lines.len());
    while prefix < min_len && left_lines[prefix] == right_lines[prefix] {
        prefix += 1;
    }

    let mut suffix = 0usize;
    while suffix < (min_len - prefix)
        && left_lines[left_lines.len() - 1 - suffix] == right_lines[right_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let mid_left = &left_lines[prefix..left_lines.len() - suffix];
    let mid_right = &right_lines[prefix..right_lines.len() - suffix];

    let mut all_ops: Vec<DiffLine> = Vec::with_capacity(left_lines.len() + right_lines.len());
    for (idx, line) in left_lines.iter().take(prefix).enumerate() {
        all_ops.push(DiffLine {
            op: DiffLineOp::Equal,
            left_line: Some(idx + 1),
            right_line: Some(idx + 1),
            content: (*line).to_string(),
        });
    }

    let mid_ops = compute_lcs_ops(mid_left, mid_right, prefix + 1, prefix + 1);
    all_ops.extend(mid_ops);

    let left_suffix_start = left_lines.len() - suffix;
    let right_suffix_start = right_lines.len() - suffix;
    for k in 0..suffix {
        all_ops.push(DiffLine {
            op: DiffLineOp::Equal,
            left_line: Some(left_suffix_start + k + 1),
            right_line: Some(right_suffix_start + k + 1),
            content: left_lines[left_suffix_start + k].to_string(),
        });
    }

    // 统计 added_lines、removed_lines 与相邻替换对数 changed_lines
    let mut added_lines = 0usize;
    let mut removed_lines = 0usize;
    let mut changed_lines = 0usize;
    let mut idx = 0usize;
    while idx < all_ops.len() {
        if all_ops[idx].op == DiffLineOp::Equal {
            idx += 1;
            continue;
        }
        let mut block_removed = 0usize;
        let mut block_added = 0usize;
        while idx < all_ops.len() && all_ops[idx].op != DiffLineOp::Equal {
            match all_ops[idx].op {
                DiffLineOp::Removed => block_removed += 1,
                DiffLineOp::Added => block_added += 1,
                DiffLineOp::Equal => {}
            }
            idx += 1;
        }
        removed_lines += block_removed;
        added_lines += block_added;
        changed_lines += block_removed.min(block_added);
    }

    let hunks = build_text_hunks(&all_ops);

    TextDiffReport {
        version: DIFF_REPORT_VERSION,
        kind: DiffKind::Text,
        same: false,
        added_lines,
        removed_lines,
        changed_lines,
        hunks,
    }
}

fn split_normalized_lines(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    text.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect()
}

fn compute_lcs_ops(
    left: &[&str],
    right: &[&str],
    left_base: usize,
    right_base: usize,
) -> Vec<DiffLine> {
    let m = left.len();
    let n = right.len();

    if m == 0 {
        return right
            .iter()
            .enumerate()
            .map(|(j, line)| DiffLine {
                op: DiffLineOp::Added,
                left_line: None,
                right_line: Some(right_base + j),
                content: (*line).to_string(),
            })
            .collect();
    }
    if n == 0 {
        return left
            .iter()
            .enumerate()
            .map(|(i, line)| DiffLine {
                op: DiffLineOp::Removed,
                left_line: Some(left_base + i),
                right_line: None,
                content: (*line).to_string(),
            })
            .collect();
    }

    // 超大矩阵保护：退化为线性逐位对比以防止内存耗尽
    if m.saturating_mul(n) > MAX_LCS_CELLS {
        let mut ops = Vec::with_capacity(m + n);
        let shared = m.min(n);
        for k in 0..shared {
            if left[k] == right[k] {
                ops.push(DiffLine {
                    op: DiffLineOp::Equal,
                    left_line: Some(left_base + k),
                    right_line: Some(right_base + k),
                    content: left[k].to_string(),
                });
            } else {
                ops.push(DiffLine {
                    op: DiffLineOp::Removed,
                    left_line: Some(left_base + k),
                    right_line: None,
                    content: left[k].to_string(),
                });
                ops.push(DiffLine {
                    op: DiffLineOp::Added,
                    left_line: None,
                    right_line: Some(right_base + k),
                    content: right[k].to_string(),
                });
            }
        }
        for (i, line) in left.iter().enumerate().skip(shared) {
            ops.push(DiffLine {
                op: DiffLineOp::Removed,
                left_line: Some(left_base + i),
                right_line: None,
                content: (*line).to_string(),
            });
        }
        for (j, line) in right.iter().enumerate().skip(shared) {
            ops.push(DiffLine {
                op: DiffLineOp::Added,
                left_line: None,
                right_line: Some(right_base + j),
                content: (*line).to_string(),
            });
        }
        return ops;
    }

    let cols = n + 1;
    let mut dp = vec![0u32; (m + 1) * cols];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            dp[i * cols + j] = if left[i] == right[j] {
                dp[(i + 1) * cols + (j + 1)] + 1
            } else {
                dp[(i + 1) * cols + j].max(dp[i * cols + (j + 1)])
            };
        }
    }

    let mut ops = Vec::with_capacity(m + n);
    let mut i = 0usize;
    let mut j = 0usize;
    while i < m && j < n {
        if left[i] == right[j] {
            ops.push(DiffLine {
                op: DiffLineOp::Equal,
                left_line: Some(left_base + i),
                right_line: Some(right_base + j),
                content: left[i].to_string(),
            });
            i += 1;
            j += 1;
        } else if dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)] {
            ops.push(DiffLine {
                op: DiffLineOp::Removed,
                left_line: Some(left_base + i),
                right_line: None,
                content: left[i].to_string(),
            });
            i += 1;
        } else {
            ops.push(DiffLine {
                op: DiffLineOp::Added,
                left_line: None,
                right_line: Some(right_base + j),
                content: right[j].to_string(),
            });
            j += 1;
        }
    }
    while i < m {
        ops.push(DiffLine {
            op: DiffLineOp::Removed,
            left_line: Some(left_base + i),
            right_line: None,
            content: left[i].to_string(),
        });
        i += 1;
    }
    while j < n {
        ops.push(DiffLine {
            op: DiffLineOp::Added,
            left_line: None,
            right_line: Some(right_base + j),
            content: right[j].to_string(),
        });
        j += 1;
    }

    ops
}

fn build_text_hunks(ops: &[DiffLine]) -> Vec<TextDiffHunk> {
    let mut hunks = Vec::new();
    let mut i = 0usize;
    while i < ops.len() {
        if ops[i].op == DiffLineOp::Equal {
            i += 1;
            continue;
        }
        let start = i;
        while i < ops.len() && ops[i].op != DiffLineOp::Equal {
            i += 1;
        }
        let slice = &ops[start..i];
        let left_count = slice.iter().filter(|l| l.op != DiffLineOp::Added).count();
        let right_count = slice.iter().filter(|l| l.op != DiffLineOp::Removed).count();
        let left_start = slice
            .iter()
            .find_map(|l| l.left_line)
            .or_else(|| {
                if start > 0 {
                    ops[start - 1].left_line.map(|n| n + 1)
                } else {
                    Some(1)
                }
            })
            .unwrap_or(1);
        let right_start = slice
            .iter()
            .find_map(|l| l.right_line)
            .or_else(|| {
                if start > 0 {
                    ops[start - 1].right_line.map(|n| n + 1)
                } else {
                    Some(1)
                }
            })
            .unwrap_or(1);

        hunks.push(TextDiffHunk {
            left_start,
            left_count,
            right_start,
            right_count,
            lines: slice.to_vec(),
        });
    }
    hunks
}

/// 逐单元格对比两个二维表格矩阵。
pub fn diff_tables(left: &[Vec<String>], right: &[Vec<String>]) -> TableDiffReport {
    let max_rows = left.len().max(right.len());
    let mut diffs = Vec::new();
    let mut added_cells = 0usize;
    let mut removed_cells = 0usize;
    let mut changed_cells = 0usize;

    for row in 0..max_rows {
        let l_row = left.get(row);
        let r_row = right.get(row);
        let max_cols = l_row.map_or(0, Vec::len).max(r_row.map_or(0, Vec::len));
        for col in 0..max_cols {
            let l_val = l_row.and_then(|r| r.get(col));
            let r_val = r_row.and_then(|r| r.get(col));
            match (l_val, r_val) {
                (Some(lv), Some(rv)) if lv == rv => {}
                (Some(lv), Some(rv)) => {
                    changed_cells += 1;
                    diffs.push(TableCellDiff {
                        row,
                        col,
                        kind: CellDiffKind::Changed,
                        left: Some(lv.clone()),
                        right: Some(rv.clone()),
                    });
                }
                (None, Some(rv)) => {
                    added_cells += 1;
                    diffs.push(TableCellDiff {
                        row,
                        col,
                        kind: CellDiffKind::Added,
                        left: None,
                        right: Some(rv.clone()),
                    });
                }
                (Some(lv), None) => {
                    removed_cells += 1;
                    diffs.push(TableCellDiff {
                        row,
                        col,
                        kind: CellDiffKind::Removed,
                        left: Some(lv.clone()),
                        right: None,
                    });
                }
                (None, None) => {}
            }
        }
    }

    TableDiffReport {
        version: DIFF_REPORT_VERSION,
        kind: DiffKind::Table,
        same: diffs.is_empty() && left.len() == right.len(),
        left_rows: left.len(),
        right_rows: right.len(),
        added_cells,
        removed_cells,
        changed_cells,
        diffs,
    }
}

/// 像素/字节同位差异统计与 SHA-256 元数据差异报告。
pub fn diff_visual_overlay(
    left_bytes: &[u8],
    right_bytes: &[u8],
    left_size: (u32, u32),
    right_size: (u32, u32),
) -> VisualDiffReport {
    let left_sha256 = sha256_hex(left_bytes);
    let right_sha256 = sha256_hex(right_bytes);
    let compared_bytes = left_bytes.len().min(right_bytes.len());
    let overlap_diffs = left_bytes[..compared_bytes]
        .iter()
        .zip(&right_bytes[..compared_bytes])
        .filter(|(a, b)| a != b)
        .count();
    let tail_diff = left_bytes.len().abs_diff(right_bytes.len());
    let differing_bytes = overlap_diffs + tail_diff;
    let max_len = left_bytes.len().max(right_bytes.len());
    let diff_ratio = if max_len == 0 {
        0.0
    } else {
        differing_bytes as f64 / max_len as f64
    };
    let dimensions_match = left_size == right_size;
    let same = dimensions_match && differing_bytes == 0;

    VisualDiffReport {
        version: DIFF_REPORT_VERSION,
        kind: DiffKind::Visual,
        same,
        left_size,
        right_size,
        dimensions_match,
        left_sha256,
        right_sha256,
        left_byte_len: left_bytes.len(),
        right_byte_len: right_bytes.len(),
        compared_bytes,
        differing_bytes,
        diff_ratio,
    }
}

// ============================================================================
// D20 / D22 / D23: 排他新文件离线转换与带批注只读副本导出
// ============================================================================

/// 将 Markdown 离线转换为独立防 XSS 的 HTML 文件（`create_new(true)` 绝不覆盖已有文件）。
pub fn convert_markdown_to_html_file(
    markdown: &str,
    title: &str,
    dest_dir: &Path,
    output_name: &str,
) -> Result<ConversionResult, PreviewFormatError> {
    let body_html = render_safe_markdown_html(markdown);
    let html = wrap_offline_html_document(title, &body_html);
    let bytes_written = write_exclusive_new_file(dest_dir, output_name, html.as_bytes())?;

    Ok(ConversionResult {
        version: CONVERSION_RESULT_VERSION,
        source_format: "markdown".to_string(),
        target_format: "html".to_string(),
        output_name: output_name.to_string(),
        bytes_written,
        warnings: vec![
            COPY_PRESERVED_WARNING.to_string(),
            LAYOUT_SIGNATURE_WARNING.to_string(),
        ],
    })
}

/// 将源文档内容与非侵入批注列表合并导出为独立的只读 HTML 副本（`create_new(true)`）。
pub fn export_annotated_html_copy(
    title: &str,
    source_body: &str,
    annotations: &[ExportAnnotation],
    dest_dir: &Path,
    output_name: &str,
) -> Result<ConversionResult, PreviewFormatError> {
    let mut body = String::new();
    body.push_str("<section class=\"source\">\n  <h2>原件只读内容</h2>\n  <pre>");
    body.push_str(&escape_html(source_body));
    body.push_str("</pre>\n</section>\n");

    body.push_str("<section class=\"annotations\">\n  <h2>非侵入批注清单</h2>\n");
    if annotations.is_empty() {
        body.push_str("  <p>暂无批注。</p>\n");
    } else {
        body.push_str("  <ul>\n");
        for ann in annotations {
            let review_badge = if ann.needs_review {
                " [待核对：原件已修订]"
            } else {
                ""
            };
            body.push_str(&format!(
                "    <li data-id=\"{}\" data-kind=\"{}\"><strong>[{}] {}</strong>{}：{}</li>\n",
                escape_html(&ann.id),
                escape_html(&ann.kind),
                escape_html(&ann.kind),
                escape_html(&ann.location),
                review_badge,
                escape_html(&ann.text),
            ));
        }
        body.push_str("  </ul>\n");
    }
    body.push_str("</section>\n");

    let html = wrap_offline_html_document(title, &body);
    let bytes_written = write_exclusive_new_file(dest_dir, output_name, html.as_bytes())?;

    let mut warnings = vec![
        COPY_PRESERVED_WARNING.to_string(),
        LAYOUT_SIGNATURE_WARNING.to_string(),
    ];
    if annotations.iter().any(|a| a.needs_review) {
        warnings.push("包含待核对批注，请结合原件最新修订确认位置".to_string());
    }

    Ok(ConversionResult {
        version: CONVERSION_RESULT_VERSION,
        source_format: "annotated-document".to_string(),
        target_format: "html".to_string(),
        output_name: output_name.to_string(),
        bytes_written,
        warnings,
    })
}

/// 将二维 CAD 导出为独立只读矢量 SVG 副本（`create_new(true)` 绝不覆盖已有文件）。
pub fn export_cad_svg_copy(
    cad_doc: &CadDocument,
    dest_dir: &Path,
    output_name: &str,
) -> Result<ConversionResult, PreviewFormatError> {
    let svg = cad_doc.render_svg();
    let bytes_written = write_exclusive_new_file(dest_dir, output_name, svg.as_bytes())?;

    Ok(ConversionResult {
        version: CONVERSION_RESULT_VERSION,
        source_format: cad_doc.format.clone(),
        target_format: "svg".to_string(),
        output_name: output_name.to_string(),
        bytes_written,
        warnings: vec![
            COPY_PRESERVED_WARNING.to_string(),
            "仅导出当前空间与可见图层的二维矢量投影，尺寸公差请以原始图纸复核".to_string(),
        ],
    })
}

/// 将文本行级对比结果导出为独立离线 Markdown 报告副本（`create_new(true)`）。
pub fn export_diff_report_markdown(
    title: &str,
    left_label: &str,
    right_label: &str,
    report: &TextDiffReport,
    dest_dir: &Path,
    output_name: &str,
) -> Result<ConversionResult, PreviewFormatError> {
    let mut md = String::new();
    md.push_str(&format!("# {title}\n\n"));
    md.push_str(&format!("- 左侧基线：{left_label}\n"));
    md.push_str(&format!("- 右侧目标：{right_label}\n"));
    md.push_str(&format!(
        "- 结论：{}\n",
        if report.same {
            "内容完全一致"
        } else {
            "存在差异"
        }
    ));
    md.push_str(&format!(
        "- 统计：新增 {} 行，删除 {} 行，替换 {} 行\n\n",
        report.added_lines, report.removed_lines, report.changed_lines
    ));

    if report.hunks.is_empty() {
        md.push_str("无文本差异。\n");
    } else {
        for (idx, hunk) in report.hunks.iter().enumerate() {
            md.push_str(&format!(
                "## 差异块 {} (L{},{} -> R{},{})\n\n```diff\n",
                idx + 1,
                hunk.left_start,
                hunk.left_count,
                hunk.right_start,
                hunk.right_count
            ));
            for line in &hunk.lines {
                let prefix = match line.op {
                    DiffLineOp::Equal => ' ',
                    DiffLineOp::Added => '+',
                    DiffLineOp::Removed => '-',
                };
                md.push(prefix);
                md.push_str(&line.content);
                md.push('\n');
            }
            md.push_str("```\n\n");
        }
    }

    let bytes_written = write_exclusive_new_file(dest_dir, output_name, md.as_bytes())?;

    Ok(ConversionResult {
        version: CONVERSION_RESULT_VERSION,
        source_format: "diff-report".to_string(),
        target_format: "markdown".to_string(),
        output_name: output_name.to_string(),
        bytes_written,
        warnings: vec![COPY_PRESERVED_WARNING.to_string()],
    })
}

/// 排他创建新文件写入字节流：严格拒绝路径穿越与同名覆盖。
fn write_exclusive_new_file(
    dest_dir: &Path,
    output_name: &str,
    bytes: &[u8],
) -> Result<u64, PreviewFormatError> {
    validate_output_name(output_name)?;

    if !dest_dir.exists() {
        fs::create_dir_all(dest_dir).map_err(|err| PreviewFormatError::IoError {
            reason: err.to_string(),
        })?;
    }

    let target = dest_dir.join(output_name);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(|err| match err.kind() {
            io::ErrorKind::AlreadyExists => PreviewFormatError::OutputAlreadyExists {
                path: target.display().to_string(),
            },
            _ => PreviewFormatError::IoError {
                reason: err.to_string(),
            },
        })?;

    file.write_all(bytes)
        .and_then(|()| file.flush())
        .map_err(|err| PreviewFormatError::IoError {
            reason: err.to_string(),
        })?;

    Ok(bytes.len() as u64)
}

fn validate_output_name(name: &str) -> Result<(), PreviewFormatError> {
    if name.trim().is_empty() {
        return Err(PreviewFormatError::InvalidOutputName {
            name: name.to_string(),
            reason: "output filename must not be empty".to_string(),
        });
    }
    if name.contains('/')
        || name.contains('\\')
        || name.chars().any(|c| c == '\0' || c.is_control())
    {
        return Err(PreviewFormatError::InvalidOutputName {
            name: name.to_string(),
            reason: "output filename must be a single safe path segment".to_string(),
        });
    }
    let mut comps = Path::new(name).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(()),
        _ => Err(PreviewFormatError::InvalidOutputName {
            name: name.to_string(),
            reason: "path traversal segments are forbidden".to_string(),
        }),
    }
}

/// 安全 HTML 实体转义，彻底阻断原始标签与脚本注入（防 XSS）。
pub fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

fn wrap_offline_html_document(title: &str, body_html: &str) -> String {
    let safe_title = escape_html(title);
    format!(
        "<!DOCTYPE html>\n\
<html lang=\"zh-CN\">\n\
<head>\n\
  <meta charset=\"utf-8\" />\n\
  <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline';\" />\n\
  <title>{safe_title}</title>\n\
  <style>\n\
    body {{ font-family: -apple-system, BlinkMacSystemFont, sans-serif; max-width: 840px; margin: 2rem auto; padding: 0 1.25rem; line-height: 1.65; color: #1b2430; }}\n\
    pre, code {{ font-family: ui-monospace, SFMono-Regular, Menlo, monospace; background: #f3f5f8; border-radius: 4px; }}\n\
    pre {{ padding: 0.9rem; overflow-x: auto; }}\n\
    code {{ padding: 0.1rem 0.3rem; }}\n\
    blockquote {{ border-left: 3px solid #9aa7b8; margin: 0.75rem 0; padding-left: 0.9rem; color: #475569; }}\n\
  </style>\n\
</head>\n\
<body>\n\
{body_html}\
</body>\n\
</html>\n"
    )
}

fn render_safe_markdown_html(markdown: &str) -> String {
    let mut html = String::new();
    let mut in_code_block = false;
    let mut in_ul = false;

    for raw_line in markdown.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let trimmed = line.trim();

        if trimmed.starts_with("```") {
            if in_ul {
                html.push_str("</ul>\n");
                in_ul = false;
            }
            if in_code_block {
                html.push_str("</code></pre>\n");
                in_code_block = false;
            } else {
                html.push_str("<pre><code>");
                in_code_block = true;
            }
            continue;
        }

        if in_code_block {
            html.push_str(&escape_html(line));
            html.push('\n');
            continue;
        }

        if trimmed.is_empty() {
            if in_ul {
                html.push_str("</ul>\n");
                in_ul = false;
            }
            continue;
        }

        // 标题 #..######
        let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes) && trimmed.as_bytes().get(hashes) == Some(&b' ') {
            if in_ul {
                html.push_str("</ul>\n");
                in_ul = false;
            }
            let content = render_inline_safe(trimmed[hashes + 1..].trim());
            html.push_str(&format!("<h{hashes}>{content}</h{hashes}>\n"));
            continue;
        }

        // 无序列表
        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            if !in_ul {
                html.push_str("<ul>\n");
                in_ul = true;
            }
            html.push_str(&format!("  <li>{}</li>\n", render_inline_safe(item)));
            continue;
        }

        if in_ul {
            html.push_str("</ul>\n");
            in_ul = false;
        }

        if let Some(quote) = trimmed.strip_prefix("> ") {
            html.push_str(&format!(
                "<blockquote>{}</blockquote>\n",
                render_inline_safe(quote)
            ));
            continue;
        }

        html.push_str(&format!("<p>{}</p>\n", render_inline_safe(trimmed)));
    }

    if in_code_block {
        html.push_str("</code></pre>\n");
    }
    if in_ul {
        html.push_str("</ul>\n");
    }
    html
}

fn render_inline_safe(text: &str) -> String {
    // 先做全量 HTML 转义，再处理安全行内代码与加粗标记
    let escaped = escape_html(text);
    let with_code = replace_delimited_pair(&escaped, "`", "<code>", "</code>");
    replace_delimited_pair(&with_code, "**", "<strong>", "</strong>")
}

fn replace_delimited_pair(input: &str, delim: &str, open_tag: &str, close_tag: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find(delim) {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + delim.len()..];
        if let Some(end) = after_open.find(delim) {
            out.push_str(open_tag);
            out.push_str(&after_open[..end]);
            out.push_str(close_tag);
            rest = &after_open[end + delim.len()..];
        } else {
            out.push_str(delim);
            rest = after_open;
            break;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cad::parse_dxf;
    use std::path::PathBuf;
    use tempfile::tempdir;

    #[test]
    fn diff_report_and_conversion_result_align_with_pro_preview_v1_contract() {
        let fixture_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/pro-preview-v1.json");
        let raw = std::fs::read_to_string(&fixture_path).expect("read pro-preview-v1.json");
        let root: serde_json::Value = serde_json::from_str(&raw).expect("parse fixture json");

        let expected_diff = &root["diffReport"];
        let parsed_diff: DiffReport =
            serde_json::from_value(expected_diff.clone()).expect("deserialize DiffReport");
        assert_eq!(parsed_diff.version, DIFF_REPORT_VERSION);
        assert_eq!(parsed_diff.kind, DiffKind::Text);
        assert!(!parsed_diff.same);
        assert_eq!(parsed_diff.added_lines, 1);
        assert_eq!(parsed_diff.removed_lines, 1);
        assert_eq!(parsed_diff.changed_lines, 0);
        assert_eq!(serde_json::to_value(&parsed_diff).unwrap(), *expected_diff);

        // TextDiffReport 也兼容该 JSON 契约反序列化
        let parsed_text_diff: TextDiffReport =
            serde_json::from_value(expected_diff.clone()).expect("deserialize TextDiffReport");
        assert_eq!(parsed_text_diff.to_diff_report(), parsed_diff);

        let expected_conv = &root["conversionResult"];
        let parsed_conv: ConversionResult =
            serde_json::from_value(expected_conv.clone()).expect("deserialize ConversionResult");
        assert_eq!(parsed_conv.version, CONVERSION_RESULT_VERSION);
        assert_eq!(parsed_conv.source_format, "markdown");
        assert_eq!(parsed_conv.target_format, "html");
        assert_eq!(parsed_conv.output_name, "设计说明.html");
        assert_eq!(parsed_conv.bytes_written, 256);
        assert_eq!(parsed_conv.warnings, vec![COPY_PRESERVED_WARNING]);
        assert_eq!(serde_json::to_value(&parsed_conv).unwrap(), *expected_conv);
    }

    #[test]
    fn text_lcs_diff_computes_added_removed_changed_and_hunks() {
        let identical = diff_text_lines("第一行\n第二行", "第一行\n第二行");
        assert!(identical.same);
        assert_eq!(identical.added_lines, 0);
        assert_eq!(identical.removed_lines, 0);
        assert_eq!(identical.changed_lines, 0);
        assert!(identical.hunks.is_empty());

        // 分离的删除与新增（非相邻） => added=1, removed=1, changed=0
        let separate = diff_text_lines("标题\n旧备注\n正文", "标题\n正文\n新结语");
        assert!(!separate.same);
        assert_eq!(separate.added_lines, 1);
        assert_eq!(separate.removed_lines, 1);
        assert_eq!(separate.changed_lines, 0);
        assert_eq!(separate.hunks.len(), 2);

        // 相邻替换 => added=1, removed=1, changed=1
        let replaced = diff_text_lines("a\nold\nc", "a\nnew\nc");
        assert!(!replaced.same);
        assert_eq!(replaced.added_lines, 1);
        assert_eq!(replaced.removed_lines, 1);
        assert_eq!(replaced.changed_lines, 1);
        assert_eq!(replaced.hunks.len(), 1);
    }

    #[test]
    fn table_and_visual_overlay_diffs_detect_exact_changes() {
        let left = vec![
            vec!["编号".to_string(), "金额".to_string()],
            vec!["A1".to_string(), "100".to_string()],
        ];
        let right = vec![
            vec!["编号".to_string(), "金额".to_string(), "备注".to_string()],
            vec!["A1".to_string(), "120".to_string()],
        ];
        let tbl = diff_tables(&left, &right);
        assert!(!tbl.same);
        assert_eq!(tbl.added_cells, 1);
        assert_eq!(tbl.removed_cells, 0);
        assert_eq!(tbl.changed_cells, 1);
        assert_eq!(tbl.diffs.len(), 2);

        let vis_same = diff_visual_overlay(&[1, 2, 3, 4], &[1, 2, 3, 4], (2, 2), (2, 2));
        assert!(vis_same.same);
        assert_eq!(vis_same.differing_bytes, 0);
        assert_eq!(vis_same.left_sha256, vis_same.right_sha256);

        let vis_diff = diff_visual_overlay(&[1, 2, 3, 4], &[1, 9, 3, 4], (2, 2), (2, 2));
        assert!(!vis_diff.same);
        assert!(vis_diff.dimensions_match);
        assert_eq!(vis_diff.differing_bytes, 1);
        assert!((vis_diff.diff_ratio - 0.25).abs() < 1e-9);
        assert_ne!(vis_diff.left_sha256, vis_diff.right_sha256);
    }

    #[test]
    fn markdown_to_html_escapes_xss_and_never_overwrites_existing_files() {
        let dir = tempdir().expect("create tempdir");
        let md = "# 设计说明\n\n包含 **重要** 与 `<script>alert(1)</script>` 以及 <img src=x onerror=alert(2)>";
        let res =
            convert_markdown_to_html_file(md, "设计<script>说明", dir.path(), "设计说明.html")
                .expect("convert markdown to html");
        assert_eq!(res.source_format, "markdown");
        assert_eq!(res.target_format, "html");
        assert_eq!(res.output_name, "设计说明.html");
        assert!(res.bytes_written > 0);
        assert!(res.warnings.iter().any(|w| w == COPY_PRESERVED_WARNING));

        let html = std::fs::read_to_string(dir.path().join("设计说明.html")).unwrap();
        assert!(html.contains("<h1>设计说明</h1>"));
        assert!(html.contains("<strong>重要</strong>"));
        assert!(!html.contains("<script>"));
        assert!(!html.contains("<img src=x"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));

        // 同名再次导出必须失败，绝不覆盖原文件
        let dup_err = convert_markdown_to_html_file("# 新内容", "新", dir.path(), "设计说明.html")
            .unwrap_err();
        assert!(matches!(
            dup_err,
            PreviewFormatError::OutputAlreadyExists { .. }
        ));
        let unchanged = std::fs::read_to_string(dir.path().join("设计说明.html")).unwrap();
        assert_eq!(unchanged, html);

        // 拒绝路径穿越输出名
        let traversal =
            convert_markdown_to_html_file("# x", "x", dir.path(), "../escape.html").unwrap_err();
        assert!(matches!(
            traversal,
            PreviewFormatError::InvalidOutputName { .. }
        ));
    }

    #[test]
    fn exports_annotated_html_cad_svg_and_diff_markdown_exclusively() {
        let dir = tempdir().expect("create tempdir");

        let annotations = vec![ExportAnnotation {
            id: "ann-1".to_string(),
            kind: "highlight".to_string(),
            text: "核对 <script> 关键尺寸".to_string(),
            location: "第 1 页".to_string(),
            needs_review: true,
        }];
        let ann_res = export_annotated_html_copy(
            "施工图审查",
            "原件第一页正文",
            &annotations,
            dir.path(),
            "施工图-带批注副本.html",
        )
        .expect("export annotated html");
        assert!(ann_res.bytes_written > 0);
        let ann_html = std::fs::read_to_string(dir.path().join("施工图-带批注副本.html")).unwrap();
        assert!(ann_html.contains("待核对"));
        assert!(!ann_html.contains("<script>"));

        let dxf = "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n墙体\n10\n0\n20\n0\n11\n10\n21\n0\n0\nENDSEC\n0\nEOF\n";
        let cad_doc = parse_dxf(dxf).expect("parse dxf");
        let svg_res =
            export_cad_svg_copy(&cad_doc, dir.path(), "墙体矢量副本.svg").expect("export svg");
        assert_eq!(svg_res.target_format, "svg");
        let svg_content = std::fs::read_to_string(dir.path().join("墙体矢量副本.svg")).unwrap();
        assert!(svg_content.contains("<svg "));
        assert!(svg_content.contains("<line "));

        let diff = diff_text_lines("版本1\n旧参数", "版本1\n新参数");
        let diff_res = export_diff_report_markdown(
            "参数对比报告",
            "v1.txt",
            "v2.txt",
            &diff,
            dir.path(),
            "对比报告.md",
        )
        .expect("export diff markdown");
        assert_eq!(diff_res.target_format, "markdown");
        let md_content = std::fs::read_to_string(dir.path().join("对比报告.md")).unwrap();
        assert!(md_content.contains("-旧参数"));
        assert!(md_content.contains("+新参数"));

        // 所有导出函数均拒绝覆盖同名已有文件
        assert!(matches!(
            export_annotated_html_copy(
                "x",
                "y",
                &annotations,
                dir.path(),
                "施工图-带批注副本.html",
            )
            .unwrap_err(),
            PreviewFormatError::OutputAlreadyExists { .. }
        ));
        assert!(matches!(
            export_cad_svg_copy(&cad_doc, dir.path(), "墙体矢量副本.svg").unwrap_err(),
            PreviewFormatError::OutputAlreadyExists { .. }
        ));
        assert!(matches!(
            export_diff_report_markdown("x", "a", "b", &diff, dir.path(), "对比报告.md")
                .unwrap_err(),
            PreviewFormatError::OutputAlreadyExists { .. }
        ));
    }
}
