//! 目录总览由已授权的目录投影生成。独立画布由项目持有，视图选择只进本机库。
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OverviewMode {
    #[default]
    MindMap,
    Tree,
    Thumbnails,
    List,
    Timeline,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Canvas {
    #[serde(skip)]
    pub(crate) drawing: crate::graph::Drawing,
    pub id: String,
    pub name: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub version: u32,
    pub revision: String,
    pub project_id: Option<String>,
    pub can_create: bool,
    pub default_view: OverviewMode,
    pub remembered: Option<OverviewMode>,
    pub canvas_id: Option<String>,
    pub canvases: Vec<Canvas>,
}

#[derive(Debug, Deserialize)]
pub struct OverviewEdit {
    pub version: u32,
    pub revision: String,
    #[serde(flatten)]
    pub action: OverviewAction,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum OverviewAction {
    Select { view: OverviewMode },
    Default { view: OverviewMode },
    Canvas { id: String },
    Reset {},
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    #[test]
    fn overview_v1_matches_desktop_contract_and_rejects_unexpected_input() {
        let wire: Value =
            serde_json::from_str(include_str!("../../../tests/overview-v1.json")).unwrap();
        let empty = Overview {
            version: 1,
            revision: "r1".into(),
            project_id: None,
            can_create: false,
            default_view: OverviewMode::MindMap,
            remembered: None,
            canvas_id: None,
            canvases: Vec::new(),
        };
        assert_eq!(json!(empty), wire["empty"]);
        let id = "8f81048f-b77c-4031-b2e9-41fb034c068c";
        let saved = Overview {
            version: 1,
            revision: "r2".into(),
            project_id: Some("b6a13a8e-0d05-4c97-8ed5-95dc5d5706ad".into()),
            can_create: true,
            default_view: OverviewMode::Tree,
            remembered: Some(OverviewMode::Timeline),
            canvas_id: Some(id.into()),
            canvases: vec![Canvas {
                drawing: Default::default(),
                id: id.into(),
                name: "创意草图".into(),
            }],
        };
        assert_eq!(json!(saved), wire["saved"]);
        for action in ["select", "canvas", "default", "reset"] {
            let mut value = wire[action].clone();
            let edit: OverviewEdit = serde_json::from_value(value.clone()).unwrap();
            assert_eq!(edit.version, 1);
            assert_eq!(value["kind"], action);
            value["unexpected"] = json!("extra");
            assert!(
                serde_json::from_value::<OverviewEdit>(value).is_err(),
                "{action}"
            );
        }
    }
}

#[cfg(all(test, any(target_os = "macos", windows)))]
mod project_tests;
