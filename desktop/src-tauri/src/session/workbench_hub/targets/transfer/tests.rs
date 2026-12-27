use super::*;
use tempfile::tempdir;

fn manage(h: &Desktop) -> String {
    let s = h.current().unwrap().session;
    h.change(|store| store.set_mode(&s, AccessMode::Manage))
        .unwrap()
        .session
}
#[test]
fn legacy_move_cannot_bypass_confirmation_or_history() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &manage(&h);
    let q = super::super::tests::link(&h, s, root.path());
    fs::write(root.path().join("合同.txt"), b"original").unwrap();
    fs::create_dir(root.path().join("out")).unwrap();
    assert!(matches!(
        h.hub_project_item_move(
            s,
            &q.project_id,
            &q.folder_id,
            vec!["合同.txt".into()],
            &q.folder_id,
            vec!["out".into()]
        ),
        Err(Error::Query {
            code: "PREVIEW_REQUIRED"
        })
    ));
    assert_eq!(fs::read(root.path().join("合同.txt")).unwrap(), b"original");
    assert!(!root.path().join("out/合同.txt").exists());
}

use super::super::super::tests::{events, write_guard};
use serde_json::{from_value, json, Value};
use weave_app::browser::catalog::test_fs_events::{after_generated_write, after_write};
fn ask(
    h: &Desktop,
    s: &str,
    state: &HubState,
    q: &HubTargetQuery,
    names: &[&str],
    action: &str,
) -> Value {
    let rev = resolve(
        h,
        s,
        HubTargetQuery {
            expected_revision: state.revision,
            kind: TargetKind::Folder,
            selector: Selector::Entry { rel_path: vec![] },
            ..q.clone()
        },
    )
    .unwrap()
    .catalog_revision;
    let place = |name: &str| json!({"projectId":q.project_id,"folderId":q.folder_id,"relPath":[name],"catalogRevision":rev});
    json!({"spaceId":state.space_id,"expectedRevision":state.revision,"action":action,"sources":names.iter().map(|n|place(n)).collect::<Vec<_>>(),"destination":place("out")})
}
fn history(state: &HubState, id: &str, action: &str) -> Value {
    json!({"spaceId":state.space_id,"expectedRevision":state.revision,"action":action,"batchId":id})
}
// macOS 可能在订阅后才递送上一步文件操作的事件。只对不写原件的同参读请求
// 模拟用户重新核验，保留每次过期证据；授权、写入以及首轮并发行为独立断言。
fn read_after_event<T>(mut read: impl FnMut() -> Result<T>) -> Result<T> {
    for attempt in 1..=3 {
        match read() {
            Err(
                e @ (Error::Catalog(weave_app::browser::catalog::CatalogError::RescanRequired)
                | Error::Workspace(WorkspaceError::StaleRevision)),
            ) => {
                eprintln!(
                    "TRANSFER_READ_RESCAN attempt={attempt} {e:?} {:?}",
                    std::thread::current().name()
                );
                if attempt == 3 {
                    return Err(e);
                }
            }
            answer => return answer,
        }
    }
    unreachable!()
}
fn resolve(h: &Desktop, s: &str, q: HubTargetQuery) -> Result<HubTarget> {
    read_after_event(|| h.hub_target_resolve(s, q.clone()))
}
fn preview_once(h: &Desktop, s: &str, q: Value) -> Result<Value> {
    h.hub_transfer_preview(s, from_value(q).unwrap())
        .map(|v| json!(v))
}
fn preview(h: &Desktop, s: &str, q: Value) -> Result<Value> {
    read_after_event(|| preview_once(h, s, q.clone()))
}
fn confirm(h: &Desktop, s: &str, state: &HubState, v: &Value, op: &str) -> Result<HubState> {
    h.hub_transfer_apply(
        s,
        write_guard(state, op),
        v["previewId"].as_str().unwrap(),
        true,
    )
}
#[test]
fn copy_move_round_trip_preserves_identity_and_requires_confirmation() {
    for action in ["copy", "move"] {
        let home = tempdir().unwrap();
        let root = tempdir().unwrap();
        let p = root.path();
        let h = Desktop::new(home.path().into());
        let s = &manage(&h);
        let q = super::super::tests::link(&h, s, p);
        fs::write(p.join("a.txt"), b"a").unwrap();
        fs::write(p.join("b.txt"), b"b").unwrap();
        fs::create_dir(p.join("out")).unwrap();
        let state = h.hub_state_read(s).unwrap();
        let req = ask(&h, s, &state, &q, &["a.txt", "b.txt"], action);
        let v = preview(&h, s, req).unwrap();
        assert_eq!(v["canApply"], true);
        assert!(!v.to_string().contains(p.to_str().unwrap()));
        assert_eq!(fs::read_dir(p).unwrap().count(), 3);
        assert!(h
            .hub_transfer_apply(
                s,
                write_guard(&state, "first"),
                v["previewId"].as_str().unwrap(),
                false
            )
            .is_err());
        let done = confirm(&h, s, &state, &v, "first").unwrap();
        assert_eq!(confirm(&h, s, &state, &v, "first").unwrap(), done);
        assert!(h
            .hub_transfer_apply(s, write_guard(&state, "first"), "different", true)
            .is_err());
        assert_eq!(p.join("a.txt").exists(), action == "copy");
        assert_eq!(fs::read(p.join("out/b.txt")).unwrap(), b"b");
        let id = v["batchId"].as_str().unwrap();
        drop(h);
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let records = json!(h.hub_transfer_history(s, &state.space_id).unwrap());
        assert_eq!(records[0]["status"], "completed");
        let undo = preview(&h, s, history(&done, id, "undo")).unwrap();
        let undone = confirm(&h, s, &done, &undo, "undo").unwrap();
        assert_eq!(fs::read(p.join("a.txt")).unwrap(), b"a");
        assert!(!p.join("out/b.txt").exists());
        events::new_file(p.join("out/b.txt"), b"occupant");
        let occupied = preview(&h, s, history(&undone, id, "redo")).unwrap();
        assert_eq!(occupied["canApply"], false);
        assert_eq!(fs::read(p.join("out/b.txt")).unwrap(), b"occupant");
        events::rename(p.join("out/b.txt"), p.join("occupied"));
        let redo = preview(&h, s, history(&undone, id, "redo")).unwrap();
        confirm(&h, s, &undone, &redo, "redo").unwrap();
        assert_eq!(fs::read(p.join("out/a.txt")).unwrap(), b"a");
        assert_eq!(fs::read(p.join("occupied")).unwrap(), b"occupant");
    }
}
thread_local! {
    static BEFORE_MOVE:std::cell::RefCell<Option<Box<dyn FnOnce()>>>=const{std::cell::RefCell::new(None)};
    static STOP:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
    pub(super) static STOP_AFTER_RESERVE:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
    pub(super) static STOP_DURING_PROTECTION:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
    pub(super) static STOP_AFTER_REGISTRATION:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
}
pub(super) fn checkpoint() {
    if let Some(run) = BEFORE_MOVE.take() {
        run();
    }
}
pub(super) fn after_item() -> Result<()> {
    if STOP.take() {
        Err(changed())
    } else {
        Ok(())
    }
}

type Fixture = (
    tempfile::TempDir,
    tempfile::TempDir,
    Desktop,
    String,
    HubTargetQuery,
);

fn fixture() -> Fixture {
    fixture_with_out(|path| fs::create_dir(path).unwrap())
}

fn fixture_with_out(create: impl FnOnce(std::path::PathBuf)) -> Fixture {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = manage(&h);
    let q = super::super::tests::link(&h, &s, root.path());
    fs::write(root.path().join("合同.txt"), b"original").unwrap();
    fs::write(root.path().join("b.txt"), b"second").unwrap();
    create(root.path().join("out"));
    (home, root, h, s, q)
}
fn inbox(h: &Desktop, s: &str, state: &HubState) -> Value {
    json!(h
        .hub_inbox_read(
            s,
            from_value(json!({"spaceId":state.space_id,"expectedRevision":state.revision}))
                .unwrap()
        )
        .unwrap())["items"][0]
        .clone()
}

#[test]
fn interrupted_batch_restarts_with_inbox_pending_and_undo_restores_pending() {
    let (home, root, h, s, q) = fixture();
    let t = resolve(&h, &s, q.clone()).unwrap();
    let input = json!({"op":"source","selections":[{"spaceId":t.space_id,"projectId":t.project_id,"folderId":t.folder_id,"kind":t.kind,"stableId":t.stable_id,"catalogRevision":t.catalog_revision}]});
    let state = h
        .hub_inbox_edit(
            &s,
            from_value(input).unwrap(),
            write_guard(&h.hub_state_read(&s).unwrap(), "collect"),
        )
        .unwrap();
    let mut req = ask(&h, &s, &state, &q, &["合同.txt", "b.txt"], "copy");
    req["sources"][0]["inboxId"] = inbox(&h, &s, &state)["id"].clone();
    let v = preview(&h, &s, req).unwrap();
    let id = v["batchId"].as_str().unwrap();
    STOP.set(true);
    assert!(matches!(
        confirm(&h, &s, &state, &v, "confirm"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    let pending = h.hub_state_read(&s).unwrap();
    assert_eq!(inbox(&h, &s, &pending)["state"], "pending");
    assert_eq!(
        fs::read(root.path().join("out/合同.txt")).unwrap(),
        b"original"
    );
    assert!(!root.path().join("out/b.txt").exists());
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    assert_eq!(
        json!(h.hub_transfer_history(s, &q.space_id).unwrap())[0]["status"],
        "pending"
    );
    assert!(preview(&h, s, history(&pending, id, "undo")).is_err());
    let r = preview(&h, s, history(&pending, id, "resume")).unwrap();
    let done = confirm(&h, s, &pending, &r, "resume").unwrap();
    assert_eq!(inbox(&h, s, &done)["state"], "classified");
    assert_eq!(fs::read(root.path().join("out/b.txt")).unwrap(), b"second");
    let v = preview(&h, s, history(&done, id, "undo")).unwrap();
    let undone = confirm(&h, s, &done, &v, "undo").unwrap();
    assert_eq!(inbox(&h, s, &undone)["state"], "pending");
    let feed=json!(h.hub_activity_read(s,from_value(json!({"spaceId":q.space_id,"projectId":q.project_id,"expectedRevision":undone.revision,"kinds":["file"]})).unwrap()).unwrap());
    let rows = feed["events"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1]["objectId"], id);
    assert_eq!(rows[1]["action"], "file.copy");
    assert_eq!(rows[0]["action"], "file.undo");
    assert!(!root.path().join("out/b.txt").exists());
}

#[test]
fn preview_refuses_stale_collisions_and_cross_window_revision_changes() {
    let (_home, root, h, s, q) = fixture();
    let p = root.path();
    let state = h.hub_state_read(&s).unwrap();
    let mut req = ask(&h, &s, &state, &q, &["b.txt", "b.txt"], "move");
    let duplicate = preview(&h, &s, req.clone()).unwrap();
    assert_eq!(duplicate["canApply"], false);
    assert!(confirm(&h, &s, &state, &duplicate, "dup").is_err());
    req["sources"].as_array_mut().unwrap().pop();
    let v = preview(&h, &s, req.clone()).unwrap();
    fs::rename(p.join("b.txt"), p.join("old.txt")).unwrap();
    fs::write(p.join("b.txt"), b"second").unwrap();
    assert!(confirm(&h, &s, &state, &v, "old").is_err());
    assert!(preview_once(&h, &s, req).is_err());
    let view = preview(&h, &s, ask(&h, &s, &state, &q, &["合同.txt"], "move")).unwrap();
    let tab = h
        .selected(&s, h.begin(&s).unwrap(), Some(p))
        .unwrap()
        .unwrap();
    let peer = h.window(&h.detach(&s, &tab.cursor, None).unwrap()).unwrap();
    assert!(confirm(&peer, &s, &state, &view, "foreign").is_err());
    peer.hub_project_unlink_folder(&s, &q.project_id, &q.folder_id)
        .unwrap();
    assert!(confirm(&h, &s, &state, &view, "stale").is_err());
    assert!(p.join("合同.txt").exists());
    assert_eq!(fs::read_dir(p.join("out")).unwrap().count(), 0);
}

#[test]
fn no_git_or_hidden_writes_and_mode_change_revokes_the_issued_plan() {
    let (_home, root, h, s, q) = fixture();
    let p = root.path();
    let state = h.hub_state_read(&s).unwrap();
    let req = ask(&h, &s, &state, &q, &["合同.txt"], "move");
    let v = preview(&h, &s, req.clone()).unwrap();
    let next = h
        .change(|store| store.set_mode(&s, AccessMode::Organize))
        .unwrap();
    assert!(confirm(&h, &s, &state, &v, "mode").is_err());
    assert!(preview_once(&h, &next.session, req).is_err());
    let s = &manage(&h);
    fs::create_dir(p.join("out/.git")).unwrap();
    assert!(preview_once(&h, s, ask(&h, s, &state, &q, &["合同.txt"], "copy")).is_err());
    assert!(p.join("合同.txt").exists());
    assert!(!p.join("out/合同.txt").exists());
}

#[test]
fn late_destination_occupant_and_changed_undo_are_preserved() {
    let (_home, root, h, s, q) = fixture();
    let state = h.hub_state_read(&s).unwrap();
    let v = preview(&h, &s, ask(&h, &s, &state, &q, &["b.txt"], "move")).unwrap();
    let out = root.path().join("out/b.txt");
    let dst = out.clone();
    BEFORE_MOVE.set(Some(Box::new(move || events::new_file(dst, b"foreign"))));
    assert!(confirm(&h, &s, &state, &v, "attempt").is_err());
    assert_eq!(fs::read(&out).unwrap(), b"foreign");
    assert_eq!(fs::read(root.path().join("b.txt")).unwrap(), b"second");
    events::rename(&out, root.path().join("elsewhere"));
    let state = h.hub_state_read(&s).unwrap();
    let id = v["batchId"].as_str().unwrap();
    let v = preview(&h, &s, history(&state, id, "resume")).unwrap();
    let done = confirm(&h, &s, &state, &v, "resume").unwrap();
    after_write(&out, || fs::write(&out, b"changed").unwrap());
    let blocked = preview(&h, &s, history(&done, id, "undo")).unwrap();
    assert_eq!(blocked["canApply"], false);
    assert_eq!(fs::read(out).unwrap(), b"changed");
}

#[test]
#[ignore = "仅使用独立小卷实测跨卷传输及满盘"]
fn cross_volume_recovery_and_full_destination() {
    use std::os::unix::fs::MetadataExt;
    let volume = PathBuf::from(std::env::var_os("WEAVE_TEST_TINY_VOLUME").unwrap())
        .canonicalize()
        .unwrap();
    let parent = volume.parent().unwrap();
    assert_eq!(volume.file_name().unwrap(), "volume");
    assert_eq!(
        parent.parent().unwrap(),
        std::env::temp_dir().canonicalize().unwrap()
    );
    assert!(parent
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("fw-contacts."));
    assert_ne!(
        fs::metadata(parent).unwrap().dev(),
        fs::metadata(&volume).unwrap().dev()
    );
    {
        let empty = tempfile::tempdir_in(&volume).unwrap();
        equivalent_names_block_empty_destination(empty.path());
    }
    let dst = tempfile::tempdir_in(&volume).unwrap();
    let (_home, root, h, s, q) = fixture();
    let state = h
        .hub_project_link_folder_path(&s, &q.project_id, dst.path(), None)
        .unwrap();
    let other = state.projects[0]
        .folders
        .iter()
        .find(|f| f.id != q.folder_id)
        .unwrap();
    let req = |state: &HubState| {
        let mut req = ask(&h, &s, state, &q, &["合同.txt"], "move");
        let target = resolve(
            &h,
            &s,
            HubTargetQuery {
                folder_id: other.id.clone(),
                kind: TargetKind::Folder,
                selector: Selector::Entry { rel_path: vec![] },
                expected_revision: state.revision,
                ..q.clone()
            },
        )
        .unwrap();
        req["destination"] = json!({"projectId":q.project_id,"folderId":other.id,"relPath":[],"catalogRevision":target.catalog_revision});
        req
    };
    let v = preview(&h, &s, req(&state)).unwrap();
    assert_eq!(v["items"][0]["crossVolume"], true);
    let done = confirm(&h, &s, &state, &v, "move").unwrap();
    let dest = dst.path().join("合同.txt");
    let src = root.path().join("合同.txt");
    assert_eq!(fs::read(&dest).unwrap(), b"original");
    assert!(!src.exists());
    let undo = preview(
        &h,
        &s,
        history(&done, v["batchId"].as_str().unwrap(), "undo"),
    )
    .unwrap();
    let undone = confirm(&h, &s, &done, &undo, "undo").unwrap();
    assert_eq!(fs::read(&src).unwrap(), b"original");
    assert!(!dest.exists());
    let mut fill = tempfile::tempfile_in(&volume).unwrap();
    // HFS+ 会整笔拒绝超大写入，不代表剩余空间已经低于预演阈值。
    let block = [0x66; 64 * 1024];
    let limit = 40 * 1024 * 1024;
    for size in [block.len(), 4096] {
        loop {
            assert!(
                fill.metadata().unwrap().len() + size as u64 <= limit,
                "隔离卷超出填充上限"
            );
            match fill.write_all(&block[..size]) {
                Ok(()) => continue,
                Err(error) => {
                    assert_eq!(error.raw_os_error(), Some(28));
                    break;
                }
            }
        }
    }
    let key = Browser::probe_root(dst.path()).unwrap();
    let free = TransferDir::open(dst.path(), &key, &[])
        .unwrap()
        .remaining();
    assert!(free < 16 * 1024, "隔离卷仍有 {free} 字节");
    let blocked = preview(&h, &s, req(&undone)).unwrap();
    assert_eq!(blocked["items"][0]["conflict"], "NO_SPACE");
    assert_eq!(fs::read(src).unwrap(), b"original");
    assert!(!dest.exists());
}

#[test]
fn occupied_move_undo_redo_undo_resolves_only_the_restored_original() {
    let (home, root, h, s, q) = fixture();
    let dst = tempdir().unwrap();
    let state = h
        .hub_project_link_folder_path(&s, &q.project_id, dst.path(), None)
        .unwrap();
    let dest = state.projects[0]
        .folders
        .iter()
        .find(|f| f.id != q.folder_id)
        .unwrap();
    let file = |revision| HubTargetQuery {
        selector: Selector::Entry {
            rel_path: vec!["b.txt".into()],
        },
        expected_revision: revision,
        ..q.clone()
    };
    let first = resolve(&h, &s, file(state.revision)).unwrap();
    let request = |host: &Desktop, session: &str, state: &HubState, action: &str| {
        let mut req = ask(host, session, state, &q, &["合同.txt", "b.txt"], action);
        let target = resolve(
            host,
            session,
            HubTargetQuery {
                kind: TargetKind::Folder,
                selector: Selector::Entry { rel_path: vec![] },
                folder_id: dest.id.clone(),
                expected_revision: state.revision,
                ..q.clone()
            },
        )
        .unwrap();
        req["destination"] = json!({"projectId":q.project_id,"folderId":dest.id,"relPath":[],"catalogRevision":target.catalog_revision});
        req
    };
    let plan = preview(&h, &s, request(&h, &s, &state, "move")).unwrap();
    let id = plan["batchId"].as_str().unwrap();
    let moved = confirm(&h, &s, &state, &plan, "initial").unwrap();
    drop(h);
    let original = root.path().join("b.txt");
    fs::write(&original, b"occupied").unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let blocked = preview(&h, s, history(&moved, id, "undo")).unwrap();
    assert_eq!(blocked["canApply"], false);
    assert_eq!(fs::read(&original).unwrap(), b"occupied");
    assert_eq!(fs::read(dst.path().join("b.txt")).unwrap(), b"second");
    assert!(matches!(
        resolve(&h, s, file(moved.revision)),
        Err(Error::Query { code: "AMBIGUOUS" })
    ));
    drop(h);
    fs::remove_file(&original).unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let mut state = moved;
    for (op, action) in [("undo-one", "undo"), ("redo", "redo"), ("undo-two", "undo")] {
        let v = preview(&h, s, history(&state, id, action)).unwrap();
        assert_eq!(v["canApply"], true);
        state = confirm(&h, s, &state, &v, op).unwrap();
    }
    let restored = resolve(&h, s, file(state.revision)).unwrap();
    assert_eq!(restored.stable_id, first.stable_id);
    assert_eq!(fs::read(&original).unwrap(), b"second");
    let copy = preview(&h, s, request(&h, s, &state, "copy")).unwrap();
    let copied = confirm(&h, s, &state, &copy, "copy").unwrap();
    assert_eq!(fs::read(dst.path().join("b.txt")).unwrap(), b"second");
    fs::hard_link(&original, root.path().join("alias")).unwrap();
    assert!(matches!(
        resolve(&h, s, file(copied.revision)),
        Err(Error::Query { code: "AMBIGUOUS" })
    ));
}

#[test]
fn same_root_selection_rejects_a_racing_first_scan_and_reuses_one_batch_snapshot() {
    let (_home, _root, h, s, q) =
        fixture_with_out(|out| events::create(out, |path| fs::create_dir(path).unwrap()));
    let peer = h.clone();
    let session = s.clone();
    let second = HubTargetQuery {
        selector: Selector::Entry {
            rel_path: vec!["b.txt".into()],
        },
        ..q.clone()
    };
    let other = second.clone();
    scan_checks::BEFORE_SCAN.set(Some(Box::new(move || {
        peer.hub_target_resolve(&session, other).unwrap();
    })));
    let stale = h.hub_target_resolve(&s, q.clone()).unwrap_err();
    assert_eq!(json!(stale)["code"], "STALE_REVISION");
    let one = resolve(&h, &s, q.clone()).unwrap();
    let two = resolve(&h, &s, second).unwrap();
    assert_eq!(one.catalog_revision, two.catalog_revision);
    assert_ne!(one.stable_id, two.stable_id);
    let state = h.hub_state_read(&s).unwrap();
    let req = ask(&h, &s, &state, &q, &["合同.txt", "b.txt"], "copy");
    scan_checks::BEFORE_SCAN.set(Some(Box::new(|| {
        scan_checks::BEFORE_SCAN.set(Some(Box::new(|| panic!("同一根应只扫描一次"))));
    })));
    let v = preview(&h, &s, req).unwrap();
    assert!(scan_checks::BEFORE_SCAN.take().is_some());
    assert_eq!(v["canApply"], true);
}

thread_local! {
    pub(super) static AFTER_SOURCE:std::cell::RefCell<Option<Box<dyn FnOnce()>>>=const{std::cell::RefCell::new(None)};
    pub(super) static AFTER_CHECK:std::cell::RefCell<Option<Box<dyn FnOnce()>>>=const{std::cell::RefCell::new(None)};
    pub(super) static OPENS:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};
}
#[test]
fn peer_revocation_stops_before_opening_the_next_file_for_copy_undo_and_resume() {
    for mode in ["copy", "undo", "resume"] {
        let (_home, root, h, s, q) = fixture();
        let page = h
            .selected(&s, h.begin(&s).unwrap(), Some(root.path()))
            .unwrap()
            .unwrap();
        let peer = h
            .window(&h.detach(&s, &page.cursor, None).unwrap())
            .unwrap();
        let state = h.hub_state_read(&s).unwrap();
        let mut request = ask(&h, &s, &state, &q, &["合同.txt", "b.txt"], "copy");
        let session = s.clone();
        let revoke = move || {
            peer.hub_project_unlink_folder(&session, &q.project_id, &q.folder_id)
                .unwrap();
        };
        if mode == "copy" {
            AFTER_SOURCE.set(Some(Box::new(revoke)));
        } else {
            let v = preview(&h, &s, request).unwrap();
            STOP.set(mode == "resume");
            assert_eq!(confirm(&h, &s, &state, &v, "first").is_ok(), mode == "undo");
            let state = h.hub_state_read(&s).unwrap();
            request = history(&state, v["batchId"].as_str().unwrap(), mode);
            AFTER_CHECK.set(Some(Box::new(revoke)));
        }
        OPENS.set(0);
        assert!(preview_once(&h, &s, request).is_err());
        assert_eq!(OPENS.get(), 1, "{mode}");
    }
}

#[test]
fn history_requires_the_actual_name_even_on_case_insensitive_volumes() {
    let (_home, root, h, s, q) = fixture();
    let state = h.hub_state_read(&s).unwrap();
    let v = preview(&h, &s, ask(&h, &s, &state, &q, &["b.txt"], "move")).unwrap();
    let id = v["batchId"].as_str().unwrap();
    let moved = confirm(&h, &s, &state, &v, "move").unwrap();
    let out = root.path().join("out");
    let denied = |state: &HubState, action: &str| {
        assert!(!preview(&h, &s, history(state, id, action)).is_ok_and(|v| v["canApply"] == true));
    };
    events::rename(out.join("b.txt"), out.join("B.txt"));
    denied(&moved, "undo");
    assert_eq!(fs::read(out.join("B.txt")).unwrap(), b"second");
    events::rename(out.join("B.txt"), out.join("b.txt"));
    events::rename(&out, root.path().join("OUT"));
    denied(&moved, "undo");
    events::rename(root.path().join("OUT"), &out);
    let v = preview(&h, &s, history(&moved, id, "undo")).unwrap();
    let undone = confirm(&h, &s, &moved, &v, "undo").unwrap();
    events::rename(root.path().join("b.txt"), root.path().join("B.txt"));
    denied(&undone, "redo");
    assert_eq!(fs::read(root.path().join("B.txt")).unwrap(), b"second");
}

#[test]
fn resume_shows_verified_routes_direction_and_per_item_progress_after_restart() {
    let (home, root, h, s, q) = fixture();
    let state = h.hub_state_read(&s).unwrap();
    let v = preview(
        &h,
        &s,
        ask(&h, &s, &state, &q, &["合同.txt", "b.txt"], "move"),
    )
    .unwrap();
    let id = v["batchId"].as_str().unwrap();
    STOP.set(true);
    assert!(confirm(&h, &s, &state, &v, "move").is_err());
    drop(h);
    for reverse in [false, true] {
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let state = h.hub_state_read(s).unwrap();
        let rows = json!(h.hub_transfer_history(s, &state.space_id).unwrap());
        let r = preview(&h, s, history(&state, id, "resume")).unwrap();
        assert_eq!(r["operation"], "move");
        assert_eq!(r["reverse"], reverse);
        assert_eq!(rows[0]["reverse"], reverse);
        for (i, name) in ["合同.txt", "b.txt"].into_iter().enumerate() {
            let item = &r["items"][i];
            assert_eq!(
                item["source"],
                json!({"projectId":q.project_id,"folderId":q.folder_id,"relPath":[name]})
            );
            assert_eq!(
                item["destination"],
                json!({"projectId":q.project_id,"folderId":q.folder_id,"relPath":["out",name]})
            );
            assert_eq!(item["completed"], i == 0);
        }
        assert!(!r.to_string().contains(root.path().to_str().unwrap()));
        let done = confirm(
            &h,
            s,
            &state,
            &r,
            if reverse {
                "finish-undo"
            } else {
                "finish-move"
            },
        )
        .unwrap();
        if !reverse {
            let undo = preview(&h, s, history(&done, id, "undo")).unwrap();
            assert_eq!(undo["reverse"], true);
            STOP.set(true);
            assert!(confirm(&h, s, &done, &undo, "undo").is_err());
        }
    }
}

thread_local! {
    pub(super) static BEFORE_CREATED:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
    pub(super) static BEFORE_RECEIPT:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
}
#[test]
fn interrupted_copy_reuses_the_recorded_slot_and_refuses_foreign_or_changed_bytes() {
    use std::os::unix::fs::MetadataExt;
    for mode in [
        "complete", "short", "foreign", "changed", "legacy", "unproven",
    ] {
        let (home, root, h, s, q) = fixture();
        let state = h.hub_state_read(&s).unwrap();
        let v = preview(&h, &s, ask(&h, &s, &state, &q, &["b.txt"], "copy")).unwrap();
        let id = v["batchId"].as_str().unwrap();
        let out = root.path().join("out");
        let slot = after_generated_write(&out, || {
            BEFORE_RECEIPT.set(true);
            assert!(confirm(&h, &s, &state, &v, "copy").is_err());
            let vault = fs::read_dir(&out).unwrap().next().unwrap().unwrap().path();
            fs::read_dir(&vault)
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path()
        });
        let vault = slot.parent().unwrap();
        let inode = fs::metadata(&slot).unwrap().ino();
        assert_eq!(fs::read(&slot).unwrap(), b"second");
        if matches!(mode, "legacy" | "unproven") {
            let mut raw = h.load_hub_state_raw(&state.space_id).unwrap();
            let step = &mut raw.transfers.get_mut(id).unwrap().steps[0];
            if mode == "legacy" {
                step.staging = None;
            } else {
                step.staging.as_mut().unwrap().created = None;
            }
            h.persist_hub_state(&mut raw).unwrap();
        }
        drop(h);
        match mode {
            "short" => after_write(&slot, || {
                fs::OpenOptions::new()
                    .write(true)
                    .open(&slot)
                    .unwrap()
                    .set_len(2)
                    .unwrap()
            }),
            "foreign" => {
                events::rename(&slot, root.path().join("elsewhere"));
                events::new_file(&slot, b"second");
            }
            "changed" => after_write(&slot, || fs::write(&slot, b"bad").unwrap()),
            _ => (),
        }
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let pending = h.hub_state_read(s).unwrap();
        let plan = preview(&h, s, history(&pending, id, "resume")).unwrap();
        if matches!(mode, "foreign" | "changed" | "legacy" | "unproven") {
            assert_eq!(plan["canApply"], false);
            assert!(!out.join("b.txt").exists());
            assert_eq!(
                fs::read(&slot).unwrap(),
                if mode != "changed" {
                    &b"second"[..]
                } else {
                    &b"bad"[..]
                }
            );
        } else {
            assert_eq!(plan["canApply"], true);
            confirm(&h, s, &pending, &plan, "resume").unwrap();
            assert_eq!(fs::metadata(out.join("b.txt")).unwrap().ino(), inode);
            assert_eq!(fs::read(out.join("b.txt")).unwrap(), b"second");
            assert_eq!(fs::read_dir(vault).unwrap().count(), 0);
        }
        assert_eq!(fs::read(root.path().join("b.txt")).unwrap(), b"second");
    }
}

#[test]
fn copy_checks_permission_at_each_chunk_and_can_finish_a_proven_prefix() {
    let dir = tempdir().unwrap();
    let path = dir.path().canonicalize().unwrap();
    let source = path.join("保留.txt");
    let data = vec![0x37; 256 * 1024];
    fs::write(&source, &data).unwrap();
    let key = Browser::probe_root(&path).unwrap();
    let recovery = uuid();
    let slot = uuid();
    let partial = path
        .join(format!(".folderweave-recovery-{recovery}"))
        .join(&slot);
    let probe = partial.clone();
    let src = TransferDir::open_while(
        &path,
        &key,
        &[],
        Arc::new(move || fs::metadata(&probe).map_or(true, |m| m.len() == 0)),
    )
    .unwrap();
    let vault = src.recovery(&recovery, true).unwrap();
    let stamp = src.inspect("保留.txt").unwrap();
    let created = vault.create_slot(&slot).unwrap();
    assert!(vault
        .finish_slot(&slot, &created, &src, "保留.txt", &stamp)
        .is_err());
    assert_eq!(fs::metadata(&partial).unwrap().len(), 64 * 1024);
    let src = TransferDir::open(&path, &key, &[]).unwrap();
    let vault = src.recovery(&recovery, false).unwrap();
    let saved = vault
        .finish_slot(&slot, &created, &src, "保留.txt", &stamp)
        .unwrap();
    assert!(saved.same_content(&stamp));
    assert_eq!(fs::read(&partial).unwrap(), data);
    assert_eq!(fs::read(&source).unwrap(), data);
}

#[test]
fn identical_names_across_roots_keep_distinct_preview_routes() {
    let (_home, _root, h, s, q) = fixture();
    let other = tempdir().unwrap();
    fs::write(other.path().join("b.txt"), b"other").unwrap();
    let state = h
        .hub_project_link_folder_path(&s, &q.project_id, other.path(), None)
        .unwrap();
    let f = state.projects[0]
        .folders
        .iter()
        .find(|f| f.id != q.folder_id)
        .unwrap();
    let mut req = ask(&h, &s, &state, &q, &["b.txt", "b.txt"], "copy");
    let revision = resolve(
        &h,
        &s,
        HubTargetQuery {
            expected_revision: state.revision,
            folder_id: f.id.clone(),
            selector: Selector::Entry {
                rel_path: vec!["b.txt".into()],
            },
            ..q.clone()
        },
    )
    .unwrap()
    .catalog_revision;
    req["sources"][1]["folderId"] = json!(f.id);
    req["sources"][1]["catalogRevision"] = json!(revision);
    let v = preview(&h, &s, req.clone()).unwrap();
    assert_eq!(v["items"][0]["source"]["folderId"], q.folder_id);
    assert_eq!(v["items"][1]["source"]["folderId"], f.id);
    assert_eq!(v["items"][1]["conflict"], "DUPLICATE");
    assert_eq!(v["canApply"], false);
    let unlinked = h
        .hub_project_unlink_folder(&s, &q.project_id, &f.id)
        .unwrap();
    req["expectedRevision"] = json!(unlinked.revision);
    assert!(preview_once(&h, &s, req).is_err());
}

fn collect_for_transfer(h: &Desktop, s: &str, q: &HubTargetQuery) -> (HubState, String) {
    let state = h.hub_state_read(s).unwrap();
    let t = resolve(
        h,
        s,
        HubTargetQuery {
            expected_revision: state.revision,
            ..q.clone()
        },
    )
    .unwrap();
    let input = json!({"op":"source","selections":[{"spaceId":t.space_id,"projectId":t.project_id,"folderId":t.folder_id,"kind":t.kind,"stableId":t.stable_id,"catalogRevision":t.catalog_revision}]});
    let added = h
        .hub_inbox_edit(
            s,
            from_value(input).unwrap(),
            write_guard(&state, "collect"),
        )
        .unwrap();
    let item = inbox(h, s, &added);
    (added, item["id"].as_str().unwrap().into())
}

#[test]
fn backup_restore_cannot_lose_transfer_placement_or_undo_resume_redo() {
    let (_home, root, h, s, q) = fixture();
    let without = h.hub_backup_create(&s, None).unwrap();
    let (state, item) = collect_for_transfer(&h, &s, &q);
    let before = h.hub_backup_create(&s, None).unwrap();
    let mut req = ask(&h, &s, &state, &q, &["合同.txt", "b.txt"], "copy");
    req["sources"][0]["inboxId"] = json!(item);
    let plan = preview(&h, &s, req).unwrap();
    let batch = plan["batchId"].as_str().unwrap();
    let done = confirm(&h, &s, &state, &plan, "copy").unwrap();
    let complete = h.hub_backup_create(&s, None).unwrap();
    let out = root.path().join("out/合同.txt");
    let refuse = |backup: &str| {
        let path = h.hub_state_path(&q.space_id);
        let original = fs::read(&path).unwrap();
        let disk = fs::read(&out).ok();
        let err = h.hub_backup_restore(&s, backup).err();
        assert!(
            matches!(
                err,
                Some(Error::Query {
                    code: "TRANSFER_RESTORE_CONFLICT"
                })
            ),
            "{err:?}"
        );
        assert_eq!(fs::read(path).unwrap(), original);
        assert_eq!(fs::read(&out).ok(), disk);
    };
    refuse(&before.id);
    refuse(&without.id);
    let restored = h.hub_backup_restore(&s, &complete.id).unwrap();
    assert!(restored.revision > done.revision);
    let undo = preview(&h, &s, history(&restored, batch, "undo")).unwrap();
    STOP.set(true);
    assert!(matches!(
        confirm(&h, &s, &restored, &undo, "undo"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    refuse(&before.id);
    refuse(&without.id);
    let pending = h.hub_backup_restore(&s, &complete.id).unwrap();
    let resume = preview(&h, &s, history(&pending, batch, "resume")).unwrap();
    assert_eq!(resume["reverse"], true);
    let undone = confirm(&h, &s, &pending, &resume, "resume").unwrap();
    assert_eq!(inbox(&h, &s, &undone)["state"], "pending");
    assert!(!out.exists());
    refuse(&complete.id);
    refuse(&without.id);
    let restored = h.hub_backup_restore(&s, &before.id).unwrap();
    let redo = preview(&h, &s, history(&restored, batch, "redo")).unwrap();
    let done = confirm(&h, &s, &restored, &redo, "redo").unwrap();
    assert_eq!(inbox(&h, &s, &done)["state"], "classified");
    assert_eq!(fs::read(out).unwrap(), b"original");
}

#[test]
fn pending_transfer_reserves_inbox_across_windows_until_successful_undo() {
    let (_home, root, h, s, q) = fixture();
    let page = h
        .selected(&s, h.begin(&s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let peer = h
        .window(&h.detach(&s, &page.cursor, None).unwrap())
        .unwrap();
    fs::create_dir(root.path().join("again")).unwrap();
    let initial = h.hub_state_read(&s).unwrap();
    h.hub_project_canvas_meta_save(
        &s,
        &q.project_id,
        from_value(json!({"topics":[{"id":"a","name":"归档"}]})).unwrap(),
        write_guard(&initial, "topic"),
    )
    .unwrap();
    let without = h.hub_backup_create(&s, None).unwrap();
    let (state, item) = collect_for_transfer(&h, &s, &q);
    let before = h.hub_backup_create(&s, None).unwrap();
    let mut req = ask(&h, &s, &state, &q, &["合同.txt", "b.txt"], "copy");
    req["sources"][0]["inboxId"] = json!(item);
    let plan = preview(&h, &s, req).unwrap();
    let batch = plan["batchId"].as_str().unwrap();
    STOP.set(true);
    for host in [&h, &peer] {
        assert!(matches!(
            confirm(host, &s, &state, &plan, "copy"),
            Err(Error::Query {
                code: "TRANSFER_PENDING"
            })
        ));
    }
    let pending = peer.hub_state_read(&s).unwrap();
    let edit = |current: &HubState, body: Value, op: &str| {
        peer.hub_inbox_edit(&s, from_value(body).unwrap(), write_guard(current, op))
    };
    let reference = |current: &HubState| {
        let row = inbox(&peer, &s, current);
        json!({"op":"reference","projectId":q.project_id,"topicKey":"topic:a","items":[{"id":item,"catalogRevision":row["catalogRevision"]}],"x":1,"y":2})
    };
    let path = h.hub_state_path(&q.space_id);
    let original = fs::read(&path).unwrap();
    for (op, input) in [
        ("reference", reference(&pending)),
        ("ignore", json!({"op":"ignore","ids":[item]})),
        ("restore", json!({"op":"restore","ids":[item]})),
    ] {
        let err = edit(&pending, input, op).err();
        assert!(
            matches!(
                err,
                Some(Error::Query {
                    code: "TRANSFER_PENDING"
                })
            ),
            "{op}: {err:?}"
        );
    }
    for attach in [true, false] {
        let mut req = ask(&peer, &s, &pending, &q, &["合同.txt"], "move");
        if attach {
            req["sources"][0]["inboxId"] = json!(item);
        }
        req["destination"]["relPath"] = json!(["again"]);
        assert!(matches!(
            preview(&peer, &s, req),
            Err(Error::Query {
                code: "TRANSFER_PENDING"
            })
        ));
    }
    assert!(matches!(
        peer.hub_backup_restore(&s, &without.id),
        Err(Error::Query {
            code: "TRANSFER_RESTORE_CONFLICT"
        })
    ));
    assert_eq!(fs::read(&path).unwrap(), original);
    let compatible = peer.hub_backup_restore(&s, &before.id).unwrap();
    let resume = preview(&peer, &s, history(&compatible, batch, "resume")).unwrap();
    let done = confirm(&peer, &s, &compatible, &resume, "resume").unwrap();
    assert_eq!(inbox(&h, &s, &done)["state"], "classified");
    let undo = preview(&h, &s, history(&done, batch, "undo")).unwrap();
    let undone = confirm(&h, &s, &done, &undo, "undo").unwrap();
    let placed = edit(&undone, reference(&undone), "reference").unwrap();
    assert_eq!(placed.projects[0].canvas_meta.free_cards.len(), 1);
    assert_eq!(fs::read(root.path().join("合同.txt")).unwrap(), b"original");
}

fn transfer_paths(
    h: &Desktop,
    s: &str,
    state: &HubState,
    q: &HubTargetQuery,
    action: &str,
    sources: &[(&str, &str)],
    dest: &str,
) -> Value {
    let mut req = ask(h, s, state, q, &vec!["x"; sources.len()], action);
    for (place, (parent, name)) in req["sources"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .zip(sources)
    {
        place["relPath"] = json!([parent, name]);
    }
    req["destination"]["relPath"] = json!([dest]);
    req
}

#[test]
fn interrupted_move_claims_both_parents_across_authorizations_and_directions() {
    let (_home, root, h, s, q) = fixture();
    let p = root.path();
    for folder in ["A", "B", "C", "D"] {
        fs::create_dir(p.join(folder)).unwrap();
    }
    for name in ["A/x", "A/y", "C/x", "C/z"] {
        fs::write(p.join(name), name).unwrap();
    }
    let state = h
        .hub_project_link_folder_path(&s, &q.project_id, &p.join("A"), None)
        .unwrap();
    let alias = state.projects[0]
        .folders
        .iter()
        .find(|f| f.id != q.folder_id)
        .unwrap()
        .id
        .clone();
    let page = h
        .selected(&s, h.begin(&s).unwrap(), Some(p))
        .unwrap()
        .unwrap();
    let peer = h
        .window(&h.detach(&s, &page.cursor, None).unwrap())
        .unwrap();
    let req = transfer_paths(&h, &s, &state, &q, "move", &[("A", "x"), ("A", "y")], "B");
    let plan = preview(&h, &s, req).unwrap();
    let batch = plan["batchId"].as_str().unwrap();
    let mut state = state;
    for reverse in [false, true] {
        let current = if reverse {
            preview(&h, &s, history(&state, batch, "undo")).unwrap()
        } else {
            plan.clone()
        };
        STOP.set(true);
        assert!(matches!(
            confirm(
                &h,
                &s,
                &state,
                &current,
                if reverse { "undo" } else { "move" }
            ),
            Err(Error::Query {
                code: "TRANSFER_PENDING"
            })
        ));
        state = h.hub_state_read(&s).unwrap();
        let (free, taken) = if reverse { ("B", "A") } else { ("A", "B") };
        let attempt = |parent: &str, name: &str, target: &str| {
            transfer_paths(&peer, &s, &state, &q, "move", &[(parent, name)], target)
        };
        let conflict = |req: Value| {
            let answer = preview(&peer, &s, req.clone());
            assert!(
                matches!(
                    answer,
                    Err(Error::Query {
                        code: "TRANSFER_PENDING"
                    })
                ),
                "reverse={reverse} req={req} answer={answer:?}"
            );
        };
        conflict(attempt("C", "x", free));
        conflict(attempt(taken, "x", "D"));
        let mut request = attempt("C", "x", "A");
        let other = resolve(
            &peer,
            &s,
            HubTargetQuery {
                folder_id: alias.clone(),
                expected_revision: state.revision,
                kind: TargetKind::Folder,
                selector: Selector::Entry { rel_path: vec![] },
                ..q.clone()
            },
        )
        .unwrap();
        request["destination"] = json!({"projectId":q.project_id,"folderId":alias,"relPath":[],"catalogRevision":other.catalog_revision});
        conflict(request);
        assert_eq!(
            preview(&peer, &s, attempt("C", "z", free)).unwrap()["canApply"],
            true
        );
        if reverse {
            let slot = p.join(free).join("x");
            events::new_file(&slot, b"foreign");
            let blocked = preview(&h, &s, history(&state, batch, "resume")).unwrap();
            assert_eq!(blocked["canApply"], false);
            assert_eq!(fs::read(&slot).unwrap(), b"foreign");
            events::remove_file(slot);
        }
        let resume = preview(&h, &s, history(&state, batch, "resume")).unwrap();
        state = confirm(
            &h,
            &s,
            &state,
            &resume,
            if reverse { "undo-rest" } else { "move-rest" },
        )
        .unwrap();
    }
    assert_eq!(fs::read(p.join("A/x")).unwrap(), b"A/x");
    assert_eq!(fs::read(p.join("A/y")).unwrap(), b"A/y");
    assert_eq!(fs::read(p.join("C/x")).unwrap(), b"C/x");
}

const NFC: &str = "é.txt";
const NFD: &str = "e\u{301}.txt";
fn equivalent_names_block_empty_destination(out: &Path) {
    let (_home, root, h, s, q) = fixture();
    let other = tempdir().unwrap();
    fs::write(root.path().join(NFC), b"first").unwrap();
    fs::write(other.path().join(NFD), b"second").unwrap();
    fs::write(root.path().join("ﬁ.txt"), b"ligature").unwrap();
    fs::write(other.path().join("fi.txt"), b"pair").unwrap();
    let before = h
        .hub_project_link_folder_path(&s, &q.project_id, other.path(), None)
        .unwrap();
    let other_id = before.projects[0]
        .folders
        .iter()
        .find(|f| f.id != q.folder_id)
        .unwrap()
        .id
        .clone();
    let state = h
        .hub_project_link_folder_path(&s, &q.project_id, out, None)
        .unwrap();
    let destination = &state.projects[0]
        .folders
        .iter()
        .find(|f| f.id != q.folder_id && f.id != other_id)
        .unwrap()
        .id;
    let place = |folder_id: &str, rel: Vec<String>| {
        let target = resolve(
            &h,
            &s,
            HubTargetQuery {
                folder_id: folder_id.into(),
                expected_revision: state.revision,
                kind: if rel.is_empty() {
                    TargetKind::Folder
                } else {
                    TargetKind::File
                },
                selector: Selector::Entry {
                    rel_path: rel.clone(),
                },
                ..q.clone()
            },
        )
        .unwrap();
        json!({"projectId":q.project_id,"folderId":folder_id,"relPath":rel,"catalogRevision":target.catalog_revision})
    };
    let req = json!({"spaceId":state.space_id,"expectedRevision":state.revision,"action":"move",
        "sources":[place(&q.folder_id,vec![NFC.into()]),place(&other_id,vec![NFD.into()]),
          place(&q.folder_id,vec!["ﬁ.txt".into()]),place(&other_id,vec!["fi.txt".into()])],"destination":place(destination,vec![])});
    let v = preview(&h, &s, req).unwrap();
    assert_eq!(v["items"][1]["conflict"], "DUPLICATE");
    assert_eq!(v["items"][3]["conflict"], "DUPLICATE");
    assert_eq!(v["canApply"], false);
    assert!(confirm(&h, &s, &state, &v, "never").is_err());
    assert_eq!(fs::read_dir(out).unwrap().count(), 0);
    assert_eq!(fs::read(root.path().join(NFC)).unwrap(), b"first");
    assert_eq!(fs::read(other.path().join(NFD)).unwrap(), b"second");
}
#[test]
fn equivalent_names_from_two_roots_are_rejected_before_publication() {
    let out = tempdir().unwrap();
    equivalent_names_block_empty_destination(out.path());
}

#[test]
fn pending_name_claims_cover_existing_undo_redo_and_case_variants() {
    for action in ["undo", "redo"] {
        let (_home, root, h, s, q) = fixture();
        let p = root.path();
        for folder in ["A", "B", "C", "D"] {
            fs::create_dir(p.join(folder)).unwrap();
        }
        let (from, to) = if action == "undo" {
            ("B", "C")
        } else {
            ("C", "B")
        };
        fs::write(p.join(from).join(NFD), b"history").unwrap();
        fs::write(p.join("A").join(NFC), b"current").unwrap();
        fs::write(p.join("A/y"), b"other").unwrap();
        fs::write(p.join("D/E\u{301}.TXT"), b"third").unwrap();
        let mut state = h.hub_state_read(&s).unwrap();
        let req = transfer_paths(&h, &s, &state, &q, "move", &[(from, NFD)], to);
        let earlier = preview(&h, &s, req).unwrap();
        let old_id = earlier["batchId"].as_str().unwrap();
        state = confirm(&h, &s, &state, &earlier, "first").unwrap();
        if action == "redo" {
            let undo = preview(&h, &s, history(&state, old_id, "undo")).unwrap();
            state = confirm(&h, &s, &state, &undo, "undo").unwrap();
        }
        assert!(!p.join("B").join(NFC).exists());
        let req = transfer_paths(&h, &s, &state, &q, "move", &[("A", "y"), ("A", NFC)], "B");
        let plan = preview(&h, &s, req).unwrap();
        STOP.set(true);
        assert!(matches!(
            confirm(&h, &s, &state, &plan, "start"),
            Err(Error::Query {
                code: "TRANSFER_PENDING"
            })
        ));
        state = h.hub_state_read(&s).unwrap();
        let again = preview(&h, &s, history(&state, old_id, action));
        assert!(
            matches!(
                again,
                Err(Error::Query {
                    code: "TRANSFER_PENDING"
                })
            ),
            "{action}: {again:?}"
        );
        let req = transfer_paths(&h, &s, &state, &q, "copy", &[("D", "E\u{301}.TXT")], "B");
        assert!(matches!(
            preview(&h, &s, req),
            Err(Error::Query {
                code: "TRANSFER_PENDING"
            })
        ));
        let resume = preview(
            &h,
            &s,
            history(&state, plan["batchId"].as_str().unwrap(), "resume"),
        )
        .unwrap();
        confirm(&h, &s, &state, &resume, "finish").unwrap();
        assert_eq!(fs::read(p.join("B").join(NFC)).unwrap(), b"current");
        assert_eq!(fs::read(p.join("C").join(NFD)).unwrap(), b"history");
    }
}

#[test]
fn apfs_folds_are_rejected_in_batch_and_both_pending_positions() {
    let (_home, root, h, s, q) = fixture();
    let p = root.path();
    for dir in ["A", "B", "C"] {
        fs::create_dir(p.join(dir)).unwrap();
    }
    let aliases = [
        ("Σ", "ς"),
        ("s", "ſ"),
        ("ß", "ss"),
        ("µ", "μ"),
        ("ﬁ", "fi"),
        ("Φ", "ϕ"),
        ("ΐ", "Ι\u{308}\u{301}"),
    ];
    for (a, b) in aliases {
        fs::write(p.join("A").join(a), b"first").unwrap();
        fs::write(p.join("C").join(b), b"second").unwrap();
    }
    let state = h.hub_state_read(&s).unwrap();
    let all: Vec<_> = aliases
        .iter()
        .flat_map(|&(a, b)| [("A", a), ("C", b)])
        .collect();
    let req = transfer_paths(&h, &s, &state, &q, "move", &all, "B");
    let plan = preview(&h, &s, req).unwrap();
    for (i, pair) in aliases.iter().enumerate() {
        assert_eq!(
            plan["items"][2 * i + 1]["conflict"],
            "DUPLICATE",
            "{pair:?}"
        );
    }
    assert_eq!(plan["canApply"], false);
    assert_eq!(fs::read_dir(p.join("B")).unwrap().count(), 0);
    let req = transfer_paths(&h, &s, &state, &q, "move", &[("A", "Σ"), ("A", "ß")], "B");
    let plan = preview(&h, &s, req).unwrap();
    STOP.set(true);
    assert!(matches!(
        confirm(&h, &s, &state, &plan, "start"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    let state = h.hub_state_read(&s).unwrap();
    for (name, dest) in [("ς", "A"), ("ss", "B")] {
        let req = transfer_paths(&h, &s, &state, &q, "copy", &[("C", name)], dest);
        assert!(matches!(
            preview(&h, &s, req),
            Err(Error::Query {
                code: "TRANSFER_PENDING"
            })
        ));
    }
    let resume = preview(
        &h,
        &s,
        history(&state, plan["batchId"].as_str().unwrap(), "resume"),
    )
    .unwrap();
    confirm(&h, &s, &state, &resume, "finish").unwrap();
    assert_eq!(fs::read(p.join("B/ß")).unwrap(), b"first");
}

#[test]
fn regrant_pending_inbox_requires_same_root_preview_and_confirm_in_either_direction() {
    let (_home, root, h, s, q) = fixture();
    let page = h
        .selected(&s, h.begin(&s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let peer = h
        .window(&h.detach(&s, &page.cursor, None).unwrap())
        .unwrap();
    let (state, item) = collect_for_transfer(&h, &s, &q);
    let mut req = ask(&h, &s, &state, &q, &["合同.txt", "b.txt"], "copy");
    req["sources"][0]["inboxId"] = json!(item);
    let mut plan = preview(&h, &s, req).unwrap();
    let batch = plan["batchId"].as_str().unwrap().to_owned();
    let mut current = state;
    let mut folder = q.folder_id.clone();
    for (reverse, start, finish) in [(false, "start", "resume"), (true, "undo", "resume-undo")] {
        STOP.set(true);
        assert!(matches!(
            confirm(&h, &s, &current, &plan, start),
            Err(Error::Query {
                code: "TRANSFER_PENDING"
            })
        ));
        let revoked = peer
            .hub_project_unlink_folder(&s, &q.project_id, &folder)
            .unwrap();
        assert!(preview(&h, &s, history(&revoked, &batch, "resume")).is_err());
        assert!(!json!(h.hub_transfer_history(&s, &q.space_id).unwrap())
            .to_string()
            .contains("合同"));
        let regranted = peer
            .hub_project_link_folder_path(&s, &q.project_id, root.path(), None)
            .unwrap();
        let next = regranted.projects[0].folders[0].id.clone();
        assert_ne!(folder, next);
        let old = inbox(&h, &s, &regranted);
        assert_eq!(old["sourceFolderId"], folder);
        assert_eq!(old["unavailable"], "UNBOUND");
        let path = h.hub_state_path(&q.space_id);
        let before = fs::read(&path).unwrap();
        let r = preview(&h, &s, history(&regranted, &batch, "resume")).unwrap();
        assert_eq!(
            r["rebindings"],
            json!([{"projectId":q.project_id,"previousFolderId":folder,"folderId":next}])
        );
        assert_eq!(r["items"][0]["source"]["folderId"], next);
        assert_eq!(r["items"][0]["destination"]["folderId"], next);
        assert_eq!(r["reverse"], reverse);
        assert!(h
            .hub_transfer_apply(
                &s,
                write_guard(&regranted, "reject"),
                r["previewId"].as_str().unwrap(),
                false
            )
            .is_err());
        assert!(confirm(&peer, &s, &regranted, &r, "peer").is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        current = confirm(&h, &s, &regranted, &r, finish).unwrap();
        let row = inbox(&h, &s, &current);
        assert_eq!(row["id"], item);
        assert_eq!(row["state"], if reverse { "pending" } else { "classified" });
        assert_eq!(row["sourceFolderId"], next);
        assert_eq!(row["label"], "合同.txt");
        folder = next;
        plan = preview(
            &h,
            &s,
            history(&current, &batch, if reverse { "redo" } else { "undo" }),
        )
        .unwrap();
        assert_eq!(plan["rebindings"], json!([]));
    }
    assert!(!root.path().join("out/合同.txt").exists());
    confirm(&h, &s, &current, &plan, "redo").unwrap();
    assert_eq!(fs::read(root.path().join("out/b.txt")).unwrap(), b"second");
}

#[test]
fn regrant_move_checks_nested_destination_root_and_does_not_restore_other_sources() {
    let (home, root, h, s, q) = fixture();
    let dirs = tempdir().unwrap();
    let dest = dirs.path().join("root");
    let moved = dirs.path().join("renamed");
    fs::create_dir_all(dest.join("out")).unwrap();
    let linked = h
        .hub_project_link_folder_path(&s, &q.project_id, &dest, None)
        .unwrap();
    let dst = linked.projects[0].folders.last().unwrap().id.clone();
    let (state, item) = collect_for_transfer(&h, &s, &q);
    let other = resolve(
        &h,
        &s,
        HubTargetQuery {
            expected_revision: state.revision,
            selector: Selector::Entry {
                rel_path: vec!["b.txt".into()],
            },
            ..q.clone()
        },
    )
    .unwrap();
    let input = json!({"op":"source","selections":[{"spaceId":other.space_id,"projectId":other.project_id,"folderId":other.folder_id,"kind":other.kind,"stableId":other.stable_id,"catalogRevision":other.catalog_revision}]});
    let state = h
        .hub_inbox_edit(&s, from_value(input).unwrap(), write_guard(&state, "other"))
        .unwrap();
    let mut req = ask(&h, &s, &state, &q, &["合同.txt", "b.txt"], "move");
    let rev = resolve(
        &h,
        &s,
        HubTargetQuery {
            expected_revision: state.revision,
            folder_id: dst.clone(),
            kind: TargetKind::Folder,
            selector: Selector::Entry {
                rel_path: vec!["out".into()],
            },
            ..q.clone()
        },
    )
    .unwrap()
    .catalog_revision;
    req["sources"][0]["inboxId"] = json!(item);
    req["destination"]["folderId"] = json!(dst);
    req["destination"]["catalogRevision"] = json!(rev);
    let plan = preview(&h, &s, req).unwrap();
    let batch = plan["batchId"].as_str().unwrap();
    STOP.set(true);
    assert!(matches!(
        confirm(&h, &s, &state, &plan, "start"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    h.hub_project_unlink_folder(&s, &q.project_id, &dst)
        .unwrap();
    fs::rename(&dest, &moved).unwrap();
    fs::create_dir(&dest).unwrap();
    // 同路径替代根连真实父目录及首件也一并接走，仍不能取得旧批次授权。
    fs::rename(moved.join("out"), dest.join("out")).unwrap();
    let replacement = h
        .hub_project_link_folder_path(&s, &q.project_id, &dest, None)
        .unwrap();
    assert!(preview(&h, &s, history(&replacement, batch, "resume")).is_err());
    fs::rename(dest.join("out"), moved.join("out")).unwrap();
    super::super::tests::link(&h, &s, &moved);
    let elsewhere = h.hub_state_read(&s).unwrap();
    assert!(preview(&h, &s, history(&elsewhere, batch, "resume")).is_err());
    let first = h
        .hub_project_link_folder_path(&s, &q.project_id, &moved, None)
        .unwrap();
    let pending = preview(&h, &s, history(&first, batch, "resume")).unwrap();
    assert_eq!(pending["rebindings"].as_array().unwrap().len(), 1);
    assert_eq!(pending["rebindings"][0]["previousFolderId"], dst);
    h.hub_project_unlink_folder(&s, &q.project_id, &q.folder_id)
        .unwrap();
    assert!(confirm(&h, &s, &first, &pending, "stale").is_err());
    let current = h
        .hub_project_link_folder_path(&s, &q.project_id, root.path(), None)
        .unwrap();
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = h.current().unwrap().session;
    let plan = preview(&h, &s, history(&current, batch, "resume")).unwrap();
    assert_eq!(plan["rebindings"].as_array().unwrap().len(), 2);
    let done = confirm(&h, &s, &current, &plan, "finish").unwrap();
    assert_eq!(fs::read(moved.join("out/b.txt")).unwrap(), b"second");
    let undo = preview(&h, &s, history(&done, batch, "undo")).unwrap();
    let undone = confirm(&h, &s, &done, &undo, "undo").unwrap();
    assert_eq!(fs::read(root.path().join("合同.txt")).unwrap(), b"original");
    let rows = json!(h
        .hub_inbox_read(
            &s,
            from_value(json!({"spaceId":q.space_id,"expectedRevision":undone.revision})).unwrap()
        )
        .unwrap());
    assert_eq!(rows["items"].as_array().unwrap().len(), 2);
    for row in rows["items"].as_array().unwrap() {
        if row["id"] == item {
            assert_eq!(
                row["sourceFolderId"],
                plan["items"][0]["source"]["folderId"]
            );
            assert_eq!(row["label"], "合同.txt");
        } else {
            assert_eq!(row["sourceFolderId"], q.folder_id);
            assert_eq!(row["unavailable"], "UNBOUND");
        }
    }
}

#[test]
fn regrant_legacy_nested_source_requires_unique_original_inbox_root() {
    let (_home, root, h, s, mut q) = fixture();
    let source = root.path().join("source");
    fs::create_dir(&source).unwrap();
    fs::rename(root.path().join("合同.txt"), source.join("合同.txt")).unwrap();
    fs::rename(root.path().join("b.txt"), source.join("b.txt")).unwrap();
    q.selector = Selector::Entry {
        rel_path: vec!["source".into(), "合同.txt".into()],
    };
    let (state, id) = collect_for_transfer(&h, &s, &q);
    let mut req = transfer_paths(
        &h,
        &s,
        &state,
        &q,
        "copy",
        &[("source", "合同.txt"), ("source", "b.txt")],
        "out",
    );
    req["sources"][0]["inboxId"] = json!(id);
    let plan = preview(&h, &s, req).unwrap();
    let batch = plan["batchId"].as_str().unwrap();
    STOP.set(true);
    assert!(matches!(
        confirm(&h, &s, &state, &plan, "start"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    let mut legacy = h.load_hub_state_raw(&q.space_id).unwrap();
    legacy.transfers.get_mut(batch).unwrap().roots.clear();
    h.persist_hub_state(&mut legacy).unwrap();
    h.hub_project_unlink_folder(&s, &q.project_id, &q.folder_id)
        .unwrap();
    let first = h
        .hub_project_link_folder_path(&s, &q.project_id, root.path(), None)
        .unwrap();
    let r = preview(&h, &s, history(&first, batch, "resume")).unwrap();
    assert_eq!(r["canApply"], true);
    let next = tempdir().unwrap();
    let relocated = next.path().join("again");
    fs::rename(root.path(), &relocated).unwrap();
    let both = h
        .hub_project_link_folder_path(&s, &q.project_id, &relocated, None)
        .unwrap();
    assert!(matches!(
        preview(&h, &s, history(&both, batch, "resume")),
        Err(Error::Query { code: "AMBIGUOUS" })
    ));
    let current = h
        .hub_project_unlink_folder(&s, &q.project_id, &first.projects[0].folders[0].id)
        .unwrap();
    let r = preview(&h, &s, history(&current, batch, "resume")).unwrap();
    confirm(&h, &s, &current, &r, "finish").unwrap();
    assert_eq!(fs::read(relocated.join("out/b.txt")).unwrap(), b"second");
}

fn first_history_batch(h: &Desktop, s: &str, state: &HubState, status: Status) -> String {
    h.hub_transfer_history(s, &state.space_id)
        .unwrap()
        .into_iter()
        .find(|item| item.status == status)
        .unwrap()
        .batch_id
}

#[test]
fn history_order_restarts_dependent_moves_in_the_last_undone_order() {
    let (home, root, h, s, q) = fixture();
    for dir in ["A", "B", "C"] {
        fs::create_dir(root.path().join(dir)).unwrap();
    }
    fs::write(root.path().join("A/x"), b"follow").unwrap();
    let mut state = h.hub_state_read(&s).unwrap();
    let mut ids = vec![];
    for (a, b) in [("A", "B"), ("B", "C")] {
        let plan = preview(
            &h,
            &s,
            transfer_paths(&h, &s, &state, &q, "move", &[(a, "x")], b),
        )
        .unwrap();
        ids.push(plan["batchId"].as_str().unwrap().to_owned());
        state = confirm(&h, &s, &state, &plan, a).unwrap();
    }
    let created = h
        .hub_transfer_history(&s, &q.space_id)
        .unwrap()
        .into_iter()
        .map(|r| (r.batch_id, r.created_at))
        .collect::<BTreeMap<_, _>>();
    for id in ids.iter().rev() {
        assert_eq!(&first_history_batch(&h, &s, &state, Status::Completed), id);
        let plan = preview(&h, &s, history(&state, id, "undo")).unwrap();
        state = confirm(&h, &s, &state, &plan, &format!("undo-{id}")).unwrap();
    }
    assert_eq!(fs::read(root.path().join("A/x")).unwrap(), b"follow");
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = h.current().unwrap().session;
    for id in &ids {
        assert_eq!(&first_history_batch(&h, &s, &state, Status::Undone), id);
        let plan = preview(&h, &s, history(&state, id, "redo")).unwrap();
        state = confirm(&h, &s, &state, &plan, &format!("redo-{id}")).unwrap();
    }
    assert_eq!(fs::read(root.path().join("C/x")).unwrap(), b"follow");
    for row in h.hub_transfer_history(&s, &q.space_id).unwrap() {
        assert_eq!(row.created_at, created[&row.batch_id]);
    }
}

#[test]
fn history_order_counts_manual_and_resumed_success_but_not_replayed_receipts() {
    let (_home, _root, h, s, q) = fixture();
    let mut state = h.hub_state_read(&s).unwrap();
    let mut ids = vec![];
    for (i, name) in ["合同.txt", "b.txt"].iter().enumerate() {
        let plan = preview(&h, &s, ask(&h, &s, &state, &q, &[name], "copy")).unwrap();
        ids.push(plan["batchId"].as_str().unwrap().to_owned());
        state = confirm(&h, &s, &state, &plan, &format!("op-{i}")).unwrap();
    }
    let (a, b) = (&ids[0], &ids[1]);
    // 模拟旧档缺少操作序号，按创建时间回退；后续操作优先于任一旧时间戳。
    let path = h.hub_state_path(&state.space_id);
    let mut old: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for (id, at) in [(a, 10), (b, 20)] {
        old["transfers"][id]
            .as_object_mut()
            .unwrap()
            .remove("lastSuccessRevision");
        old["transfers"][id]["createdAt"] = json!(at);
    }
    fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
    assert_eq!(&first_history_batch(&h, &s, &state, Status::Completed), b);
    let plan = preview(&h, &s, history(&state, a, "undo")).unwrap();
    STOP.set(true);
    assert!(matches!(
        confirm(&h, &s, &state, &plan, "interrupt"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    let pending = h.hub_state_read(&s).unwrap();
    assert_eq!(&first_history_batch(&h, &s, &pending, Status::Pending), a);
    let undo_b = preview(&h, &s, history(&pending, b, "undo")).unwrap();
    state = confirm(&h, &s, &pending, &undo_b, "undo-b").unwrap();
    let resume = preview(&h, &s, history(&state, a, "resume")).unwrap();
    state = confirm(&h, &s, &state, &resume, "resume-a").unwrap();
    assert_eq!(&first_history_batch(&h, &s, &state, Status::Undone), a);
    // 手动先选较早撤销的 B，再重做 A。重复提交 B 的回执不能使它重新排到首位。
    let undone = state.clone();
    let redo_b = preview(&h, &s, history(&state, b, "redo")).unwrap();
    state = confirm(&h, &s, &state, &redo_b, "redo-b").unwrap();
    let redo_a = preview(&h, &s, history(&state, a, "redo")).unwrap();
    state = confirm(&h, &s, &state, &redo_a, "redo-a").unwrap();
    assert_eq!(confirm(&h, &s, &undone, &redo_b, "redo-b").unwrap(), state);
    assert_eq!(&first_history_batch(&h, &s, &state, Status::Completed), a);
    let rows = json!(h.hub_transfer_history(&s, &q.space_id).unwrap());
    assert_eq!(rows[0]["createdAt"], 10);
    assert_eq!(rows[1]["createdAt"], 20);
    assert!(!rows.to_string().contains("lastSuccessRevision"));
}

mod creation;

mod single;

mod continuation;
