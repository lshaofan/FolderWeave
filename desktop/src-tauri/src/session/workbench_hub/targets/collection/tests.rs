use super::super::super::tests::write_guard;
use super::*;
use serde_json::{from_value, json, Value};
use tempfile::tempdir;

fn read(host: &Desktop, s: &str, state: &HubState) -> View {
    host.hub_inbox_read(
        s,
        from_value(json!({"spaceId":state.space_id,"expectedRevision":state.revision})).unwrap(),
    )
    .unwrap()
}
fn edit(host: &Desktop, s: &str, state: &HubState, input: Value, op: &str) -> Result<HubState> {
    host.hub_inbox_edit(s, from_value(input).unwrap(), write_guard(state, op))
}
fn topic(host: &Desktop, s: &str, state: &HubState, p: &str) -> HubState {
    host.hub_project_canvas_meta_save(
        s,
        p,
        from_value(json!({"topics":[{"id":"a","name":"归档"}]})).unwrap(),
        write_guard(state, "topic"),
    )
    .unwrap()
}
fn selection(host: &Desktop, s: &str, mut q: HubTargetQuery, state: &HubState) -> Value {
    q.expected_revision = state.revision;
    let t = host.hub_target_resolve(s, q).unwrap();
    json!({"spaceId":t.space_id,"projectId":t.project_id,"folderId":t.folder_id,"stableId":t.stable_id,"kind":t.kind,"catalogRevision":t.catalog_revision})
}
fn reference(p: &str, rows: Vec<Value>) -> Value {
    json!({"op":"reference","items":rows,"topicKey":"topic:a","projectId":p,"x":10,"y":20})
}

#[test]
fn capture_is_private_scoped_replayable_and_atomic_with_topic_and_history() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = super::super::tests::link(&host, s, root.path());
    let p = &q.project_id;
    let state = topic(&host, s, &host.hub_state_read(s).unwrap(), p);
    let view = read(&host, s, &state);
    assert!(view.items.is_empty() && view.watching.is_empty());
    let capture = json!({"op":"capture","format":"text","content":"合成项目核对\n私有备注"});
    let added = edit(&host, s, &state, capture.clone(), "capture").unwrap();
    assert_eq!(
        edit(&host, s, &state, capture, "capture").unwrap().revision,
        added.revision
    );
    assert!(edit(
        &host,
        s,
        &state,
        json!({"op":"capture","format":"text","content":"不同"}),
        "capture"
    )
    .is_err());
    assert!(!json!(added).to_string().contains("私有备注"));
    let view = read(&host, s, &added);
    assert_eq!(view.items.len(), 1);
    assert_eq!(view.items[0].suggestions[0].project_id, *p);
    let id = &view.items[0].id;
    let ignored = edit(
        &host,
        s,
        &added,
        json!({"op":"ignore","ids":[id]}),
        "ignore",
    )
    .unwrap();
    let restored = edit(
        &host,
        s,
        &ignored,
        json!({"op":"restore","ids":[id]}),
        "restore",
    )
    .unwrap();
    assert!(edit(
        &host,
        s,
        &restored,
        reference(p, vec![json!({"id":id}), json!({"id":"missing"})]),
        "failed"
    )
    .is_err());
    assert_eq!(read(&host, s, &restored).items[0].state, State::Pending);
    let saved = edit(
        &host,
        s,
        &restored,
        reference(p, vec![json!({"id":id})]),
        "ref",
    )
    .unwrap();
    let card = &saved.projects[0].canvas_meta.free_cards[0];
    assert_eq!(card.content, "合成项目核对\n私有备注");
    assert_eq!(saved.projects[0].canvas_meta.links.len(), 1);
    drop(host);
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let view = read(&host, s, &saved);
    assert_eq!(view.items[0].state, State::Classified);
    assert_eq!(view.items[0].placed.as_ref().unwrap().card_id, card.id);
    let next = host.change(|store| store.create(s, "另一空间")).unwrap();
    assert!(read(
        &host,
        &next.session,
        &host.hub_state_read(&next.session).unwrap()
    )
    .items
    .is_empty());
}

#[test]
fn same_names_are_distinct_only_the_same_authorized_root_can_be_referenced() {
    let home = tempdir().unwrap();
    let left = tempdir().unwrap();
    let right = tempdir().unwrap();
    for dir in [&left, &right] {
        fs::write(dir.path().join("合同.txt"), b"same").unwrap();
    }
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let l = super::super::tests::link(&host, s, left.path());
    let r = super::super::tests::link(&host, s, right.path());
    let dest = &r.project_id;
    let state = topic(&host, s, &host.hub_state_read(s).unwrap(), dest);
    let a = selection(&host, s, l.clone(), &state);
    let b = selection(&host, s, r.clone(), &state);
    let source = json!({"op":"source","selections":[a,b]});
    let added = edit(&host, s, &state, source.clone(), "source").unwrap();
    assert!(matches!(
        edit(&host, s, &added, source, "dup"),
        Err(Error::Query {
            code: "DUPLICATE_SOURCE"
        })
    ));
    let current = host.hub_state_read(s).unwrap();
    let view = read(&host, s, &current);
    assert_eq!(view.items.len(), 2);
    let a = view
        .items
        .iter()
        .find(|i| i.source_folder_id.as_ref() == Some(&l.folder_id))
        .unwrap();
    let choice = json!({"id":a.id,"catalogRevision":a.catalog_revision});
    assert!(edit(&host, s, &current, reference(dest, vec![choice]), "cross").is_err());
    let linked = host
        .hub_project_link_folder_path(s, dest, left.path(), None)
        .unwrap();
    let view = read(&host, s, &linked);
    let choices = view
        .items
        .iter()
        .map(|i| json!({"id":i.id,"catalogRevision":i.catalog_revision}))
        .collect();
    let done = edit(&host, s, &linked, reference(dest, choices), "batch").unwrap();
    let cards = &done
        .projects
        .iter()
        .find(|p| p.id == *dest)
        .unwrap()
        .canvas_meta
        .free_cards;
    assert_eq!(cards.len(), 2);
    assert!(cards
        .iter()
        .all(|c| c.reference.as_ref().unwrap().target.project_id == *dest));
    assert_ne!(cards[0].reference, cards[1].reference);
    assert!(read(&host, s, &done)
        .items
        .iter()
        .all(|i| i.state == State::Classified));
    let revoked = host
        .hub_project_unlink_folder(s, &l.project_id, &l.folder_id)
        .unwrap();
    let item = read(&host, s, &revoked)
        .items
        .into_iter()
        .find(|i| i.id == a.id)
        .unwrap();
    assert!(item.rel_path.is_none() && item.label.is_empty() && item.unavailable.is_some());
    for dir in [&left, &right] {
        assert_eq!(fs::read(dir.path().join("合同.txt")).unwrap(), b"same");
    }
}

#[test]
fn opt_in_watch_captures_only_new_files_and_revocation_cancels_cross_window() {
    use std::{sync::mpsc, time::Duration};
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    fs::write(files.path().join("已有.txt"), b"old").unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let page = host
        .selected(s, host.begin(s).unwrap(), Some(files.path()))
        .unwrap()
        .unwrap();
    let peer = host
        .window(&host.detach(s, &page.cursor, None).unwrap())
        .unwrap();
    let q = super::super::tests::link(&host, s, files.path());
    let state = host.hub_state_read(s).unwrap();
    assert!(read(&host, s, &state).watching.is_empty());
    let (tx, rx) = mpsc::channel();
    let signal: tasks::Signal = Arc::new(move || {
        let _ = tx.send(());
    });
    let watch = |enabled| {
        from_value(json!({"projectId":q.project_id,"folderId":q.folder_id,"enabled":enabled}))
            .unwrap()
    };
    let active = host
        .hub_inbox_watch(s, watch(true), write_guard(&state, "begin"), signal.clone())
        .unwrap();
    let view = read(&peer, s, &active);
    assert!(view.items.is_empty());
    assert_eq!(view.watching.len(), 1);
    fs::write(files.path().join("新到.txt"), b"new").unwrap();
    rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let state = host.hub_state_read(s).unwrap();
    let view = read(&host, s, &state);
    assert_eq!(view.items.len(), 1);
    assert_eq!(view.items[0].label, "新到.txt");
    fs::write(files.path().join("新到.txt"), b"edited").unwrap();
    fs::write(files.path().join("第二份.txt"), b"second").unwrap();
    rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let state = host.hub_state_read(s).unwrap();
    assert_eq!(read(&host, s, &state).items.len(), 2);
    let stopped = peer
        .hub_inbox_watch(s, watch(false), write_guard(&state, "stop"), signal.clone())
        .unwrap();
    assert!(read(&host, s, &stopped).watching.is_empty());
    let active = host
        .hub_inbox_watch(
            s,
            watch(true),
            write_guard(&stopped, "again"),
            signal.clone(),
        )
        .unwrap();
    assert_eq!(read(&peer, s, &active).watching.len(), 1);
    let revoked = peer
        .hub_project_unlink_folder(s, &q.project_id, &q.folder_id)
        .unwrap();
    fs::write(files.path().join("撤权.txt"), b"other").unwrap();
    let view = read(&host, s, &revoked);
    assert!(view.watching.is_empty());
    assert_eq!(view.items.len(), 2);
    assert!(view.items.iter().all(|i| i.label.is_empty()));
    drop(peer);
    drop(host);
    let host = Desktop::new(home.path().into());
    let current = host.current().unwrap();
    assert!(read(&host, &current.session, &revoked).watching.is_empty());
}

#[test]
fn undo_redo_id_reuse_and_project_deletion_reconcile_only_the_original_placement() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = super::super::tests::link(&host, s, root.path());
    let p = &q.project_id;
    let state = topic(&host, s, &host.hub_state_read(s).unwrap(), p);
    let added = edit(
        &host,
        s,
        &state,
        json!({"op":"capture","format":"text","content":"核对正文"}),
        "add",
    )
    .unwrap();
    let id = &read(&host, s, &added).items[0].id;
    let place = reference(p, vec![json!({"id":id})]);
    let posted = edit(&host, s, &added, place.clone(), "place").unwrap();
    let save = |from: &HubState, meta: &HubProjectCanvasMeta, op| {
        host.hub_project_canvas_meta_save(s, p, meta.clone(), write_guard(from, op))
            .unwrap()
    };
    let undo = save(&posted, &added.projects[0].canvas_meta, "undo");
    let pending = |state: &HubState| {
        let view = read(&host, s, state);
        assert!(view.items[0].placed.is_none());
        assert_eq!(view.items[0].state, State::Pending);
    };
    pending(&undo);
    let prior = &posted.projects[0].canvas_meta;
    let redo = save(&undo, prior, "redo");
    assert_eq!(read(&host, s, &redo).items[0].state, State::Classified);
    let mut reused = prior.clone();
    reused.free_cards[0].content = "其他内容".to_string();
    reused.free_cards[0].x += 10;
    let edited = save(&redo, &reused, "edit");
    assert_eq!(read(&host, s, &edited).items[0].state, State::Classified);
    reused.free_cards[0].created_at += 1;
    let replaced = save(&edited, &reused, "reused");
    pending(&replaced);
    let again = edit(&host, s, &replaced, place, "reassign").unwrap();
    assert_ne!(
        read(&host, s, &again).items[0]
            .placed
            .as_ref()
            .unwrap()
            .card_id,
        prior.free_cards[0].id
    );
    let deleted = host.hub_project_delete(s, p).unwrap();
    pending(&deleted);
    assert!(edit(
        &host,
        s,
        &deleted,
        json!({"op":"ignore","ids":[id]}),
        "ignore"
    )
    .is_ok());
}

#[test]
fn loss_is_distinct_from_ambiguity_and_the_old_catalog_cannot_place_a_replacement() {
    let home = tempdir().unwrap();
    let dir = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let path = dir.path().join("合同.txt");
    fs::write(&path, b"original").unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = super::super::tests::link(&host, s, dir.path());
    let state = topic(&host, s, &host.hub_state_read(s).unwrap(), &q.project_id);
    let source = selection(&host, s, q.clone(), &state);
    let state = edit(
        &host,
        s,
        &state,
        json!({"op":"source","selections":[source]}),
        "add",
    )
    .unwrap();
    let item = &read(&host, s, &state).items[0];
    let place = reference(
        &q.project_id,
        vec![json!({"id":item.id,"catalogRevision":item.catalog_revision})],
    );
    fs::hard_link(&path, dir.path().join("副本.txt")).unwrap();
    let review = &read(&host, s, &state).items[0];
    assert_eq!(review.unavailable, Some("AMBIGUOUS"));
    assert!(review.label.is_empty() && review.rel_path.is_none());
    fs::remove_file(dir.path().join("副本.txt")).unwrap();
    fs::rename(&path, outside.path().join("原件")).unwrap();
    let item = &read(&host, s, &state).items[0];
    assert_eq!(item.unavailable, Some("NOT_FOUND"));
    fs::write(&path, b"other").unwrap();
    assert!(edit(&host, s, &state, place, "stale").is_err());
    assert_eq!(read(&host, s, &state).items[0].state, State::Pending);
    assert_eq!(fs::read(path).unwrap(), b"other");
}

#[test]
fn legacy_is_not_guessed_and_private_images_are_atomic_and_excluded_from_packages() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let export = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = super::super::tests::link(&host, s, files.path());
    let p = &q.project_id;
    let legacy: HubProjectUpdateInput = from_value(
        json!({"inboxItems":[{"title":"旧私密题目","sourceKind":"file","note":"私人小记"}]}),
    )
    .unwrap();
    let updated = host.hub_project_update(s, p, legacy).unwrap();
    let state = topic(&host, s, &updated, p);
    let snapshot = host.hub_state_path(&state.space_id);
    let before = fs::read(&snapshot).unwrap();
    let old = &read(&host, s, &state).items[0];
    assert!(old.rel_path.is_none() && old.source_folder_id.is_none());
    assert_eq!(fs::read(&snapshot).unwrap(), before);
    let pixel="iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    let input = json!({"op":"capture","format":"png","content":pixel});
    let images = home.path().join("hub-canvas-images");
    fs::write(&images, b"blocked").unwrap();
    assert!(edit(&host, s, &state, input.clone(), "paste").is_err());
    assert_eq!(fs::read(&snapshot).unwrap(), before);
    fs::remove_file(&images).unwrap();
    let added = edit(&host, s, &state, input, "paste").unwrap();
    assert!(!fs::read_to_string(&snapshot).unwrap().contains("iVBOR"));
    let backup = host.hub_backup_create(s, None).unwrap();
    let items = read(&host, s, &added).items;
    let batch = reference(p, items.iter().map(|i| json!({"id":i.id})).collect());
    let done = edit(&host, s, &added, batch.clone(), "place").unwrap();
    let card = done.projects[0]
        .canvas_meta
        .free_cards
        .iter()
        .find(|c| c.kind == "image")
        .unwrap();
    let id = card.attachment_id.as_deref().unwrap();
    assert!(host
        .hub_canvas_image_read(s, p, &card.id, id)
        .unwrap()
        .contains(pixel));
    host.hub_package_export_to(s, export.path(), &HubPackageExportOptions::default())
        .unwrap();
    let package = fs::read_dir(export.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let raw = fs::read_to_string(package.join("data.json")).unwrap();
    assert!(
        !raw.contains("私人小记")
            && !raw.contains("旧私密题目")
            && !raw.contains(id)
            && !raw.contains("inbox-")
    );
    let restored = host.hub_backup_restore(s, &backup.id).unwrap();
    assert!(read(&host, s, &restored)
        .items
        .iter()
        .all(|i| i.state == State::Pending));
    assert!(edit(&host, s, &restored, batch, "place-again").is_ok());
}

#[test]
fn readonly_stale_and_closed_window_may_not_capture_or_keep_a_watch_alive() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let page = host
        .selected(s, host.begin(s).unwrap(), Some(files.path()))
        .unwrap()
        .unwrap();
    let label = host.detach(s, &page.cursor, None).unwrap();
    let peer = host.window(&label).unwrap();
    let q = super::super::tests::link(&host, s, files.path());
    let state = host.hub_state_read(s).unwrap();
    let req = Request {
        project_id: q.project_id,
        folder_id: q.folder_id,
        enabled: true,
    };
    let watch = |session: &str, host: &Desktop, state: &HubState| {
        host.hub_inbox_watch(
            session,
            req.clone(),
            write_guard(state, "watch"),
            Arc::new(|| {}),
        )
    };
    let active = watch(s, &peer, &state).unwrap();
    let paste = json!({"op":"capture","format":"text","content":"新资料"});
    assert!(matches!(
        edit(&host, s, &state, paste.clone(), "stale"),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    host.destroy_window(&label);
    assert!(read(&host, s, &active).watching.is_empty());
    let ro = host
        .change(|store| store.set_mode(s, AccessMode::ReadOnly))
        .unwrap();
    assert!(matches!(
        edit(&host, &ro.session, &active, paste, "ro"),
        Err(Error::Workspace(WorkspaceError::ReadOnly))
    ));
    assert!(matches!(
        watch(&ro.session, &host, &active),
        Err(Error::Workspace(WorkspaceError::ReadOnly))
    ));
    assert!(read(&host, &ro.session, &active).items.is_empty());
}

#[test]
fn revoked_source_can_only_be_repaired_by_explicit_verified_reselection() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    fs::write(root.path().join("合同.txt"), "样本").unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let mut q = super::super::tests::link(&h, s, root.path());
    let state = h.hub_state_read(s).unwrap();
    let collect = |q: HubTargetQuery, state: &HubState| json!({"op":"source","selections":[selection(&h,s,q,state)]});
    let added = edit(&h, s, &state, collect(q.clone(), &state), "first").unwrap();
    let old = read(&h, s, &added).items.remove(0);
    h.hub_project_unlink_folder(s, &q.project_id, &q.folder_id)
        .unwrap();
    let linked = h
        .hub_project_link_folder_path(s, &q.project_id, root.path(), None)
        .unwrap();
    q.folder_id = linked.projects[0].folders[0].id.clone();
    let input = collect(q.clone(), &linked);
    assert!(read(&h, s, &linked).items[0].unavailable.is_some());
    let saved = edit(&h, s, &linked, input.clone(), "repair").unwrap();
    let rows = read(&h, s, &saved).items;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, old.id);
    assert_eq!(rows[0].label, "合同.txt");
    assert_eq!(rows[0].source_folder_id.as_ref(), Some(&q.folder_id));
    assert_eq!(
        edit(&h, s, &linked, input, "repair").unwrap().revision,
        saved.revision
    );
    assert!(edit(&h, s, &saved, collect(q, &saved), "again").is_err());
}

#[test]
fn revoke_during_watch_activation_cancels_before_enumeration() {
    use weave_app::browser::catalog::CatalogError;
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let page = h
        .selected(s, h.begin(s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let peer = h.window(&h.detach(s, &page.cursor, None).unwrap()).unwrap();
    let q = super::super::tests::link(&h, s, root.path());
    let state = h.hub_state_read(s).unwrap();
    let req = from_value(json!({"projectId":q.project_id,"folderId":q.folder_id,"enabled":true}))
        .unwrap();
    let session = s.clone();
    scan_checks::BEFORE_SCAN.set(Some(Box::new(move || {
        peer.hub_project_unlink_folder(&session, &q.project_id, &q.folder_id)
            .unwrap();
    })));
    let actual = h.hub_inbox_watch(s, req, write_guard(&state, "activate"), Arc::new(|| {}));
    assert!(matches!(
        actual,
        Err(Error::Catalog(CatalogError::Cancelled))
    ));
    assert!(read(&h, s, &h.hub_state_read(s).unwrap())
        .watching
        .is_empty());
}

#[test]
fn legacy_count_limits_new_rows_not_reads_stopping_or_explicit_rich_captures_at_boundary() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = super::super::tests::link(&h, s, root.path());
    let mut state = h.load_hub_state_raw(&q.space_id).unwrap();
    let old = |i: usize| HubInboxItem {
        id: i.to_string(),
        title: format!("旧件{i}"),
        source_kind: "file".into(),
        added_at: i as u64,
        note: String::new(),
    };
    state.projects[0].inbox_items = (0..LIMIT - 1).map(old).collect();
    h.persist_hub_state(&mut state).unwrap();
    let watch = |enabled| {
        from_value(json!({"projectId":q.project_id,"folderId":q.folder_id,"enabled":enabled}))
            .unwrap()
    };
    let active = h
        .hub_inbox_watch(
            s,
            watch(true),
            write_guard(&state, "begin"),
            Arc::new(|| {}),
        )
        .unwrap();
    let capture = json!({"op":"capture","format":"rich","content":"合成的富文本\n保留换行"});
    let full = edit(&h, s, &active, capture.clone(), "last").unwrap();
    let page = read(&h, s, &full);
    assert_eq!(page.items.len(), LIMIT);
    assert_eq!(json!(page)["items"][0]["format"], "rich");
    assert!(matches!(
        edit(&h, s, &full, capture, "over"),
        Err(Error::Query {
            code: "INBOX_LIMIT"
        })
    ));
    let mut state = h.load_hub_state_raw(&q.space_id).unwrap();
    state.projects[0].inbox_items.push(old(LIMIT));
    h.persist_hub_state(&mut state).unwrap();
    let view = read(&h, s, &state);
    assert_eq!(json!(view)["total"], LIMIT + 1);
    assert_eq!(view.items.len(), LIMIT);
    assert_eq!(view.watching.len(), 1);
    let next = h
        .hub_inbox_read(
            s,
            from_value(
                json!({"spaceId":state.space_id,"expectedRevision":state.revision,"offset":LIMIT}),
            )
            .unwrap(),
        )
        .unwrap();
    assert_eq!(next.items.len(), 1);
    assert_eq!(next.items[0].label, "旧件0");
    let stopped = h
        .hub_inbox_watch(
            s,
            watch(false),
            write_guard(&state, "stop"),
            Arc::new(|| {}),
        )
        .unwrap();
    assert!(read(&h, s, &stopped).watching.is_empty());
}

#[test]
fn watch_arrivals_cannot_overfill_a_collection_with_legacy_rows() {
    use std::{sync::mpsc, time::Duration};
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = super::super::tests::link(&h, s, root.path());
    let mut state = h.load_hub_state_raw(&q.space_id).unwrap();
    state.projects[0].inbox_items = (0..LIMIT - 1)
        .map(|i| HubInboxItem {
            id: i.to_string(),
            title: format!("旧件{i}"),
            source_kind: "file".into(),
            added_at: i as u64,
            note: String::new(),
        })
        .collect();
    h.persist_hub_state(&mut state).unwrap();
    let watch = || {
        from_value(json!({"projectId":q.project_id,"folderId":q.folder_id,"enabled":true})).unwrap()
    };
    let (tx, rx) = mpsc::channel();
    let active = h
        .hub_inbox_watch(
            s,
            watch(),
            write_guard(&state, "begin"),
            Arc::new(move || {
                let _ = tx.send(());
            }),
        )
        .unwrap();
    let full = edit(
        &h,
        s,
        &active,
        json!({"op":"capture","format":"text","content":"手动最后一项"}),
        "last",
    )
    .unwrap();
    fs::write(root.path().join("已满.txt"), "保留原件").unwrap();
    rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let view = read(&h, s, &full);
    assert!(view.watching.is_empty());
    assert_eq!(view.items.len(), LIMIT);
    assert!(!view.items.iter().any(|i| i.label == "已满.txt"));
    assert!(matches!(
        h.hub_inbox_watch(s, watch(), write_guard(&full, "again"), Arc::new(|| {})),
        Err(Error::Query {
            code: "INBOX_LIMIT"
        })
    ));
}

#[test]
fn full_store_can_still_ignore_restore_and_place_old_rows_without_counting_them_twice() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = super::super::tests::link(&h, s, root.path());
    let p = &q.project_id;
    topic(&h, s, &h.hub_state_read(s).unwrap(), p);
    let mut state = h.load_hub_state_raw(&q.space_id).unwrap();
    state.projects[0].inbox_items.push(HubInboxItem {
        id: "old".into(),
        title: "旧文字".into(),
        source_kind: "file".into(),
        added_at: 0,
        note: String::new(),
    });
    state.collection = (0..LIMIT)
        .map(|i| Record {
            id: Uuid::new_v4().to_string(),
            added_at: (i + 1) as u64,
            state: State::Pending,
            placed: None,
            placement_identity: None,
            legacy_project: None,
            body: Body::Capture {
                format: CaptureFormat::Text,
                content: "新收件".into(),
            },
        })
        .collect();
    h.persist_hub_state(&mut state).unwrap();
    let old = |state: &HubState| {
        let view = h
            .hub_inbox_read(
                s,
                from_value(
                    json!({"spaceId":q.space_id,"expectedRevision":state.revision,"offset":LIMIT}),
                )
                .unwrap(),
            )
            .unwrap();
        assert_eq!(json!(view)["total"], LIMIT + 1);
        assert_eq!(view.items.len(), 1);
        view.items.into_iter().next().unwrap()
    };
    let id = old(&state).id;
    let ignored = edit(&h, s, &state, json!({"op":"ignore","ids":[id]}), "ignore").unwrap();
    assert_eq!(old(&ignored).state, State::Ignored);
    let restored = edit(
        &h,
        s,
        &ignored,
        json!({"op":"restore","ids":[id]}),
        "restore",
    )
    .unwrap();
    assert_eq!(old(&restored).state, State::Pending);
    let placed = edit(
        &h,
        s,
        &restored,
        reference(p, vec![json!({"id":id})]),
        "place",
    )
    .unwrap();
    assert_eq!(old(&placed).state, State::Classified);
    assert!(matches!(
        edit(
            &h,
            s,
            &placed,
            json!({"op":"capture","format":"text","content":"越界"}),
            "over"
        ),
        Err(Error::Query {
            code: "INBOX_LIMIT"
        })
    ));
}

pub(in crate::session::workbench_hub::targets) fn bind_from_second_workspace(
    home: &Path,
    folder: &Path,
) {
    use weave_app::metadata::Scope;
    let h = Desktop::new(home.into());
    let s = &h.current().unwrap().session;
    let page = h
        .selected(s, h.begin(s).unwrap(), Some(folder))
        .unwrap()
        .unwrap();
    let cursor = &page.cursor;
    h.project_save(s, cursor, "第二空间项目", StorageHint::Project, false)
        .unwrap();
    let view = h.catalog(s, cursor, None).unwrap().unwrap();
    let ids: Vec<_> = view
        .records
        .iter()
        .filter(|e| e.path == ["合同.txt"] || e.path == ["资料"])
        .map(|e| &e.id)
        .collect();
    assert!(!ids.is_empty());
    let edit = |action: Value| {
        let current = h.metadata(s, cursor, Scope::Project).unwrap().data.unwrap();
        let edit=from_value(json!({"version":1,"revision":current.revision,"scope":"project","confirmed":true,"action":action})).unwrap();
        h.apply_metadata(s, cursor, &view.revision, edit)
            .unwrap()
            .data
            .unwrap()
    };
    let tags = edit(
        json!({"op":"createTag","name":"跨空间登记","icon":"flag","color":"#445566","parentId":null}),
    );
    edit(json!({"op":"tag","tagIds":[tags.tags[0].id],"recordIds":ids,"remove":false}));
}

#[test]
fn second_workspace_project_binding_preserves_prior_source_and_reference_once() {
    let home = tempdir().unwrap();
    let other = tempdir().unwrap();
    let root = tempdir().unwrap();
    fs::write(root.path().join("合同.txt"), "合成").unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = super::super::tests::link(&h, s, root.path());
    let state = topic(&h, s, &h.hub_state_read(s).unwrap(), &q.project_id);
    let old = selection(&h, s, q.clone(), &state);
    let state = edit(
        &h,
        s,
        &state,
        json!({"op":"source","selections":[old]}),
        "collect",
    )
    .unwrap();
    let before = read(&h, s, &state).items.remove(0);
    bind_from_second_workspace(other.path(), root.path());
    let current = selection(&h, s, q.clone(), &state);
    assert_ne!(old["stableId"], current["stableId"]);
    let item = read(&h, s, &state).items.remove(0);
    assert_eq!(item.label, "合同.txt");
    assert_eq!(before.id, item.id);
    assert!(matches!(
        edit(
            &h,
            s,
            &state,
            json!({"op":"source","selections":[current]}),
            "again"
        ),
        Err(Error::Query {
            code: "DUPLICATE_SOURCE"
        })
    ));
    let placed = edit(
        &h,
        s,
        &state,
        reference(
            &q.project_id,
            vec![json!({"id":item.id,"catalogRevision":item.catalog_revision})],
        ),
        "place",
    )
    .unwrap();
    assert_eq!(
        placed.projects[0].canvas_meta.free_cards[0]
            .reference
            .as_ref()
            .unwrap()
            .target
            .stable_id,
        current["stableId"]
    );
}

#[test]
fn revoke_cancels_inbox_list_manual_and_arrival_secondary_scans() {
    use weave_app::browser::catalog::CatalogError;
    for op in ["read", "manual", "arrived"] {
        let home = tempdir().unwrap();
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("合同.txt"), "合成").unwrap();
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let tab = h
            .selected(s, h.begin(s).unwrap(), Some(dir.path()))
            .unwrap()
            .unwrap();
        let peer = h.window(&h.detach(s, &tab.cursor, None).unwrap()).unwrap();
        let q = super::super::tests::link(&h, s, dir.path());
        let mut state = h.hub_state_read(s).unwrap();
        let mut watcher = None;
        if op == "arrived" {
            state = h
                .hub_inbox_watch(
                    s,
                    from_value(
                        json!({"projectId":q.project_id,"folderId":q.folder_id,"enabled":true}),
                    )
                    .unwrap(),
                    write_guard(&state, "begin"),
                    Arc::new(|| {}),
                )
                .unwrap();
            watcher = h
                .active(s)
                .unwrap()
                .window(&h.label)
                .unwrap()
                .collection_watches
                .keys()
                .copied()
                .next();
            assert!(watcher.is_some());
        }
        let capture = json!({"op":"source","selections":[selection(&h,s,q.clone(),&state)]});
        if op == "read" {
            state = edit(&h, s, &state, capture.clone(), "initial").unwrap();
        }
        let session = s.clone();
        let label = h.label.clone();
        scan_checks::BEFORE_SCAN.set(Some(Box::new(move || {
            let permit = Arc::downgrade(
                peer.active(&session)
                    .unwrap()
                    .window(&label)
                    .unwrap()
                    .folder_reads
                    .get(&q.folder_id)
                    .unwrap(),
            );
            peer.hub_project_unlink_folder(&session, &q.project_id, &q.folder_id)
                .unwrap();
            assert!(permit.upgrade().is_none());
        })));
        let result = if op == "read" {
            h.hub_inbox_read(
                s,
                from_value(json!({"spaceId":state.space_id,"expectedRevision":state.revision}))
                    .unwrap(),
            )
            .map(|_| ())
        } else {
            h.collection_edit(
                s,
                from_value(capture).unwrap(),
                write_guard(&state, "manual"),
                watcher,
            )
            .map(|_| ())
        };
        if op == "read" {
            assert!(matches!(
                result,
                Err(Error::Catalog(CatalogError::Cancelled))
            ));
        } else {
            // 写入回锁时优先检查重放和工作台修订。
            assert!(
                matches!(result, Err(Error::Workspace(WorkspaceError::StaleRevision))),
                "{op}: {result:?}"
            );
        }
    }
}

#[test]
fn watch_does_not_collect_a_project_id_already_seen_under_a_space_alias() {
    use std::{sync::mpsc, time::Duration};
    let home = tempdir().unwrap();
    let other = tempdir().unwrap();
    let root = tempdir().unwrap();
    fs::write(root.path().join("合同.txt"), "合成").unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = super::super::tests::link(&h, s, root.path());
    let before = h.hub_state_read(s).unwrap();
    let old = selection(&h, s, q.clone(), &before);
    let (tx, rx) = mpsc::channel();
    let active = h
        .hub_inbox_watch(
            s,
            from_value(json!({"projectId":q.project_id,"folderId":q.folder_id,"enabled":true}))
                .unwrap(),
            write_guard(&before, "begin"),
            Arc::new(move || {
                let _ = tx.send(());
            }),
        )
        .unwrap();
    bind_from_second_workspace(other.path(), root.path());
    fs::write(root.path().join("新到件.txt"), "合成新到件").unwrap();
    rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let view = read(&h, s, &h.hub_state_read(s).unwrap());
    assert_eq!(view.watching.len(), 1);
    assert_eq!(view.items.len(), 1);
    assert_eq!(view.items[0].label, "新到件.txt");
    let current = selection(&h, s, q, &h.hub_state_read(s).unwrap());
    assert_ne!(old["stableId"], current["stableId"]);
    assert!(active.revision < h.hub_state_read(s).unwrap().revision);
}

#[test]
fn revoke_between_record_checks_stops_before_next_inbox_file() {
    use weave_app::browser::catalog::CatalogError;

    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    for name in ["合同.txt", "甲.txt", "乙.txt"] {
        fs::write(root.path().join(name), "合成").unwrap();
    }
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let tab = host
        .selected(s, host.begin(s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let peer = host
        .window(&host.detach(s, &tab.cursor, None).unwrap())
        .unwrap();
    let q = super::super::tests::link(&host, s, root.path());
    let initial = host.hub_state_read(s).unwrap();
    let selections = ["合同.txt", "甲.txt", "乙.txt"].map(|name| {
        let mut item = q.clone();
        item.selector = Selector::Entry {
            rel_path: vec![name.into()],
        };
        selection(&host, s, item, &initial)
    });
    let state = edit(
        &host,
        s,
        &initial,
        json!({"op":"source","selections":selections}),
        "batch",
    )
    .unwrap();
    let session = s.clone();
    let checks = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let observed = checks.clone();
    scan_checks::BEFORE_RECORD.set(Some(Box::new(move || {
        observed.set(observed.get() + 1);
        if observed.get() == 2 {
            peer.hub_project_unlink_folder(&session, &q.project_id, &q.folder_id)
                .unwrap();
        }
    })));
    let result = host.hub_inbox_read(
        s,
        from_value(json!({"spaceId":state.space_id,"expectedRevision":state.revision})).unwrap(),
    );
    scan_checks::BEFORE_RECORD.take();
    assert_eq!(checks.get(), 2);
    assert!(matches!(
        result,
        Err(Error::Catalog(CatalogError::Cancelled))
    ));
}

#[test]
fn project_binding_after_placement_keeps_old_canvas_and_folder_routes() {
    let home = tempdir().unwrap();
    let other = tempdir().unwrap();
    let root = tempdir().unwrap();
    fs::write(root.path().join("合同.txt"), "合成").unwrap();
    fs::create_dir(root.path().join("资料")).unwrap();
    fs::write(root.path().join("资料/附表.txt"), "附表").unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = super::super::tests::link(&h, s, root.path());
    let initial = topic(&h, s, &h.hub_state_read(s).unwrap(), &q.project_id);
    let folder = HubTargetQuery {
        kind: TargetKind::Folder,
        selector: Selector::Entry {
            rel_path: vec!["资料".into()],
        },
        ..q.clone()
    };
    let file = selection(&h, s, q.clone(), &initial);
    let directory = selection(&h, s, folder.clone(), &initial);
    let collected = edit(
        &h,
        s,
        &initial,
        json!({"op":"source","selections":[file,directory]}),
        "add",
    )
    .unwrap();
    let choices = read(&h, s, &collected)
        .items
        .into_iter()
        .map(|row| json!({"id":row.id,"catalogRevision":row.catalog_revision}))
        .collect();
    let placed = edit(
        &h,
        s,
        &collected,
        reference(&q.project_id, choices),
        "place",
    )
    .unwrap();
    bind_from_second_workspace(other.path(), root.path());
    for (req, old) in [(&q, &file), (&folder, &directory)] {
        assert_ne!(
            selection(&h, s, req.clone(), &placed)["stableId"],
            old["stableId"]
        );
    }
    let items = read(&h, s, &placed).items;
    assert_eq!(items.len(), 2);
    assert!(items
        .iter()
        .all(|row| row.state == State::Classified && row.unavailable.is_none()));
    let routes = h
        .hub_canvas_targets(
            s,
            TodoTargetsQuery {
                space_id: q.space_id.clone(),
                project_id: q.project_id.clone(),
                folder_id: q.folder_id.clone(),
                expected_revision: placed.revision,
            },
        )
        .unwrap();
    assert!(routes.unresolved.is_empty(), "{routes:?}");
    for (req, old, label) in [(&q, &file, "合同.txt"), (&folder, &directory, "资料")] {
        assert!(routes
            .entries
            .iter()
            .any(|e| e.stable_id == old["stableId"] && e.rel_path == [label]));
        let stable_id = old["stableId"].as_str().unwrap().to_owned();
        let resolved = h
            .hub_target_resolve(
                s,
                HubTargetQuery {
                    selector: Selector::Record {
                        stable_id: stable_id.clone(),
                    },
                    expected_revision: placed.revision,
                    ..req.clone()
                },
            )
            .unwrap();
        assert_eq!(resolved.stable_id, stable_id);
        assert_eq!(resolved.rel_path, [label]);
    }
    let card = &items
        .iter()
        .find(|i| i.label == "资料")
        .unwrap()
        .placed
        .as_ref()
        .unwrap()
        .card_id;
    let listing=h.hub_reference_entries(s,from_value(json!({"spaceId":q.space_id,"expectedRevision":placed.revision,"projectId":q.project_id,"cardId":card,"relPath":[]})).unwrap()).unwrap();
    assert_eq!(listing.listing.entries[0].name, "附表.txt");
}

#[test]
fn stop_watch_before_arrival_scan_keeps_preview_and_skips_enumeration() {
    stop_during_arrival(true);
}

#[test]
fn stop_watch_during_arrival_verification_never_reads_the_next_record() {
    stop_during_arrival(false);
}

fn stop_during_arrival(before_scan: bool) {
    let home = tempdir().unwrap();
    let dir = tempdir().unwrap();
    let names = ["甲.txt", "乙.txt", "丙.txt"];
    for name in names.into_iter().chain(["预览.pdf"]) {
        fs::write(
            dir.path().join(name),
            if name.ends_with(".pdf") {
                crate::session::workbench_hub::pdf_fixture("sample")
            } else {
                "合成".to_owned()
            },
        )
        .unwrap();
    }
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let tab = h
        .selected(s, h.begin(s).unwrap(), Some(dir.path()))
        .unwrap()
        .unwrap();
    let peer = h.window(&h.detach(s, &tab.cursor, None).unwrap()).unwrap();
    let q = super::super::tests::link(&h, s, dir.path());
    let initial = h.hub_state_read(s).unwrap();
    let req = Request {
        project_id: q.project_id.clone(),
        folder_id: q.folder_id.clone(),
        enabled: true,
    };
    let active = h
        .hub_inbox_watch(
            s,
            req.clone(),
            write_guard(&initial, "start"),
            Arc::new(|| {}),
        )
        .unwrap();
    let watch = *h
        .active(s)
        .unwrap()
        .window(&h.label)
        .unwrap()
        .collection_watches
        .keys()
        .next()
        .unwrap();
    let uri = h
        .hub_project_file_preview(s, &q.project_id, &q.folder_id, vec!["预览.pdf".into()])
        .unwrap()
        .stream_url
        .unwrap();
    let token = uri.rsplit('/').next().unwrap();
    let selections = names.map(|name| {
        let mut item = q.clone();
        item.selector = Selector::Entry {
            rel_path: vec![name.into()],
        };
        selection(&h, s, item, &active)
    });
    let session = s.clone();
    let guard = write_guard(&active, "stop");
    let mut stop = Some(move || {
        peer.hub_inbox_watch(
            &session,
            Request {
                enabled: false,
                ..req
            },
            guard,
            Arc::new(|| {}),
        )
        .unwrap();
    });
    let calls = std::rc::Rc::new(std::cell::Cell::new(0));
    scan_checks::SCANNED.set(0);
    if before_scan {
        scan_checks::BEFORE_SCAN.set(Some(Box::new(stop.take().unwrap())));
    } else {
        let seen = calls.clone();
        scan_checks::BEFORE_RECORD.set(Some(Box::new(move || {
            seen.set(seen.get() + 1);
            if seen.get() == 2 {
                stop.take().unwrap()();
            }
        })));
    }
    let result = h.collection_edit(
        s,
        from_value(json!({"op":"source","selections":selections})).unwrap(),
        write_guard(&active, "arrival"),
        Some(watch),
    );
    scan_checks::BEFORE_RECORD.take();
    assert!(matches!(
        result,
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    assert!(h.resolve_preview_token(token).is_some());
    assert!(read(&h, s, &h.hub_state_read(s).unwrap()).items.is_empty());
    if before_scan {
        assert_eq!(scan_checks::SCANNED.get(), 0);
    } else {
        assert_eq!(calls.get(), 2);
    }
}

#[test]
fn preferences_only_stop_another_windows_watch_after_a_committed_visibility_change() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let page = host
        .selected(s, host.begin(s).unwrap(), Some(files.path()))
        .unwrap()
        .unwrap();
    let peer = host
        .window(&host.detach(s, &page.cursor, None).unwrap())
        .unwrap();
    let q = super::super::tests::link(&host, s, files.path());
    let start = |state: &HubState, op: &str| {
        host.hub_inbox_watch(
            s,
            from_value(json!({"projectId":q.project_id,"folderId":q.folder_id,"enabled":true}))
                .unwrap(),
            write_guard(state, op),
            Arc::new(|| {}),
        )
        .unwrap()
    };
    let initial = host.hub_state_read(s).unwrap();
    let watched = start(&initial, "watch-initial");
    let mut layout = watched.prefs.clone();
    layout.sidebar_collapsed = true;
    layout.file_display.drop_policy = "link".into();
    let (saved, notify) = peer
        .save_display_preferences(s, layout, write_guard(&watched, "layout"))
        .unwrap();
    assert!(!notify);
    assert_eq!(read(&host, s, &saved).watching.len(), 1);

    let mut filtered = saved.prefs.clone();
    filtered.file_display.custom_rules.push("*.txt".into());
    let save = || peer.save_display_preferences(s, filtered.clone(), write_guard(&saved, "filter"));
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::PermissionsExt;
        let path = host.hub_state_path(&saved.space_id);
        let dir = path.parent().unwrap();
        let mode = dir.metadata().unwrap().permissions();
        fs::set_permissions(dir, fs::Permissions::from_mode(0o500)).unwrap();
        let denied = save();
        fs::set_permissions(dir, mode).unwrap();
        assert!(matches!(
            denied,
            Err(Error::Workspace(WorkspaceError::StorageError))
        ));
        assert_eq!(read(&host, s, &saved).watching.len(), 1);
    }
    let (changed, notify) = save().unwrap();
    assert!(notify);
    assert!(read(&host, s, &changed).watching.is_empty());
    let again = start(&changed, "watch-again");
    let (replayed, notify) = save().unwrap();
    assert_eq!(replayed.revision, again.revision);
    assert!(!notify);
    assert_eq!(read(&host, s, &again).watching.len(), 1);
    let (reset, notify) = peer
        .save_display_preferences(s, HubPrefs::default(), write_guard(&again, "reset"))
        .unwrap();
    assert!(notify);
    assert!(!reset.prefs.auto_backup_enabled);
    assert!(read(&host, s, &reset).watching.is_empty());
}
