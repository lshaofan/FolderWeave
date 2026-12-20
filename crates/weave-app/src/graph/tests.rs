use super::*;
use serde_json::json;

#[test]
fn graph_edits_remove_only_edges_incident_to_selected_node() {
    let mut drawing = Drawing::default();
    for kind in ["versionGroup", "todo", "knowledge", "library", "excerpt"] {
        drawing
            .apply(
                serde_json::from_value(json!({"op":"add","kind":kind})).unwrap(),
                None,
            )
            .unwrap();
    }
    let ids = drawing
        .nodes
        .iter()
        .map(|n| n.id.clone())
        .collect::<Vec<_>>();
    for (i, kind) in [EdgeKind::Hierarchy, EdgeKind::Reference, EdgeKind::Custom]
        .into_iter()
        .enumerate()
    {
        drawing
            .apply(
                Edit::Connect {
                    kind,
                    from: ids[i].clone(),
                    to: ids[i + 1].clone(),
                },
                None,
            )
            .unwrap();
    }
    drawing
        .apply(Edit::Remove { id: ids[1].clone() }, None)
        .unwrap();
    assert_eq!(drawing.nodes.len(), 4);
    assert_eq!(drawing.edges.len(), 1);
    assert_eq!(drawing.edges[0].kind, EdgeKind::Custom);
    assert!(drawing
        .apply(
            Edit::Connect {
                kind: EdgeKind::Reference,
                from: ids[1].clone(),
                to: ids[2].clone()
            },
            None
        )
        .is_err());
    assert!(drawing
        .apply(
            Edit::Add {
                kind: NodeKind::File,
                label: Some("文件名".into()),
                target: None
            },
            None
        )
        .is_err());
}

#[test]
fn graph_v1_matches_desktop_wire_and_rejects_path_substitution() {
    let wire: serde_json::Value =
        serde_json::from_str(include_str!("../../../../tests/graph-v1.json")).unwrap();
    let mut graph = Graph {
        version: 1,
        revision: "r1".into(),
        can_save: true,
        nodes: vec![],
        edges: vec![],
    };
    assert_eq!(json!(graph), wire["empty"]);
    graph.revision = "r2".into();
    graph.nodes = vec![
        NodeView {
            source: None,
            smart_id: None,
            capture: None,
            style: None,
            id: "n1".into(),
            kind: NodeKind::Topic,
            label: Some("交付资料".into()),
            state: State::Ready,
        },
        NodeView {
            source: None,
            smart_id: None,
            capture: None,
            style: None,
            id: "n2".into(),
            kind: NodeKind::FileReference,
            label: None,
            state: State::Unavailable,
        },
        NodeView {
            source: None,
            smart_id: None,
            capture: None,
            style: None,
            id: "n3".into(),
            kind: NodeKind::Todo,
            label: None,
            state: State::Placeholder,
        },
    ];
    graph.edges.push(Edge {
        style: None,
        id: "e1".into(),
        kind: EdgeKind::Reference,
        from: "n1".into(),
        to: "n2".into(),
    });
    assert_eq!(json!(graph), wire["saved"]);
    let path = vec!["资料".into(), "草图.png".into()];
    assert_eq!(
        json!(Targets {
            version: 1,
            targets: vec![Target {
                id: "t1".into(),
                kind: TargetKind::File,
                path: path.clone()
            }]
        }),
        wire["targets"]
    );
    let mut location = wire["locate"].clone();
    location.as_object_mut().unwrap().remove("page");
    assert_eq!(
        json!(Location {
            version: 1,
            tab_id: "tab2".into(),
            path,
            canvas_id: None
        }),
        location
    );
    for op in ["add", "remove", "connect", "disconnect"] {
        let mut action = wire[op].clone();
        serde_json::from_value::<Edit>(action.clone()).unwrap();
        action["path"] = json!(["任意路径"]);
        assert!(serde_json::from_value::<Edit>(action).is_err());
    }
}

#[test]
fn graph_edits_v1_matches_desktop_and_rejects_unknown_operations_and_fields() {
    let wire: serde_json::Value =
        serde_json::from_str(include_str!("../../../../tests/graph-edits-v1.json")).unwrap();
    for (key, value) in wire.as_object().unwrap() {
        let edit: Edit = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(edit.target_tab(), (key == "reference").then_some("tab2"));
        let mut extra = value.clone();
        extra["path"] = json!("/untrusted");
        assert!(serde_json::from_value::<Edit>(extra).is_err());
    }
    for invalid in [
        json!({"op":"unknown"}),
        json!({"op":"capture","format":"html","content":"<iframe>"}),
        json!({"op":"decorate","id":"a","style":{"fontSize":12.5}}),
        json!({"op":"decorate","id":"a","style":{"source":"file:///untrusted"}}),
        json!({"op":"revise","id":"a","from":"b","to":"c","kind":"custom","style":{"line":"spline"}}),
    ] {
        assert!(serde_json::from_value::<Edit>(invalid).is_err());
    }
}
