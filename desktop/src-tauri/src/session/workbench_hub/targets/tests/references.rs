use super::super::super::tests::write_guard;
use super::*;
use serde_json::{json, Value};

fn target(answer: &HubTarget) -> Value {
    json!({"spaceId":answer.space_id,"projectId":answer.project_id,"folderId":answer.folder_id,"kind":answer.kind,"stableId":answer.stable_id,"catalogRevision":answer.catalog_revision})
}

fn reference(id: &str, topic: &str, source: &HubTarget) -> Value {
    json!({"id":id,"kind":"reference","x":10,"y":20,"topicKey":topic,"reference":target(source)})
}

pub(super) fn draft(source: &HubTarget) -> Value {
    json!({"topics":[{"id":"one","name":"主题一"}],"freeCards":[{"kind":"topic","id":"two","title":"主题二"},
        reference("a","topic:one",source),reference("b","card:two",source)]})
}

pub(super) fn save(
    host: &Desktop,
    s: &str,
    state: &HubState,
    meta: &Value,
    op: &str,
) -> Result<HubState> {
    host.hub_project_canvas_meta_save(
        s,
        &state.projects[0].id,
        serde_json::from_value(meta.clone()).unwrap(),
        write_guard(state, op),
    )
}

pub(super) fn wire(state: &HubState) -> Value {
    serde_json::to_value(&state.projects[0].canvas_meta).unwrap()
}

#[test]
fn two_topic_instances_follow_one_original_and_removal_does_not_delete_it() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path();
    fs::write(root.join("合同.txt"), b"source").unwrap();
    fs::create_dir(root.join("改名")).unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = link(&host, s, root);
    let source = host.hub_target_resolve(s, q.clone()).unwrap();
    let initial = host.hub_state_read(s).unwrap();
    let meta = draft(&source);
    let created = save(&host, s, &initial, &meta, "add").unwrap();
    let stored = wire(&created);
    assert_eq!(
        stored["freeCards"][1]["reference"]["stableId"],
        source.stable_id
    );
    assert_eq!(
        stored["freeCards"][2]["reference"],
        stored["freeCards"][1]["reference"]
    );
    assert!(stored["freeCards"][1]["reference"]
        .get("catalogRevision")
        .is_none());
    assert!(!stored.to_string().contains("合同.txt"));
    assert_eq!(
        save(&host, s, &initial, &meta, "add").unwrap().revision,
        created.revision
    );
    drop(host);
    events::rename(root.join("合同.txt"), root.join("改名/新名.txt"));
    events::new_file(root.join("合同.txt"), b"source");
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let state = host.hub_state_read(s).unwrap();
    let rows = host.hub_canvas_targets(s, batch(&q, &state)).unwrap();
    assert_eq!(rows.entries.len(), 1);
    assert_eq!(rows.entries[0].rel_path, ["改名", "新名.txt"]);
    let mut remove = wire(&state);
    remove["freeCards"].as_array_mut().unwrap().remove(1);
    let remaining = save(&host, s, &state, &remove, "remove-a").unwrap();
    assert_eq!(
        host.hub_canvas_targets(s, batch(&q, &remaining))
            .unwrap()
            .entries
            .len(),
        1
    );
    remove["freeCards"].as_array_mut().unwrap().remove(1);
    let removed = save(&host, s, &remaining, &remove, "remove-b").unwrap();
    assert!(host
        .hub_canvas_targets(s, batch(&q, &removed))
        .unwrap()
        .entries
        .is_empty());
    assert_eq!(fs::read(root.join("改名/新名.txt")).unwrap(), b"source");
    assert_eq!(fs::read(root.join("合同.txt")).unwrap(), b"source");
}

#[test]
fn reference_rejects_invalid_topic_scope_path_and_unsolicited_target_change() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path();
    fs::write(root.join("合同.txt"), b"source").unwrap();
    fs::write(root.join("副本.txt"), b"source").unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = link(&host, s, root);
    let source = host.hub_target_resolve(s, q.clone()).unwrap();
    let initial = host.hub_state_read(s).unwrap();
    let meta = draft(&source);
    for (key, value) in [
        ("topicKey", json!("card:a")),
        ("topicKey", json!("topic:missing")),
        ("refRelPath", json!(["合同.txt"])),
        ("content", json!("/private/file")),
        ("reference", Value::Null),
    ] {
        let mut bad = meta.clone();
        bad["freeCards"][1][key] = value;
        assert!(save(&host, s, &initial, &bad, "bad").is_err(), "{key}");
    }
    for key in [
        "spaceId",
        "projectId",
        "folderId",
        "catalogRevision",
        "stableId",
    ] {
        let mut bad = meta.clone();
        bad["freeCards"][1]["reference"][key] = json!("other");
        assert!(save(&host, s, &initial, &bad, "bad").is_err(), "{key}");
    }
    let created = save(&host, s, &initial, &meta, "good").unwrap();
    let second = host
        .hub_target_resolve(
            s,
            HubTargetQuery {
                expected_revision: created.revision,
                selector: Selector::Entry {
                    rel_path: vec!["副本.txt".into()],
                },
                ..q
            },
        )
        .unwrap();
    let mut rewire = wire(&created);
    rewire["freeCards"][1]["reference"] = target(&second);
    assert!(save(&host, s, &created, &rewire, "rewire").is_err());
    assert_eq!(host.hub_state_read(s).unwrap().revision, created.revision);
}

#[test]
fn reference_history_rejects_a_forged_peer_or_stale_snapshot_and_rechecks_current_root() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path().join("资料");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("合同.txt"), b"source").unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let page = host
        .selected(s, host.begin(s).unwrap(), Some(&root))
        .unwrap()
        .unwrap();
    let peer = host
        .window(&host.detach(s, &page.cursor, None).unwrap())
        .unwrap();
    let q = link(&host, s, &root);
    let source = host.hub_target_resolve(s, q.clone()).unwrap();
    let initial = host.hub_state_read(s).unwrap();
    let state = save(&host, s, &initial, &draft(&source), "create").unwrap();
    let snapshot = wire(&state);
    let mut remove = snapshot.clone();
    remove["freeCards"].as_array_mut().unwrap().remove(1);
    let deleted = save(&host, s, &state, &remove, "delete").unwrap();
    assert!(save(&peer, s, &deleted, &snapshot, "peer").is_err());
    for (field, value) in [
        ("id", json!("altered")),
        ("topicKey", json!("card:two")),
        ("x", json!(43)),
    ] {
        let mut forged = snapshot.clone();
        forged["freeCards"][1][field] = value;
        assert!(save(&host, s, &deleted, &forged, "forged").is_err());
    }
    let mut forged = snapshot.clone();
    forged["freeCards"][1]["reference"]["stableId"] = json!("a".repeat(64));
    assert!(save(&host, s, &deleted, &forged, "forged").is_err());
    let moved = files.path().join("原目录");
    fs::rename(&root, &moved).unwrap();
    fs::create_dir(&root).unwrap();
    fs::write(root.join("合同.txt"), b"source").unwrap();
    assert!(save(&host, s, &deleted, &snapshot, "undo").is_err());
    fs::rename(&root, files.path().join("副本")).unwrap();
    fs::rename(moved, &root).unwrap();
    let restored = save(&host, s, &deleted, &snapshot, "undo").unwrap();
    assert_eq!(wire(&restored), snapshot);
    let deleted = save(&host, s, &restored, &remove, "redo").unwrap();
    let touched = peer.hub_project_touch(s, &q.project_id).unwrap();
    assert!(touched.revision > deleted.revision);
    assert!(save(&host, s, &touched, &snapshot, "stale").is_err());
    let revoked = peer
        .hub_project_unlink_folder(s, &q.project_id, &q.folder_id)
        .unwrap();
    assert!(save(&host, s, &revoked, &snapshot, "revoked").is_err());
}

#[test]
fn blank_canvas_references_require_verified_targets_and_round_trip_undo() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    fs::write(files.path().join("合同.txt"), b"source").unwrap();
    fs::create_dir(files.path().join("目录")).unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = link(&h, s, files.path());
    let file = h.hub_target_resolve(s, q.clone()).unwrap();
    let dir = h
        .hub_target_resolve(
            s,
            HubTargetQuery {
                kind: TargetKind::Folder,
                selector: Selector::Entry {
                    rel_path: vec!["目录".into()],
                },
                ..q.clone()
            },
        )
        .unwrap();
    let state = h.hub_state_read(s).unwrap();
    let input = json!({"freeCards":[
        {"id":"a","kind":"reference","x":30,"y":40,"reference":target(&file)},
        {"id":"b","kind":"reference","x":200,"y":40,"reference":target(&dir)}
    ]});
    for key in ["", "topic:missing", "card:b"] {
        let mut invalid = input.clone();
        invalid["freeCards"][0]["topicKey"] = json!(key);
        assert!(save(&h, s, &state, &invalid, "bad").is_err());
    }
    for field in [
        "spaceId",
        "projectId",
        "folderId",
        "stableId",
        "catalogRevision",
    ] {
        let mut invalid = input.clone();
        invalid["freeCards"][0]["reference"][field] = json!("other");
        assert!(save(&h, s, &state, &invalid, "bad").is_err(), "{field}");
    }
    let created = save(&h, s, &state, &input, "put").unwrap();
    let snapshot = wire(&created);
    for card in snapshot["freeCards"].as_array().unwrap() {
        assert!(card.get("topicKey").is_none());
        assert!(card["reference"].get("catalogRevision").is_none());
    }
    assert!(!snapshot.to_string().contains("合同.txt"));
    assert_eq!(
        h.hub_canvas_targets(s, batch(&q, &created))
            .unwrap()
            .entries
            .len(),
        2
    );
    let removed = save(&h, s, &created, &wire(&state), "remove").unwrap();
    let restored = save(&h, s, &removed, &snapshot, "undo").unwrap();
    assert_eq!(wire(&restored), snapshot);
    let removed = save(&h, s, &restored, &wire(&state), "redo").unwrap();
    assert!(h
        .hub_canvas_targets(s, batch(&q, &removed))
        .unwrap()
        .entries
        .is_empty());
    let revoked = h
        .hub_project_unlink_folder(s, &q.project_id, &q.folder_id)
        .unwrap();
    assert!(save(&h, s, &revoked, &snapshot, "stale").is_err());
    assert!(save(&h, s, &revoked, &input, "unbound").is_err());
    assert_eq!(fs::read(files.path().join("合同.txt")).unwrap(), b"source");
    assert!(files.path().join("目录").is_dir());
}
