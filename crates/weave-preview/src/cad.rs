//! D09/D10 二维 CAD（ASCII DXF）离线解析、图层显隐、模型/布局空间切换、
//! 几何距离/面积测量与只读 SVG/打印布局生成（Q52）。

pub use crate::PreviewFormatError;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// CAD 检查视图契约版本（对齐 `tests/pro-preview-v1.json#cadInspect`）。
pub const CAD_INSPECT_VERSION: u32 = 1;

/// CAD 绘图空间：模型空间或布局（图纸）空间。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CadSpace {
    Model,
    Layout,
}

/// CAD 查看器背景底色预设。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CadBackground {
    Dark,
    Light,
    Blueprint,
}

impl CadBackground {
    /// 返回 SVG 渲染对应的背景色和默认描边色。
    pub fn palette(self) -> (&'static str, &'static str) {
        match self {
            Self::Dark => ("#14181f", "#e8eef7"),
            Self::Light => ("#ffffff", "#1c2430"),
            Self::Blueprint => ("#0f2d52", "#f0f6ff"),
        }
    }
}

/// 二维平面点坐标。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CadPoint {
    pub x: f64,
    pub y: f64,
}

/// 二维包围盒。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CadBounds {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

/// 支持的二维 DXF 实体类型。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CadEntity {
    Line {
        layer: String,
        space: CadSpace,
        start: CadPoint,
        end: CadPoint,
    },
    Circle {
        layer: String,
        space: CadSpace,
        center: CadPoint,
        radius: f64,
    },
    Arc {
        layer: String,
        space: CadSpace,
        center: CadPoint,
        radius: f64,
        #[serde(alias = "start_angle_deg")]
        start_angle_deg: f64,
        #[serde(alias = "end_angle_deg")]
        end_angle_deg: f64,
    },
    Text {
        layer: String,
        space: CadSpace,
        position: CadPoint,
        height: f64,
        content: String,
        #[serde(alias = "is_mtext")]
        is_mtext: bool,
    },
}

impl CadEntity {
    pub fn layer(&self) -> &str {
        match self {
            Self::Line { layer, .. }
            | Self::Circle { layer, .. }
            | Self::Arc { layer, .. }
            | Self::Text { layer, .. } => layer,
        }
    }

    pub fn space(&self) -> CadSpace {
        match self {
            Self::Line { space, .. }
            | Self::Circle { space, .. }
            | Self::Arc { space, .. }
            | Self::Text { space, .. } => *space,
        }
    }
}

/// 图层可见状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CadLayerState {
    pub name: String,
    pub visible: bool,
}

/// 图层摘要（严格对齐 `tests/pro-preview-v1.json#cadInspect.layers`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CadLayerSummary {
    pub name: String,
    pub visible: bool,
    pub entity_count: usize,
}

/// CAD 检查视图（严格对齐 `tests/pro-preview-v1.json#cadInspect`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CadInspectView {
    pub version: u32,
    pub format: String,
    pub space: CadSpace,
    pub layers: Vec<CadLayerSummary>,
    pub entity_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<f64>,
}

/// 只读打印布局导出数据。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CadPrintLayout {
    pub title: String,
    pub space: CadSpace,
    pub background: CadBackground,
    pub bounds: CadBounds,
    pub visible_entity_count: usize,
    pub svg: String,
}

/// 已解析的二维 CAD 文档模型（纯只读内存状态）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CadDocument {
    pub format: String,
    pub active_space: CadSpace,
    pub background: CadBackground,
    pub layers: Vec<CadLayerState>,
    pub entities: Vec<CadEntity>,
}

impl CadDocument {
    /// 切换指定图层的显隐状态；若图层不存在则返回 `false`。
    pub fn set_layer_visible(&mut self, layer_name: &str, visible: bool) -> bool {
        if let Some(layer) = self.layers.iter_mut().find(|l| l.name == layer_name) {
            layer.visible = visible;
            true
        } else {
            false
        }
    }

    /// 切换模型空间或布局空间。
    pub fn set_space(&mut self, space: CadSpace) {
        self.active_space = space;
    }

    /// 切换查看背景底色。
    pub fn set_background(&mut self, background: CadBackground) {
        self.background = background;
    }

    /// 返回当前空间且所属图层处于显示状态的实体切片。
    pub fn visible_entities(&self) -> Vec<&CadEntity> {
        let visible_map: HashMap<&str, bool> = self
            .layers
            .iter()
            .map(|l| (l.name.as_str(), l.visible))
            .collect();
        self.entities
            .iter()
            .filter(|e| {
                e.space() == self.active_space
                    && visible_map.get(e.layer()).copied().unwrap_or(true)
            })
            .collect()
    }

    /// 计算当前可见实体的二维包围盒；若无可见实体则返回默认 `(0,0)-(100,100)`。
    pub fn bounds(&self) -> CadBounds {
        let visible = self.visible_entities();
        if visible.is_empty() {
            return CadBounds {
                min_x: 0.0,
                min_y: 0.0,
                max_x: 100.0,
                max_y: 100.0,
            };
        }

        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;

        let mut expand = |x: f64, y: f64| {
            if x.is_finite() && y.is_finite() {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        };

        for entity in visible {
            match entity {
                CadEntity::Line { start, end, .. } => {
                    expand(start.x, start.y);
                    expand(end.x, end.y);
                }
                CadEntity::Circle { center, radius, .. }
                | CadEntity::Arc { center, radius, .. } => {
                    expand(center.x - radius, center.y - radius);
                    expand(center.x + radius, center.y + radius);
                }
                CadEntity::Text {
                    position,
                    height,
                    content,
                    ..
                } => {
                    // 与前端使用同一多行包络，不依赖系统字体是否可用。
                    let h = height.max(1.0);
                    let mut width = 1;
                    let mut lines = 0;
                    for line in content.split('\n') {
                        width = width.max(line.chars().count());
                        lines += 1;
                    }
                    expand(
                        position.x,
                        position.y - h * (0.4 + 1.2 * f64::from(lines - 1)),
                    );
                    expand(position.x + 2. * h * width as f64, position.y + 1.3 * h);
                }
            }
        }

        if !min_x.is_finite() {
            CadBounds {
                min_x: 0.0,
                min_y: 0.0,
                max_x: 100.0,
                max_y: 100.0,
            }
        } else {
            CadBounds {
                min_x,
                min_y,
                max_x,
                max_y,
            }
        }
    }

    /// 生成对齐 `tests/pro-preview-v1.json#cadInspect` 的检查视图。
    pub fn inspect_view(&self, distance: Option<f64>, area: Option<f64>) -> CadInspectView {
        let mut counts_by_layer: HashMap<&str, usize> = HashMap::new();
        for entity in &self.entities {
            if entity.space() == self.active_space {
                *counts_by_layer.entry(entity.layer()).or_insert(0) += 1;
            }
        }

        let mut layers = Vec::with_capacity(self.layers.len());
        let mut visible_count = 0usize;
        for layer in &self.layers {
            let count = counts_by_layer
                .get(layer.name.as_str())
                .copied()
                .unwrap_or(0);
            if count == 0 && !self.entities.is_empty() && !counts_by_layer.is_empty() {
                // 仍保留显式声明的图层，便于用户切换
            }
            if layer.visible {
                visible_count += count;
            }
            layers.push(CadLayerSummary {
                name: layer.name.clone(),
                visible: layer.visible,
                entity_count: count,
            });
        }

        CadInspectView {
            version: CAD_INSPECT_VERSION,
            format: self.format.clone(),
            space: self.active_space,
            layers,
            entity_count: visible_count,
            distance,
            area,
        }
    }

    /// 渲染当前可见实体与背景底色为独立只读 SVG 矢量文本。
    pub fn render_svg(&self) -> String {
        let bounds = self.bounds();
        let width = (bounds.max_x - bounds.min_x).max(10.0);
        let height = (bounds.max_y - bounds.min_y).max(10.0);
        let pad = (width.max(height) * 0.08).max(2.0);
        let vb_x = bounds.min_x - pad;
        let vb_y = bounds.min_y - pad;
        let vb_w = width + pad * 2.0;
        let vb_h = height + pad * 2.0;
        let stroke_w = (vb_w.max(vb_h) * 0.004).max(0.2);
        let (bg_color, fg_color) = self.background.palette();

        // DXF 使用 Y 轴向上坐标系，在 SVG 中围绕包围盒水平中心线翻转 Y 轴
        let map_y = |y: f64| bounds.min_y + bounds.max_y - y;

        let mut svg = String::new();
        svg.push_str(&format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{vb_x:.3} {vb_y:.3} {vb_w:.3} {vb_h:.3}\">\n"
        ));
        svg.push_str(&format!(
            "  <rect x=\"{vb_x:.3}\" y=\"{vb_y:.3}\" width=\"{vb_w:.3}\" height=\"{vb_h:.3}\" fill=\"{bg_color}\" />\n"
        ));
        svg.push_str(&format!(
            "  <g fill=\"none\" stroke=\"{fg_color}\" stroke-width=\"{stroke_w:.3}\" stroke-linecap=\"round\" stroke-linejoin=\"round\">\n"
        ));

        for entity in self.visible_entities() {
            match entity {
                CadEntity::Line {
                    layer, start, end, ..
                } => {
                    let y1 = map_y(start.y);
                    let y2 = map_y(end.y);
                    svg.push_str(&format!(
                        "    <line data-layer=\"{}\" x1=\"{:.3}\" y1=\"{:.3}\" x2=\"{:.3}\" y2=\"{:.3}\" />\n",
                        escape_svg_attr(layer),
                        start.x,
                        y1,
                        end.x,
                        y2
                    ));
                }
                CadEntity::Circle {
                    layer,
                    center,
                    radius,
                    ..
                } => {
                    let cy = map_y(center.y);
                    svg.push_str(&format!(
                        "    <circle data-layer=\"{}\" cx=\"{:.3}\" cy=\"{:.3}\" r=\"{:.3}\" />\n",
                        escape_svg_attr(layer),
                        center.x,
                        cy,
                        radius
                    ));
                }
                CadEntity::Arc {
                    layer,
                    center,
                    radius,
                    start_angle_deg,
                    end_angle_deg,
                    ..
                } => {
                    let start_rad = start_angle_deg.to_radians();
                    let end_rad = end_angle_deg.to_radians();
                    let sx = center.x + radius * start_rad.cos();
                    let sy = map_y(center.y + radius * start_rad.sin());
                    let ex = center.x + radius * end_rad.cos();
                    let ey = map_y(center.y + radius * end_rad.sin());
                    let mut sweep = (end_angle_deg - start_angle_deg) % 360.0;
                    if sweep < 0.0 {
                        sweep += 360.0;
                    }
                    let large_arc = if sweep > 180.0 { 1 } else { 0 };
                    // Y 轴翻转后，DXF 逆时针圆弧在 SVG 坐标系对应 sweep-flag = 0
                    svg.push_str(&format!(
                        "    <path data-layer=\"{}\" d=\"M {sx:.3} {sy:.3} A {radius:.3} {radius:.3} 0 {large_arc} 0 {ex:.3} {ey:.3}\" />\n",
                        escape_svg_attr(layer)
                    ));
                }
                CadEntity::Text {
                    layer,
                    position,
                    height,
                    content,
                    ..
                } => {
                    let ty = map_y(position.y);
                    let font_size = height.max(1.);
                    svg.push_str(&format!(
                        r#"    <text data-layer="{}" x="{:.3}" y="{ty:.3}" fill="{fg_color}" stroke="none" font-size="{font_size:.3}" font-family="sans-serif">"#,
                        escape_svg_attr(layer),position.x));
                    for (idx, line) in content.split('\n').enumerate() {
                        if idx == 0 {
                            svg.push_str(&escape_svg_text(line));
                        } else {
                            svg.push_str(&format!(
                                r#"<tspan x="{:.3}" y="{:.3}">{}</tspan>"#,
                                position.x,
                                ty + idx as f64 * 1.2 * font_size,
                                escape_svg_text(line)
                            ));
                        }
                    }
                    svg.push_str("</text>\n");
                }
            }
        }

        svg.push_str("  </g>\n</svg>\n");
        svg
    }

    /// 导出当前只读打印布局数据（包含包围盒与矢量 SVG）。
    pub fn build_print_layout(&self, title: &str) -> CadPrintLayout {
        let bounds = self.bounds();
        let visible_entity_count = self.visible_entities().len();
        let svg = self.render_svg();
        CadPrintLayout {
            title: title.to_string(),
            space: self.active_space,
            background: self.background,
            bounds,
            visible_entity_count,
            svg,
        }
    }
}

/// 真实解析 ASCII DXF 文本（支持 `TABLES/LAYER` 与 `ENTITIES` 段中的 `LINE`、直边 `LWPOLYLINE`、`CIRCLE`、`ARC`、`TEXT`、`MTEXT`）。
pub fn parse_dxf(text: &str) -> Result<CadDocument, PreviewFormatError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(PreviewFormatError::InvalidHeader {
            format: "dxf".to_string(),
            reason: "empty DXF input".to_string(),
        });
    }

    let raw_lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();

    // 去除末尾空行，确保按组码/值成对解析
    let mut effective_len = raw_lines.len();
    while effective_len > 0 && raw_lines[effective_len - 1].trim().is_empty() {
        effective_len -= 1;
    }
    if effective_len < 4 || !effective_len.is_multiple_of(2) {
        return Err(PreviewFormatError::TruncatedOrCorrupted {
            format: "dxf".to_string(),
            reason: "DXF group-code/value pairs are incomplete or truncated".to_string(),
        });
    }

    let mut pairs: Vec<(i32, &str, usize)> = Vec::with_capacity(effective_len / 2);
    for idx in (0..effective_len).step_by(2) {
        let code_str = raw_lines[idx].trim();
        let code: i32 = code_str
            .parse()
            .map_err(|_| PreviewFormatError::InvalidSyntax {
                format: "dxf".to_string(),
                line: Some(idx + 1),
                reason: format!("expected integer group code, got '{code_str}'"),
            })?;
        pairs.push((code, raw_lines[idx + 1], idx + 1));
    }

    let has_eof = pairs
        .iter()
        .any(|(code, val, _)| *code == 0 && val.trim().eq_ignore_ascii_case("EOF"));
    if !has_eof {
        return Err(PreviewFormatError::TruncatedOrCorrupted {
            format: "dxf".to_string(),
            reason: "missing EOF sentinel in DXF".to_string(),
        });
    }

    let mut layers: Vec<CadLayerState> = Vec::new();
    let mut layer_index: HashMap<String, usize> = HashMap::new();
    let mut entities: Vec<CadEntity> = Vec::new();
    let mut saw_entities_section = false;
    let mut paper_layout = None;

    let mut i = 0usize;
    while i < pairs.len() {
        let (code, val, _) = pairs[i];
        if code == 0 && val.trim().eq_ignore_ascii_case("SECTION") {
            i += 1;
            if i >= pairs.len() || pairs[i].0 != 2 {
                return Err(PreviewFormatError::TruncatedOrCorrupted {
                    format: "dxf".to_string(),
                    reason: "SECTION header missing group code 2 section name".to_string(),
                });
            }
            let section_name = pairs[i].1.trim().to_ascii_uppercase();
            i += 1;

            let section_start = i;
            let mut section_end = None;
            while i < pairs.len() {
                if pairs[i].0 == 0 && pairs[i].1.trim().eq_ignore_ascii_case("ENDSEC") {
                    section_end = Some(i);
                    i += 1;
                    break;
                }
                i += 1;
            }
            let Some(end_idx) = section_end else {
                return Err(PreviewFormatError::TruncatedOrCorrupted {
                    format: "dxf".to_string(),
                    reason: format!("unterminated SECTION {section_name} missing ENDSEC"),
                });
            };

            let section_pairs = &pairs[section_start..end_idx];
            if section_name == "TABLES" {
                parse_dxf_layer_table(section_pairs, &mut layers, &mut layer_index);
            } else if section_name == "ENTITIES" {
                saw_entities_section = true;
                parse_dxf_entities_section(
                    section_pairs,
                    &mut layers,
                    &mut layer_index,
                    &mut entities,
                    &mut paper_layout,
                )?;
            }
            continue;
        }
        i += 1;
    }

    if !saw_entities_section {
        return Err(PreviewFormatError::InvalidHeader {
            format: "dxf".to_string(),
            reason: "DXF missing ENTITIES section".to_string(),
        });
    }

    if layers.iter().any(|l| {
        l.name.trim().is_empty()
            || l.name.chars().count() > 128
            || l.name.chars().any(char::is_control)
    }) {
        return Err(PreviewFormatError::InvalidSyntax {
            format: "dxf".to_owned(),
            line: None,
            reason: "invalid layer name".to_owned(),
        });
    }
    Ok(CadDocument {
        format: "dxf".to_string(),
        active_space: CadSpace::Model,
        background: CadBackground::Dark,
        layers,
        entities,
    })
}

fn ensure_layer(
    layers: &mut Vec<CadLayerState>,
    layer_index: &mut HashMap<String, usize>,
    name: &str,
    default_visible: bool,
) {
    if !layer_index.contains_key(name) {
        let idx = layers.len();
        layers.push(CadLayerState {
            name: name.to_string(),
            visible: default_visible,
        });
        layer_index.insert(name.to_string(), idx);
    }
}

fn parse_dxf_layer_table(
    pairs: &[(i32, &str, usize)],
    layers: &mut Vec<CadLayerState>,
    layer_index: &mut HashMap<String, usize>,
) {
    let mut i = 0usize;
    while i < pairs.len() {
        if pairs[i].0 == 0 && pairs[i].1.trim().eq_ignore_ascii_case("LAYER") {
            i += 1;
            let mut name: Option<String> = None;
            let mut visible = true;
            while i < pairs.len() && pairs[i].0 != 0 {
                match pairs[i].0 {
                    2 => {
                        let trimmed = pairs[i].1.trim();
                        if !trimmed.is_empty() {
                            name = Some(decode_dxf_text(trimmed));
                        }
                    }
                    62 => {
                        if let Ok(color) = pairs[i].1.trim().parse::<i32>() {
                            if color < 0 {
                                visible = false;
                            }
                        }
                    }
                    70 => {
                        if let Ok(flags) = pairs[i].1.trim().parse::<i32>() {
                            if (flags & 1) != 0 {
                                visible = false;
                            }
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
            if let Some(layer_name) = name {
                ensure_layer(layers, layer_index, &layer_name, visible);
            }
            continue;
        }
        i += 1;
    }
}

fn parse_dxf_entities_section(
    pairs: &[(i32, &str, usize)],
    layers: &mut Vec<CadLayerState>,
    layer_index: &mut HashMap<String, usize>,
    entities: &mut Vec<CadEntity>,
    paper_layout: &mut Option<String>,
) -> Result<(), PreviewFormatError> {
    let mut i = 0usize;
    while i < pairs.len() {
        if pairs[i].0 != 0 {
            i += 1;
            continue;
        }
        let entity_type = pairs[i].1.trim().to_ascii_uppercase();
        let entity_line = pairs[i].2;
        i += 1;
        let start = i;
        while i < pairs.len() && pairs[i].0 != 0 {
            i += 1;
        }
        let body = &pairs[start..i];

        let unsupported = || PreviewFormatError::UnsupportedFormat {
            format: "dxf".into(),
            reason: "multiple paper layouts or unsupported entity".into(),
        };
        // 不可见实体不进入图元、文字、边界或图层推导，不允许切图层后复现。
        if body
            .iter()
            .any(|(key, value, _)| *key == 60 && value.trim() == "1")
        {
            continue;
        }
        if body
            .iter()
            .any(|(key, value, _)| *key == 60 && value.trim() != "0")
        {
            return Err(unsupported());
        }
        // 缺坐标的实体不得用默认零点拼出可测量的图形。
        let required: &[i32] = match entity_type.as_str() {
            "LINE" => &[10, 20, 11, 21],
            "ARC" => &[10, 20, 40, 50, 51],
            "CIRCLE" => &[10, 20, 40],
            "TEXT" | "MTEXT" => &[10, 20],
            "LWPOLYLINE" => &[90],
            _ => return Err(unsupported()),
        };
        let invalid = || PreviewFormatError::InvalidSyntax {
            format: "dxf".into(),
            line: Some(entity_line),
            reason: "missing or inconsistent 2D entity geometry".into(),
        };
        if required
            .iter()
            .any(|key| body.iter().filter(|(code, _, _)| code == key).count() != 1)
        {
            return Err(invalid());
        }
        let mut layer = "0".to_string();
        let mut layout = None;
        let mut paper = None;
        let mut x1 = 0.0_f64;
        let mut y1 = 0.0_f64;
        let mut x2 = 0.0_f64;
        let mut y2 = 0.0_f64;
        let mut radius_or_height: Option<f64> = None;
        let mut start_angle = 0.0_f64;
        let mut end_angle = 360.0_f64;
        let mut text_chunks: Vec<String> = Vec::new();
        let mut primary_text: Option<String> = None;

        for &(code, val, line_no) in body {
            match code {
                8 => {
                    let name = decode_dxf_text(val.trim());
                    if !name.is_empty() {
                        layer = name;
                    }
                }
                410 if !val.trim().is_empty() => {
                    if layout.replace(decode_dxf_text(val.trim())).is_some() {
                        return Err(invalid());
                    }
                }
                67 => {
                    let is_paper = match val.trim() {
                        "0" => false,
                        "1" => true,
                        _ => return Err(invalid()),
                    };
                    if paper.replace(is_paper).is_some() {
                        return Err(invalid());
                    }
                }
                10 => x1 = parse_dxf_f64(val, line_no)?,
                20 => y1 = parse_dxf_f64(val, line_no)?,
                11 => x2 = parse_dxf_f64(val, line_no)?,
                21 => y2 = parse_dxf_f64(val, line_no)?,
                40 => radius_or_height = Some(parse_dxf_f64(val, line_no)?),
                50 => start_angle = parse_dxf_f64(val, line_no)?,
                51 => end_angle = parse_dxf_f64(val, line_no)?,
                3 => text_chunks.push(val.to_string()),
                1 => primary_text = Some(val.to_string()),
                _ => {}
            }
        }

        // 当前协议只有一个纸空间；不同布局若合并成一组，坐标与量距都会错。
        let named_paper = layout
            .as_ref()
            .map(|name| !name.eq_ignore_ascii_case("model"));
        if paper
            .zip(named_paper)
            .is_some_and(|(flag, named)| flag != named)
        {
            return Err(unsupported());
        }
        let space = if named_paper.or(paper).unwrap_or(false) {
            let name = layout.unwrap_or_default();
            if paper_layout.get_or_insert_with(|| name.clone()) != &name {
                return Err(unsupported());
            }
            CadSpace::Layout
        } else {
            CadSpace::Model
        };
        match entity_type.as_str() {
            "LWPOLYLINE" => {
                // 仅将直线边拆分。带凸度的圆弧不能用弦长近似给出测量结果。
                if body
                    .iter()
                    .any(|(k, v, _)| *k == 42 && v.trim().parse::<f64>() != Ok(0.))
                {
                    return Err(unsupported());
                }
                let attr = |key| {
                    body.iter()
                        .find(|(k, _, _)| *k == key)
                        .map(|(_, v, _)| v.trim())
                };
                let n = attr(90)
                    .and_then(|v| v.parse::<usize>().ok())
                    .ok_or_else(invalid)?;
                let close = attr(70)
                    .unwrap_or("0")
                    .parse::<u16>()
                    .map_err(|_| invalid())?
                    & 1
                    != 0;
                if !(2..=50000).contains(&n) || layer.len() > 512 || entities.len() + n > 50001 {
                    return Err(invalid());
                }
                let mut points = Vec::new();
                let mut x = None;
                for &(k, v, line) in body {
                    match k {
                        10 if x.is_none() => x = Some(parse_dxf_f64(v, line)?),
                        10 => return Err(invalid()),
                        20 => points.push(CadPoint {
                            x: x.take().ok_or_else(invalid)?,
                            y: parse_dxf_f64(v, line)?,
                        }),
                        _ => {}
                    }
                }
                if points.len() != n || x.is_some() {
                    return Err(invalid());
                }
                if close {
                    points.push(points[0]);
                }
                ensure_layer(layers, layer_index, &layer, true);
                entities.extend(points.windows(2).map(|pair| CadEntity::Line {
                    layer: layer.clone(),
                    space,
                    start: pair[0],
                    end: pair[1],
                }));
            }
            "LINE" => {
                ensure_layer(layers, layer_index, &layer, true);
                entities.push(CadEntity::Line {
                    layer,
                    space,
                    start: CadPoint { x: x1, y: y1 },
                    end: CadPoint { x: x2, y: y2 },
                });
            }
            "CIRCLE" => {
                let radius = radius_or_height.unwrap_or(0.0);
                if !radius.is_finite() || radius <= 0.0 {
                    return Err(PreviewFormatError::InvalidSyntax {
                        format: "dxf".to_string(),
                        line: Some(entity_line),
                        reason: "CIRCLE radius must be positive".to_string(),
                    });
                }
                ensure_layer(layers, layer_index, &layer, true);
                entities.push(CadEntity::Circle {
                    layer,
                    space,
                    center: CadPoint { x: x1, y: y1 },
                    radius,
                });
            }
            "ARC" => {
                let radius = radius_or_height.unwrap_or(0.0);
                if !radius.is_finite() || radius <= 0.0 {
                    return Err(PreviewFormatError::InvalidSyntax {
                        format: "dxf".to_string(),
                        line: Some(entity_line),
                        reason: "ARC radius must be positive".to_string(),
                    });
                }
                ensure_layer(layers, layer_index, &layer, true);
                entities.push(CadEntity::Arc {
                    layer,
                    space,
                    center: CadPoint { x: x1, y: y1 },
                    radius,
                    start_angle_deg: start_angle,
                    end_angle_deg: end_angle,
                });
            }
            "TEXT" | "MTEXT" => {
                let is_mtext = entity_type == "MTEXT";
                let mut combined = text_chunks.join("");
                if let Some(tail) = primary_text {
                    combined.push_str(&tail);
                }
                let decoded = decode_dxf_text(combined.trim());
                let content = if is_mtext {
                    decoded.replace("\\P", "\n")
                } else {
                    decoded
                };
                ensure_layer(layers, layer_index, &layer, true);
                entities.push(CadEntity::Text {
                    layer,
                    space,
                    position: CadPoint { x: x1, y: y1 },
                    height: radius_or_height.unwrap_or(2.5).max(0.1),
                    content,
                    is_mtext,
                });
            }
            _ => {}
        }
    }
    Ok(())
}

fn parse_dxf_f64(raw: &str, line_no: usize) -> Result<f64, PreviewFormatError> {
    let parsed: f64 = raw
        .trim()
        .parse()
        .map_err(|_| PreviewFormatError::InvalidSyntax {
            format: "dxf".to_string(),
            line: Some(line_no),
            reason: format!("invalid floating-point coordinate '{}'", raw.trim()),
        })?;
    if !parsed.is_finite() || parsed.abs() > 1e15 {
        return Err(PreviewFormatError::InvalidSyntax {
            format: "dxf".to_string(),
            line: Some(line_no),
            reason: "invalid or unrepresentable DXF coordinate".to_string(),
        });
    }
    Ok(parsed)
}

/// 解码 DXF 文本中的 `\U+XXXX` Unicode 转义，同时完整保留原生 UTF-8 中文标注。
fn decode_dxf_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if i + 7 <= bytes.len()
            && bytes[i] == b'\\'
            && (bytes[i + 1] == b'U' || bytes[i + 1] == b'u')
            && bytes[i + 2] == b'+'
        {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 3..i + 7]) {
                if let Ok(code) = u32::from_str_radix(hex, 16) {
                    if let Some(ch) = char::from_u32(code) {
                        out.push(ch);
                        i += 7;
                        continue;
                    }
                }
            }
        }
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

/// 精确计算两点欧氏距离。
pub fn measure_distance(p1: (f64, f64), p2: (f64, f64)) -> f64 {
    (p2.0 - p1.0).hypot(p2.1 - p1.1)
}

/// 使用鞋带公式（Shoelace formula）精确计算二维简单多边形面积。
/// 顶点数少于 3 时返回 `0.0`。
pub fn measure_polygon_area(points: &[(f64, f64)]) -> f64 {
    if points.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0_f64;
    for i in 0..points.len() {
        let (x1, y1) = points[i];
        let (x2, y2) = points[(i + 1) % points.len()];
        sum += x1 * y2 - x2 * y1;
    }
    0.5 * sum.abs()
}

fn escape_svg_attr(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn escape_svg_text(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn sample_dxf() -> &'static str {
        "\
0
SECTION
2
ENTITIES
0
LINE
8
墙体
10
0.0
20
0.0
11
3.0
21
4.0
0
CIRCLE
8
墙体
10
10.0
20
10.0
40
2.5
0
ARC
8
墙体
10
5.0
20
5.0
40
3.0
50
0.0
51
90.0
0
TEXT
8
墙体
10
1.0
20
2.0
40
2.0
1
承重墙标注 \\U+6807\\U+9AD8
0
MTEXT
8
标注层
67
1
10
2.0
20
3.0
40
1.8
3
图纸布局说明\\P
1
比例 1:100
0
ENDSEC
0
EOF
"
    }

    #[test]
    fn cad_inspect_aligns_bidirectionally_with_pro_preview_v1_contract() {
        let fixture_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/pro-preview-v1.json");
        let raw = std::fs::read_to_string(&fixture_path).expect("read pro-preview-v1.json");
        let root: serde_json::Value = serde_json::from_str(&raw).expect("parse fixture json");
        let expected = &root["cadInspect"];

        let parsed: CadInspectView =
            serde_json::from_value(expected.clone()).expect("deserialize CadInspectView");
        assert_eq!(parsed.version, CAD_INSPECT_VERSION);
        assert_eq!(parsed.format, "dxf");
        assert_eq!(parsed.space, CadSpace::Model);
        assert_eq!(parsed.layers.len(), 1);
        assert_eq!(parsed.layers[0].name, "墙体");
        assert_eq!(parsed.entity_count, 4);
        assert_eq!(parsed.distance, Some(5.0));
        assert_eq!(parsed.area, Some(12.0));

        let reserialized = serde_json::to_value(&parsed).expect("serialize CadInspectView");
        assert_eq!(&reserialized, expected);
    }

    #[test]
    fn parses_dxf_entities_chinese_annotations_layers_spaces_and_svg() {
        let mut doc = parse_dxf(sample_dxf()).expect("parse sample dxf");
        assert_eq!(doc.entities.len(), 5);

        // 模型空间包含 4 个墙体实体
        let dist = measure_distance((0.0, 0.0), (3.0, 4.0));
        let area = measure_polygon_area(&[(0.0, 0.0), (4.0, 0.0), (4.0, 3.0), (0.0, 3.0)]);
        assert!((dist - 5.0).abs() < 1e-9);
        assert!((area - 12.0).abs() < 1e-9);

        let view = doc.inspect_view(Some(dist), Some(area));
        assert_eq!(view.space, CadSpace::Model);
        assert_eq!(view.entity_count, 4);
        let wall_layer = view.layers.iter().find(|l| l.name == "墙体").unwrap();
        assert_eq!(wall_layer.entity_count, 4);
        assert!(wall_layer.visible);

        // 验证中文标注与 \U+XXXX 解码
        let text_entity = doc
            .entities
            .iter()
            .find_map(|e| match e {
                CadEntity::Text {
                    content,
                    is_mtext: false,
                    ..
                } => Some(content.as_str()),
                _ => None,
            })
            .unwrap();
        assert_eq!(text_entity, "承重墙标注 标高");

        // 图层隐藏后可见实体归零
        assert!(doc.set_layer_visible("墙体", false));
        assert_eq!(doc.visible_entities().len(), 0);
        assert_eq!(doc.inspect_view(None, None).entity_count, 0);

        // 切换至布局空间与浅色背景
        doc.set_space(CadSpace::Layout);
        doc.set_background(CadBackground::Light);
        assert_eq!(doc.visible_entities().len(), 1);
        let layout = doc.build_print_layout("首层平面图");
        assert_eq!(layout.visible_entity_count, 1);
        assert!(layout.svg.contains("#ffffff"));
        assert!(layout.svg.contains("图纸布局说明"));
    }

    #[test]
    fn rejects_invalid_or_truncated_dxf() {
        assert!(matches!(
            parse_dxf("").unwrap_err(),
            PreviewFormatError::InvalidHeader { .. }
        ));
        assert!(matches!(
            parse_dxf("0\nSECTION\n2\nENTITIES\n0\nENDSEC\n").unwrap_err(),
            PreviewFormatError::TruncatedOrCorrupted { .. }
        ));
        assert!(matches!(
            parse_dxf("0\nSECTION\n2\nHEADER\n0\nENDSEC\n0\nEOF\n").unwrap_err(),
            PreviewFormatError::InvalidHeader { .. }
        ));
    }

    #[test]
    fn parses_dxf_layer_table_hidden_flag_and_rejects_negative_radius() {
        let dxf = "\
0
SECTION
2
TABLES
0
LAYER
2
隐藏辅助线
62
-7
0
LAYER
2
主轮廓
62
7
0
ENDSEC
0
SECTION
2
ENTITIES
0
LINE
8
隐藏辅助线
10
0
20
0
11
5
21
0
0
CIRCLE
8
主轮廓
10
2
20
2
40
3
0
ENDSEC
0
EOF
";
        let doc = parse_dxf(dxf).expect("parse dxf with layer table");
        assert_eq!(doc.visible_entities().len(), 1);
        let view = doc.inspect_view(None, None);
        assert_eq!(view.entity_count, 1);
        let hidden = view.layers.iter().find(|l| l.name == "隐藏辅助线").unwrap();
        assert!(!hidden.visible);
        assert_eq!(hidden.entity_count, 1);

        let bad_radius =
            "0\nSECTION\n2\nENTITIES\n0\nCIRCLE\n8\n0\n10\n0\n20\n0\n40\n-1.5\n0\nENDSEC\n0\nEOF\n";
        assert!(matches!(
            parse_dxf(bad_radius).unwrap_err(),
            PreviewFormatError::InvalidSyntax { .. }
        ));
    }

    #[test]
    fn measures_general_polygon_area_accurately() {
        // 梯形：顶点 (0,0), (6,0), (4,3), (1,3) -> 面积 = (6+3)*3/2 = 13.5
        let area = measure_polygon_area(&[(0.0, 0.0), (6.0, 0.0), (4.0, 3.0), (1.0, 3.0)]);
        assert!((area - 13.5).abs() < 1e-9);
        assert_eq!(measure_polygon_area(&[(0.0, 0.0), (1.0, 1.0)]), 0.0);
    }
}
