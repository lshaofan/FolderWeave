//! E03 画布导出（Q45、Q139）。
//!
//! 支持按全图、分支或选区导出 SVG、独立离线 HTML（含无外链 CSP 与严格转义）、
//! Markdown 大纲以及 `.fwcanvas` v1 原生格式。导出前自动执行全图可见性继承、
//! 多跳私密引用检查、绝对路径与内部备注脱敏，并以 `create_new(true)` 排他落盘。

use crate::output_guard::{write_exclusive_output, OutputPolicy, Visibility};
use crate::project::ProjectError;
use crate::templates::visibility::{
    preflight_canvas_visibility, redact_embedded_paths, CanvasEdge, CanvasNode, DisplayMode,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt::Write as _;
use std::path::Path;

pub const CANVAS_EXPORT_VERSION: u32 = 1;
pub const FWCANVAS_FORMAT_VERSION: u32 = 1;

/// 画布导出目标格式。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CanvasExportFormat {
    Svg,
    Html,
    Markdown,
    NativeFwCanvas,
}

/// 画布导出范围：全图、指定分支或手工选区。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExportScope {
    Full,
    Branch(String),
    Selection(Vec<String>),
}

/// 画布导出结果摘要，严格对齐 `tests/templates-work-v1.json#canvasExport`。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanvasExportResult {
    pub version: u32,
    pub format: CanvasExportFormat,
    pub mode: DisplayMode,
    pub excluded_private_count: usize,
    pub excluded_internal_count: usize,
    pub stripped_paths: bool,
    pub output_name: String,
}

/// 导出用的脱敏画布节点（不包含 `source_path`、`internal_notes`、`has_gps`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SanitizedCanvasNode {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub kind: String,
    pub visibility: Visibility,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    pub x: i32,
    pub y: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
}

/// `.fwcanvas` v1 原生交换文档结构。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FwCanvasDocument {
    pub version: u32,
    pub mode: DisplayMode,
    pub stripped_paths: bool,
    pub nodes: Vec<SanitizedCanvasNode>,
    pub edges: Vec<CanvasEdge>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FwCanvasHeader {
    version: u32,
}

/// 解析导出作用域对应的节点 ID 列表（保留输入顺序并去重）。
fn resolve_scope_ids(
    nodes: &[CanvasNode],
    scope: &ExportScope,
) -> Result<Vec<String>, ProjectError> {
    let by_id: HashMap<&str, &CanvasNode> = nodes.iter().map(|n| (n.id.as_str(), n)).collect();

    match scope {
        ExportScope::Full => Ok(nodes.iter().map(|n| n.id.clone()).collect()),
        ExportScope::Branch(root_id) => {
            if !by_id.contains_key(root_id.as_str()) {
                return Err(ProjectError::InvalidProject);
            }
            let mut children_map: HashMap<&str, Vec<&str>> = HashMap::new();
            for node in nodes {
                if let Some(pid) = node.parent_id.as_deref() {
                    children_map.entry(pid).or_default().push(node.id.as_str());
                }
            }
            let mut visited: HashSet<&str> = HashSet::new();
            let mut queue: VecDeque<&str> = VecDeque::new();
            visited.insert(root_id.as_str());
            queue.push_back(root_id.as_str());

            let mut collected: HashSet<&str> = HashSet::new();
            while let Some(curr) = queue.pop_front() {
                collected.insert(curr);
                if let Some(kids) = children_map.get(curr) {
                    for &kid in kids {
                        if visited.insert(kid) {
                            queue.push_back(kid);
                        }
                    }
                }
            }

            Ok(nodes
                .iter()
                .filter(|n| collected.contains(n.id.as_str()))
                .map(|n| n.id.clone())
                .collect())
        }
        ExportScope::Selection(ids) => {
            if ids.is_empty() {
                return Err(ProjectError::InvalidProject);
            }
            let mut seen: HashSet<&str> = HashSet::new();
            let mut out = Vec::with_capacity(ids.len());
            for id in ids {
                if !by_id.contains_key(id.as_str()) {
                    return Err(ProjectError::InvalidProject);
                }
                if seen.insert(id.as_str()) {
                    out.push(id.clone());
                }
            }
            Ok(out)
        }
    }
}

fn escape_xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn compute_layout_coords(nodes: &[SanitizedCanvasNode]) -> Vec<(i32, i32)> {
    let all_origin = nodes.iter().all(|n| n.x == 0 && n.y == 0);
    if !all_origin {
        return nodes.iter().map(|n| (n.x, n.y)).collect();
    }
    nodes
        .iter()
        .enumerate()
        .map(|(i, _)| {
            let col = (i % 3) as i32;
            let row = (i / 3) as i32;
            (40 + col * 240, 40 + row * 120)
        })
        .collect()
}

fn render_svg(nodes: &[SanitizedCanvasNode], edges: &[CanvasEdge]) -> String {
    render_svg_with_options(nodes, edges, true)
}

fn render_svg_with_options(
    nodes: &[SanitizedCanvasNode],
    edges: &[CanvasEdge],
    standalone_xml: bool,
) -> String {
    const BOX_W: i32 = 200;
    const BOX_H: i32 = 72;
    let coords = compute_layout_coords(nodes);
    let mut coord_map: HashMap<&str, (i32, i32)> = HashMap::with_capacity(nodes.len());
    for (node, &(x, y)) in nodes.iter().zip(coords.iter()) {
        coord_map.insert(node.id.as_str(), (x, y));
    }

    let (min_x, min_y, max_x, max_y) = if coords.is_empty() {
        (0, 0, 640, 240)
    } else {
        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;
        for &(x, y) in &coords {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x + BOX_W);
            max_y = max_y.max(y + BOX_H);
        }
        (min_x - 32, min_y - 32, max_x + 32, max_y + 32)
    };
    let width = (max_x - min_x).max(320);
    let height = (max_y - min_y).max(160);

    let mut svg = String::new();
    if standalone_xml {
        let _ = writeln!(svg, r#"<?xml version="1.0" encoding="UTF-8"?>"#);
        let _ = writeln!(
            svg,
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{min_x} {min_y} {width} {height}" width="{width}" height="{height}">"#
        );
    } else {
        let _ = writeln!(
            svg,
            r#"<svg viewBox="{min_x} {min_y} {width} {height}" width="{width}" height="{height}" role="img" aria-label="Canvas preview">"#
        );
    }
    let _ = writeln!(
        svg,
        r##"  <rect x="{min_x}" y="{min_y}" width="{width}" height="{height}" fill="#f8fafc" />"##
    );

    // 1. 绘制父子层级连线
    for node in nodes {
        if let Some(pid) = node.parent_id.as_deref() {
            if let (Some(&(px, py)), Some(&(cx, cy))) =
                (coord_map.get(pid), coord_map.get(node.id.as_str()))
            {
                let x1 = px + BOX_W / 2;
                let y1 = py + BOX_H / 2;
                let x2 = cx + BOX_W / 2;
                let y2 = cy + BOX_H / 2;
                let _ = writeln!(
                    svg,
                    r##"  <line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" stroke="#94a3b8" stroke-width="2" />"##
                );
            }
        }
    }

    // 2. 绘制自定义关系连线
    for edge in edges {
        if let (Some(&(fx, fy)), Some(&(tx, ty))) = (
            coord_map.get(edge.from_id.as_str()),
            coord_map.get(edge.to_id.as_str()),
        ) {
            let x1 = fx + BOX_W / 2;
            let y1 = fy + BOX_H / 2;
            let x2 = tx + BOX_W / 2;
            let y2 = ty + BOX_H / 2;
            let _ = writeln!(
                svg,
                r##"  <line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" stroke="#475569" stroke-width="1.5" stroke-dasharray="6,4" />"##
            );
            if let Some(label) = edge.label.as_deref() {
                let mx = (x1 + x2) / 2;
                let my = (y1 + y2) / 2 - 6;
                let _ = writeln!(
                    svg,
                    r##"  <text x="{mx}" y="{my}" font-size="11" fill="#334155" text-anchor="middle">{}</text>"##,
                    escape_xml(label)
                );
            }
        }
    }

    // 3. 绘制节点卡片
    for (node, &(x, y)) in nodes.iter().zip(coords.iter()) {
        let _ = writeln!(svg, r##"  <g data-node-id="{}">"##, escape_xml(&node.id));
        let _ = writeln!(
            svg,
            r##"    <rect x="{x}" y="{y}" width="{BOX_W}" height="{BOX_H}" rx="8" fill="#ffffff" stroke="#334155" stroke-width="1.5" />"##
        );
        let _ = writeln!(
            svg,
            r##"    <text x="{}" y="{}" font-size="14" font-weight="600" fill="#0f172a">{}</text>"##,
            x + 12,
            y + 28,
            escape_xml(&node.title)
        );
        if let Some(summary) = node.summary.as_deref() {
            let _ = writeln!(
                svg,
                r##"    <text x="{}" y="{}" font-size="11" fill="#475569">{}</text>"##,
                x + 12,
                y + 50,
                escape_xml(summary)
            );
        }
        let _ = writeln!(svg, "  </g>");
    }

    let _ = writeln!(svg, "</svg>");
    svg
}

fn render_html(
    nodes: &[SanitizedCanvasNode],
    edges: &[CanvasEdge],
    mode: DisplayMode,
    output_name: &str,
) -> String {
    let svg_raw = render_svg_with_options(nodes, edges, false);
    let svg_inline = svg_raw.trim();

    let mut html = String::new();
    let _ = writeln!(html, "<!DOCTYPE html>");
    let _ = writeln!(html, r#"<html lang="zh-CN">"#);
    let _ = writeln!(html, "<head>");
    let _ = writeln!(html, r#"  <meta charset="UTF-8" />"#);
    let _ = writeln!(
        html,
        r#"  <meta name="viewport" content="width=device-width, initial-scale=1.0" />"#
    );
    let _ = writeln!(
        html,
        r#"  <meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'" />"#
    );
    let _ = writeln!(html, "  <title>{}</title>", escape_xml(output_name));
    let _ = writeln!(
        html,
        "  <style>body{{font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',sans-serif;margin:24px;background:#f8fafc;color:#0f172a;}}main{{max-width:1080px;margin:0 auto;}}.canvas-wrap{{background:#fff;border:1px solid #cbd5e1;border-radius:10px;padding:16px;overflow:auto;}}ul.nodes{{list-style:none;padding:0;display:grid;gap:12px;margin-top:20px;}}ul.nodes li{{background:#fff;border:1px solid #e2e8f0;border-radius:8px;padding:12px 16px;}}.meta{{font-size:12px;color:#64748b;}}</style>"
    );
    let _ = writeln!(html, "</head>");
    let _ = writeln!(html, "<body>");
    let _ = writeln!(html, "  <main>");
    let _ = writeln!(html, r#"    <h1>{}</h1>"#, escape_xml(output_name));
    let _ = writeln!(
        html,
        r#"    <p class="meta">导出模式：{:?} · 已脱敏路径与内部备注 · 离线只读副本</p>"#,
        mode
    );
    let _ = writeln!(html, r#"    <section class="canvas-wrap">"#);
    let _ = writeln!(html, "      {svg_inline}");
    let _ = writeln!(html, "    </section>");
    let _ = writeln!(html, r#"    <ul class="nodes">"#);
    for node in nodes {
        let _ = write!(
            html,
            r#"      <li data-node-id="{}"><strong>{}</strong> <span class="meta">({})</span>"#,
            escape_xml(&node.id),
            escape_xml(&node.title),
            escape_xml(&node.kind)
        );
        if let Some(summary) = node.summary.as_deref() {
            let _ = write!(html, "<p>{}</p>", escape_xml(summary));
        }
        let _ = writeln!(html, "</li>");
    }
    let _ = writeln!(html, "    </ul>");
    let _ = writeln!(html, "  </main>");
    let _ = writeln!(html, "</body>");
    let _ = writeln!(html, "</html>");
    html
}

fn render_markdown(
    nodes: &[SanitizedCanvasNode],
    edges: &[CanvasEdge],
    output_name: &str,
) -> String {
    let id_set: HashSet<&str> = nodes.iter().map(|n| n.id.as_str()).collect();
    let by_id: HashMap<&str, &SanitizedCanvasNode> =
        nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut children_map: HashMap<&str, Vec<&SanitizedCanvasNode>> = HashMap::new();
    let mut roots: Vec<&SanitizedCanvasNode> = Vec::new();

    for node in nodes {
        match node.parent_id.as_deref() {
            Some(pid) if id_set.contains(pid) => {
                children_map.entry(pid).or_default().push(node);
            }
            _ => roots.push(node),
        }
    }

    let mut md = String::new();
    let _ = writeln!(md, "# {output_name}");
    let _ = writeln!(md);

    fn write_subtree<'a>(
        node: &'a SanitizedCanvasNode,
        depth: usize,
        children_map: &HashMap<&str, Vec<&'a SanitizedCanvasNode>>,
        visited: &mut HashSet<&'a str>,
        out: &mut String,
    ) {
        if !visited.insert(node.id.as_str()) {
            return;
        }
        let indent = "  ".repeat(depth);
        let _ = writeln!(out, "{indent}- **{}** (`{}`)", node.title, node.kind);
        if let Some(summary) = node.summary.as_deref() {
            let _ = writeln!(out, "{indent}  - {summary}");
        }
        if let Some(children) = children_map.get(node.id.as_str()) {
            for child in children {
                write_subtree(child, depth + 1, children_map, visited, out);
            }
        }
    }

    let mut visited: HashSet<&str> = HashSet::new();
    for root in roots {
        write_subtree(root, 0, &children_map, &mut visited, &mut md);
    }
    // 防御环状孤岛节点未输出
    for node in nodes {
        if !visited.contains(node.id.as_str()) {
            write_subtree(node, 0, &children_map, &mut visited, &mut md);
        }
    }

    if !edges.is_empty() {
        let _ = writeln!(md);
        let _ = writeln!(md, "## 节点关系");
        let _ = writeln!(md);
        for edge in edges {
            let from_title = by_id
                .get(edge.from_id.as_str())
                .map_or(edge.from_id.as_str(), |n| n.title.as_str());
            let to_title = by_id
                .get(edge.to_id.as_str())
                .map_or(edge.to_id.as_str(), |n| n.title.as_str());
            match edge.label.as_deref() {
                Some(label) if !label.trim().is_empty() => {
                    let _ = writeln!(md, "- {from_title} -> {to_title}：{label}");
                }
                _ => {
                    let _ = writeln!(md, "- {from_title} -> {to_title}");
                }
            }
        }
    }

    md
}

/// E03 画布安全导出（排他写入，绝不覆盖已有文件）。
///
/// 流程：
/// 1. 按 `scope` 解析候选节点；
/// 2. 在全图计算向下继承可见性并执行 C15/E01 预检（拦截私密多跳引用、撤权来源与目标已占）；
/// 3. 过滤所有有效可见性为 `Private` 与 `Internal` 的节点及其关联边，剥离绝对路径与内部备注；
/// 4. 生成 SVG / 独立离线 HTML / Markdown / `.fwcanvas` v1 JSON；
/// 5. 经 `output_guard::write_exclusive_output` 以 `OpenOptions::create_new(true)` 原子写入。
pub fn export_canvas_exclusive(
    nodes: &[CanvasNode],
    edges: &[CanvasEdge],
    format: CanvasExportFormat,
    scope: &ExportScope,
    mode: DisplayMode,
    dest_dir: &Path,
    output_name: &str,
) -> Result<CanvasExportResult, ProjectError> {
    let scope_ids = resolve_scope_ids(nodes, scope)?;
    let target_exists = dest_dir.join(output_name).exists();

    let policy = OutputPolicy {
        allow_internal: false,
        allow_private: false,
        strip_absolute_path: true,
        strip_gps: true,
        strip_internal_notes: true,
        require_final_only: false,
    };

    let preflight =
        preflight_canvas_visibility(nodes, edges, Some(&scope_ids), &policy, target_exists);
    if !preflight.check.allowed {
        // 复用 output_guard 语义：目标已存在返回 AlreadyExists，其余安全阻断返回 ReadOnly
        return write_exclusive_output(dest_dir, output_name, b"", &preflight.check)
            .map(|_| unreachable!("blocked check must not succeed"));
    }

    let scope_set: HashSet<&str> = scope_ids.iter().map(String::as_str).collect();
    let included_nodes_raw: Vec<&CanvasNode> = nodes
        .iter()
        .filter(|node| {
            if !scope_set.contains(node.id.as_str()) || !node.authorized {
                return false;
            }
            let eff = preflight
                .effective_visibilities
                .get(&node.id)
                .map_or(node.visibility, |v| v.effective);
            eff == Visibility::Public
        })
        .collect();

    let included_ids: HashSet<&str> = included_nodes_raw.iter().map(|n| n.id.as_str()).collect();

    let sanitized_nodes: Vec<SanitizedCanvasNode> = included_nodes_raw
        .iter()
        .map(|node| {
            let (clean_title, _) = redact_embedded_paths(&node.title);
            let clean_summary = node.summary.as_deref().map(|s| redact_embedded_paths(s).0);
            let parent_id = node
                .parent_id
                .as_deref()
                .filter(|pid| included_ids.contains(pid))
                .map(ToOwned::to_owned);
            let clean_refs: Vec<String> = node
                .references
                .iter()
                .filter(|r| included_ids.contains(r.as_str()))
                .cloned()
                .collect();

            SanitizedCanvasNode {
                id: node.id.clone(),
                parent_id,
                title: clean_title,
                kind: node.kind.clone(),
                visibility: Visibility::Public,
                references: clean_refs,
                summary: clean_summary,
                x: node.x,
                y: node.y,
                style: node.style.clone(),
            }
        })
        .collect();

    let sanitized_edges: Vec<CanvasEdge> = edges
        .iter()
        .filter(|e| {
            included_ids.contains(e.from_id.as_str()) && included_ids.contains(e.to_id.as_str())
        })
        .map(|e| {
            let clean_label = e.label.as_deref().map(|l| redact_embedded_paths(l).0);
            CanvasEdge {
                id: e.id.clone(),
                from_id: e.from_id.clone(),
                to_id: e.to_id.clone(),
                label: clean_label,
                kind: e.kind.clone(),
            }
        })
        .collect();

    let payload: Vec<u8> = match format {
        CanvasExportFormat::Svg => render_svg(&sanitized_nodes, &sanitized_edges).into_bytes(),
        CanvasExportFormat::Html => {
            render_html(&sanitized_nodes, &sanitized_edges, mode, output_name).into_bytes()
        }
        CanvasExportFormat::Markdown => {
            render_markdown(&sanitized_nodes, &sanitized_edges, output_name).into_bytes()
        }
        CanvasExportFormat::NativeFwCanvas => {
            let doc = FwCanvasDocument {
                version: FWCANVAS_FORMAT_VERSION,
                mode,
                stripped_paths: true,
                nodes: sanitized_nodes,
                edges: sanitized_edges,
            };
            serde_json::to_vec_pretty(&doc).map_err(|_| ProjectError::StorageError)?
        }
    };

    write_exclusive_output(dest_dir, output_name, &payload, &preflight.check)?;

    Ok(CanvasExportResult {
        version: CANVAS_EXPORT_VERSION,
        format,
        mode,
        excluded_private_count: preflight.excluded_private_count,
        excluded_internal_count: preflight.excluded_internal_count,
        stripped_paths: true,
        output_name: output_name.to_owned(),
    })
}

/// 离线回导 `.fwcanvas` v1 JSON 文档，拒绝未知高版本（返回 `NewerFormat`）。
pub fn import_fwcanvas_json(bytes: &[u8]) -> Result<FwCanvasDocument, ProjectError> {
    let header: FwCanvasHeader =
        serde_json::from_slice(bytes).map_err(|_| ProjectError::InvalidProject)?;
    if header.version > FWCANVAS_FORMAT_VERSION {
        return Err(ProjectError::NewerFormat);
    }
    if header.version == 0 {
        return Err(ProjectError::InvalidProject);
    }
    let doc: FwCanvasDocument =
        serde_json::from_slice(bytes).map_err(|_| ProjectError::InvalidProject)?;
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::fs;

    fn sample_nodes() -> (Vec<CanvasNode>, Vec<CanvasEdge>) {
        let mut pub_root = CanvasNode::new("n-pub", "建筑方案总览 <v1>");
        pub_root.summary = Some("关联图纸 /Users/alice/Drawings/plan.dwg 审定版".into());
        pub_root.source_path = Some("/Users/alice/Drawings/plan.dwg".into());
        pub_root.internal_notes = Some("内部成本敏感备注".into());
        pub_root.x = 40;
        pub_root.y = 40;

        let mut int_node = CanvasNode::new("n-int", "内部复核清单");
        int_node.parent_id = Some("n-pub".into());
        int_node.visibility = Visibility::Internal;

        let mut priv_node = CanvasNode::new("n-priv", "私密报价底价");
        priv_node.parent_id = Some("n-pub".into());
        priv_node.visibility = Visibility::Private;

        let edges = vec![CanvasEdge {
            id: "e-1".into(),
            from_id: "n-pub".into(),
            to_id: "n-pub".into(),
            label: Some("自查".into()),
            kind: "custom".into(),
        }];

        (vec![pub_root, int_node, priv_node], edges)
    }

    #[test]
    fn matches_templates_work_v1_canvas_export_contract() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../../tests/templates-work-v1.json")).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (nodes, edges) = sample_nodes();

        let result = export_canvas_exclusive(
            &nodes,
            &edges,
            CanvasExportFormat::Html,
            &ExportScope::Full,
            DisplayMode::Presentation,
            dir.path(),
            "评审画布.html",
        )
        .unwrap();

        assert_eq!(
            serde_json::to_value(&result).unwrap(),
            fixture["canvasExport"]
        );

        let html = fs::read_to_string(dir.path().join("评审画布.html")).unwrap();
        // 含严格无外链 CSP 与 HTML 转义，零私密/内部内容与绝对路径
        assert!(html.contains("Content-Security-Policy"));
        assert!(html.contains("default-src 'none'"));
        assert!(!html.contains("http://"));
        assert!(!html.contains("https://"));
        assert!(html.contains("建筑方案总览 &lt;v1&gt;"));
        assert!(!html.contains("/Users/alice/Drawings/plan.dwg"));
        assert!(!html.contains("内部成本敏感备注"));
        assert!(!html.contains("内部复核清单"));
        assert!(!html.contains("私密报价底价"));
    }

    #[test]
    fn exports_svg_markdown_and_fwcanvas_roundtrip_exclusively() {
        let dir = tempfile::tempdir().unwrap();
        let (nodes, edges) = sample_nodes();

        // SVG
        export_canvas_exclusive(
            &nodes,
            &edges,
            CanvasExportFormat::Svg,
            &ExportScope::Full,
            DisplayMode::Normal,
            dir.path(),
            "diagram.svg",
        )
        .unwrap();
        let svg = fs::read_to_string(dir.path().join("diagram.svg")).unwrap();
        assert!(svg.starts_with("<?xml version=\"1.0\""));
        assert!(svg.contains("<svg xmlns=\"http://www.w3.org/2000/svg\""));
        assert!(svg.contains("&lt;v1&gt;"));
        assert!(!svg.contains("私密报价底价"));

        // Markdown
        export_canvas_exclusive(
            &nodes,
            &edges,
            CanvasExportFormat::Markdown,
            &ExportScope::Full,
            DisplayMode::Reading,
            dir.path(),
            "outline.md",
        )
        .unwrap();
        let md = fs::read_to_string(dir.path().join("outline.md")).unwrap();
        assert!(md.contains("建筑方案总览 <v1>"));
        assert!(!md.contains("私密报价底价"));
        assert!(!md.contains("/Users/alice/Drawings/plan.dwg"));

        // .fwcanvas v1 JSON + 离线回导
        export_canvas_exclusive(
            &nodes,
            &edges,
            CanvasExportFormat::NativeFwCanvas,
            &ExportScope::Full,
            DisplayMode::Normal,
            dir.path(),
            "board.fwcanvas",
        )
        .unwrap();
        let raw = fs::read(dir.path().join("board.fwcanvas")).unwrap();
        let imported = import_fwcanvas_json(&raw).unwrap();
        assert_eq!(imported.version, 1);
        assert_eq!(imported.nodes.len(), 1);
        assert_eq!(imported.nodes[0].id, "n-pub");

        // 未知高版本拒绝回导
        let future = br#"{"version": 99, "mode": "normal", "strippedPaths": true, "nodes": [], "edges": []}"#;
        assert_eq!(
            import_fwcanvas_json(future).unwrap_err(),
            ProjectError::NewerFormat
        );

        // 排他写入：重名目标拒绝覆盖且保持原内容不变
        let before = fs::read(dir.path().join("board.fwcanvas")).unwrap();
        let err = export_canvas_exclusive(
            &nodes,
            &edges,
            CanvasExportFormat::NativeFwCanvas,
            &ExportScope::Full,
            DisplayMode::Normal,
            dir.path(),
            "board.fwcanvas",
        )
        .unwrap_err();
        assert_eq!(err, ProjectError::AlreadyExists);
        assert_eq!(fs::read(dir.path().join("board.fwcanvas")).unwrap(), before);
    }

    #[test]
    fn scope_branch_and_selection_enforce_inherited_private_exclusion() {
        let dir = tempfile::tempdir().unwrap();
        let mut priv_parent = CanvasNode::new("priv-p", "私密父目录");
        priv_parent.visibility = Visibility::Private;
        let mut child_declared_pub = CanvasNode::new("priv-c", "私密子项_不可放宽");
        child_declared_pub.parent_id = Some("priv-p".into());
        child_declared_pub.visibility = Visibility::Public;

        let mut other_pub = CanvasNode::new("ok-pub", "公开汇报");
        other_pub.x = 10;

        let all = vec![priv_parent, child_declared_pub, other_pub];

        // 即使 Selection 只选了声明 Public 的 priv-c 和 ok-pub，全图继承仍必须把 priv-c 当作 Private 排除
        let res = export_canvas_exclusive(
            &all,
            &[],
            CanvasExportFormat::Markdown,
            &ExportScope::Selection(vec!["priv-c".into(), "ok-pub".into()]),
            DisplayMode::Presentation,
            dir.path(),
            "sel.md",
        )
        .unwrap();
        assert_eq!(res.excluded_private_count, 1);
        let md = fs::read_to_string(dir.path().join("sel.md")).unwrap();
        assert!(md.contains("公开汇报"));
        assert!(!md.contains("私密子项_不可放宽"));
    }

    #[test]
    fn blocks_export_with_zero_write_when_public_node_references_private_node() {
        let dir = tempfile::tempdir().unwrap();
        let mut pub_node = CanvasNode::new("p", "公开节点");
        pub_node.references.push("s".into());
        let mut priv_node = CanvasNode::new("s", "私密节点");
        priv_node.visibility = Visibility::Private;

        let err = export_canvas_exclusive(
            &[pub_node, priv_node],
            &[],
            CanvasExportFormat::Html,
            &ExportScope::Full,
            DisplayMode::Presentation,
            dir.path(),
            "blocked.html",
        )
        .unwrap_err();
        assert_eq!(err, ProjectError::ReadOnly);
        assert!(!dir.path().join("blocked.html").exists());
    }
}
