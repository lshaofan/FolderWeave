use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Direction {
    None,
    Forward,
    Both,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Line {
    Straight,
    Curve,
    Elbow,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Dash {
    Solid,
    Dashed,
    Dotted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Anchor {
    Auto,
    Top,
    Right,
    Bottom,
    Left,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EdgeStyle {
    #[serde(skip_serializing_if = "Option::is_none")]
    direction: Option<Direction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<Line>,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    width: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dash: Option<Dash>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    start: Option<Anchor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    end: Option<Anchor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hidden: Option<bool>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NodeStyle {
    #[serde(skip_serializing_if = "Option::is_none")]
    background: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    border: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    font_size: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    width: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cover: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    thumbnail: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    inherit: Option<bool>,
}

fn color(s: &Option<String>) -> bool {
    s.as_ref().is_none_or(|v| {
        v.len() == 7 && v.starts_with('#') && v[1..].bytes().all(|b| b.is_ascii_hexdigit())
    })
}
fn text(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.chars().count() <= max && !s.chars().any(char::is_control)
}
impl super::Edge {
    pub(crate) fn redact_label(&mut self) {
        if let Some(style) = &mut self.style {
            style.label = None;
            if *style == EdgeStyle::default() {
                self.style = None;
            }
        }
    }
}
impl EdgeStyle {
    pub(super) fn valid(&self) -> bool {
        color(&self.color)
            && self.width.is_none_or(|n| (1..=8).contains(&n))
            && self
                .label
                .as_ref()
                .is_none_or(|s| s.is_empty() || text(s, 80))
    }
}
fn visible_icon(s: &str) -> bool {
    static VISIBLE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"[\p{L}\p{N}\p{P}\p{S}]").expect("可见图标字符类别")
    });
    text(s, 12) && s.graphemes(true).count() == 1 && VISIBLE.is_match(s)
}

impl NodeStyle {
    pub(super) fn valid(&self) -> bool {
        color(&self.background)
            && color(&self.border)
            && color(&self.color)
            && color(&self.cover)
            && self.font_size.is_none_or(|n| (10..=32).contains(&n))
            && self.width.is_none_or(|n| (144..=400).contains(&n))
            && self.tag.as_ref().is_none_or(|s| text(s, 40))
            && self.icon.as_ref().is_none_or(|s| visible_icon(s))
    }
}
