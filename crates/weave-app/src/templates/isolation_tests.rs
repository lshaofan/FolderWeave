//! E07 跨入口私密内容隔离回归测试（Q139、Q140）。
//!
//! 构造同一份含私密主题、多层继承子节点、内部节点、内部备注、绝对路径、
//! 敏感金额/联系方式与多跳引用链的合成项目，一次性校验全部出口零泄漏。

use crate::output_guard::{
    OutputPolicy, Visibility, REASON_PRIVATE_REFERENCE_LEAK, REASON_REVOKED_OR_UNKNOWN_SOURCE,
};
use crate::project::ProjectError;
use crate::templates::{
    build_presentation_deck, export_canvas_exclusive, export_template_json,
    extract_canvas_template, extract_project_template, import_fwcanvas_json, import_template_json,
    preflight_canvas_visibility, resolve_effective_visibility, CanvasEdge, CanvasExportFormat,
    CanvasNode, DisplayMode, ExportScope, ProjectDirectoryInput, ProjectFieldInput,
    ProjectReferenceInput, ProjectRuleInput, ProjectTemplateSource, ProjectTodoInput,
    TemplateStage,
};
use std::fs;

const SECRET_MARKERS: &[&str] = &[
    "绝密投标底价",
    "SECRET_CHILD_7742",
    "SECRET_GRAND_3319",
    "TOKEN_SECRET_9981",
    "内部成本红线_580万",
    "内部评审草稿_INT_101",
    "内部利润测算_INT_202",
    "/Users/secret-client/Vault/",
    "C:\\Confidential\\bid.xlsx",
    "13912345678",
    "cfo@secret-client.example",
    "¥8,880,000",
];

fn assert_zero_leak(output: &str, channel: &str) {
    for marker in SECRET_MARKERS {
        assert!(
            !output.contains(marker),
            "通道 [{channel}] 发生私密或敏感内容泄漏，命中标记: {marker}\n输出片段: {output}"
        );
    }
}

/// 构造无引用泄漏的完整项目图（公开 + 内部 + 私密及其继承后代）。
fn build_clean_graph() -> (Vec<CanvasNode>, Vec<CanvasEdge>) {
    let mut pub_root = CanvasNode::new("pub-root", "建筑方案对外汇报");
    pub_root.summary = Some("方案总体构思与交通流线说明".into());
    pub_root.x = 40;
    pub_root.y = 40;

    let mut pub_child = CanvasNode::new("pub-child", "平面布局总图");
    pub_child.parent_id = Some("pub-root".into());
    pub_child.kind = "file".into();
    pub_child.summary = Some("参考原件 /Users/secret-client/Vault/floorplan.dwg 已审定".into());
    pub_child.source_path = Some("/Users/secret-client/Vault/floorplan.dwg".into());
    pub_child.internal_notes = Some("内部成本红线_580万".into());
    pub_child.has_gps = true;
    pub_child.x = 300;
    pub_child.y = 40;

    let mut int_topic = CanvasNode::new("int-topic", "内部评审草稿_INT_101");
    int_topic.parent_id = Some("pub-root".into());
    int_topic.visibility = Visibility::Internal;

    // 声明为 Public，但父节点是 Internal -> 继承为 Internal
    let mut int_child = CanvasNode::new("int-child", "内部利润测算_INT_202");
    int_child.parent_id = Some("int-topic".into());
    int_child.visibility = Visibility::Public;

    let mut priv_root = CanvasNode::new("priv-root", "绝密投标底价");
    priv_root.parent_id = Some("pub-root".into());
    priv_root.visibility = Visibility::Private;
    priv_root.internal_notes = Some("TOKEN_SECRET_9981".into());
    priv_root.source_path = Some("C:\\Confidential\\bid.xlsx".into());

    // 声明为 Public，但父节点是 Private -> 继承为 Private
    let mut priv_child = CanvasNode::new("priv-child", "底价分项表_SECRET_CHILD_7742");
    priv_child.parent_id = Some("priv-root".into());
    priv_child.visibility = Visibility::Public;

    // 孙节点声明为 Public -> 同样必须继承为 Private
    let mut priv_grand = CanvasNode::new("priv-grand", "供应商返点_SECRET_GRAND_3319");
    priv_grand.parent_id = Some("priv-child".into());
    priv_grand.visibility = Visibility::Public;

    let edges = vec![
        CanvasEdge {
            id: "e-pub".into(),
            from_id: "pub-root".into(),
            to_id: "pub-child".into(),
            label: Some("配套图纸".into()),
            kind: "hierarchy".into(),
        },
        CanvasEdge {
            id: "e-priv".into(),
            from_id: "priv-root".into(),
            to_id: "priv-child".into(),
            label: Some("TOKEN_SECRET_9981".into()),
            kind: "hierarchy".into(),
        },
    ];

    (
        vec![
            pub_root, pub_child, int_topic, int_child, priv_root, priv_child, priv_grand,
        ],
        edges,
    )
}

#[test]
fn e07_cross_entry_private_isolation_regression() {
    let (nodes, edges) = build_clean_graph();

    // 1. E01：验证向下继承不可放宽
    let eff = resolve_effective_visibility(&nodes);
    assert_eq!(eff["int-child"].effective, Visibility::Internal);
    assert!(eff["int-child"].inherited);
    assert_eq!(eff["priv-child"].effective, Visibility::Private);
    assert!(eff["priv-child"].inherited);
    assert_eq!(eff["priv-grand"].effective, Visibility::Private);
    assert!(eff["priv-grand"].inherited);

    // 2. E02：全屏演示模式（即使自定义顺序试图点名私密与内部节点）
    let deck = build_presentation_deck(
        &nodes,
        &[
            "priv-grand".into(),
            "priv-root".into(),
            "int-child".into(),
            "pub-child".into(),
            "pub-root".into(),
        ],
        false,
    );
    assert_eq!(deck.excluded_private_count, 3);
    assert_eq!(deck.excluded_internal_count, 2);
    assert!(deck.stripped_paths);
    assert!(deck.stripped_internal_notes);
    assert_eq!(
        deck.slides
            .iter()
            .map(|s| s.node_id.as_str())
            .collect::<Vec<_>>(),
        vec!["pub-child", "pub-root"]
    );
    assert_zero_leak(&serde_json::to_string(&deck).unwrap(), "E02-演示模式");

    // 3. E03：画布四种格式导出（SVG / HTML / Markdown / .fwcanvas）
    let dir = tempfile::tempdir().unwrap();
    let formats = [
        (CanvasExportFormat::Svg, "review.svg", "E03-SVG"),
        (CanvasExportFormat::Html, "review.html", "E03-HTML"),
        (CanvasExportFormat::Markdown, "review.md", "E03-Markdown"),
        (
            CanvasExportFormat::NativeFwCanvas,
            "review.fwcanvas",
            "E03-FwCanvas",
        ),
    ];

    for (fmt, filename, label) in formats {
        let res = export_canvas_exclusive(
            &nodes,
            &edges,
            fmt,
            &ExportScope::Full,
            DisplayMode::Presentation,
            dir.path(),
            filename,
        )
        .unwrap();
        assert_eq!(res.excluded_private_count, 3);
        assert_eq!(res.excluded_internal_count, 2);
        assert!(res.stripped_paths);

        let content = fs::read_to_string(dir.path().join(filename)).unwrap();
        assert!(content.contains("建筑方案对外汇报"));
        assert!(content.contains("平面布局总图"));
        assert_zero_leak(&content, label);

        if fmt == CanvasExportFormat::Html {
            assert!(content.contains("Content-Security-Policy"));
            assert!(!content.contains("http://"));
            assert!(!content.contains("https://"));
        }
        if fmt == CanvasExportFormat::NativeFwCanvas {
            let doc = import_fwcanvas_json(content.as_bytes()).unwrap();
            assert_eq!(doc.nodes.len(), 2);
            assert_eq!(doc.edges.len(), 1);
        }
    }

    // 4. E04：画布模板提取与导出
    let canvas_tpl = extract_canvas_template("建筑汇报画布模板", &nodes, &edges).unwrap();
    let canvas_tpl_json = String::from_utf8(export_template_json(&canvas_tpl).unwrap()).unwrap();
    assert_zero_leak(&canvas_tpl_json, "E04-画布模板");
    let imported_canvas = import_template_json(canvas_tpl_json.as_bytes()).unwrap();
    assert!(!imported_canvas.rules_executed);
    assert_eq!(
        imported_canvas
            .package
            .canvas_skeleton
            .as_ref()
            .unwrap()
            .nodes
            .len(),
        2
    );

    // 5. E06：项目模板提取、导出与导入（含联系方式、金额、自动规则、私密目录）
    let source = ProjectTemplateSource {
        name: "建筑方案完整项目模板".into(),
        directories: vec![
            ProjectDirectoryInput {
                relative_path: "01-对外图纸".into(),
                visibility: Visibility::Public,
            },
            ProjectDirectoryInput {
                relative_path: "99-绝密投标底价".into(),
                visibility: Visibility::Private,
            },
        ],
        stages: vec![TemplateStage {
            name: "方案汇报".into(),
            order: 1,
            color: Some("#0f766e".into()),
        }],
        fields: vec![
            ProjectFieldInput {
                key: "budget".into(),
                label: "合同总价".into(),
                field_type: "currency".into(),
                required: true,
                sensitive: true,
                value: Some("¥8,880,000".into()),
                options: vec![],
            },
            ProjectFieldInput {
                key: "owner_contact".into(),
                label: "财务联系方式".into(),
                field_type: "contact".into(),
                required: false,
                sensitive: true,
                value: Some("13912345678 / cfo@secret-client.example".into()),
                options: vec![],
            },
        ],
        canvas_nodes: nodes.clone(),
        canvas_edges: edges.clone(),
        todos: vec![
            ProjectTodoInput {
                title: "提交 13912345678 审核 /Users/secret-client/Vault/floorplan.dwg".into(),
                stage: Some("方案汇报".into()),
                priority: "high".into(),
                visibility: Visibility::Public,
                linked_file_path: Some("/Users/secret-client/Vault/floorplan.dwg".into()),
                assignee_contact: Some("cfo@secret-client.example".into()),
            },
            ProjectTodoInput {
                title: "绝密投标底价终审".into(),
                stage: Some("方案汇报".into()),
                priority: "high".into(),
                visibility: Visibility::Private,
                linked_file_path: Some("C:\\Confidential\\bid.xlsx".into()),
                assignee_contact: None,
            },
        ],
        rules: vec![ProjectRuleInput {
            id: "auto-rule-1".into(),
            name: "整理 /Users/secret-client/Vault/ 图纸".into(),
            condition_expr: "ext=dwg".into(),
            action_kind: "tag".into(),
            auto_execute: true,
        }],
        external_references: vec![ProjectReferenceInput {
            kind: "review".into(),
            label: "绝密投标底价复核".into(),
            visibility: Visibility::Private,
            source_path: Some("C:\\Confidential\\bid.xlsx".into()),
        }],
    };

    let proj_tpl = extract_project_template(&source).unwrap();
    let proj_tpl_json = String::from_utf8(export_template_json(&proj_tpl).unwrap()).unwrap();
    assert_zero_leak(&proj_tpl_json, "E06-项目模板");
    let imported_proj = import_template_json(proj_tpl_json.as_bytes()).unwrap();
    assert!(!imported_proj.rules_executed);
    assert!(imported_proj
        .package
        .rule_structures
        .iter()
        .all(|r| !r.auto_execute));
}

#[test]
fn e07_blocks_multi_hop_reference_chain_and_revocation_across_entries() {
    let (mut nodes, edges) = build_clean_graph();

    // 构造多跳跨节点引用链：pub-leaker -> pub-bridge -> priv-grand（继承私密孙节点）
    let mut bridge = CanvasNode::new("pub-bridge", "中转节点");
    bridge.references.push("priv-grand".into());

    let mut leaker = CanvasNode::new("pub-leaker", "企图越权引用的公开节点");
    leaker.references.push("pub-bridge".into());

    nodes.push(bridge);
    nodes.push(leaker);

    // 1. E01 预检阻断
    let preflight = preflight_canvas_visibility(
        &nodes,
        &edges,
        Some(&["pub-leaker".into()]),
        &OutputPolicy::default(),
        false,
    );
    assert!(!preflight.check.allowed);
    assert_eq!(
        preflight.check.blocked_reasons,
        [REASON_PRIVATE_REFERENCE_LEAK]
    );

    // 2. E02 演示模式拒绝将 pub-leaker 与 pub-bridge 纳入幻灯片
    let deck = build_presentation_deck(&nodes, &["pub-leaker".into(), "pub-bridge".into()], false);
    assert!(deck
        .blocked_reasons
        .iter()
        .any(|r| r == REASON_PRIVATE_REFERENCE_LEAK));
    assert!(deck
        .slides
        .iter()
        .all(|s| s.node_id != "pub-leaker" && s.node_id != "pub-bridge"));
    assert_zero_leak(&serde_json::to_string(&deck).unwrap(), "E02-多跳阻断");

    // 3. E03 所有导出格式全部阻断且零文件写入
    let dir = tempfile::tempdir().unwrap();
    for (fmt, name) in [
        (CanvasExportFormat::Svg, "leak.svg"),
        (CanvasExportFormat::Html, "leak.html"),
        (CanvasExportFormat::Markdown, "leak.md"),
        (CanvasExportFormat::NativeFwCanvas, "leak.fwcanvas"),
    ] {
        let err = export_canvas_exclusive(
            &nodes,
            &edges,
            fmt,
            &ExportScope::Full,
            DisplayMode::Presentation,
            dir.path(),
            name,
        )
        .unwrap_err();
        assert_eq!(err, ProjectError::ReadOnly);
        assert!(!dir.path().join(name).exists());
    }

    // 4. 预演后撤权必须立即停止导出
    let (mut revoked_nodes, clean_edges) = build_clean_graph();
    revoked_nodes[0].authorized = false;
    let rev_preflight = preflight_canvas_visibility(
        &revoked_nodes,
        &clean_edges,
        None,
        &OutputPolicy::default(),
        false,
    );
    assert!(!rev_preflight.check.allowed);
    assert!(rev_preflight
        .check
        .blocked_reasons
        .iter()
        .any(|r| r == REASON_REVOKED_OR_UNKNOWN_SOURCE));

    let err = export_canvas_exclusive(
        &revoked_nodes,
        &clean_edges,
        CanvasExportFormat::Html,
        &ExportScope::Full,
        DisplayMode::Presentation,
        dir.path(),
        "revoked.html",
    )
    .unwrap_err();
    assert_eq!(err, ProjectError::ReadOnly);
    assert!(!dir.path().join("revoked.html").exists());
}
