use super::*;
use serde_json::{json, Value};
use tempfile::tempdir;
use weave_app::graph::{Graph, State};

fn open(host: &Desktop, s: &str, path: &Path) -> Page {
    host.selected(s, host.begin(s).unwrap(), Some(path))
        .unwrap()
        .unwrap()
}
fn canvas(host: &Desktop, s: &str, c: &str) -> String {
    let before = host.overview_current(s, c).unwrap();
    host.overview_create(s, c, &before.revision, "独立图", None)
        .unwrap()
        .canvases
        .last()
        .unwrap()
        .id
        .clone()
}
fn edit(host: &Desktop, s: &str, c: &str, id: &str, view: &Graph, e: Value) -> Result<Graph> {
    host.graph_apply(
        s,
        c,
        id,
        &view.revision,
        None,
        serde_json::from_value(e).unwrap(),
        || {},
    )?
    .ok_or(WorkspaceError::StaleRevision.into())
}

#[test]
fn graph_file_identity_survives_rename_and_reopen_but_not_revocation_or_replacement() {
    let home = tempdir().unwrap();
    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    std::fs::write(b.path().join("机密原件.txt"), "内容").unwrap();
    let host = Desktop::new(home.path().into());
    let s = host.current().unwrap().session;
    let owner = open(&host, &s, a.path());
    let c = owner.cursor.as_str();
    let source = open(&host, &s, b.path());
    for cursor in [c, &source.cursor] {
        host.project_save(&s, cursor, "合成资料", StorageHint::Project, false)
            .unwrap();
    }
    let first = canvas(&host, &s, c);
    let second = canvas(&host, &s, c);
    for id in [&first, &second] {
        let before = host.graph_current(&s, c, id).unwrap();
        let targets = host.graph_targets(&s, c, id, &source.tab_id).unwrap();
        let t = targets
            .targets
            .iter()
            .find(|t| t.path == ["机密原件.txt"])
            .unwrap();
        let action = json!({"op":"add","kind":"fileReference","target":t.id});
        let view = edit(&host, &s, c, id, &before, action.clone()).unwrap();
        assert!(edit(&host, &s, c, id, &before, action).is_err());
        assert_eq!(view.nodes[0].label.as_deref(), Some("机密原件.txt"));
        let catalog = host.catalog(&s, &source.cursor, None).unwrap().unwrap();
        assert_eq!(
            json!(view.nodes[0])["source"],
            json!({"tabId":source.tab_id, "recordId":catalog.records[0].id})
        );
        assert_eq!(
            host.graph_locate(&s, c, id, &view.nodes[0].id)
                .unwrap()
                .tab_id,
            source.tab_id
        );
    }
    let db = std::fs::read(a.path().join(".folderweave/project.db")).unwrap();
    assert!(!db
        .windows("机密原件.txt".len())
        .any(|s| s == "机密原件.txt".as_bytes()));
    let view = host.graph_current(&s, c, &first).unwrap();
    edit(
        &host,
        &s,
        c,
        &first,
        &view,
        json!({"op":"remove","id":view.nodes[0].id}),
    )
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(b.path().join("机密原件.txt")).unwrap(),
        "内容"
    );
    std::fs::rename(b.path().join("机密原件.txt"), b.path().join("改名.txt")).unwrap();
    let view = host.graph_current(&s, c, &second).unwrap();
    let node = &view.nodes[0].id;
    assert_eq!(
        host.graph_locate(&s, c, &second, node).unwrap().path,
        ["改名.txt"]
    );
    host.close_tab(&s, Some(&source.cursor)).unwrap();
    assert!(host.graph_locate(&s, c, &second, node).is_err());
    let hidden = host.graph_current(&s, c, &second).unwrap();
    assert_eq!(hidden.nodes[0].state, State::Unavailable);
    assert_eq!(hidden.nodes[0].label, None);
    assert!(json!(hidden.nodes[0]).get("source").is_none());
    drop(host);
    let host = Desktop::new(home.path().into());
    let s = host.current().unwrap().session;
    let owner = open(&host, &s, a.path());
    let c = owner.cursor.as_str();
    open(&host, &s, b.path());
    assert_eq!(
        host.graph_locate(&s, c, &second, node).unwrap().path,
        ["改名.txt"]
    );
    let parked = tempdir().unwrap();
    std::fs::rename(b.path().join("改名.txt"), parked.path().join("原件")).unwrap();
    std::fs::write(b.path().join("改名.txt"), "新内容").unwrap();
    assert!(host.graph_locate(&s, c, &second, node).is_err());
    assert_eq!(
        host.graph_current(&s, c, &second).unwrap().nodes[0].label,
        None
    );
}

#[test]
fn graph_all_nineteen_kinds_and_edges_reopen_after_migration_and_metadata_edits() {
    use weave_app::metadata::Scope;
    let home = tempdir().unwrap();
    let a = tempdir().unwrap();
    std::fs::create_dir(a.path().join("资料")).unwrap();
    std::fs::write(a.path().join("资料/素材.png"), "合成").unwrap();
    let mut host = Desktop::new(home.path().into());
    let mut s = host.current().unwrap().session;
    let mut p = open(&host, &s, a.path());
    let c = p.cursor.as_str();
    host.project_save(&s, c, "资料项目", StorageHint::Project, false)
        .unwrap();
    let id = canvas(&host, &s, c);
    let other = canvas(&host, &s, c);
    let mut view = host.graph_current(&s, c, &id).unwrap();
    for (kind, target) in [
        ("project", "project"),
        ("folder", "folder"),
        ("file", "file"),
        ("fileReference", "file"),
        ("folderReference", "folder"),
        ("versionGroup", ""),
        ("topic", "inline"),
        ("text", "inline"),
        ("note", "inline"),
        ("image", "file"),
        ("video", "file"),
        ("audio", "file"),
        ("webLink", "inline"),
        ("todo", ""),
        ("knowledge", ""),
        ("library", ""),
        ("excerpt", ""),
        ("canvasReference", "canvas"),
        ("group", "inline"),
    ] {
        let c = p.cursor.as_str();
        let mut action = json!({"op":"add","kind":kind});
        match target {
            "" => (),
            "inline" => action["label"] = json!("合成内容"),
            _ => {
                let options = host.graph_targets(&s, c, &id, &p.tab_id).unwrap();
                let choice = options
                    .targets
                    .iter()
                    .rev()
                    .find(|t| json!(t.kind) == target)
                    .unwrap();
                action["target"] = json!(choice.id);
            }
        }
        let mut saved = edit(&host, &s, c, &id, &view, action).unwrap();
        assert_eq!(json!(saved.nodes.last().unwrap().kind), kind);
        host.close(&s).unwrap();
        drop(host);
        host = Desktop::new(home.path().into());
        s = host.current().unwrap().session;
        let prior_tab = p.tab_id;
        p = open(&host, &s, a.path());
        assert_ne!(p.tab_id, prior_tab);
        view = host.graph_current(&s, &p.cursor, &id).unwrap();
        // 标签随新窗口换发。原件、记录和节点必须逐一保持原身份。
        for node in &mut saved.nodes {
            if let Some(source) = &mut node.source {
                assert_eq!(source.tab_id, prior_tab);
                source.tab_id.clone_from(&p.tab_id);
            }
        }
        assert_eq!(json!(view.nodes), json!(saved.nodes), "{kind}");
    }
    let c = p.cursor.as_str();
    for (i, kind) in ["hierarchy", "reference", "custom"].into_iter().enumerate() {
        view = edit(
            &host,
            &s,
            c,
            &id,
            &view,
            json!({"op":"connect","kind":kind,"from":view.nodes[i].id,"to":view.nodes[i+1].id}),
        )
        .unwrap();
    }
    let catalog = host.catalog(&s, c, None).unwrap().unwrap();
    let meta = host.metadata(&s, c, Scope::Project).unwrap().data.unwrap();
    let tag=serde_json::from_value(json!({"version":1,"scope":"project","revision":meta.revision,
        "confirmed":false,"action":{"op":"createTag","name":"已审","icon":"flag","color":"#445566","parentId":null}})).unwrap();
    host.apply_metadata(&s, c, &catalog.revision, tag).unwrap();
    canvas(&host, &s, c);
    for _ in 0..2 {
        let migration = host.migration_preview(&s, c).unwrap();
        host.migration_apply(&s, c, &migration.token).unwrap();
        let now = host.graph_current(&s, c, &id).unwrap();
        assert_eq!(json!(now.nodes), json!(view.nodes));
        assert_eq!(json!(now.edges), json!(view.edges));
        assert_eq!(now.nodes.len(), 19);
        assert_eq!(
            now.nodes
                .iter()
                .filter(|n| n.state == State::Placeholder)
                .count(),
            5
        );
        assert!(now.nodes.iter().all(|n| n.state != State::Unavailable));
        assert_eq!(
            host.graph_locate(&s, c, &id, &now.nodes[17].id)
                .unwrap()
                .canvas_id
                .as_ref(),
            Some(&other)
        );
        assert_eq!(
            host.graph_locate(&s, c, &id, &now.nodes[4].id)
                .unwrap()
                .path,
            ["资料"]
        );
        assert!(host.graph_locate(&s, c, &id, &now.nodes[5].id).is_err());
    }
    assert!(edit(
        &host,
        &s,
        c,
        &id,
        &view,
        json!({"op":"remove","id":view.nodes[0].id})
    )
    .is_err());
    let now = host.graph_current(&s, c, &id).unwrap();
    let remaining = edit(
        &host,
        &s,
        c,
        &id,
        &now,
        json!({"op":"remove","id":now.nodes[1].id}),
    )
    .unwrap();
    assert_eq!(remaining.edges.len(), 1);
    assert_eq!(
        host.metadata(&s, c, Scope::Project)
            .unwrap()
            .data
            .unwrap()
            .tags[0]
            .name,
        "已审"
    );
    assert_eq!(
        std::fs::read_to_string(a.path().join("资料/素材.png")).unwrap(),
        "合成"
    );
}

#[test]
fn graph_only_resolves_authorized_space_and_unambiguous_open_projects() {
    use weave_app::workspace::AccessMode;
    let home = tempdir().unwrap();
    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    let copy = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = host.current().unwrap().session;
    let owner = open(&host, &s, a.path());
    let c = owner.cursor.as_str();
    let source = open(&host, &s, b.path());
    for cursor in [c, &source.cursor] {
        host.project_save(&s, cursor, "目标项目", StorageHint::Project, false)
            .unwrap();
    }
    let id = canvas(&host, &s, c);
    let view = host.graph_current(&s, c, &id).unwrap();
    let choices = host.graph_targets(&s, c, &id, &source.tab_id).unwrap();
    let add = json!({"op":"add","kind":"project","target":choices.targets[0].id});
    assert!(host
        .graph_apply(
            &s,
            c,
            &id,
            &view.revision,
            Some("0"),
            serde_json::from_value(add.clone()).unwrap(),
            || {}
        )
        .is_err());
    let saved = edit(&host, &s, c, &id, &view, add).unwrap();
    let child = host.window(&host.detach(&s, c, None).unwrap()).unwrap();
    let other = child.initial(&s).unwrap().unwrap().page;
    assert!(child
        .graph_targets(&s, &other.cursor, &id, &source.tab_id)
        .is_err());
    assert_eq!(
        child.graph_current(&s, &other.cursor, &id).unwrap().nodes[0].label,
        None
    );
    std::fs::create_dir(copy.path().join(".folderweave")).unwrap();
    for f in ["project.db", "project.json"] {
        let path = Path::new(".folderweave").join(f);
        std::fs::copy(b.path().join(&path), copy.path().join(&path)).unwrap();
    }
    open(&child, &s, copy.path());
    assert!(host.graph_targets(&s, c, &id, &source.tab_id).is_err());
    assert_eq!(host.graph_current(&s, c, &id).unwrap().nodes[0].label, None);
    host.destroy_window(&child.label);
    assert_eq!(
        host.graph_current(&s, c, &id).unwrap().nodes[0]
            .label
            .as_deref(),
        Some("目标项目")
    );
    let ro = host
        .change(|store| store.set_mode(&s, AccessMode::ReadOnly))
        .unwrap()
        .session;
    let p = open(&host, &ro, a.path());
    open(&host, &ro, b.path());
    let view = host.graph_current(&ro, &p.cursor, &id).unwrap();
    assert!(!view.can_save);
    assert!(edit(
        &host,
        &ro,
        &p.cursor,
        &id,
        &view,
        json!({"op":"remove","id":saved.nodes[0].id})
    )
    .is_err());
    let next = host
        .change(|store| store.create(&ro, "另一个空间"))
        .unwrap()
        .session;
    let p = open(&host, &next, a.path());
    open(&host, &next, b.path());
    assert!(host.graph_current(&ro, &p.cursor, &id).is_err());
    assert_eq!(
        host.graph_current(&next, &p.cursor, &id).unwrap().nodes[0].label,
        None
    );
}

#[test]
fn graph_unlabelled_target_with_copy_in_other_window_stays_unavailable() {
    let app = tempdir().unwrap();
    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    let blank = b.path().join("　");
    std::fs::create_dir(&blank).unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let owner = open(&host, &s, a.path());
    let target = open(&host, &s, &blank);
    for page in [&owner, &target] {
        host.project_save(&s, &page.cursor, "授权项目", StorageHint::Project, false)
            .unwrap();
    }
    let id = canvas(&host, &s, &owner.cursor);
    let copy = tempdir().unwrap();
    std::fs::create_dir(copy.path().join(".folderweave")).unwrap();
    for f in ["project.db", "project.json"] {
        let path = Path::new(".folderweave").join(f);
        std::fs::copy(blank.join(&path), copy.path().join(&path)).unwrap();
    }
    let child = host
        .window(&host.detach(&s, &owner.cursor, None).unwrap())
        .unwrap();
    child.initial(&s).unwrap().unwrap();
    open(&child, &s, copy.path());
    assert!(host
        .graph_targets(&s, &owner.cursor, &id, &target.tab_id)
        .is_err());
}

#[test]
fn graph_watcher_ignores_old_cancel_and_stops_when_owner_closes() {
    let home = tempdir().unwrap();
    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    std::fs::write(b.path().join("原件"), "初版").unwrap();
    let host = Desktop::new(home.path().into());
    let s = host.current().unwrap().session;
    let p = open(&host, &s, a.path());
    let c = p.cursor.as_str();
    let target = open(&host, &s, b.path());
    host.project_save(&s, c, "资料", StorageHint::Project, false)
        .unwrap();
    let id = canvas(&host, &s, c);
    let view = host.graph_current(&s, c, &id).unwrap();
    let choices = host.graph_targets(&s, c, &id, &target.tab_id).unwrap();
    let action = json!({"op":"add","kind":"file","target":choices.targets[0].id});
    edit(&host, &s, c, &id, &view, action).unwrap();
    let first = Uuid::new_v4().to_string();
    let second = Uuid::new_v4().to_string();
    let (tx, rx) = std::sync::mpsc::channel();
    host.graph_observe(&s, c, &id, &first, || {}).unwrap();
    host.graph_observe(&s, c, &id, &second, move || {
        let _ = tx.send(());
    })
    .unwrap();
    host.graph_cancel(&s, c, &first).unwrap();
    std::fs::rename(b.path().join("原件"), b.path().join("改名")).unwrap();
    rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert_eq!(
        host.graph_current(&s, c, &id).unwrap().nodes[0]
            .label
            .as_deref(),
        Some("改名")
    );
    host.close_tab(&s, Some(c)).unwrap();
    assert!(rx.recv_timeout(std::time::Duration::from_secs(2)).is_err());
}

#[test]
fn graph_cancel_releases_old_subscription_after_owner_cursor_changes() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = host.current().unwrap().session;
    let page = open(&host, &s, root.path());
    let c = page.cursor.as_str();
    host.project_save(&s, c, "项目", StorageHint::Project, false)
        .unwrap();
    let id = canvas(&host, &s, c);
    let sub = Uuid::new_v4().to_string();
    host.graph_observe(&s, c, &id, &sub, || {}).unwrap();
    let next = host.navigate(&s, c, "refresh", None).unwrap();
    assert_ne!(next.cursor, c);
    host.graph_cancel(&s, c, &sub).unwrap();
    assert!(host
        .active(&s)
        .unwrap()
        .window(&host.label)
        .unwrap()
        .graph_active
        .is_none());
}

#[test]
fn graph_navigation_rechecks_identity_before_installing_the_staged_page() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    std::fs::create_dir(root.path().join("目录")).unwrap();
    let file = root.path().join("目录/目标");
    std::fs::write(&file, "初稿").unwrap();
    let host = Desktop::new(home.path().into());
    let s = host.current().unwrap().session;
    let owner = open(&host, &s, root.path());
    let c = owner.cursor.as_str();
    host.project_save(&s, c, "项目", StorageHint::Project, false)
        .unwrap();
    let id = canvas(&host, &s, c);
    let view = host.graph_current(&s, c, &id).unwrap();
    let choices = host.graph_targets(&s, c, &id, &owner.tab_id).unwrap();
    let token = &choices
        .targets
        .iter()
        .find(|t| t.path == ["目录", "目标"])
        .unwrap()
        .id;
    let saved = edit(
        &host,
        &s,
        c,
        &id,
        &view,
        json!({"op":"add","kind":"fileReference","target":token}),
    )
    .unwrap();
    let node = &saved.nodes[0].id;
    let staged = host.graph_stage(&s, c, &id, node).unwrap();
    std::fs::rename(&file, root.path().join("旧件")).unwrap();
    std::fs::write(&file, "新稿").unwrap();
    assert!(host.graph_finish(&s, c, &id, staged).is_err());
    assert!(host.graph_current(&s, c, &id).is_ok());
    host.catalog(&s, c, None).unwrap().unwrap();
    let located = host.graph_navigate(&s, c, &id, node).unwrap();
    assert_eq!(
        serde_json::to_value(host.tasks_list(&s, Some(&located.page.cursor)).unwrap()).unwrap()
            ["tasks"],
        json!([])
    );
    assert_eq!(located.location.path, ["旧件"]);
    assert!(located
        .page
        .entries
        .iter()
        .any(|e| e.name == "旧件" && e.kind == "file"));
    assert!(host.graph_current(&s, c, &id).is_err());
}

#[test]
fn graph_commit_notifies_and_returns_saved_when_refresh_loses_its_grant() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = host.current().unwrap().session;
    let owner = open(&host, &s, root.path());
    let c = owner.cursor.as_str();
    host.project_save(&s, c, "项目", StorageHint::Project, false)
        .unwrap();
    let id = canvas(&host, &s, c);
    let before = host.graph_current(&s, c, &id).unwrap();
    let action =
        serde_json::from_value(json!({"op":"add","kind":"topic","label":"已保存"})).unwrap();
    let mut committed = false;
    let result = host.graph_apply(&s, c, &id, &before.revision, None, action, || {
        committed = true;
        host.close_tab(&s, Some(c)).unwrap();
    });
    assert!(committed);
    assert!(matches!(result, Ok(None)));
    let reopened = open(&host, &s, root.path());
    let view = host.graph_current(&s, &reopened.cursor, &id).unwrap();
    assert_eq!(view.nodes.len(), 1);
    assert_eq!(view.nodes[0].label.as_deref(), Some("已保存"));
}

#[test]
fn graph_watches_referenced_project_and_canvas_even_when_project_is_private() {
    for private in [false, true] {
        let home = tempdir().unwrap();
        let a = tempdir().unwrap();
        let b = tempdir().unwrap();
        let host = Desktop::new(home.path().into());
        let s = host.current().unwrap().session;
        let owner = open(&host, &s, a.path());
        let target = open(&host, &s, b.path());
        let c = owner.cursor.as_str();
        host.project_save(&s, c, "本图", StorageHint::Project, false)
            .unwrap();
        host.project_save(&s, &target.cursor, "来源", StorageHint::Project, private)
            .unwrap();
        let id = canvas(&host, &s, c);
        canvas(&host, &s, &target.cursor);
        let view = host.graph_current(&s, c, &id).unwrap();
        let choices = host.graph_targets(&s, c, &id, &target.tab_id).unwrap();
        let (kind, token) = if private {
            ("canvasReference", &choices.targets[1].id)
        } else {
            ("project", &choices.targets[0].id)
        };
        edit(
            &host,
            &s,
            c,
            &id,
            &view,
            json!({"op":"add","kind":kind,"target":token}),
        )
        .unwrap();
        let sub = Uuid::new_v4().to_string();
        let (tx, rx) = std::sync::mpsc::channel();
        host.graph_observe(&s, c, &id, &sub, move || {
            let _ = tx.send(());
        })
        .unwrap();
        let source = if private {
            let space = host.current().unwrap().active_id;
            let parent = home.path().join("spaces").join(space).join("projects");
            parent
                .read_dir()
                .unwrap()
                .flat_map(|dir| dir.unwrap().path().read_dir().unwrap())
                .map(|e| e.unwrap().path())
                .find(|p| p.join("project.db").exists())
                .unwrap()
        } else {
            b.path().join(".folderweave")
        };
        std::fs::rename(source.join("project.db"), source.join("parked")).unwrap();
        rx.recv_timeout(std::time::Duration::from_secs(3)).unwrap();
        assert_eq!(host.graph_current(&s, c, &id).unwrap().nodes[0].label, None);
    }
}

#[test]
fn graph_picker_watches_unreferenced_root_and_rejects_expired_subscription() {
    use std::sync::mpsc;
    use std::time::Duration;
    let home = tempdir().unwrap();
    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    std::fs::write(b.path().join("候选"), "单次").unwrap();
    let host = Desktop::new(home.path().into());
    let s = host.current().unwrap().session;
    let owner = open(&host, &s, a.path());
    let target = open(&host, &s, b.path());
    let c = owner.cursor.as_str();
    host.project_save(&s, c, "本图", StorageHint::Project, false)
        .unwrap();
    let id = canvas(&host, &s, c);
    let sub = Uuid::new_v4().to_string();
    let (tx, rx) = mpsc::channel();
    host.graph_observe(&s, c, &id, &sub, move || {
        let _ = tx.send(());
    })
    .unwrap();
    let items = host
        .graph_observe_targets(&s, c, &id, &target.tab_id, &sub)
        .unwrap();
    assert_eq!(items.targets[0].path, ["候选"]);
    assert_eq!(
        rx.recv_timeout(Duration::from_millis(250)),
        Err(mpsc::RecvTimeoutError::Timeout)
    );
    std::fs::rename(b.path().join("候选"), b.path().join("新候选")).unwrap();
    rx.recv_timeout(Duration::from_secs(2)).unwrap();
    host.graph_cancel(&s, c, &sub).unwrap();
    assert!(host
        .graph_observe_targets(&s, c, &id, &target.tab_id, &sub)
        .is_err());
}

#[test]
fn graph_canvas_navigation_returns_fresh_root_page_from_a_nested_target() {
    let home = tempdir().unwrap();
    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    std::fs::create_dir(b.path().join("层级")).unwrap();
    let host = Desktop::new(home.path().into());
    let s = host.current().unwrap().session;
    let owner = open(&host, &s, a.path());
    let target = open(&host, &s, b.path());
    let c = owner.cursor.as_str();
    for p in [&owner, &target] {
        host.project_save(&s, &p.cursor, "资料", StorageHint::Project, false)
            .unwrap();
    }
    let id = canvas(&host, &s, c);
    let destination = canvas(&host, &s, &target.cursor);
    let view = host.graph_current(&s, c, &id).unwrap();
    let choices = host.graph_targets(&s, c, &id, &target.tab_id).unwrap();
    let saved = edit(
        &host,
        &s,
        c,
        &id,
        &view,
        json!({"op":"add","kind":"canvasReference","target":choices.targets[1].id}),
    )
    .unwrap();
    let nested = host
        .restore(&s, &target.cursor, &["层级".into()], None)
        .unwrap();
    let located = host.graph_navigate(&s, c, &id, &saved.nodes[0].id).unwrap();
    assert_eq!(located.location.canvas_id.as_ref(), Some(&destination));
    assert_eq!(located.page.tab_id, target.tab_id);
    assert_ne!(located.page.cursor, nested.cursor);
    assert_eq!(located.page.breadcrumbs.len(), 1);
    assert_eq!(
        host.overview_current(&s, &located.page.cursor)
            .unwrap()
            .canvases[0]
            .id,
        destination
    );
}

#[test]
fn graph_branch_and_rename_are_atomic_and_confined_to_the_drawing() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = host.current().unwrap().session;
    let owner = open(&host, &s, root.path());
    let c = owner.cursor.as_str();
    host.project_save(&s, c, "项目", StorageHint::Project, false)
        .unwrap();
    let id = canvas(&host, &s, c);
    let empty = host.graph_current(&s, c, &id).unwrap();
    let root = edit(
        &host,
        &s,
        c,
        &id,
        &empty,
        json!({"op":"branch","label":" 资料 "}),
    )
    .unwrap();
    assert!(root.edges.is_empty());
    let child = edit(
        &host,
        &s,
        c,
        &id,
        &root,
        json!({"op":"branch","parent":root.nodes[0].id,"label":"子主题"}),
    )
    .unwrap();
    assert_eq!(json!(child.edges[0].kind), "hierarchy");
    assert_eq!(child.edges[0].from, root.nodes[0].id);
    assert_eq!(child.edges[0].to, child.nodes[1].id);
    let rename = json!({"op":"rename","id":child.nodes[1].id,"label":"新标题"});
    assert!(edit(&host, &s, c, &id, &root, rename.clone()).is_err());
    assert!(edit(
        &host,
        &s,
        c,
        &id,
        &child,
        json!({"op":"branch","parent":"missing","label":"不会创建"})
    )
    .is_err());
    let after = edit(&host, &s, c, &id, &child, rename).unwrap();
    assert_eq!(after.nodes.len(), 2);
    assert_eq!(after.nodes[0].label.as_deref(), Some("资料"));
    assert_eq!(after.nodes[1].label.as_deref(), Some("新标题"));
}

#[test]
fn graph_styles_reconnect_and_reset_one_object_at_a_time() {
    let wire: Value =
        serde_json::from_str(include_str!("../../../../tests/graph-edits-v1.json")).unwrap();
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = host.current().unwrap().session;
    let owner = open(&host, &s, root.path());
    let c = owner.cursor.as_str();
    host.project_save(&s, c, "项目", StorageHint::Project, false)
        .unwrap();
    let id = canvas(&host, &s, c);
    let empty = host.graph_current(&s, c, &id).unwrap();
    let parent = edit(
        &host,
        &s,
        c,
        &id,
        &empty,
        json!({"op":"branch","label":"主题"}),
    )
    .unwrap();
    let mut branch = wire["branch"].clone();
    branch["parent"] = json!(parent.nodes[0].id);
    let child = edit(&host, &s, c, &id, &parent, branch).unwrap();
    let mut decorate = wire["decorate"].clone();
    decorate["id"] = json!(child.nodes[0].id);
    let styled = edit(&host, &s, c, &id, &child, decorate.clone()).unwrap();
    let mut revise = wire["revise"].clone();
    revise["id"] = json!(child.edges[0].id);
    revise["from"] = json!(child.nodes[1].id);
    revise["to"] = json!(child.nodes[0].id);
    let updated = edit(&host, &s, c, &id, &styled, revise.clone()).unwrap();
    let saved = host.graph_current(&s, c, &id).unwrap();
    assert_eq!(json!(saved.nodes[0])["style"], decorate["style"]);
    assert_eq!(json!(saved.edges[0])["style"], revise["style"]);
    assert_eq!(saved.edges[0].from, child.nodes[1].id);
    assert_eq!(json!(saved.edges[0].kind), "custom");
    for invalid in [
        json!({"width":0}),
        json!({"color":"url(file:///x)"}),
        json!({"label":"x".repeat(81)}),
    ] {
        revise["style"] = invalid;
        assert!(edit(&host, &s, c, &id, &updated, revise.clone()).is_err());
    }
    for invalid in [
        json!({"tag":" "}),
        json!({"icon":"🍃🍃"}),
        json!({"icon":"\u{200b}"}),
        json!({"fontSize":33}),
        json!({"width":143}),
        json!({"cover":"relative.png"}),
    ] {
        decorate["style"] = invalid;
        assert!(edit(&host, &s, c, &id, &updated, decorate.clone()).is_err());
    }
    decorate["style"] = json!({});
    let reset = edit(&host, &s, c, &id, &updated, decorate).unwrap();
    assert!(json!(reset.nodes[0]).get("style").is_none());
    assert_eq!(json!(reset.edges[0])["style"], wire["revise"]["style"]);
    revise.as_object_mut().unwrap().remove("style");
    let reset = edit(&host, &s, c, &id, &reset, revise).unwrap();
    assert!(json!(reset.edges[0]).get("style").is_none());
}

#[test]
fn graph_capture_reference_requires_a_fresh_token_and_never_renames_an_original() {
    let home = tempdir().unwrap();
    let owner = tempdir().unwrap();
    let source = tempdir().unwrap();
    let file = source.path().join("机密");
    std::fs::write(&file, "原始数据").unwrap();
    let before = file.metadata().unwrap().modified().unwrap();
    std::fs::create_dir(source.path().join("目录")).unwrap();
    let host = Desktop::new(home.path().into());
    let s = host.current().unwrap().session;
    let p = open(&host, &s, owner.path());
    let target = open(&host, &s, source.path());
    let c = p.cursor.as_str();
    host.project_save(&s, c, "项目", StorageHint::Project, false)
        .unwrap();
    let id = canvas(&host, &s, c);
    let mut view = host.graph_current(&s, c, &id).unwrap();
    view = edit(
        &host,
        &s,
        c,
        &id,
        &view,
        json!({"op":"branch","label":"主题"}),
    )
    .unwrap();
    for (kind, other) in [("folder", "file"), ("file", "folder")] {
        let targets = host
            .graph_targets(&s, c, &id, &target.tab_id)
            .unwrap()
            .targets;
        let token = &targets.iter().find(|t| json!(t.kind) == kind).unwrap().id;
        let action =
            json!({"op":"capture","parent":view.nodes[0].id,"format":kind,"content":token});
        for bad in [
            json!({"op":"capture","format":kind,"content":file.to_str().unwrap()}),
            json!({"op":"capture","format":other,"content":token}),
        ] {
            assert!(edit(&host, &s, c, &id, &view, bad).is_err());
        }
        view = edit(&host, &s, c, &id, &view, action.clone()).unwrap();
        assert!(edit(&host, &s, c, &id, &view, action).is_err());
        let node = view.nodes.last().unwrap();
        assert_eq!(json!(node.kind), format!("{kind}Reference"));
        assert!(json!(node).get("capture").is_none());
        assert_eq!(view.edges.last().unwrap().to, node.id);
        assert!(edit(
            &host,
            &s,
            c,
            &id,
            &view,
            json!({"op":"rename","id":node.id,"label":"改名"})
        )
        .is_err());
    }
    view = edit(
        &host,
        &s,
        c,
        &id,
        &view,
        json!({"op":"decorate","id":view.nodes[2].id,"style":{"tag":"机密"}}),
    )
    .unwrap();
    assert_eq!(json!(view.nodes[2])["style"]["tag"], "机密");
    // 两条边分别撤销起点和终点的授权，保留不同的显隐状态。
    for (index, from, to, hidden) in [(0, 1, 0, true), (1, 0, 2, false)] {
        view=edit(&host,&s,c,&id,&view,json!({"op":"revise","kind":"custom","id":view.edges[index].id,
            "from":view.nodes[from].id,"to":view.nodes[to].id,"style":{"label":"机密关系","hidden":hidden}})).unwrap();
        assert_eq!(json!(view.edges[index])["style"]["label"], "机密关系");
    }
    let token = host
        .graph_targets(&s, c, &id, &target.tab_id)
        .unwrap()
        .targets
        .remove(0)
        .id;
    host.close_tab(&s, Some(&target.cursor)).unwrap();
    assert!(edit(
        &host,
        &s,
        c,
        &id,
        &view,
        json!({"op":"capture","format":"folder","content":token})
    )
    .is_err());
    let hidden = host.graph_current(&s, c, &id).unwrap();
    assert!(hidden.nodes[1..]
        .iter()
        .all(|n| n.label.is_none() && n.state == State::Unavailable));
    assert_eq!(json!(hidden.edges[0])["style"], json!({"hidden":true}));
    assert_eq!(json!(hidden.edges[1])["style"], json!({"hidden":false}));
    assert!(!json!(hidden).to_string().contains("机密"));
    let reopened = open(&host, &s, source.path());
    assert_ne!(reopened.tab_id, target.tab_id);
    for node in &mut view.nodes[1..] {
        let source = node.source.as_mut().unwrap();
        assert_eq!(source.tab_id, target.tab_id);
        source.tab_id.clone_from(&reopened.tab_id);
    }
    let restored = host.graph_current(&s, c, &id).unwrap();
    assert_eq!(json!(restored.edges), json!(view.edges));
    assert_eq!(json!(restored.nodes), json!(view.nodes));
    assert_eq!(std::fs::read(&file).unwrap(), "原始数据".as_bytes());
    assert_eq!(before, file.metadata().unwrap().modified().unwrap());
}

#[test]
fn graph_captures_preserve_text_and_large_image_across_restart_and_migration() {
    use base64::prelude::*;
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = host.current().unwrap().session;
    let owner = open(&host, &s, root.path());
    let c = owner.cursor.as_str();
    host.project_save(&s, c, "项目", StorageHint::Project, false)
        .unwrap();
    let id = canvas(&host, &s, c);
    let empty = host.graph_current(&s, c, &id).unwrap();
    let mut view = edit(
        &host,
        &s,
        c,
        &id,
        &empty,
        json!({"op":"branch","label":"主题"}),
    )
    .unwrap();
    // 在合成 PNG 的 IEND 前插入 100000 字节注释，保留完整图片、块长与 CRC。
    let png = include_bytes!("../../icons/32x32.png");
    let (header, end) = png.split_at(png.len() - 12);
    let mut bytes = header.to_vec();
    bytes.extend(100008u32.to_be_bytes());
    bytes.extend(b"tEXtComment\0");
    bytes.extend(std::iter::repeat_n(b'x', 100000));
    bytes.extend(0x5babca9bu32.to_be_bytes());
    bytes.extend(end);
    let screenshot = BASE64_STANDARD.encode(&bytes);
    // 1×1 灰阶 JPEG，单分量零系数。
    let jpeg = "/9j/2wBDAAEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQH/wAALCAABAAEBAREA/8QAJgABAAAAAAAAAAAAAAAAAAAAABABAAAAAAAAAAAAAAAAAAAAAP/aAAgBAQAAPwA//9k=";
    let mut oversized = png.to_vec();
    oversized[16..20].copy_from_slice(&8193u32.to_be_bytes());
    for (format, content, kind) in [
        ("text", " 合成文字\n第二行 ", "text"),
        ("rich", "已转换的中文 & 1 < 2", "text"),
        ("code", "  let n = 42;\n\t// 注释\n", "text"),
        ("link", "https://example.invalid/path#test", "webLink"),
        ("jpeg", jpeg, "image"),
        ("png", screenshot.as_str(), "image"),
    ] {
        view = edit(
            &host,
            &s,
            c,
            &id,
            &view,
            json!({"op":"capture","parent":view.nodes[0].id,"format":format,"content":content}),
        )
        .unwrap();
        let node = json!(view.nodes.last().unwrap());
        assert_eq!(node["kind"], kind);
        assert_eq!(node["state"], "ready");
        assert_eq!(node["capture"], json!({"format":format,"content":content}));
    }
    let path = root.path().join(".folderweave/project.db");
    let before = std::fs::read(&path).unwrap();
    assert!(before.len() > 64 * 1024);
    for invalid in [
        json!({"format":"text","content":" "}),
        json!({"format":"link","content":"file:///tmp/x"}),
        json!({"format":"text","content":"a".repeat(65537)}),
        json!({"format":"png","content":"aGVsbG8="}),
        json!({"format":"png","content":BASE64_STANDARD.encode(oversized)}),
        json!({"format":"png","content":"a".repeat(8*1024*1024+4)}),
        json!({"format":"jpeg","content":screenshot}),
        json!({"parent":view.nodes[1].id,"format":"text","content":"非主题"}),
    ] {
        let mut action = invalid;
        action["op"] = json!("capture");
        assert!(edit(&host, &s, c, &id, &view, action).is_err());
    }
    assert_eq!(std::fs::read(&path).unwrap(), before);
    canvas(&host, &s, c);
    for _ in 0..2 {
        let plan = host.migration_preview(&s, c).unwrap();
        host.migration_apply(&s, c, &plan.token).unwrap();
        assert_eq!(
            json!(host.graph_current(&s, c, &id).unwrap().nodes),
            json!(view.nodes)
        );
    }
    drop(host);
    let host = Desktop::new(home.path().into());
    let s = host.current().unwrap().session;
    let owner = open(&host, &s, root.path());
    let c = owner.cursor.as_str();
    let reopened = host.graph_current(&s, c, &id).unwrap();
    assert_eq!(json!(reopened.nodes), json!(view.nodes));
    let after = edit(
        &host,
        &s,
        c,
        &id,
        &reopened,
        json!({"op":"remove","id":reopened.nodes.last().unwrap().id}),
    )
    .unwrap();
    assert_eq!(after.nodes.len(), 6);
    assert!(std::fs::read(&path).unwrap().len() <= 64 * 1024);
}

#[test]
fn graph_thumbnail_uses_the_authorized_subject_without_navigating_or_trusting_a_replacement() {
    use base64::prelude::*;
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let source = tempdir().unwrap();
    let parked = tempdir().unwrap();
    let bytes = include_bytes!("../../icons/32x32.png");
    let path = source.path().join("样本.png");
    std::fs::write(&path, bytes).unwrap();
    std::fs::create_dir(source.path().join("其他")).unwrap();
    let host = Desktop::new(home.path().into());
    let s = host.current().unwrap().session;
    let owner = open(&host, &s, root.path());
    let source_page = open(&host, &s, source.path());
    let c = owner.cursor.as_str();
    host.project_save(&s, c, "项目", StorageHint::Project, false)
        .unwrap();
    let id = canvas(&host, &s, c);
    let empty = host.graph_current(&s, c, &id).unwrap();
    let targets = host.graph_targets(&s, c, &id, &source_page.tab_id).unwrap();
    let target = targets
        .targets
        .iter()
        .find(|t| t.path == ["样本.png"])
        .unwrap();
    let saved = edit(
        &host,
        &s,
        c,
        &id,
        &empty,
        json!({"op":"capture","format":"file","content":target.id}),
    )
    .unwrap();
    let node = &saved.nodes[0].id;
    let nested = host
        .restore(&s, &source_page.cursor, &["其他".into()], None)
        .unwrap();
    assert!(host
        .graph_thumbnail(&s, c, &id, node, &empty.revision)
        .is_err());
    let preview = || host.graph_thumbnail(&s, c, &id, node, &saved.revision);
    assert_eq!(
        preview().unwrap().unwrap(),
        format!("data:image/png;base64,{}", BASE64_STANDARD.encode(bytes))
    );
    assert_eq!(
        host.active(&s)
            .unwrap()
            .tab(&host.label, &nested.cursor)
            .unwrap()
            .page
            .breadcrumbs,
        nested.breadcrumbs
    );
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    std::fs::rename(&path, parked.path().join("原图")).unwrap();
    std::fs::write(&path, include_bytes!("../../icons/128x128.png")).unwrap();
    assert!(preview().is_err());
    std::fs::rename(&path, parked.path().join("替身")).unwrap();
    std::fs::rename(parked.path().join("原图"), &path).unwrap();
    host.close_tab(&s, Some(&nested.cursor)).unwrap();
    assert!(preview().is_err());
}

#[test]
fn file_review_manual_reconnection_preserves_each_canvas_and_rechecks_the_target_after_restart() {
    let home = tempdir().unwrap();
    let dir = tempdir().unwrap();
    let parked = tempdir().unwrap();
    let old = dir.path().join("报价.txt");
    std::fs::write(&old, "合成报价").unwrap();
    let h = Desktop::new(home.path().into());
    let s = h.current().unwrap().session;
    let page = open(&h, &s, dir.path());
    let c = page.cursor.as_str();
    h.project_save(&s, c, "报价", StorageHint::Project, false)
        .unwrap();
    let mut nodes = Vec::new();
    for _ in 0..2 {
        let id = canvas(&h, &s, c);
        let before = h.graph_current(&s, c, &id).unwrap();
        let targets = h.graph_targets(&s, c, &id, &page.tab_id).unwrap();
        let t = targets
            .targets
            .iter()
            .find(|t| t.path == ["报价.txt"])
            .unwrap();
        let updated = edit(
            &h,
            &s,
            c,
            &id,
            &before,
            json!({"op":"add","kind":"fileReference","target":t.id}),
        )
        .unwrap();
        nodes.push((id, updated.nodes[0].id.clone()));
    }
    let scan = h.catalog(&s, c, None).unwrap().unwrap();
    let source = scan
        .records
        .iter()
        .find(|r| r.path == ["报价.txt"])
        .unwrap()
        .id
        .clone();
    std::fs::rename(&old, parked.path().join("原件")).unwrap();
    std::fs::write(&old, "同名替换").unwrap();
    std::fs::write(dir.path().join("复核稿.txt"), "合成报价").unwrap();
    for (id, node) in &nodes {
        assert!(h.graph_locate(&s, c, id, node).is_err());
    }
    let review = h.file_review(&s, c).unwrap();
    let target = review
        .items
        .iter()
        .find(|r| r.path == ["复核稿.txt"] && r.available)
        .unwrap();
    h.file_reconnect(&s, c, &review.revision, &source, &target.id)
        .unwrap();
    for (id, node) in &nodes {
        assert_eq!(
            h.graph_locate(&s, c, id, node).unwrap().path,
            ["复核稿.txt"]
        );
    }
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = h.current().unwrap().session;
    let page = open(&h, &s, dir.path());
    let c = page.cursor.as_str();
    for (id, node) in &nodes {
        assert_eq!(
            h.graph_locate(&s, c, id, node).unwrap().path,
            ["复核稿.txt"]
        );
    }
    std::fs::rename(dir.path().join("复核稿.txt"), parked.path().join("新稿")).unwrap();
    std::fs::write(dir.path().join("复核稿.txt"), "合成报价").unwrap();
    for (id, node) in &nodes {
        assert!(h.graph_locate(&s, c, id, node).is_err());
    }
}

#[test]
fn file_review_relinks_across_authorized_projects_without_writing_the_referring_project() {
    let home = tempdir().unwrap();
    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    let parked = tempdir().unwrap();
    std::fs::write(b.path().join("客户稿.txt"), "原件").unwrap();
    std::fs::write(b.path().join("签字稿.txt"), "实际定稿").unwrap();
    let h = Desktop::new(home.path().into());
    let s = h.current().unwrap().session;
    let owner = open(&h, &s, a.path());
    let files = open(&h, &s, b.path());
    let c = &owner.cursor;
    let f = &files.cursor;
    for cursor in [c, f] {
        h.project_save(&s, cursor, "项目", StorageHint::Project, false)
            .unwrap();
    }
    let canvas = canvas(&h, &s, c);
    let before = h.graph_current(&s, c, &canvas).unwrap();
    let targets = h.graph_targets(&s, c, &canvas, &files.tab_id).unwrap();
    let reference = targets
        .targets
        .iter()
        .find(|t| t.path == ["客户稿.txt"])
        .unwrap();
    let view = edit(
        &h,
        &s,
        c,
        &canvas,
        &before,
        json!({"op":"add","kind":"fileReference","target":reference.id}),
    )
    .unwrap();
    let node = &view.nodes[0].id;
    let targets = h.graph_targets(&s, c, &canvas, &files.tab_id).unwrap();
    let target = targets
        .targets
        .iter()
        .find(|t| t.path == ["签字稿.txt"])
        .unwrap();
    let both = edit(
        &h,
        &s,
        c,
        &canvas,
        &view,
        json!({"op":"add","kind":"fileReference","target":target.id}),
    )
    .unwrap();
    let other = &both.nodes.iter().find(|n| &n.id != node).unwrap().id;
    assert_eq!(
        h.graph_locate(&s, c, &canvas, other).unwrap().path,
        ["签字稿.txt"]
    );
    let db = a.path().join(".folderweave/project.db");
    let state = std::fs::read(&db).unwrap();
    assert_eq!(
        h.graph_locate(&s, c, &canvas, node).unwrap().path,
        ["客户稿.txt"]
    );
    std::fs::rename(b.path().join("客户稿.txt"), parked.path().join("旧")).unwrap();
    std::fs::write(b.path().join("客户稿.txt"), "同名替换").unwrap();
    assert!(h.graph_locate(&s, c, &canvas, node).is_err());
    let v = h.file_review(&s, f).unwrap();
    let old = v
        .items
        .iter()
        .find(|r| r.path == ["客户稿.txt"] && !r.available)
        .unwrap();
    let next = v
        .items
        .iter()
        .find(|r| r.path == ["签字稿.txt"] && r.available)
        .unwrap();
    h.file_reconnect(&s, f, &v.revision, &old.id, &next.id)
        .unwrap();
    assert_eq!(
        h.graph_locate(&s, c, &canvas, node).unwrap().path,
        ["签字稿.txt"]
    );
    assert_eq!(
        h.graph_locate(&s, c, &canvas, other).unwrap().path,
        ["签字稿.txt"]
    );
    h.close_tab(&s, Some(f)).unwrap();
    assert!(h.graph_locate(&s, c, &canvas, node).is_err());
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = h.current().unwrap().session;
    let owner = open(&h, &s, a.path());
    assert!(h.graph_locate(&s, &owner.cursor, &canvas, node).is_err());
    let files = open(&h, &s, b.path());
    let got = h.graph_locate(&s, &owner.cursor, &canvas, node).unwrap();
    assert_eq!(got.path, ["签字稿.txt"]);
    assert_eq!(got.tab_id, files.tab_id);
    assert_eq!(
        h.graph_locate(&s, &owner.cursor, &canvas, other)
            .unwrap()
            .path,
        ["签字稿.txt"]
    );
    assert_eq!(state, std::fs::read(&db).unwrap());
}
