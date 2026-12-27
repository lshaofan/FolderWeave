use super::*;
use serde_json::{json, Value};
use tempfile::tempdir;
use weave_app::inbox::{Edit, View};

fn apply(h: &Desktop, session: &str, revision: &str, edit: Value) -> Result<View> {
    h.inbox_apply(
        session,
        revision,
        serde_json::from_value(edit).unwrap(),
        Arc::new(|| {}),
    )
}

#[test]
fn inbox_capture_contract_persists_across_restart_and_scopes_to_workspace() {
    let mut wire: Value =
        serde_json::from_str(include_str!("../../../../tests/inbox-v1.json")).unwrap();
    let home = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let session = host.current().unwrap().session;
    let saved = apply(&host, &session, "0", wire["capture"].clone()).unwrap();
    wire["view"]["items"][0]["id"] = json!(saved.items[0].id);
    assert_eq!(json!(saved), wire["view"]);
    assert_eq!(
        json!(apply(&host, &session, "0", wire["capture"].clone()).unwrap_err()),
        wire["stale"]
    );
    drop(host);
    let host = Desktop::new(home.path().into());
    let s = host.current().unwrap().session;
    assert_eq!(json!(host.inbox_current(&s).unwrap()), wire["view"]);
    let other = host.change(|store| store.create(&s, "另一个空间")).unwrap();
    assert!(host.inbox_current(&s).is_err());
    assert!(host.inbox_current(&other.session).unwrap().items.is_empty());
    let locked = host
        .change(|store| store.set_mode(&other.session, weave_app::workspace::AccessMode::ReadOnly))
        .unwrap();
    assert!(!host.inbox_current(&locked.session).unwrap().can_edit);
    assert!(apply(&host, &locked.session, "0", wire["capture"].clone()).is_err());
    assert!(serde_json::from_value::<Edit>(
        json!({"op":"capture","format":"text","content":"abc","path":"secret"})
    )
    .is_err());
}

#[test]
fn inbox_batches_are_atomic_validate_b10_payloads_and_reject_replays() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    for (format, content) in [
        ("file", "fake.token"),
        ("folder", ".."),
        ("link", "file:///etc"),
        ("png", "AAAA"),
        ("rich", "  "),
    ] {
        assert!(apply(
            &h,
            s,
            "0",
            json!({"op":"capture","format":format,"content":content})
        )
        .is_err());
    }
    for (rev, format) in [("0", "rich"), ("1", "text")] {
        apply(
            &h,
            s,
            rev,
            json!({"op":"capture","format":format,"content":"选中内容"}),
        )
        .unwrap();
    }
    let view = h.inbox_current(s).unwrap();
    let ids: Vec<_> = view.items.iter().map(|e| &e.id).collect();
    for bad in [
        json!([ids[0], ids[0]]),
        json!([ids[1], "unknown"]),
        json!([]),
    ] {
        assert!(apply(&h, s, "2", json!({"op":"ignore","ids":bad})).is_err());
    }
    assert_eq!(json!(h.inbox_current(s).unwrap()), json!(view));
    let v = apply(
        &h,
        s,
        "2",
        json!({"op":"classify","ids":ids,"category":" 摘录 "}),
    )
    .unwrap();
    assert!(v
        .items
        .iter()
        .all(|e| e.category.as_deref() == Some("摘录")));
    for (revision, op) in [("3", "restore"), ("4", "ignore"), ("5", "restore")] {
        let saved = apply(&h, s, revision, json!({"op":op,"ids":ids})).unwrap();
        assert!(saved.items.iter().all(|item| item.category.is_none()
            && json!(item.state) == if op == "ignore" { "ignored" } else { "pending" }));
    }
}

fn open(host: &Desktop, s: &str, path: &Path) -> Page {
    host.selected(s, host.begin(s).unwrap(), Some(path))
        .unwrap()
        .unwrap()
}
#[test]
fn inbox_source_candidates_require_live_window_and_record_identity() {
    #[cfg(target_os = "macos")]
    use weave_app::browser::catalog::test_fs_events::{after_create_write, after_rename};
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let path = files.path().join("合成原件.txt");
    let initial = || std::fs::write(&path, "私有正文").unwrap();
    #[cfg(target_os = "macos")]
    after_create_write(&path, initial);
    #[cfg(not(target_os = "macos"))]
    initial();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let tab = open(&host, s, files.path());
    let other = open(&host, s, outside.path());
    let list = host
        .inbox_sources(s, &tab.tab_id, "合成原件.txt", "file")
        .unwrap();
    let id = &list.entries[0].id;
    assert_eq!(
        json!(list),
        json!({"version":1,"entries":[{"id":id,"path":["合成原件.txt"],"kind":"file"}]})
    );
    let source = |tab: &Page| json!({"op":"source","tabId":tab.tab_id,"recordId":id});
    assert!(apply(&host, s, "0", source(&other)).is_err());
    let saved = apply(&host, s, "0", source(&tab)).unwrap();
    assert_eq!(saved.items[0].label, "合成原件.txt");
    assert!(!json!(saved).to_string().contains("私有正文"));
    let label = host.detach(s, &other.cursor, None).unwrap();
    let peer = host.window(&label).unwrap();
    assert!(peer.inbox_sources(s, &tab.tab_id, "", "file").is_err());
    assert_eq!(peer.inbox_current(s).unwrap().items[0].label, "");
    host.close_tab(s, Some(&tab.cursor)).unwrap();
    assert_eq!(host.inbox_current(s).unwrap().items[0].label, "");
    let reopened = open(&host, s, files.path());
    assert_eq!(
        host.inbox_current(s).unwrap().items[0].label,
        "合成原件.txt"
    );
    let remove = || std::fs::rename(&path, outside.path().join("原件")).unwrap();
    let replace = || std::fs::write(&path, "同名替换").unwrap();
    #[cfg(target_os = "macos")]
    {
        after_rename(&path, remove);
        after_create_write(&path, replace);
    }
    #[cfg(not(target_os = "macos"))]
    {
        remove();
        replace();
    }
    assert_eq!(host.inbox_current(s).unwrap().items[0].label, "");
    assert!(apply(&host, s, "1", source(&reopened)).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "同名替换");
    assert_eq!(std::fs::read_dir(files.path()).unwrap().count(), 1);
}

#[test]
fn inbox_batch_reference_saves_once_to_real_topic_with_fresh_grants() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let owner = tempdir().unwrap();
    let path = files.path().join("合成原件.txt");
    std::fs::write(&path, "合成内容").unwrap();
    let stamp = std::fs::metadata(&path).unwrap().modified().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let c = &open(&h, s, owner.path()).cursor;
    let tab = open(&h, s, files.path());
    h.project_save(s, c, "项目", StorageHint::Project, false)
        .unwrap();
    let rev = h.overview_current(s, c).unwrap().revision;
    let canvas = &h
        .overview_create(s, c, &rev, "收集画布", None)
        .unwrap()
        .canvases[0]
        .id;
    let before = h.graph_current(s, c, canvas).unwrap();
    let graph = h
        .graph_apply(
            s,
            c,
            canvas,
            &before.revision,
            None,
            serde_json::from_value(json!({"op":"branch","label":"主题"})).unwrap(),
            || {},
        )
        .unwrap()
        .unwrap();
    apply(
        &h,
        s,
        "0",
        json!({"op":"capture","format":"text","content":"合成文字"}),
    )
    .unwrap();
    let record = &h.inbox_sources(s, &tab.tab_id, "", "file").unwrap().entries[0].id;
    let v = apply(
        &h,
        s,
        "1",
        json!({"op":"source","tabId":tab.tab_id,"recordId":record}),
    )
    .unwrap();
    let ids: Vec<_> = v.items.iter().map(|e| &e.id).collect();
    let action = json!({"op":"reference","cursor":c,"canvasId":canvas,"parent":graph.nodes[0].id,"graphRevision":graph.revision,"ids":ids});
    h.close_tab(s, Some(&tab.cursor)).unwrap();
    assert!(apply(&h, s, "2", action.clone()).is_err());
    assert_eq!(h.graph_current(s, c, canvas).unwrap().nodes.len(), 1);
    open(&h, s, files.path());
    for field in ["graphRevision", "parent", "generation"] {
        let mut invalid = action.clone();
        invalid[field] = json!("过期");
        assert!(apply(&h, s, "2", invalid).is_err());
    }
    assert_eq!(json!(h.inbox_current(s).unwrap()), json!(v));
    let saved = apply(&h, s, "2", action.clone()).unwrap();
    assert!(saved.items.iter().all(|i| json!(i.state) == "classified"));
    assert!(apply(&h, s, "2", action.clone()).is_err());
    let updated = h.graph_current(s, c, canvas).unwrap();
    assert_eq!(updated.nodes.len(), 3);
    assert_eq!(updated.nodes[1].label.as_deref(), Some("合成文字"));
    assert_eq!(updated.nodes[2].label.as_deref(), Some("合成原件.txt"));
    assert_eq!(updated.edges.len(), 2);
    assert!(updated
        .edges
        .iter()
        .all(|edge| edge.from == graph.nodes[0].id));
    assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), stamp);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "合成内容");
    apply(&h, s, "3", json!({"op":"restore","ids":ids})).unwrap();
    let mut retry = action;
    retry["graphRevision"] = json!(updated.revision);
    apply(&h, s, "4", retry).unwrap();
    assert_eq!(h.graph_current(s, c, canvas).unwrap().nodes.len(), 3);
}

#[test]
fn inbox_watch_commits_only_new_files_until_revocation_and_never_resumes() {
    use std::{sync::mpsc, time::Duration};
    let app = tempdir().unwrap();
    let docs = tempdir().unwrap();
    let other = tempdir().unwrap();
    let host = Desktop::new(app.path().into());
    let session = host.current().unwrap();
    let s = &session.session;
    let tab = open(&host, s, docs.path());
    open(&host, s, other.path());
    std::fs::write(docs.path().join("过往.txt"), "不收集").unwrap();
    assert!(host.inbox_current(s).unwrap().watching.is_empty());
    let watch = |enabled| json!({"op":"watch","tabId":tab.tab_id,"enabled":enabled});
    let (send, recv) = mpsc::channel();
    let view = host
        .inbox_apply(
            s,
            "0",
            serde_json::from_value(watch(true)).unwrap(),
            Arc::new(move || {
                let _ = send.send(());
            }),
        )
        .unwrap();
    assert_eq!(view.watching, std::slice::from_ref(&tab.tab_id));
    assert!(view.items.is_empty());
    std::fs::write(other.path().join("未授权.txt"), "不收集").unwrap();
    std::fs::write(docs.path().join("新增.txt"), "合成自动收集").unwrap();
    recv.recv_timeout(Duration::from_secs(10)).unwrap();
    let view = host.inbox_current(s).unwrap();
    assert_eq!(view.items.len(), 1);
    assert_eq!(view.items[0].label, "新增.txt");
    let off = apply(&host, s, "0", watch(false)).unwrap();
    assert!(off.watching.is_empty());
    assert!(apply(&host, s, "0", watch(true)).is_err());
    std::fs::write(docs.path().join("停止后.txt"), "不收集").unwrap();
    assert!(recv.recv_timeout(Duration::from_secs(2)).is_err());
    let on = apply(&host, s, &off.revision, watch(true)).unwrap();
    assert_eq!(on.items.len(), 1);
    host.close_tab(s, Some(&tab.cursor)).unwrap();
    assert!(host.inbox_current(s).unwrap().watching.is_empty());
    let again = open(&host, s, docs.path());
    let current = host.inbox_current(s).unwrap();
    apply(
        &host,
        s,
        &current.revision,
        json!({"op":"watch","tabId":again.tab_id,"enabled":true}),
    )
    .unwrap();
    let space = host.change(|store| store.create(s, "另一个空间")).unwrap();
    std::fs::write(docs.path().join("换空间后.txt"), "不收集").unwrap();
    assert!(host.inbox_current(&space.session).unwrap().items.is_empty());
    let back = host
        .change(|store| store.switch(&space.session, &session.active_id))
        .unwrap();
    assert_eq!(host.inbox_current(&back.session).unwrap().items.len(), 1);
    drop(host);
    let host = Desktop::new(app.path().into());
    let s = &host.current().unwrap().session;
    open(&host, s, docs.path());
    assert!(host.inbox_current(s).unwrap().watching.is_empty());
}
