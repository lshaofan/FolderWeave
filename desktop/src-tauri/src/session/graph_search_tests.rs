use super::*;
use serde_json::{json, Value};
use tempfile::tempdir;
use weave_app::graph::Graph;

fn open(h: &Desktop, s: &str, root: &Path) -> Page {
    h.selected(s, h.begin(s).unwrap(), Some(root))
        .unwrap()
        .unwrap()
}
fn create(h: &Desktop, s: &str, c: &str) -> String {
    h.project_save(s, c, "资料", StorageHint::Project, false)
        .unwrap();
    let v = h.overview_current(s, c).unwrap();
    h.overview_create(s, c, &v.revision, "独立图", None)
        .unwrap()
        .canvases[0]
        .id
        .clone()
}
fn apply(h: &Desktop, s: &str, c: &str, id: &str, rev: &str, edit: Value) -> Result<Graph> {
    h.graph_apply(
        s,
        c,
        id,
        rev,
        None,
        serde_json::from_value(edit).unwrap(),
        || {},
    )?
    .ok_or(WorkspaceError::StaleRevision.into())
}
fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../../tests/graph-search-v1.json")).unwrap()
}

#[test]
fn graph_search_smart_nodes_resolve_in_the_active_space_without_copying_queries() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let initial = h.current().unwrap();
    let s = &initial.session;
    let c = &open(&h, s, root.path()).cursor;
    let id = &create(&h, s, c);
    let initial_graph = h.graph_current(s, c, id).unwrap();
    let graph = apply(
        &h,
        s,
        c,
        id,
        &initial_graph.revision,
        json!({"op":"branch","label":"交付清单"}),
    )
    .unwrap();
    let mut edit = fixture()["smart"].clone();
    edit["parent"] = json!(graph.nodes[0].id);
    assert!(apply(&h, s, c, id, &graph.revision, edit.clone()).is_err());
    let saved=h.smart_apply(s,serde_json::from_value(json!({"action":"create","revision":"0","name":"本机智能收藏","query":"ext:txt 合成条件"})).unwrap()).unwrap();
    let smart_id = &saved.folders[0].id;
    edit["id"] = json!(smart_id);
    let graph = apply(&h, s, c, id, &graph.revision, edit).unwrap();
    let smart = &graph.nodes[1].id;
    assert_eq!(json!(graph.nodes[1])["smartId"], *smart_id);
    assert_eq!(graph.nodes[1].label.as_deref(), Some("本机智能收藏"));
    assert!(apply(
        &h,
        s,
        c,
        id,
        &graph.revision,
        json!({"op":"rename","id":smart,"label":"缓存名称"})
    )
    .is_err());
    let edge = &graph.edges[0];
    apply(&h,s,c,id,&graph.revision,json!({"op":"revise","id":edge.id,"from":edge.from,"to":edge.to,"kind":"reference","style":{"label":"私密反链"}})).unwrap();
    let db = std::fs::read(root.path().join(".folderweave/project.db")).unwrap();
    for secret in ["本机智能收藏", "合成条件"] {
        assert!(!db.windows(secret.len()).any(|b| b == secret.as_bytes()));
    }
    h.smart_apply(s,serde_json::from_value(json!({"action":"update","id":smart_id,"revision":"1","name":"新智能收藏","query":"ext:png"})).unwrap()).unwrap();
    assert_eq!(
        h.graph_current(s, c, id).unwrap().nodes[1].label.as_deref(),
        Some("新智能收藏")
    );
    let other = h.change(|store| store.create(s, "新空间")).unwrap();
    let read = |session: &str| {
        let c = &open(&h, session, root.path()).cursor;
        let hidden = h.graph_current(session, c, id).unwrap();
        assert_eq!(json!(hidden.nodes[1])["state"], "unavailable");
        assert!(!json!(hidden).to_string().contains("私密反链"));
        assert!(!json!(hidden).to_string().contains(smart_id));
    };
    read(&other.session);
    let back = h
        .change(|store| store.switch(&other.session, &initial.active_id))
        .unwrap();
    h.smart_apply(
        &back.session,
        serde_json::from_value(json!({"action":"remove","id":smart_id,"revision":"2"})).unwrap(),
    )
    .unwrap();
    read(&back.session);
}

fn query(
    h: &Desktop,
    s: &str,
    q: &str,
    backlinks: Option<Value>,
    exact: Option<Value>,
) -> Result<Value> {
    Ok(json!(h.graph_search(
        s,
        q,
        backlinks.map(|v| serde_json::from_value(v).unwrap()),
        exact.map(|v| serde_json::from_value(v).unwrap()),
        None,
        None
    )?))
}

#[test]
fn graph_search_v1_finds_current_topics_nodes_and_edges_then_rejects_stale_navigation() {
    let home = tempdir().unwrap();
    let docs = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let p = open(&h, s, docs.path());
    let c = &p.cursor;
    let canvas = &create(&h, s, c);
    let g = h.graph_current(s, c, canvas).unwrap();
    let g = apply(
        &h,
        s,
        c,
        canvas,
        &g.revision,
        json!({"op":"branch","label":"交付清单"}),
    )
    .unwrap();
    let n = &g.nodes[0].id;
    let mut wire = fixture();
    for key in ["exact", "backlinks"] {
        wire[key]["tabId"] = json!(p.tab_id);
        wire[key]["canvasId"] = json!(canvas);
        wire[key]["revision"] = json!(g.revision);
        wire[key]["nodeId"] = json!(n);
    }
    for key in ["tabId", "canvasId", "revision", "nodeId"] {
        wire["result"]["hits"][0][key] = wire["exact"][key].clone()
    }
    assert_eq!(query(&h, s, "交付", None, None).unwrap(), wire["result"]);
    assert_eq!(
        query(&h, s, "", None, Some(wire["exact"].clone())).unwrap(),
        wire["result"]
    );
    let g = apply(
        &h,
        s,
        c,
        canvas,
        &g.revision,
        json!({"op":"capture","format":"code","content":"Synthetic code","parent":n}),
    )
    .unwrap();
    let e = &g.edges[0];
    let g=apply(&h,s,c,canvas,&g.revision,json!({"op":"revise","id":e.id,"from":e.from,"to":e.to,"kind":"reference","style":{"label":"审阅关系"}})).unwrap();
    assert_eq!(
        query(&h, s, "", None, None).unwrap()["hits"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        query(&h, s, "syNTHETIC", None, None).unwrap()["hits"][0]["kind"],
        "node"
    );
    let edge = query(&h, s, "审阅", None, None).unwrap()["hits"][0].clone();
    assert_eq!(edge["edgeId"], e.id);
    assert_eq!(
        query(&h, s, "", None, Some(wire["exact"].clone())).unwrap()["hits"],
        json!([])
    );
    let origin =
        json!({"tabId":p.tab_id,"canvasId":canvas,"revision":g.revision,"nodeId":g.nodes[1].id});
    assert_eq!(
        query(&h, s, "", Some(origin.clone()), None).unwrap()["hits"][0],
        edge
    );
    apply(&h, s, c, canvas, &g.revision, json!({"op":"remove","id":n})).unwrap();
    assert_eq!(query(&h, s, "审阅", None, None).unwrap()["hits"], json!([]));
    assert!(query(&h, s, "", Some(origin), None).is_err());
}

#[test]
fn graph_search_wakes_on_external_replacement_and_matches_only_identical_authorized_sources() {
    use std::{sync::mpsc, time::Duration};
    let home = tempdir().unwrap();
    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    let source = tempdir().unwrap();
    let copy = tempdir().unwrap();
    let name = "合成反链.txt";
    for root in [&source, &copy] {
        std::fs::write(root.path().join(name), "同内容").unwrap();
    }
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let owner = open(&host, s, a.path());
    let other = open(&host, s, b.path());
    let src = open(&host, s, source.path());
    let alias = open(&host, s, copy.path());
    let c1 = create(&host, s, &owner.cursor);
    let c2 = create(&host, s, &other.cursor);
    let attach = |owner: &Page, canvas: &str, src: &Page| {
        let before = host.graph_current(s, &owner.cursor, canvas).unwrap();
        let entries = host
            .graph_targets(s, &owner.cursor, canvas, &src.tab_id)
            .unwrap();
        let id = &entries
            .targets
            .iter()
            .find(|t| t.path == [name])
            .unwrap()
            .id;
        apply(
            &host,
            s,
            &owner.cursor,
            canvas,
            &before.revision,
            json!({"op":"capture","format":"file","content":id}),
        )
        .unwrap()
    };
    let first = attach(&owner, &c1, &src);
    let second = attach(&other, &c2, &src);
    attach(&other, &c2, &alias);
    let origin = json!({"tabId":owner.tab_id,"canvasId":c1,"nodeId":first.nodes[0].id,"revision":first.revision});
    let (send, recv) = mpsc::channel();
    let sub = Uuid::new_v4();
    let matches = host
        .graph_search(
            s,
            "",
            Some(serde_json::from_value(origin.clone()).unwrap()),
            None,
            None,
            Some((
                sub,
                Arc::new(move || {
                    let _ = send.send(());
                }),
            )),
        )
        .unwrap();
    assert_eq!(matches.hits.len(), 1);
    assert_eq!(json!(matches.hits[0])["nodeId"], second.nodes[0].id);
    let label = host.detach(s, &other.cursor, None).unwrap();
    let peer = host.window(&label).unwrap();
    assert!(query(&peer, s, "", Some(origin.clone()), None).is_err());
    assert_eq!(
        query(&peer, s, name, None, None).unwrap()["hits"],
        json!([])
    );
    std::fs::rename(source.path().join(name), home.path().join("移走的原件")).unwrap();
    std::fs::write(source.path().join(name), "同内容").unwrap();
    recv.recv_timeout(Duration::from_secs(5)).unwrap();
    host.graph_search_cancel(s, sub).unwrap();
    assert!(query(&host, s, "", Some(origin.clone()), None).is_err());
    assert_eq!(
        query(&host, s, "", None, Some(origin)).unwrap()["hits"],
        json!([])
    );
    assert_eq!(
        query(&host, s, name, None, None).unwrap()["hits"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    host.close_tab(s, Some(&alias.cursor)).unwrap();
    assert_eq!(
        query(&host, s, name, None, None).unwrap()["hits"],
        json!([])
    );
}

#[test]
fn graph_search_exact_can_revalidate_a_node_beyond_the_first_256_results() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let mut view = h.inbox_current(s).unwrap();
    for i in 0..86 {
        view = h
            .inbox_apply(
                s,
                &view.revision,
                serde_json::from_value(
                    json!({"op":"capture","format":"text","content":format!("条目{i}")}),
                )
                .unwrap(),
                Arc::new(|| {}),
            )
            .unwrap();
    }
    let ids: Vec<_> = view.items.iter().map(|item| item.id.clone()).collect();
    let directories = [tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap()];
    let mut tail = None;
    for root in &directories {
        let page = open(&h, s, root.path());
        let canvas = create(&h, s, &page.cursor);
        let g = h.graph_current(s, &page.cursor, &canvas).unwrap();
        let attach = json!({"op":"reference","canvasId":canvas,"cursor":page.cursor,"ids":ids,"graphRevision":g.revision});
        view = h
            .inbox_apply(
                s,
                &view.revision,
                serde_json::from_value(attach).unwrap(),
                Arc::new(|| {}),
            )
            .unwrap();
        let g = h.graph_current(s, &page.cursor, &canvas).unwrap();
        tail = Some(
            json!({"tabId":page.tab_id,"canvasId":canvas,"nodeId":g.nodes.last().unwrap().id,"revision":g.revision}),
        );
        view = h
            .inbox_apply(
                s,
                &view.revision,
                serde_json::from_value(json!({"op":"restore","ids":ids})).unwrap(),
                Arc::new(|| {}),
            )
            .unwrap();
    }
    let results = query(&h, s, "条目", None, None).unwrap();
    assert_eq!(results["truncated"], true);
    assert_eq!(results["hits"].as_array().unwrap().len(), 256);
    let tail = tail.unwrap();
    assert!(!results["hits"]
        .as_array()
        .unwrap()
        .iter()
        .any(|hit| hit["nodeId"] == tail["nodeId"]));
    let resolved = query(&h, s, "", None, Some(tail.clone())).unwrap();
    assert_eq!(resolved["hits"][0]["nodeId"], tail["nodeId"]);
    assert_eq!(resolved["truncated"], false);
}

#[test]
fn graph_search_saved_projects_only_requested_live_topics_and_uses_current_labels() {
    let app = tempdir().unwrap();
    let docs = tempdir().unwrap();
    let h = Desktop::new(app.path().into());
    let s = &h.current().unwrap().session;
    let page = open(&h, s, docs.path());
    let c = &page.cursor;
    let canvas = &create(&h, s, c);
    let g = h.graph_current(s, c, canvas).unwrap();
    let g = apply(
        &h,
        s,
        c,
        canvas,
        &g.revision,
        json!({"op":"branch","label":"旧主题"}),
    )
    .unwrap();
    let target = json!({"tabId":page.tab_id,"canvasId":canvas,"nodeId":g.nodes[0].id});
    let saved = |items: Vec<Value>| {
        h.graph_search(
            s,
            "",
            None,
            None,
            Some(serde_json::from_value(json!(items)).unwrap()),
            None,
        )
    };
    let g = apply(
        &h,
        s,
        c,
        canvas,
        &g.revision,
        json!({"op":"rename","id":g.nodes[0].id,"label":"新主题"}),
    )
    .unwrap();
    let g = apply(
        &h,
        s,
        c,
        canvas,
        &g.revision,
        json!({"op":"branch","label":"未选中主题"}),
    )
    .unwrap();
    let g = apply(
        &h,
        s,
        c,
        canvas,
        &g.revision,
        json!({"op":"capture","format":"text","content":"非主题"}),
    )
    .unwrap();
    let mut other = target.clone();
    other["nodeId"] = json!(g.nodes[2].id);
    let result = saved(vec![target.clone(), other]).unwrap();
    assert_eq!(result.hits.len(), 1);
    assert_eq!(json!(result.hits[0])["label"], "新主题");
    assert_eq!(json!(result.hits[0])["revision"], g.revision);
    assert!(saved(vec![target.clone(); 257]).is_err());
    apply(
        &h,
        s,
        c,
        canvas,
        &g.revision,
        json!({"op":"remove","id":g.nodes[0].id}),
    )
    .unwrap();
    assert!(saved(vec![target]).unwrap().hits.is_empty());
}

#[test]
fn graph_search_ignores_an_already_offline_root_without_reusing_its_labels_or_references() {
    let app = tempdir().unwrap();
    let docs = tempdir().unwrap();
    let host = Desktop::new(app.path().into());
    let s = &host.current().unwrap().session;
    let open_root = |name: &str| {
        let dir = docs.path().join(name);
        std::fs::create_dir(&dir).unwrap();
        let tab = open(&host, s, &dir);
        let canvas = create(&host, s, &tab.cursor);
        (tab, canvas)
    };
    let (a, ca) = open_root("甲");
    let (b, cb) = open_root("乙");
    let (c, cc) = open_root("丙");
    let reference = |owner: &Page, canvas: &str, source: &Page, name: &str| {
        let g = host.graph_current(s, &owner.cursor, canvas).unwrap();
        let targets = host
            .graph_targets(s, &owner.cursor, canvas, &source.tab_id)
            .unwrap();
        let target = &targets
            .targets
            .iter()
            .find(|t| t.path == [name])
            .unwrap()
            .id;
        apply(
            &host,
            s,
            &owner.cursor,
            canvas,
            &g.revision,
            json!({"op":"capture","format":"file","content":target}),
        )
        .unwrap()
    };
    std::fs::write(docs.path().join("甲/仍可用.txt"), "合成一").unwrap();
    std::fs::write(docs.path().join("丙/失效来源.txt"), "合成二").unwrap();
    let a_graph = reference(&a, &ca, &a, "仍可用.txt");
    let b_graph = reference(&b, &cb, &a, "仍可用.txt");
    let b_graph_after = reference(&b, &cb, &c, "失效来源.txt");
    let c_graph = host.graph_current(s, &c.cursor, &cc).unwrap();
    apply(
        &host,
        s,
        &c.cursor,
        &cc,
        &c_graph.revision,
        json!({"op":"branch","label":"失效主题"}),
    )
    .unwrap();
    let active = json!({"tabId":a.tab_id,"canvasId":ca,"nodeId":a_graph.nodes[0].id,"revision":a_graph.revision});
    let unavailable = json!({"tabId":b.tab_id,"canvasId":cb,"nodeId":b_graph_after.nodes[1].id,"revision":b_graph_after.revision});
    assert_eq!(
        query(&host, s, "失效", None, None).unwrap()["hits"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    std::fs::rename(docs.path().join("丙"), docs.path().join("断开")).unwrap();
    let catalog = host.catalog(s, &a.cursor, None).unwrap().unwrap();
    let sub = Uuid::new_v4();
    let links = host
        .directory_links(
            s,
            &a.tab_id,
            &catalog.records[0].id,
            &catalog.revision,
            weave_app::first_save::graph::search::DirectoryKind::Backlinks,
            (sub, Arc::new(|| {})),
        )
        .unwrap();
    assert_eq!(links.hits.len(), 2);
    assert_eq!(json!(links.hits[0])["nodeId"], a_graph.nodes[0].id);
    assert_eq!(json!(links.hits[1])["nodeId"], b_graph.nodes[0].id);
    host.graph_search_cancel(s, sub).unwrap();
    let hits = query(&host, s, "仍可用", None, None).unwrap();
    assert_eq!(hits["hits"].as_array().unwrap().len(), 2);
    assert_eq!(
        query(&host, s, "失效", None, None).unwrap()["hits"],
        json!([])
    );
    assert_eq!(
        query(&host, s, "", Some(active.clone()), None).unwrap()["hits"][0]["nodeId"],
        b_graph.nodes[0].id
    );
    assert_eq!(
        query(&host, s, "", None, Some(active)).unwrap()["hits"][0]["label"],
        "仍可用.txt"
    );
    assert!(query(&host, s, "", Some(unavailable.clone()), None).is_err());
    assert_eq!(
        query(&host, s, "", None, Some(unavailable)).unwrap()["hits"],
        json!([])
    );
}

#[test]
fn directory_links_v1_matches_current_records_and_rejects_stale_or_unknown_sources() {
    use weave_app::first_save::graph::search::DirectoryKind;
    let mut wire: Value =
        serde_json::from_str(include_str!("../../../../tests/directory-links-v1.json")).unwrap();
    let home = tempdir().unwrap();
    let docs = tempdir().unwrap();
    let source = tempdir().unwrap();
    let alias = tempdir().unwrap();
    for root in [&source, &alias] {
        std::fs::write(root.path().join("样本.txt"), "同内容").unwrap();
    }
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let owner = open(&h, s, docs.path());
    let src = open(&h, s, source.path());
    let copy = open(&h, s, alias.path());
    let c = &owner.cursor;
    let canvas = &create(&h, s, c);
    let mut g = h.graph_current(s, c, canvas).unwrap();
    for root in [&src, &copy] {
        let file = &h.graph_targets(s, c, canvas, &root.tab_id).unwrap().targets[0];
        g = apply(
            &h,
            s,
            c,
            canvas,
            &g.revision,
            json!({"op":"add","kind":"fileReference","target":file.id}),
        )
        .unwrap();
    }
    let catalog = h.catalog(s, &src.cursor, None).unwrap().unwrap();
    let record = &catalog.records[0].id;
    wire["source"]["tabId"] = json!(src.tab_id);
    wire["source"]["recordId"] = json!(record);
    assert_eq!(json!(g.nodes[0])["source"], wire["source"]);
    let hit = &mut wire["result"]["hits"][0];
    hit["tabId"] = json!(owner.tab_id);
    hit["canvasId"] = json!(canvas);
    hit["revision"] = json!(g.revision);
    hit["nodeId"] = json!(g.nodes[0].id);
    let kind: DirectoryKind = serde_json::from_value(wire["request"]["kind"].clone()).unwrap();
    let sub = Uuid::parse_str(wire["request"]["subscriptionId"].as_str().unwrap()).unwrap();
    let read = |record_id: &str, revision: &str| {
        h.directory_links(
            s,
            &src.tab_id,
            record_id,
            revision,
            kind,
            (sub, Arc::new(|| {})),
        )
    };
    assert_eq!(json!(read(record, "0").unwrap_err()), wire["conflict"]);
    assert_eq!(
        json!(read("missing", &catalog.revision).unwrap_err()),
        wire["unavailable"]
    );
    assert_eq!(
        json!(read(record, &catalog.revision).unwrap()),
        wire["result"]
    );
    assert_eq!(
        json!(read(record, &catalog.revision).unwrap_err()),
        wire["conflict"]
    );
    h.graph_search_cancel(s, sub).unwrap();
    assert!(!source.path().join(".folderweave").exists());
    std::fs::rename(source.path().join("样本.txt"), home.path().join("移走")).unwrap();
    std::fs::write(source.path().join("样本.txt"), "同内容").unwrap();
    assert!(read(record, &catalog.revision).is_err());
    let fresh = h.catalog(s, &src.cursor, None).unwrap().unwrap();
    assert_eq!(
        json!(read(record, &fresh.revision).unwrap_err()),
        wire["unavailable"]
    );
    let replacement = fresh.records.iter().find(|r| r.id != *record).unwrap();
    assert_eq!(replacement.state, "review");
    assert_eq!(
        json!(read(&replacement.id, &fresh.revision).unwrap_err()),
        wire["unavailable"]
    );
    h.graph_search_cancel(s, sub).unwrap();
}

#[test]
fn directory_links_attachments_only_include_live_direct_children_and_can_be_revalidated() {
    use std::{sync::mpsc, time::Duration};
    let mut wire: Value =
        serde_json::from_str(include_str!("../../../../tests/directory-links-v1.json")).unwrap();
    let home = tempdir().unwrap();
    let docs = tempdir().unwrap();
    let src = tempdir().unwrap();
    let child = tempdir().unwrap();
    std::fs::create_dir(src.path().join("选中目录")).unwrap();
    std::fs::write(child.path().join("子文件.txt"), "合成原件").unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let owner = open(&h, s, docs.path());
    let source = open(&h, s, src.path());
    let other = open(&h, s, child.path());
    let c = &owner.cursor;
    let canvas = &create(&h, s, c);
    let folder = &h
        .graph_targets(s, c, canvas, &source.tab_id)
        .unwrap()
        .targets[0];
    let g = h.graph_current(s, c, canvas).unwrap();
    let mut g = apply(
        &h,
        s,
        c,
        canvas,
        &g.revision,
        json!({"op":"add","kind":"folder","target":folder.id}),
    )
    .unwrap();
    let parent = g.nodes[0].id.clone();
    for action in [
        json!({"op":"capture","format":"text","content":"收集内容\n不应返回的正文"}),
        json!({"op":"branch","label":"普通主题","parent":parent}),
        json!({"op":"capture","format":"text","content":"非直接子项"}),
        json!({"op":"capture","format":"text","content":"关联项"}),
    ] {
        g = apply(&h, s, c, canvas, &g.revision, action).unwrap();
    }
    for (kind, from, to) in [
        ("hierarchy", 0, 1),
        ("hierarchy", 2, 3),
        ("reference", 0, 4),
    ] {
        g = apply(
            &h,
            s,
            c,
            canvas,
            &g.revision,
            json!({"op":"connect","kind":kind,"from":g.nodes[from].id,"to":g.nodes[to].id}),
        )
        .unwrap();
    }
    let file = &h
        .graph_targets(s, c, canvas, &other.tab_id)
        .unwrap()
        .targets[0];
    g = apply(
        &h,
        s,
        c,
        canvas,
        &g.revision,
        json!({"op":"capture","format":"file","content":file.id}),
    )
    .unwrap();
    g = apply(
        &h,
        s,
        c,
        canvas,
        &g.revision,
        json!({"op":"connect","kind":"hierarchy","from":parent,"to":g.nodes[5].id}),
    )
    .unwrap();
    let catalog = h.catalog(s, &source.cursor, None).unwrap().unwrap();
    let (send, recv) = mpsc::channel();
    let sub = Uuid::new_v4();
    let read = |host: &Desktop| {
        let wake = send.clone();
        host.directory_links(
            s,
            &source.tab_id,
            &catalog.records[0].id,
            &catalog.revision,
            serde_json::from_str(r#""attachments""#).unwrap(),
            (
                sub,
                Arc::new(move || {
                    let _ = wake.send(());
                }),
            ),
        )
    };
    let initial = read(&h).unwrap();
    assert_eq!(initial.hits.len(), 2);
    assert_eq!(json!(initial.hits[1])["nodeId"], g.nodes[5].id);
    let exact = json!({"tabId":owner.tab_id,"canvasId":canvas,"revision":g.revision,"nodeId":g.nodes[5].id});
    assert_eq!(
        query(&h, s, "", None, Some(exact.clone())).unwrap()["hits"][0],
        json!(initial.hits[1])
    );
    h.close_tab(s, Some(&other.cursor)).unwrap();
    recv.recv_timeout(Duration::from_secs(5)).unwrap();
    h.graph_search_cancel(s, sub).unwrap();
    let hit = &mut wire["attachments"]["hits"][0];
    hit["tabId"] = json!(owner.tab_id);
    hit["canvasId"] = json!(canvas);
    hit["revision"] = json!(g.revision);
    hit["nodeId"] = json!(g.nodes[1].id);
    assert_eq!(json!(read(&h).unwrap()), wire["attachments"]);
    assert_eq!(
        query(&h, s, "", None, Some(exact)).unwrap()["hits"],
        json!([])
    );
    let peer = h.window(&h.detach(s, c, None).unwrap()).unwrap();
    assert!(read(&peer).is_err());
    h.graph_search_cancel(s, sub).unwrap();
}

#[test]
fn directory_links_withdraws_results_on_cross_window_rule_revocation() {
    use std::{sync::mpsc, time::Duration};
    let home = tempdir().unwrap();
    let docs = tempdir().unwrap();
    std::fs::write(docs.path().join("敏感.tmp"), "只测名称").unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let owner = open(&h, s, docs.path());
    let c = &owner.cursor;
    let canvas = &create(&h, s, c);
    let g = h.graph_current(s, c, canvas).unwrap();
    let options = h.graph_targets(s, c, canvas, &owner.tab_id).unwrap();
    let token = &options
        .targets
        .iter()
        .find(|t| t.path == ["敏感.tmp"])
        .unwrap()
        .id;
    let g = apply(
        &h,
        s,
        c,
        canvas,
        &g.revision,
        json!({"op":"add","kind":"file","target":token}),
    )
    .unwrap();
    let catalog = h.catalog(s, c, None).unwrap().unwrap();
    let reader = h.window(&h.detach(s, c, None).unwrap()).unwrap();
    let p = reader.initial(s).unwrap().unwrap().page;
    let sub = Uuid::new_v4();
    let (send, recv) = mpsc::channel();
    let read = || {
        let wake = send.clone();
        reader.directory_links(
            s,
            &p.tab_id,
            &catalog.records[0].id,
            &catalog.revision,
            weave_app::first_save::graph::search::DirectoryKind::Backlinks,
            (
                sub,
                Arc::new(move || {
                    let _ = wake.send(());
                }),
            ),
        )
    };
    assert_eq!(json!(read().unwrap().hits[0])["nodeId"], g.nodes[0].id);
    let rules = serde_json::from_value(json!({
        "version":1,"scope":"global","revision":h.ignore_current(s,c).unwrap().revision,
        "rules":[{"kind":"extension","value":"tmp"}],"followGit":true,"allowFile":false
    }))
    .unwrap();
    h.ignore_save(s, c, rules).unwrap();
    recv.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(read().is_err());
    let fresh = reader.navigate(s, &p.cursor, "refresh", None).unwrap();
    assert!(read().is_err());
    let redacted = reader.graph_current(s, &fresh.cursor, canvas).unwrap();
    assert_eq!(json!(redacted.nodes[0])["state"], "unavailable");
    assert!(json!(redacted.nodes[0]).get("source").is_none());
}
