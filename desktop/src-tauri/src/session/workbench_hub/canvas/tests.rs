use super::super::tests::write_guard;
use super::*;
use crate::session::workbench_hub::tests::events;
use serde_json::{json, Value};
use tempfile::tempdir;

fn project(host: &Desktop, s: &str) -> HubState {
    host.hub_project_create(
        s,
        HubProjectCreateInput {
            name: "画布".into(),
            ..Default::default()
        },
    )
    .unwrap()
}
fn save(host: &Desktop, s: &str, state: &HubState, op: &str, meta: Value) -> Result<HubState> {
    host.hub_project_canvas_meta_save(
        s,
        &state.projects[0].id,
        serde_json::from_value(meta).unwrap(),
        write_guard(state, op),
    )
}
fn cards() -> Value {
    json!([
        {"id":"t","kind":"topic","title":"主题","x":30,"y":40},
        {"id":"x","kind":"text","content":"文字","x":45,"y":10},
        {"id":"w","kind":"url","content":"https://example.invalid/view","x":30,"y":15}
    ])
}
fn relation(id: &str, label: &str) -> Value {
    json!({"id":id,"label":label,"fromKey":"card:t","toKey":"card:x","direction":"forward","shape":"elbow","width":3,"dashed":true,"color":"#123456","fromPort":"left","toPort":"top","hidden":false})
}
#[test]
fn parallel_relations_rewire_undo_reopen_and_validate_before_publish() {
    let home = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let initial = project(&host, s);
    let meta = json!({"freeCards":cards(),"links":[relation("one","依据"),relation("two","替代")]});
    let first = save(&host, s, &initial, "parallel", meta.clone()).unwrap();
    let wire = serde_json::to_value(&first.projects[0].canvas_meta).unwrap();
    assert_eq!(wire["links"], meta["links"]);
    let mut changed = meta.clone();
    changed["links"][1]["toKey"] = json!("card:w");
    changed["links"][1]["direction"] = json!("both");
    changed["links"][1]["shape"] = json!("curve");
    changed["links"][1]["hidden"] = json!(true);
    let reconnected = save(&host, s, &first, "reconnect", changed).unwrap();
    let restored = save(&host, s, &reconnected, "undo", meta.clone()).unwrap();
    drop(host);
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    assert_eq!(
        host.hub_state_read(s).unwrap().projects[0].canvas_meta,
        first.projects[0].canvas_meta
    );
    for (key, value) in [
        ("width", json!(9)),
        ("color", json!("url(http://example.invalid)")),
        ("fromKey", json!("other::secret")),
        ("id", json!("two")),
        ("toKey", json!("card:missing")),
    ] {
        let mut invalid = meta.clone();
        invalid["links"][0][key] = value;
        assert!(
            save(&host, s, &restored, "invalid", invalid).is_err(),
            "{key}"
        );
    }
    let mut invalid = meta;
    invalid["freeCards"][2]["content"] = json!("javascript:alert(1)");
    assert!(save(&host, s, &restored, "bad-url", invalid).is_err());
    assert_eq!(host.hub_state_read(s).unwrap().revision, restored.revision);
}

fn target_wire(answer: &targets::HubTarget) -> Value {
    json!({"spaceId":answer.space_id,"projectId":answer.project_id,"folderId":answer.folder_id,"kind":answer.kind,"stableId":answer.stable_id,"catalogRevision":answer.catalog_revision})
}

#[test]
fn file_endpoints_require_explicit_current_selection_and_survive_restart() {
    use targets::{HubTargetQuery, Selector, TargetKind};
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path();
    for name in ["甲", "乙"] {
        fs::write(root.join(name), b"same").unwrap();
    }
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let project_id = project(&host, s).projects[0].id.clone();
    let initial = host
        .hub_project_link_folder_path(s, &project_id, root, None)
        .unwrap();
    let folder_id = initial.projects[0].folders[0].id.clone();
    let q = HubTargetQuery {
        space_id: initial.space_id.clone(),
        project_id: project_id.clone(),
        folder_id: folder_id.clone(),
        expected_revision: initial.revision,
        kind: TargetKind::File,
        selector: Selector::Entry {
            rel_path: vec!["甲".into()],
        },
    };
    let first = host.hub_target_resolve(s, q.clone()).unwrap();
    let second = host
        .hub_target_resolve(
            s,
            HubTargetQuery {
                selector: Selector::Entry {
                    rel_path: vec!["乙".into()],
                },
                ..q.clone()
            },
        )
        .unwrap();
    let mut link = relation("files", "依据");
    link["fromKey"] = json!(format!("target:{}", first.stable_id));
    link["toKey"] = json!(format!("target:{}", second.stable_id));
    link["fromTarget"] = target_wire(&first);
    link["toTarget"] = target_wire(&second);
    let mut bad = link.clone();
    bad["fromTarget"]["catalogRevision"] = json!("stale");
    assert!(save(&host, s, &initial, "files", json!({"links":[bad]})).is_err());
    let mut bad = link.clone();
    bad["toTarget"]["spaceId"] = json!("another");
    assert!(save(&host, s, &initial, "files", json!({"links":[bad]})).is_err());
    let mut other = link.clone();
    other["id"] = json!("other");
    other["label"] = json!("替代");
    let saved = save(&host, s, &initial, "files", json!({"links":[link,other]})).unwrap();
    let wire = serde_json::to_value(&saved.projects[0].canvas_meta).unwrap();
    assert_eq!(wire["links"][0]["fromTarget"]["stableId"], first.stable_id);
    assert!(wire["links"][0]["fromTarget"]
        .get("catalogRevision")
        .is_none());
    drop(host);
    events::rename(root.join("甲"), root.join("丙"));
    events::new_file(root.join("甲"), b"replacement");
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let case = host.hub_state_read(s).unwrap();
    assert_eq!(case.projects[0].canvas_meta, saved.projects[0].canvas_meta);
    let rows = host
        .hub_canvas_targets(
            s,
            targets::TodoTargetsQuery {
                space_id: case.space_id.clone(),
                project_id,
                folder_id,
                expected_revision: case.revision,
            },
        )
        .unwrap();
    assert_eq!(rows.entries.len(), 2);
    assert_eq!(
        rows.entries
            .iter()
            .find(|e| e.stable_id == first.stable_id)
            .unwrap()
            .rel_path,
        ["丙"]
    );
    assert!(!serde_json::to_string(&rows).unwrap().contains("todoIds"));
    let mut style = wire;
    style["links"][0]["hidden"] = json!(true);
    style["links"][0]["shape"] = json!("straight");
    let edited = save(&host, s, &case, "style", style).unwrap();
    let raw: Value =
        serde_json::from_slice(&fs::read(host.hub_state_path(&case.space_id)).unwrap()).unwrap();
    assert!(raw["activities"].get("style").is_none());
    assert_eq!(fs::read(root.join("丙")).unwrap(), b"same");
    assert_eq!(edited.revision, case.revision + 1);
}

const PIXEL:&str="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
fn photo(data: &str) -> Value {
    json!({"freeCards":[{"id":"p","kind":"image","content":"","imageDataUrl":data,"x":14,"y":28}]})
}

#[test]
fn image_write_failure_is_atomic_and_retriable_without_inline_or_remote_images() {
    let home = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let initial = project(&host, s);
    let snapshot = host.hub_state_path(&initial.space_id);
    let before = fs::read(&snapshot).unwrap();
    let dir = home.path().join("hub-canvas-images");
    fs::write(&dir, b"occupied").unwrap();
    assert!(save(&host, s, &initial, "image", photo(PIXEL)).is_err());
    assert_eq!(fs::read(&snapshot).unwrap(), before);
    fs::remove_file(&dir).unwrap();
    for bad in [
        "https://example.invalid/p.png",
        "data:image/png;base64,iVBORw==",
        "data:image/svg+xml;base64,PHN2Zz4=",
        "data:image/jpeg;base64,AAAA",
    ] {
        assert!(save(&host, s, &initial, "image", photo(bad)).is_err());
    }
    let large = format!("data:image/png;base64,{}", "A".repeat(8 * 1024 * 1024 + 4));
    assert!(save(&host, s, &initial, "image", photo(&large)).is_err());
    assert_eq!(fs::read(&snapshot).unwrap(), before);
    let saved = save(&host, s, &initial, "image", photo(PIXEL)).unwrap();
    let wire = serde_json::to_value(&saved.projects[0].canvas_meta).unwrap();
    assert!(wire["freeCards"][0]["attachmentId"].is_string());
    assert!(wire["freeCards"][0].get("imageDataUrl").is_none());
    assert!(!fs::read_to_string(&snapshot).unwrap().contains("iVBOR"));
    assert_eq!(
        save(&host, s, &initial, "image", photo(PIXEL))
            .unwrap()
            .revision,
        saved.revision
    );
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
}

#[test]
fn photo_is_private_to_scope_and_backup_not_delivery_package() {
    let home = tempdir().unwrap();
    let export = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let initial = project(&host, s);
    let mut meta = photo(PIXEL);
    meta["freeCards"]
        .as_array_mut()
        .unwrap()
        .push(cards()[0].clone());
    let mut edge = relation("e", "照片");
    edge["toKey"] = json!("card:p");
    meta["links"] = json!([edge]);
    let state = save(&host, s, &initial, "paste", meta).unwrap();
    let p = &state.projects[0];
    let id = p.canvas_meta.free_cards[0]
        .attachment_id
        .as_deref()
        .unwrap();
    let backup = host.hub_backup_create(s, None).unwrap();
    assert_eq!(
        host.hub_canvas_image_read(s, &p.id, "p", id).unwrap(),
        PIXEL
    );
    assert!(host.hub_canvas_image_read(s, &p.id, "t", id).is_err());
    assert!(host.hub_canvas_image_read(s, "foreign", "p", id).is_err());
    let mut forged = serde_json::to_value(&p.canvas_meta).unwrap();
    forged["freeCards"][0]["id"] = json!("forged");
    forged["links"] = json!([]);
    assert!(save(&host, s, &state, "forged", forged).is_err());
    save(&host, s, &state, "remove", json!({})).unwrap();
    assert!(host.hub_canvas_image_read(s, &p.id, "p", id).is_err());
    drop(host);
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let restored = host.hub_backup_restore(s, &backup.id).unwrap();
    assert_eq!(restored.projects[0].canvas_meta, p.canvas_meta);
    assert_eq!(
        host.hub_canvas_image_read(s, &p.id, "p", id).unwrap(),
        PIXEL
    );
    host.hub_package_export_to(s, export.path(), &HubPackageExportOptions::default())
        .unwrap();
    let package = fs::read_dir(export.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let raw = fs::read_to_string(package.join("data.json")).unwrap();
    assert!(!raw.contains(id));
    assert!(!raw.contains("iVBOR"));
    let data: HubPackageData = serde_json::from_str(&raw).unwrap();
    assert_eq!(data.projects[0].canvas_meta.free_cards.len(), 1);
    assert!(data.projects[0].canvas_meta.links.is_empty());
    let other = host.change(|store| store.create(s, "另一个空间")).unwrap();
    assert!(host
        .hub_canvas_image_read(&other.session, &p.id, "p", id)
        .is_err());
    assert!(host.hub_canvas_image_read(s, &p.id, "p", id).is_err());
    let other_state = project(&host, &other.session);
    assert!(save(
        &host,
        &other.session,
        &other_state,
        "reuse",
        serde_json::to_value(&p.canvas_meta).unwrap()
    )
    .is_err());
}

#[test]
fn failed_second_image_rolls_back_the_first_file_and_all_changes() {
    let home = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let initial = project(&host, s);
    let mut batch = photo(PIXEL);
    batch["freeCards"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"q","kind":"image","imageDataUrl":"data:image/png;base64,AAAA"}));
    assert!(save(&host, s, &initial, "two", batch).is_err());
    assert_eq!(host.hub_state_read(s).unwrap(), initial);
    let dir = home.path().join("hub-canvas-images");
    assert!(!dir.exists() || fs::read_dir(dir).unwrap().next().is_none());
}

#[test]
fn approved_directory_media_are_references_not_private_uploads() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path().join("材料");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("图.png"), b"photo").unwrap();
    fs::write(root.join("片.mov"), b"video").unwrap();
    fs::write(root.join("文.txt"), b"text").unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let id = project(&host, s).projects[0].id.clone();
    let initial = host
        .hub_project_link_folder_path(s, &id, &root, None)
        .unwrap();
    let folder = &initial.projects[0].folders[0].id;
    let reference = |kind: &str, name: &str, fid: &str| json!({"id":kind,"kind":kind,"title":name,"refFolderId":fid,"refRelPath":[name],"content":name});
    let valid = json!({"freeCards":[reference("image","图.png",folder),reference("video","片.mov",folder)]});
    for wrong in [
        reference("image", "文.txt", folder),
        reference("video", "图.png", folder),
        reference("image", "../图.png", folder),
        reference("image", "图.png", "foreign"),
    ] {
        assert!(save(&host, s, &initial, "bad", json!({"freeCards":[wrong]})).is_err());
    }
    let saved = save(&host, s, &initial, "valid", valid.clone()).unwrap();
    assert!(saved.projects[0]
        .canvas_meta
        .free_cards
        .iter()
        .all(|c| c.attachment_id.is_none()));
    assert!(!home.path().join("hub-canvas-images").exists());
    assert_eq!(fs::read(root.join("图.png")).unwrap(), b"photo");
    fs::rename(&root, files.path().join("原目录")).unwrap();
    fs::create_dir(&root).unwrap();
    fs::write(root.join("图.png"), b"other").unwrap();
    let mut replaced = valid;
    replaced["freeCards"][0]["id"] = json!("changed");
    assert!(save(&host, s, &saved, "replaced", replaced).is_err());
}

#[test]
fn legacy_path_links_are_not_inferred_or_reused_for_a_new_relation() {
    let home = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let initial = project(&host, s);
    let path = host.hub_state_path(&initial.space_id);
    let mut raw: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let mut meta =
        json!({"links":[{"id":"old","label":"旧关系","fromKey":"a::合同","toKey":"b::合同"}]});
    raw["projects"][0]["canvasMeta"] = meta.clone();
    fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();
    meta["links"][0]["color"] = json!("#345678");
    let saved = save(&host, s, &initial, "style", meta.clone()).unwrap();
    let old = &saved.projects[0].canvas_meta.links[0];
    assert!(old.from_target.is_none() && old.to_target.is_none());
    assert_eq!(old.from_key, "a::合同");
    meta["links"][0]["id"] = json!("new");
    assert!(save(&host, s, &saved, "forged", meta).is_err());
}

fn legacy_pair(host: &Desktop, s: &str, root: &Path) -> (HubState, Value) {
    let id = project(host, s).projects[0].id.clone();
    let linked = host
        .hub_project_link_folder_path(s, &id, root, None)
        .unwrap();
    let folder = &linked.projects[0].folders[0].id;
    let meta = json!({"freeCards":cards(),"links":[{
        "id":"old","label":"旧关系","fromKey":format!("{folder}::合同.txt"),"toKey":format!("{folder}::样张.txt")
    }]});
    let path = host.hub_state_path(&linked.space_id);
    let mut raw: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    raw["projects"][0]["canvasMeta"] = meta.clone();
    fs::write(path, serde_json::to_vec(&raw).unwrap()).unwrap();
    (host.hub_state_read(s).unwrap(), meta)
}

#[test]
fn legacy_history_allows_real_rewire_and_delete_undo_redo_only_in_the_origin_window() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path();
    fs::write(root.join("合同.txt"), b"source").unwrap();
    fs::write(root.join("样张.txt"), b"sample").unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let page = host
        .selected(s, host.begin(s).unwrap(), Some(root))
        .unwrap()
        .unwrap();
    let peer = host
        .window(&host.detach(s, &page.cursor, None).unwrap())
        .unwrap();
    let (state, old) = legacy_pair(&host, s, root);
    let mut changed = old.clone();
    changed["links"][0]["toKey"] = json!("card:x");
    let saved = save(&host, s, &state, "rewire", changed.clone()).unwrap();
    assert!(save(&peer, s, &saved, "peer", old.clone()).is_err());
    for (field, value) in [
        ("id", json!("other")),
        ("toKey", json!("foreign::合同.txt")),
        ("label", json!("改写旧快照")),
    ] {
        let mut forged = old.clone();
        forged["links"][0][field] = value;
        assert!(save(&host, s, &saved, "forged", forged).is_err());
    }
    let undone = save(&host, s, &saved, "undo", old.clone()).unwrap();
    assert_eq!(
        undone.projects[0].canvas_meta,
        state.projects[0].canvas_meta
    );
    let redone = save(&host, s, &undone, "redo", changed).unwrap();
    assert_eq!(
        redone.projects[0].canvas_meta,
        saved.projects[0].canvas_meta
    );
    let restored = save(&host, s, &redone, "undo-again", old.clone()).unwrap();
    let mut empty = old.clone();
    empty["links"] = json!([]);
    let deleted = save(&host, s, &restored, "delete", empty.clone()).unwrap();
    let mut reversed = old.clone();
    reversed["links"][0]["toKey"] = old["links"][0]["fromKey"].clone();
    reversed["links"][0]["fromKey"] = old["links"][0]["toKey"].clone();
    assert!(save(&host, s, &deleted, "swap", reversed).is_err());
    let restored = save(&host, s, &deleted, "restore", old.clone()).unwrap();
    assert_eq!(
        restored.projects[0].canvas_meta,
        state.projects[0].canvas_meta
    );
    let deleted = save(&host, s, &restored, "redo-delete", empty).unwrap();
    let external = peer.hub_project_touch(s, &deleted.projects[0].id).unwrap();
    assert!(save(&host, s, &external, "too-late", old).is_err());
}

#[test]
fn legacy_history_cannot_cross_projects_spaces_or_a_replaced_or_revoked_root() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path().join("目录");
    fs::create_dir(&root).unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let (_, old) = legacy_pair(&host, s, &root);
    let initial = project(&host, s);
    let saved = save(&host, s, &initial, "delete", json!({})).unwrap();
    let foreign = &initial.projects[1].id;
    assert!(host
        .hub_project_canvas_meta_save(
            s,
            foreign,
            serde_json::from_value(old.clone()).unwrap(),
            write_guard(&saved, "foreign")
        )
        .is_err());
    fs::rename(&root, files.path().join("移走")).unwrap();
    fs::create_dir(&root).unwrap();
    assert!(save(&host, s, &saved, "changed", old.clone()).is_err());
    let p = &saved.projects[0];
    let revoked = host
        .hub_project_unlink_folder(s, &p.id, &p.folders[0].id)
        .unwrap();
    assert!(save(&host, s, &revoked, "revoked", old.clone()).is_err());
    let other = host.change(|store| store.create(s, "新空间")).unwrap();
    let state = project(&host, &other.session);
    assert!(save(&host, &other.session, &state, "other", old).is_err());
}

#[test]
fn legacy_history_keeps_at_most_thirty_undo_steps() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let (initial, original) = legacy_pair(&host, s, files.path());
    let mut drafts = vec![original.clone()];
    let mut state = initial;
    for step in 1..=31 {
        let mut next = original.clone();
        next["links"] = json!([]);
        next["freeCards"][0]["x"] = json!(step);
        state = save(&host, s, &state, &format!("move-{step}"), next.clone()).unwrap();
        drafts.push(next);
    }
    for step in (1..31).rev() {
        state = save(
            &host,
            s,
            &state,
            &format!("undo-{step}"),
            drafts[step].clone(),
        )
        .unwrap();
    }
    assert!(save(&host, s, &state, "expired", original).is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn failed_legacy_replay_does_not_consume_the_undo_step() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let (initial, old) = legacy_pair(&host, s, files.path());
    let removed = save(&host, s, &initial, "delete", json!({})).unwrap();
    let path = host.hub_state_path(&initial.space_id);
    let dir = path.parent().unwrap();
    let mode = fs::metadata(dir).unwrap().permissions();
    fs::set_permissions(dir, fs::Permissions::from_mode(0o500)).unwrap();
    let failure = save(&host, s, &removed, "restore", old.clone());
    fs::set_permissions(dir, mode).unwrap();
    assert!(failure.is_err());
    let restored = save(&host, s, &removed, "restore", old.clone()).unwrap();
    assert_eq!(
        restored.projects[0].canvas_meta,
        initial.projects[0].canvas_meta
    );
    let user_edit = save(
        &host,
        s,
        &restored,
        "new-edit",
        json!({"freeCards":cards()}),
    )
    .unwrap();
    assert!(save(
        &host,
        s,
        &user_edit,
        "replay-other",
        json!({"links":[{"id":"old","fromKey":"wrong::合同","toKey":"b::样张"}]})
    )
    .is_err());
}

#[test]
fn stable_style_requires_original_proof_and_tracks_renames_not_replacements() {
    use targets::{HubTargetQuery, Selector, TargetKind};
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path();
    fs::write(root.join("原件.txt"), b"same").unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let project_id = project(&host, s).projects[0].id.clone();
    let state = host
        .hub_project_link_folder_path(s, &project_id, root, None)
        .unwrap();
    let folder_id = state.projects[0].folders[0].id.clone();
    let target = host
        .hub_target_resolve(
            s,
            HubTargetQuery {
                space_id: state.space_id.clone(),
                project_id: project_id.clone(),
                folder_id: folder_id.clone(),
                expected_revision: state.revision,
                kind: TargetKind::File,
                selector: Selector::Entry {
                    rel_path: vec!["原件.txt".into()],
                },
            },
        )
        .unwrap();
    let key = format!("target:{}", target.stable_id);
    let mut meta = json!({"nodeStyles":{(&key):{"note":"核验","color":"green","target":target_wire(&target)}}});
    let mut stale = meta.clone();
    stale["nodeStyles"][&key]["target"]["catalogRevision"] = json!("stale");
    assert!(save(&host, s, &state, "stale", stale).is_err());
    let saved = save(&host, s, &state, "style-add", meta.clone()).unwrap();
    let wire = json!(saved.projects[0].canvas_meta);
    assert_eq!(
        wire["nodeStyles"][&key]["target"]["stableId"],
        target.stable_id
    );
    assert!(wire["nodeStyles"][&key]["target"]
        .get("catalogRevision")
        .is_none());
    let undo = save(&host, s, &saved, "style-undo", json!({})).unwrap();
    let redo = save(&host, s, &undo, "style-redo", wire.clone()).unwrap();
    drop(host);
    fs::rename(root.join("原件.txt"), root.join("改名.txt")).unwrap();
    fs::write(root.join("原件.txt"), b"same").unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let state = host.hub_state_read(s).unwrap();
    assert_eq!(state.revision, redo.revision);
    assert!(save(&host, s, &state, "forge-delete", json!({})).is_err());
    meta["nodeStyles"][&key]["note"] = json!("错误新备注");
    assert!(save(&host, s, &state, "expired-edit", meta.clone()).is_err());
    let rows = host
        .hub_canvas_targets(
            s,
            targets::TodoTargetsQuery {
                space_id: state.space_id.clone(),
                project_id,
                folder_id,
                expected_revision: state.revision,
            },
        )
        .unwrap();
    assert_eq!(rows.entries.len(), 1);
    assert_eq!(rows.entries[0].rel_path, ["改名.txt"]);
    meta["nodeStyles"][&key]["note"] = json!("");
    meta["nodeStyles"][&key]["color"] = Value::Null;
    assert!(save(&host, s, &state, "expired-clear", meta.clone()).is_err());
    meta["nodeStyles"][&key]["target"]["catalogRevision"] = json!(rows.catalog_revision);
    let cleared = save(&host, s, &state, "clear", meta).unwrap();
    assert!(cleared.projects[0].canvas_meta.node_styles.is_empty());
    fs::remove_file(root.join("改名.txt")).unwrap();
    assert!(save(&host, s, &cleared, "missing-undo", wire).is_err());
}

#[test]
fn stable_root_clear_preserves_preferences_and_private_history_but_never_exports_targets() {
    use targets::{HubTargetQuery, Selector, TargetKind};
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let export = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let project_id = project(&host, s).projects[0].id.clone();
    let linked = host
        .hub_project_link_folder_path(s, &project_id, files.path(), None)
        .unwrap();
    let folder_id = linked.projects[0].folders[0].id.clone();
    let legacy = format!("{folder_id}::");
    let mut state = host.load_hub_state_raw(&linked.space_id).unwrap();
    state.projects[0].canvas_meta.node_styles.insert(
        legacy.clone(),
        serde_json::from_value(
            json!({"note":"旧根事项","color":"gray","sortMode":"time","pinned":true}),
        )
        .unwrap(),
    );
    host.persist_hub_state(&mut state).unwrap();
    let root = host
        .hub_target_resolve(
            s,
            HubTargetQuery {
                space_id: state.space_id.clone(),
                project_id: project_id.clone(),
                folder_id: folder_id.clone(),
                expected_revision: state.revision,
                kind: TargetKind::Folder,
                selector: Selector::Entry { rel_path: vec![] },
            },
        )
        .unwrap();
    let key = format!("target:{}", root.stable_id);
    let old = json!(state.projects[0].canvas_meta);
    let mut meta = old.clone();
    meta["nodeStyles"][&key] = json!({"note":"","color":null,"target":target_wire(&root)});
    assert!(save(&host, s, &state, "direct-remove", json!({})).is_err());
    let clean = save(&host, s, &state, "clear-legacy", meta.clone()).unwrap();
    let n = &clean.projects[0].canvas_meta.node_styles[&legacy];
    assert!(
        n.pinned
            && n.note.is_empty()
            && n.color.is_none()
            && n.sort_mode.as_deref() == Some("time")
    );
    let undo = save(&host, s, &clean, "legacy-undo", old).unwrap();
    assert_eq!(undo.projects[0].canvas_meta, state.projects[0].canvas_meta);
    for change in [
        json!({"note":"错误值","color":"#001122","target":target_wire(&root)}),
        json!({"note":"错".repeat(4097),"target":target_wire(&root)}),
        json!({"note":"绕过身份","hidden":true,"target":target_wire(&root)}),
    ] {
        meta["nodeStyles"][&key] = change;
        assert!(save(&host, s, &undo, "bad-style", meta.clone()).is_err());
    }
    meta["nodeStyles"][&key] =
        json!({"note":"专属新备注","color":"blue","target":target_wire(&root)});
    let mut foreign = meta.clone();
    foreign["nodeStyles"][&key]["target"]["spaceId"] = json!("elsewhere");
    assert!(save(&host, s, &undo, "foreign", foreign).is_err());
    let marked = save(&host, s, &undo, "root-note", meta).unwrap();
    let backup = host.hub_backup_create(s, None).unwrap();
    host.hub_package_export_to(s, export.path(), &HubPackageExportOptions::default())
        .unwrap();
    let package = fs::read_dir(export.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let raw = fs::read_to_string(package.join("data.json")).unwrap();
    assert!(!raw.contains(&root.stable_id) && !raw.contains("专属新备注"));
    let restored = host.hub_backup_restore(s, &backup.id).unwrap();
    assert_eq!(
        restored.projects[0].canvas_meta,
        marked.projects[0].canvas_meta
    );
}

#[test]
fn reauthorizing_a_replacement_root_never_inherits_legacy_notes_or_color() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path().join("目录");
    fs::create_dir(&root).unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let id = project(&host, s).projects[0].id.clone();
    let linked = host
        .hub_project_link_folder_path(s, &id, &root, None)
        .unwrap();
    let folder = &linked.projects[0].folders[0].id;
    let key = format!("{folder}::");
    let mut state = host.load_hub_state_raw(&linked.space_id).unwrap();
    state.projects[0].canvas_meta.node_styles.insert(
        key.clone(),
        serde_json::from_value(json!({"note":"原根专属","color":"red","pinned":true})).unwrap(),
    );
    host.persist_hub_state(&mut state).unwrap();
    let backup = host.hub_backup_create(s, None).unwrap();
    let same = host.hub_backup_restore(s, &backup.id).unwrap();
    assert_eq!(same.projects[0].canvas_meta, state.projects[0].canvas_meta);
    fs::rename(&root, files.path().join("旧目录")).unwrap();
    fs::create_dir(&root).unwrap();
    let relinked = host
        .hub_project_link_folder_path(s, &id, &root, None)
        .unwrap();
    let restored = host.hub_backup_restore(s, &backup.id).unwrap();
    for state in [relinked, restored] {
        let meta = &state.projects[0].canvas_meta;
        let style = &meta.node_styles[&key];
        assert!(style.note.is_empty() && style.color.is_none() && style.pinned);
        assert!(serde_json::to_string(meta).unwrap().contains("原根专属"));
        let rows = host
            .hub_canvas_targets(
                s,
                targets::TodoTargetsQuery {
                    space_id: state.space_id.clone(),
                    project_id: id.clone(),
                    folder_id: folder.clone(),
                    expected_revision: host.hub_state_read(s).unwrap().revision,
                },
            )
            .unwrap();
        assert!(rows.entries.is_empty());
    }
}
