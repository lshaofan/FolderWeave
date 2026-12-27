use super::super::tests::write_guard;
use super::*;
use serde_json::{from_value, json, Value};
use tempfile::tempdir;

fn fixture(h: &Desktop, s: &str) -> HubState {
    let st = h
        .hub_project_create(
            s,
            HubProjectCreateInput {
                name: "示例项目".into(),
                department: "委托方哨兵".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let card = |id: &str, title: &str, content: &str| json!({"id":id,"kind":"topic","title":title,"content":content});
    let meta=from_value(json!({
        "topics":[{"id":"rootA","name":"资料复核"},{"id":"rootB","name":"交付范围"},{"id":"rootC","name":"标题哨兵"}],
        "freeCards":[card("plan","计划管理","项目安排"),card("markup","校核 <strong>加急</strong> & 说明",""),
            card("other","交付清单","可见"),card("hidden","隐藏哨兵",""),
            card("private","后代哨兵",""),card("sensitive","联系人 138-0013-8000","/Users/never-send"),
            card("dept","委托方哨兵","")],
        "links":[{"id":"logic","fromKey":"card:plan","toKey":"card:markup","label":"校核后复查"},
            {"id":"private-link","fromKey":"card:other","toKey":"card:private","label":"关系哨兵"}],
        "nodeStyles":{"card:hidden":{"hidden":true},"card:plan":{"note":"批注哨兵"},
            "topic:rootC":{"visibility":"private"},"card:private":{"visibility":"internal"}}
    })).unwrap();
    h.hub_project_canvas_meta_save(s, &st.projects[0].id, meta, write_guard(&st, "meta"))
        .unwrap()
}
fn query(st: &HubState, scope: &str, keys: &[&str]) -> Value {
    json!({"spaceId":st.space_id,"projectId":st.projects[0].id,"expectedRevision":st.revision,"scope":scope,"keys":keys})
}
fn preview(h: &Desktop, s: &str, q: Value) -> Value {
    json!(h
        .hub_canvas_share_preview(s, from_value(q).unwrap())
        .unwrap())
}
#[test]
fn canvas_share_scopes_and_html_use_only_the_approved_public_projection() {
    let home = tempdir().unwrap();
    let out = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = fixture(&h, s);
    for (scope, keys, nodes, edges) in [
        ("all", vec![], 7, 1),
        ("branch", vec!["card:plan"], 1, 0),
        ("selection", vec!["card:plan", "card:other"], 2, 0),
    ] {
        let pv = preview(&h, s, query(&st, scope, &keys));
        assert_eq!(pv["canExport"], true);
        assert_eq!(pv["nodes"].as_array().unwrap().len(), nodes, "{pv}");
        assert_eq!(pv["links"].as_array().unwrap().len(), edges);
        assert!(!pv.to_string().contains("哨兵"));
        let dest = out.path().join(format!("{scope}.html"));
        let input = from_value(json!({"previewId":pv["previewId"]})).unwrap();
        let saved = h
            .hub_canvas_share_export_to(s, &input, &write_guard(&st, scope), &dest)
            .unwrap();
        assert!(saved.saved);
        let html = fs::read_to_string(&dest).unwrap();
        assert!(html.contains("项目安排"));
        assert_eq!(html.contains("交付清单"), scope != "branch");
        assert_eq!(html.contains("校核后复查"), edges == 1);
        assert_eq!(
            html.contains("&lt;strong&gt;加急&lt;/strong&gt;"),
            edges == 1
        );
        for value in [
            "哨兵",
            "<strong>加急",
            "138-0013",
            "/Users",
            "card:plan",
            "rootA",
            "private-link",
            &st.projects[0].id,
            &st.space_id,
        ] {
            assert!(!html.contains(value), "{value}");
        }
    }
}

use super::super::tests::events;

#[test]
fn directory_selection_rechecks_visible_names_and_fails_on_late_replacement() {
    let home = tempdir().unwrap();
    let source = tempdir().unwrap();
    let output = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let project = h
        .hub_project_create(
            s,
            HubProjectCreateInput {
                name: "案例".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let pid = &project.projects[0].id;
    let branch = source.path().join("提交");
    fs::create_dir(&branch).unwrap();
    fs::create_dir(source.path().join("排除")).unwrap();
    let leaf = branch.join("规格.txt");
    fs::write(&leaf, b"DO_NOT_READ").unwrap();
    fs::write(branch.join("未展开.txt"), b"x").unwrap();
    fs::write(source.path().join("排除/标题哨兵.txt"), b"x").unwrap();
    events::new_file(source.path().join("另支.txt"), b"other");
    let st = h
        .hub_project_link_folder_path(s, pid, source.path(), None)
        .unwrap();
    let f = &st.projects[0].folders[0].id;
    let key = |path: &str| format!("{f}::{path}");
    let meta=from_value(json!({"nodeStyles":{(key("排除")):{"visibility":"private"},(key("排除/标题哨兵.txt")):{"visibility":"public"}}})).unwrap();
    let st = h
        .hub_project_canvas_meta_save(s, pid, meta, write_guard(&st, "visibility"))
        .unwrap();
    let mut request = query(&st, "branch", &[&key("提交")]);
    request["visibleKeys"] = json!([
        key(""),
        key("提交"),
        key("提交/规格.txt"),
        key("排除"),
        key("排除/标题哨兵.txt"),
        key("另支.txt")
    ]);
    let pv = preview(&h, s, request.clone());
    assert_eq!(pv["nodes"].as_array().unwrap().len(), 2, "{pv}");
    assert_eq!(pv["nodes"][1]["parentId"], pv["nodes"][0]["id"]);
    assert_eq!(pv["nodes"][1]["title"], "规格.txt");
    assert!(!pv.to_string().contains("DO_NOT_READ"));
    request["scope"] = json!("selection");
    request["keys"] = json!([key("排除/标题哨兵.txt"), key("提交/规格.txt")]);
    let pv = preview(&h, s, request);
    assert_eq!(pv["nodes"].as_array().unwrap().len(), 1);
    assert!(!pv.to_string().contains("标题哨兵"));
    let input = from_value(json!({"previewId":pv["previewId"]})).unwrap();
    fs::rename(&leaf, branch.join("移出.txt")).unwrap();
    events::new_file(&leaf, b"DO_NOT_READ");
    let dest = output.path().join("画布.html");
    assert!(h
        .hub_canvas_share_export_to(s, &input, &write_guard(&st, "publish"), &dest)
        .is_err());
    assert_eq!(fs::read_dir(output.path()).unwrap().count(), 0);
}

#[test]
fn topic_reference_exports_only_verified_title_under_current_visibility() {
    let home = tempdir().unwrap();
    let source = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h
        .hub_project_create(
            s,
            HubProjectCreateInput {
                name: "案例".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let pid = &st.projects[0].id;
    events::new_file(source.path().join("合同.txt"), b"BODY_SENTINEL");
    let st = h
        .hub_project_link_folder_path(s, pid, source.path(), None)
        .unwrap();
    let folder = &st.projects[0].folders[0].id;
    let t=h.hub_target_resolve(s,from_value(json!({"spaceId":st.space_id,"projectId":pid,"folderId":folder,"expectedRevision":st.revision,"kind":"file","selector":{"by":"entry","relPath":["合同.txt"]}})).unwrap()).unwrap();
    let meta=from_value(json!({"topics":[{"id":"a","name":"公开主题","itemKeys":["旧件哨兵"]}],
        "freeCards":[{"id":"ref","kind":"reference","topicKey":"topic:a","reference":{"spaceId":st.space_id,"projectId":pid,"folderId":folder,"kind":"file","stableId":t.stable_id,"catalogRevision":t.catalog_revision}}]
    })).unwrap();
    let st = h
        .hub_project_canvas_meta_save(s, pid, meta, write_guard(&st, "bind"))
        .unwrap();
    let pv = preview(&h, s, query(&st, "branch", &["topic:a"]));
    assert_eq!(pv["nodes"][1]["title"], "合同.txt", "{pv}");
    assert_eq!(pv["nodes"][1]["parentId"], pv["nodes"][0]["id"]);
    for text in ["BODY_SENTINEL", "旧件哨兵", &t.stable_id, folder] {
        assert!(!pv.to_string().contains(text))
    }
    let mut meta = st.projects[0].canvas_meta.clone();
    meta.node_styles.insert(
        format!("{folder}::合同.txt"),
        HubCanvasNodeMeta {
            visibility: Some(Visibility::Internal),
            ..Default::default()
        },
    );
    let st = h
        .hub_project_canvas_meta_save(s, pid, meta, write_guard(&st, "restrict"))
        .unwrap();
    let pv = preview(&h, s, query(&st, "selection", &["card:ref"]));
    assert!(!pv.to_string().contains("合同.txt"));
    assert_eq!(pv["canExport"], false);
}

#[test]
fn single_offline_document_escapes_markup_and_has_only_fixed_local_controls() {
    let home = tempdir().unwrap();
    let out = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = fixture(&h, s);
    let mut meta = st.projects[0].canvas_meta.clone();
    meta.free_cards[1].title = "</script><script>alert('注入')</script>".into();
    let st = h
        .hub_project_canvas_meta_save(s, &st.projects[0].id, meta, write_guard(&st, "edit"))
        .unwrap();
    let pv = preview(&h, s, query(&st, "all", &[]));
    assert!(pv.to_string().contains("alert"));
    let input = from_value(json!({"previewId":pv["previewId"]})).unwrap();
    let guard = write_guard(&st, "publish");
    let dest = out.path().join("复核.html");
    let saved = h
        .hub_canvas_share_export_to(s, &input, &guard, &dest)
        .unwrap();
    let html = fs::read_to_string(&dest).unwrap();
    assert!(html.contains("&lt;/script&gt;&lt;script&gt;alert"));
    for required in [
        "Content-Security-Policy",
        "default-src 'none'",
        "script-src 'sha256-",
        "搜索",
        "展开",
        "缩小",
        "放大",
        "演示",
        "下一支",
    ] {
        assert!(html.contains(required), "{required}")
    }
    for unsafe_api in [
        "http:",
        "https:",
        "file:",
        "src=",
        "fetch(",
        "XMLHttpRequest",
        ".innerHTML",
        "eval(",
        "alert('注入')",
    ] {
        assert!(!html.contains(unsafe_api), "{unsafe_api}")
    }
    assert_eq!(html.matches("<script>").count(), 1);
    let replay = out.path().join("不可重复.html");
    assert_eq!(
        h.hub_canvas_share_export_to(s, &input, &guard, &replay)
            .unwrap(),
        saved
    );
    assert!(!replay.exists());
}

#[test]
fn mask_and_exclusion_remove_relations_notes_and_sensitive_values() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = fixture(&h, s);
    let mut q = query(&st, "all", &[]);
    q["maskKeys"] = json!(["card:plan"]);
    q["excludeKeys"] = json!(["card:other"]);
    let pv = preview(&h, s, q);
    assert!(!pv.to_string().contains("交付清单"));
    assert!(!pv.to_string().contains("计划管理"));
    assert!(!pv.to_string().contains("校核后复查"));
    assert!(pv["exclusions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["reason"] == "note" && e["count"] == 1));
}

#[test]
fn stable_visibility_alone_survives_restart_and_locks_descendants_and_references() {
    let home = tempdir().unwrap();
    let source = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h
        .hub_project_create(
            s,
            HubProjectCreateInput {
                name: "案例".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let pid = &st.projects[0].id;
    fs::create_dir(source.path().join("子目录")).unwrap();
    events::new_file(source.path().join("子目录/附件.txt"), b"untouched");
    let st = h
        .hub_project_link_folder_path(s, pid, source.path(), None)
        .unwrap();
    let folder = &st.projects[0].folders[0].id;
    let resolve = |kind: &str, path: Vec<&str>| {
        let t=h.hub_target_resolve(s,from_value(json!({"spaceId":st.space_id,"projectId":pid,"folderId":folder,"expectedRevision":st.revision,"kind":kind,"selector":{"by":"entry","relPath":path}})).unwrap()).unwrap();
        json!({"spaceId":st.space_id,"projectId":pid,"folderId":folder,"kind":kind,"stableId":t.stable_id,"catalogRevision":t.catalog_revision})
    };
    let file = resolve("file", vec!["子目录", "附件.txt"]);
    let dir = resolve("folder", vec!["子目录"]);
    let key = format!("target:{}", dir["stableId"].as_str().unwrap());
    let meta = json!({"topics":[{"id":"one","name":"主题一"}],
        "freeCards":[{"kind":"reference","id":"p","topicKey":"topic:one","reference":file}],
        "nodeStyles":{(&key):{"target":dir,"visibility":"private"}}});
    let mut stale = meta.clone();
    stale["nodeStyles"][&key]["target"]["catalogRevision"] = json!("stale");
    assert!(h
        .hub_project_canvas_meta_save(
            s,
            pid,
            from_value(stale).unwrap(),
            write_guard(&st, "stale")
        )
        .is_err());
    let saved = h
        .hub_project_canvas_meta_save(
            s,
            pid,
            from_value(meta).unwrap(),
            write_guard(&st, "restrict"),
        )
        .unwrap();
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let reopened = h.hub_state_read(s).unwrap();
    assert_eq!(reopened.revision, saved.revision);
    assert_eq!(
        json!(reopened.projects[0].canvas_meta)["nodeStyles"][&key]["visibility"],
        "private"
    );
    let mut q = query(&reopened, "all", &[]);
    q["visibleKeys"] = json!([format!("{folder}::子目录/附件.txt")]);
    let pv = preview(&h, s, q);
    assert_eq!(pv["nodes"].as_array().unwrap().len(), 1, "{pv}");
    assert!(!pv.to_string().contains("附件.txt"));
    assert_eq!(
        fs::read(source.path().join("子目录/附件.txt")).unwrap(),
        b"untouched"
    );
}

#[test]
fn automatic_mask_hides_the_endpoints_relationship_and_private_echoes() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = fixture(&h, s);
    let mut meta = st.projects[0].canvas_meta.clone();
    meta.free_cards[0].content = "报价 ￥12,345".into();
    meta.free_cards[2].content = "关联 后代哨兵".into();
    let st = h
        .hub_project_canvas_meta_save(s, &st.projects[0].id, meta, write_guard(&st, "edit"))
        .unwrap();
    let pv = preview(&h, s, query(&st, "all", &[]));
    assert_eq!(pv["links"], json!([]));
    assert!(!pv.to_string().contains("后代哨兵"));
}

#[test]
fn private_reference_and_temporary_masks_cannot_be_bypassed_by_another_instance() {
    let home = tempdir().unwrap();
    let source = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h
        .hub_project_create(
            s,
            HubProjectCreateInput {
                name: "合成".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let pid = &st.projects[0].id;
    events::new_file(source.path().join("合同.txt"), b"not exported");
    let st = h
        .hub_project_link_folder_path(s, pid, source.path(), None)
        .unwrap();
    let folder = &st.projects[0].folders[0].id;
    let t=h.hub_target_resolve(s,from_value(json!({"spaceId":st.space_id,"projectId":pid,"folderId":folder,"expectedRevision":st.revision,"kind":"file","selector":{"by":"entry","relPath":["合同.txt"]}})).unwrap()).unwrap();
    let endpoint = json!({"spaceId":st.space_id,"projectId":pid,"folderId":folder,"kind":"file","stableId":t.stable_id,"catalogRevision":t.catalog_revision});
    let meta = from_value(
        json!({"topics":[{"id":"a","name":"甲"},{"id":"b","name":"乙"}],
            "freeCards":[{"id":"a1","kind":"reference","topicKey":"topic:a","reference":endpoint},
                         {"id":"b1","kind":"reference","topicKey":"topic:b","reference":endpoint}]
        }),
    )
    .unwrap();
    let st = h
        .hub_project_canvas_meta_save(s, pid, meta, write_guard(&st, "bind"))
        .unwrap();
    let mut q = query(&st, "all", &[]);
    q["visibleKeys"] = json!([format!("{folder}::合同.txt")]);
    q["maskKeys"] = json!(["card:a1"]);
    let pv = preview(&h, s, q.clone());
    assert_eq!(
        pv["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|n| n["masked"] == true)
            .count(),
        3
    );
    q["maskKeys"] = q["visibleKeys"].clone();
    let pv = preview(&h, s, q.clone());
    assert_eq!(
        pv["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|n| n["masked"] == true)
            .count(),
        3
    );
    let mut narrow = query(&st, "branch", &["topic:b"]);
    narrow["maskKeys"] = q["maskKeys"].clone();
    assert_eq!(preview(&h, s, narrow)["nodes"][1]["masked"], true);
    let mut meta = st.projects[0].canvas_meta.clone();
    meta.node_styles.insert(
        "topic:a".into(),
        HubCanvasNodeMeta {
            visibility: Some(Visibility::Private),
            ..Default::default()
        },
    );
    let st = h
        .hub_project_canvas_meta_save(s, pid, meta, write_guard(&st, "restrict"))
        .unwrap();
    let pv = preview(&h, s, query(&st, "branch", &["topic:b"]));
    assert!(!pv.to_string().contains("合同.txt"));
    assert_eq!(pv["nodes"].as_array().unwrap().len(), 1);
}

#[test]
fn restricted_cards_are_not_in_exchanges_or_templates_or_overwritten_on_return() {
    let home = tempdir().unwrap();
    let out = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = fixture(&h, s);
    h.hub_package_export_to(s, out.path(), &HubPackageExportOptions::default())
        .unwrap();
    let package = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let file = package.join("data.json");
    let text = fs::read_to_string(&file).unwrap();
    for secret in ["后代哨兵", "关系哨兵", "标题哨兵"] {
        assert!(!text.contains(secret), "{secret}")
    }
    assert!(text.contains("计划管理"));
    let mut doc: Value = serde_json::from_str(&text).unwrap();
    doc["projects"][0]["name"] = json!("他处改名");
    doc["projects"][0]["updatedAt"] = json!(st.projects[0].updated_at + 10000);
    let data = serde_json::to_vec(&doc).unwrap();
    let path = package.join("folderweave-package.json");
    let mut manifest: HubPackageManifest =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest.data_sha256 = weave_app::sha256_hex(&data);
    fs::write(file, &data).unwrap();
    fs::write(path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    h.hub_package_import_from(s, &package, None).unwrap();
    let returned = h.hub_state_read(s).unwrap();
    assert_eq!(returned.projects[0].name, "他处改名");
    assert_eq!(returned.projects[0].canvas_meta, st.projects[0].canvas_meta);
    let summary = json!(h
        .hub_project_template_prepare(
            s,
            from_value(json!({
                "spaceId":st.space_id,"expectedRevision":returned.revision,
                "source":{"kind":"project","projectId":st.projects[0].id,"name":"设计流程"}
            }))
            .unwrap()
        )
        .unwrap());
    for secret in ["后代哨兵", "关系哨兵", "标题哨兵"] {
        assert!(!summary.to_string().contains(secret), "{secret}")
    }
    assert!(summary.to_string().contains("计划管理"));
}

mod boundaries;
