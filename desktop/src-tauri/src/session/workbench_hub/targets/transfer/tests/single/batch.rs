use super::*;
fn request(h: &Desktop, s: &str, state: &HubState, q: &HubTargetQuery, names: [&str; 2]) -> Value {
    let mut v = ask(h, s, state, q, &["合同.txt", "b.txt"], "batchRename");
    v.as_object_mut().unwrap().remove("destination");
    v["newNames"] = json!(names);
    v
}
fn snapshot_count(h: &Desktop, s: &str, root: &Path) -> usize {
    let browser = Browser::scan_verified(root, &Browser::probe_root(root).unwrap()).unwrap();
    let v = h
        .active(s)
        .unwrap()
        .store()
        .unwrap()
        .snapshots_read(s, &browser, browser.cursor())
        .unwrap();
    assert!(v.snapshots.iter().all(|f| f.protected));
    v.snapshots.len()
}
#[test]
fn batch_numbering_protects_each_original_and_restarts_as_one_history_entry() {
    let (home, root, h, s, q) = single_fixture();
    let initial = h.hub_state_read(&s).unwrap();
    let original = resolve(&h, &s, q.clone()).unwrap();
    let req = request(&h, &s, &initial, &q, ["01 合同.txt", "02 b.txt"]);
    let v = preview(&h, &s, req).unwrap();
    assert_eq!(v["canApply"], true);
    assert_eq!(v["requiresApfsAck"], true);
    assert_eq!(v["requiresSnapshot"], true);
    assert_eq!(v["initializePrivateProject"], true);
    assert_eq!(v["items"].as_array().unwrap().len(), 2);
    assert!(h
        .hub_transfer_history(&s, &initial.space_id)
        .unwrap()
        .is_empty());
    assert!(confirm(&h, &s, &initial, &v, "noack").is_err());
    assert_eq!(fs::read(root.path().join("合同.txt")).unwrap(), b"original");
    let done = ack(&h, &s, &initial, &v, "commit").unwrap();
    assert_eq!(ack(&h, &s, &initial, &v, "commit").unwrap(), done);
    assert_eq!(snapshot_count(&h, &s, root.path()), 2);
    let id = v["batchId"].as_str().unwrap();
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let history_rows = json!(h.hub_transfer_history(s, &done.space_id).unwrap());
    assert_eq!(history_rows.as_array().unwrap().len(), 1);
    assert_eq!(history_rows[0]["batchRename"], true);
    assert_eq!(history_rows[0]["count"], 2);
    let proof = |rev| {
        resolve(
            &h,
            s,
            HubTargetQuery {
                selector: Selector::Record {
                    stable_id: original.stable_id.clone(),
                },
                expected_revision: rev,
                ..q.clone()
            },
        )
        .unwrap()
        .rel_path
    };
    assert_eq!(proof(done.revision), ["01 合同.txt"]);
    let undo = preview(&h, s, history(&done, id, "undo")).unwrap();
    let undone = ack(&h, s, &done, &undo, "undo").unwrap();
    assert_eq!(proof(undone.revision), ["合同.txt"]);
    assert_eq!(fs::read(root.path().join("b.txt")).unwrap(), b"second");
    let redo = preview(&h, s, history(&undone, id, "redo")).unwrap();
    let redone = ack(&h, s, &undone, &redo, "redo").unwrap();
    assert_eq!(proof(redone.revision), ["01 合同.txt"]);
    assert_eq!(snapshot_count(&h, s, root.path()), 4);
    assert_eq!(fs::read(root.path().join("02 b.txt")).unwrap(), b"second");
}

fn interrupt(h: &Desktop, s: &str, state: &HubState, v: &Value, op: &str) -> HubState {
    STOP.set(true);
    assert!(matches!(
        ack(h, s, state, v, op),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    h.hub_state_read(s).unwrap()
}

#[test]
fn cycle_mid_hop_restarts_blocks_foreign_occupant_and_resumes_both_directions() {
    let (home, root, h, s, q) = single_fixture();
    let initial = h.hub_state_read(&s).unwrap();
    let original = resolve(&h, &s, q.clone()).unwrap();
    let req = request(&h, &s, &initial, &q, ["b.txt", "合同.txt"]);
    let v = preview(&h, &s, req).unwrap();
    let id = v["batchId"].as_str().unwrap();
    let pending = interrupt(&h, &s, &initial, &v, "cycle");
    let a = root.path().join("合同.txt");
    let b = root.path().join("b.txt");
    assert!(!a.exists());
    assert_eq!(fs::read(&b).unwrap(), b"second");
    assert_eq!(snapshot_count(&h, &s, root.path()), 2);
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    events::new_file(&a, b"foreign");
    let blocked = preview(&h, s, history(&pending, id, "resume")).unwrap();
    assert_eq!(blocked["canApply"], false);
    assert_eq!(blocked["items"][1]["conflict"], "TARGET_EXISTS");
    assert_eq!(fs::read(&a).unwrap(), b"foreign");
    let safe = tempdir().unwrap();
    events::rename(&a, safe.path().join("foreign"));
    let ready = preview(&h, s, history(&pending, id, "resume")).unwrap();
    assert_eq!(ready["initializePrivateProject"], false);
    let done = ack(&h, s, &pending, &ready, "resume").unwrap();
    assert_eq!(snapshot_count(&h, s, root.path()), 2);
    assert_eq!(fs::read(&b).unwrap(), b"original");
    assert_eq!(fs::read(&a).unwrap(), b"second");
    let proof = |rev| {
        resolve(
            &h,
            s,
            HubTargetQuery {
                selector: Selector::Record {
                    stable_id: original.stable_id.clone(),
                },
                expected_revision: rev,
                ..q.clone()
            },
        )
        .unwrap()
        .rel_path
    };
    assert_eq!(proof(done.revision), ["b.txt"]);
    let undo = preview(&h, s, history(&done, id, "undo")).unwrap();
    let reversing = interrupt(&h, s, &done, &undo, "undo");
    let back = preview(&h, s, history(&reversing, id, "resume")).unwrap();
    assert_eq!(back["reverse"], true);
    let undone = ack(&h, s, &reversing, &back, "resume-undo").unwrap();
    assert_eq!(fs::read(&a).unwrap(), b"original");
    assert_eq!(fs::read(&b).unwrap(), b"second");
    assert_eq!(proof(undone.revision), ["合同.txt"]);
    assert_eq!(snapshot_count(&h, s, root.path()), 2);
    assert_eq!(fs::read(safe.path().join("foreign")).unwrap(), b"foreign");
}

#[test]
fn late_occupant_after_confirmation_blocks_its_step_and_pending_excludes_other_actions() {
    let (_home, root, h, s, q) = single_fixture();
    let initial = h.hub_state_read(&s).unwrap();
    let v = preview(&h, &s, request(&h, &s, &initial, &q, ["a1.txt", "b2.txt"])).unwrap();
    let id = v["batchId"].as_str().unwrap();
    let b = root.path().join("b2.txt");
    let copy = b.clone();
    BEFORE_MOVE.set(Some(Box::new(move || events::new_file(&copy, b"occupant"))));
    assert!(matches!(
        ack(&h, &s, &initial, &v, "late"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    let pending = h.hub_state_read(&s).unwrap();
    assert_eq!(fs::read(root.path().join("a1.txt")).unwrap(), b"original");
    assert_eq!(fs::read(root.path().join("b.txt")).unwrap(), b"second");
    assert_eq!(fs::read(&b).unwrap(), b"occupant");
    let other = ask(&h, &s, &pending, &q, &["a1.txt"], "move");
    assert!(matches!(
        preview(&h, &s, other),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    let next = preview(&h, &s, history(&pending, id, "resume")).unwrap();
    assert_eq!(next["canApply"], false);
    assert_eq!(next["items"][0]["completed"], true);
    events::remove_file(&b);
    let go = preview(&h, &s, history(&pending, id, "resume")).unwrap();
    let done = ack(&h, &s, &pending, &go, "resume").unwrap();
    assert_eq!(fs::read(&b).unwrap(), b"second");
    assert_eq!(snapshot_count(&h, &s, root.path()), 2);
    events::new_file(root.path().join("合同.txt"), b"external");
    let no = preview(&h, &s, history(&done, id, "undo")).unwrap();
    assert_eq!(no["canApply"], false);
    assert_eq!(fs::read(root.path().join("合同.txt")).unwrap(), b"external");
}

#[test]
fn equivalent_destinations_stale_and_replaced_sources_cannot_publish() {
    let (_home, root, h, s, q) = single_fixture();
    let state = h.hub_state_read(&s).unwrap();
    for names in [
        ["a.txt", "A.txt"],
        ["é.txt", "e\u{301}.txt"],
        ["Σ.txt", "ς.txt"],
        ["S.txt", "ſ.txt"],
    ] {
        assert!(matches!(
            preview(&h, &s, request(&h, &s, &state, &q, names)),
            Err(Error::Query {
                code: "TARGET_EXISTS"
            })
        ));
    }
    let req = request(&h, &s, &state, &q, ["a.txt", "b2.txt"]);
    let v = preview(&h, &s, req.clone()).unwrap();
    let other = tempdir().unwrap();
    let original = root.path().join("合同.txt");
    events::rename(&original, other.path().join("elsewhere"));
    events::new_file(&original, b"original");
    assert!(ack(&h, &s, &state, &v, "replaced").is_err());
    assert!(preview_once(&h, &s, req).is_err());
    assert!(h
        .hub_transfer_history(&s, &state.space_id)
        .unwrap()
        .is_empty());
    assert_eq!(fs::read(&original).unwrap(), b"original");
    assert_eq!(fs::read(root.path().join("b.txt")).unwrap(), b"second");
}

#[test]
fn occupied_original_name_undo_keeps_both_ids_and_replays_after_registration_crash() {
    let (home, root, h, s, q) = single_fixture();
    let initial = h.hub_state_read(&s).unwrap();
    let old = resolve(&h, &s, q.clone()).unwrap();
    let v = preview(&h, &s, request(&h, &s, &initial, &q, ["a1.txt", "b2.txt"])).unwrap();
    let id = v["batchId"].as_str().unwrap();
    let done = ack(&h, &s, &initial, &v, "commit").unwrap();
    let occupied = root.path().join("合同.txt");
    events::new_file(&occupied, b"foreign");
    let blocked = preview(&h, &s, history(&done, id, "undo")).unwrap();
    assert_eq!(blocked["canApply"], false);
    assert_eq!(blocked["items"][0]["conflict"], "TARGET_EXISTS");
    let other = resolve(
        &h,
        &s,
        HubTargetQuery {
            expected_revision: done.revision,
            ..q.clone()
        },
    )
    .unwrap();
    assert_ne!(other.stable_id, old.stable_id);
    let parked = tempdir().unwrap();
    let foreign = parked.path().join("foreign");
    events::rename(&occupied, &foreign);
    let undo = preview(&h, &s, history(&done, id, "undo")).unwrap();
    STOP_AFTER_REGISTRATION.set(true);
    assert!(matches!(
        ack(&h, &s, &done, &undo, "undo"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    assert_eq!(fs::read(&occupied).unwrap(), b"original");
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let pending = h.hub_state_read(s).unwrap();
    let resume = preview(&h, s, history(&pending, id, "resume")).unwrap();
    assert_eq!(resume["reverse"], true);
    assert!(resume["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|i| i["completed"] == true));
    let undone = ack(&h, s, &pending, &resume, "continue").unwrap();
    assert_eq!(ack(&h, s, &done, &undo, "undo").unwrap(), undone);
    let proof = |stable: &str, rev| {
        resolve(
            &h,
            s,
            HubTargetQuery {
                selector: Selector::Record {
                    stable_id: stable.into(),
                },
                expected_revision: rev,
                ..q.clone()
            },
        )
    };
    assert_eq!(
        proof(&old.stable_id, undone.revision).unwrap().rel_path,
        ["合同.txt"]
    );
    assert!(proof(&other.stable_id, undone.revision).is_err());
    events::rename(&foreign, root.path().join("external.txt"));
    assert_eq!(
        proof(&other.stable_id, undone.revision).unwrap().rel_path,
        ["external.txt"]
    );
    let redo = preview(&h, s, history(&undone, id, "redo")).unwrap();
    let redone = ack(&h, s, &undone, &redo, "redo").unwrap();
    assert_eq!(
        proof(&old.stable_id, redone.revision).unwrap().rel_path,
        ["a1.txt"]
    );
    assert_eq!(
        proof(&other.stable_id, redone.revision).unwrap().rel_path,
        ["external.txt"]
    );
    assert_eq!(
        fs::read(root.path().join("external.txt")).unwrap(),
        b"foreign"
    );
    assert_eq!(snapshot_count(&h, s, root.path()), 4);
}

#[test]
fn pending_batch_regrant_requires_original_root_and_restores_alias_for_redo() {
    let (_home, root, h, s, q) = single_fixture();
    let initial = h.hub_state_read(&s).unwrap();
    let v = preview(
        &h,
        &s,
        request(&h, &s, &initial, &q, ["合同.TXT", "new.txt"]),
    )
    .unwrap();
    let id = v["batchId"].as_str().unwrap();
    interrupt(&h, &s, &initial, &v, "pending");
    let gone = h
        .hub_project_unlink_folder(&s, &q.project_id, &q.folder_id)
        .unwrap();
    assert!(preview(&h, &s, history(&gone, id, "resume")).is_err());
    let replacement = tempdir().unwrap();
    events::new_file(replacement.path().join("合同.txt"), b"original");
    let wrong = h
        .hub_project_link_folder_path(&s, &q.project_id, replacement.path(), None)
        .unwrap();
    assert!(preview(&h, &s, history(&wrong, id, "resume")).is_err());
    let granted = h
        .hub_project_link_folder_path(&s, &q.project_id, root.path(), None)
        .unwrap();
    let next = preview(&h, &s, history(&granted, id, "resume")).unwrap();
    assert_eq!(next["rebindings"].as_array().unwrap().len(), 1);
    let done = ack(&h, &s, &granted, &next, "resume").unwrap();
    let undo = preview(&h, &s, history(&done, id, "undo")).unwrap();
    let undone = ack(&h, &s, &done, &undo, "undo").unwrap();
    let redo = preview(&h, &s, history(&undone, id, "redo")).unwrap();
    ack(&h, &s, &undone, &redo, "redo").unwrap();
    assert_eq!(fs::read(root.path().join("合同.TXT")).unwrap(), b"original");
    assert_eq!(
        fs::read(replacement.path().join("合同.txt")).unwrap(),
        b"original"
    );
    assert_eq!(snapshot_count(&h, &s, root.path()), 4);
}

#[test]
fn interruption_after_first_protected_snapshot_cannot_move_or_leave_a_pending_success() {
    let (home, root, h, s, q) = single_fixture();
    let initial = h.hub_state_read(&s).unwrap();
    let p = preview(&h, &s, request(&h, &s, &initial, &q, ["1.txt", "2.txt"])).unwrap();
    STOP_DURING_PROTECTION.set(true);
    assert!(matches!(
        ack(&h, &s, &initial, &p, "interrupted"),
        Err(Error::Query {
            code: "SNAPSHOT_REQUIRED"
        })
    ));
    assert!(ack(&h, &s, &initial, &p, "interrupted").is_err());
    assert_eq!(snapshot_count(&h, &s, root.path()), 1);
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let raw = h.load_hub_state_raw(&initial.space_id).unwrap();
    assert_eq!(raw.revision, initial.revision);
    assert!(!raw
        .operations
        .contains_key(&write_guard(&initial, "interrupted").operation_id));
    assert!(h
        .hub_transfer_history(s, &initial.space_id)
        .unwrap()
        .is_empty());
    assert_eq!(fs::read(root.path().join("合同.txt")).unwrap(), b"original");
    assert_eq!(fs::read(root.path().join("b.txt")).unwrap(), b"second");
    assert!(!root.path().join("1.txt").exists());
    assert!(!root.path().join("2.txt").exists());
    assert_eq!(snapshot_count(&h, s, root.path()), 1);
    let path = root.path().join("合同.txt");
    after_write(&path, || fs::write(&path, b"revised").unwrap());
    let next = preview(&h, s, request(&h, s, &raw, &q, ["1.txt", "2.txt"])).unwrap();
    ack(&h, s, &raw, &next, "new-confirm").unwrap();
    assert_eq!(fs::read(root.path().join("1.txt")).unwrap(), b"revised");
    assert_eq!(snapshot_count(&h, s, root.path()), 3);
}

#[test]
fn chain_with_hidden_or_cross_parent_sources_and_invalid_names_is_not_executable() {
    let (_home, root, h, s, q) = single_fixture();
    let initial = h.hub_state_read(&s).unwrap();
    fs::write(root.path().join("out/x.txt"), b"outside").unwrap();
    events::new_file(root.path().join(".private"), b"hidden");
    let base = request(&h, &s, &initial, &q, ["b.txt", "finish.txt"]);
    for (i, path) in [
        json!(["out", "x.txt"]),
        json!([".private"]),
        json!(["合同.txt"]),
    ]
    .into_iter()
    .enumerate()
    {
        let mut req = base.clone();
        req["sources"][1]["relPath"] = path;
        assert!(preview_once(&h, &s, req).is_err(), "bad source {i}");
    }
    for name in ["../x", "CON.txt", ".folderweave/private", "合同.txt"] {
        let mut req = base.clone();
        req["newNames"][0] = json!(name);
        assert!(preview_once(&h, &s, req).is_err(), "bad destination {name}");
    }
    let v = preview(&h, &s, base).unwrap();
    let done = ack(&h, &s, &initial, &v, "go").unwrap();
    assert_eq!(fs::read(root.path().join("b.txt")).unwrap(), b"original");
    assert_eq!(fs::read(root.path().join("finish.txt")).unwrap(), b"second");
    let r = history(&done, v["batchId"].as_str().unwrap(), "undo");
    let back = preview(&h, &s, r).unwrap();
    ack(&h, &s, &done, &back, "back").unwrap();
    assert_eq!(fs::read(root.path().join("合同.txt")).unwrap(), b"original");
    assert_eq!(fs::read(root.path().join("b.txt")).unwrap(), b"second");
}

#[test]
fn batch_rename_rules_only_project_verified_stems_dates_and_ordered_proofs() {
    let (_home, root, h, s, q) = single_fixture();
    let initial = h.hub_state_read(&s).unwrap();
    let mut photo=b"\xff\xd8\xff\xe1\x00HExif\0\0II*\0\x08\0\0\0\x01\0\x69\x87\x04\0\x01\0\0\0\x1a\0\0\0\0\0\0\0\x01\0\x03\x90\x02\0\x14\0\0\0\x2c\0\0\0\0\0\0\0".to_vec();
    photo.extend_from_slice(
        b"2024:02:29 19:31:21\0\xff\xc0\0\x0b\x08\0\x08\0\x08\x01\x01\x11\0\xff\xd9",
    );
    events::new_file(root.path().join("IMG_001.JPG"), &photo);
    let req = ask(
        &h,
        &s,
        &initial,
        &q,
        &["IMG_001.JPG", "合同.txt"],
        "batchRename",
    );
    let base = json!({"spaceId":initial.space_id,"expectedRevision":initial.revision,"sources":req["sources"],
        "pattern":"^IMG_0*([1-9]+)$","replacement":"现场-$1","captureDate":true});
    let rules = |v: Value| {
        h.hub_batch_rename_rules(&s, from_value(v).unwrap())
            .map(|r| json!(r))
    };
    let v = rules(base.clone()).unwrap();
    let items = &v["items"];
    assert_eq!(items[0]["stem"], "现场-1");
    assert_eq!(items[0]["capturedOn"], "2024-02-29");
    assert_eq!(items[1]["capturedOn"], Value::Null);
    assert_eq!(items[1]["stem"], "合同");
    assert_eq!(
        items[1]["stableId"],
        resolve(&h, &s, q.clone()).unwrap().stable_id
    );
    assert_eq!(items[0].as_object().unwrap().len(), 4);
    assert!(!v.to_string().contains("19:31"));
    assert!(!v.to_string().contains(root.path().to_str().unwrap()));
    assert_eq!(h.hub_state_read(&s).unwrap().revision, initial.revision);
    assert!(h
        .hub_transfer_history(&s, &initial.space_id)
        .unwrap()
        .is_empty());
    let mut plain = base.clone();
    plain["captureDate"] = json!(false);
    assert_eq!(rules(plain).unwrap()["items"][0]["capturedOn"], Value::Null);
    let mut apply = json!({"spaceId":initial.space_id,"expectedRevision":initial.revision,"sources":req["sources"],
        "action":"batchRename","newNames":["现场-1.JPG","新合同.txt"],"ruleProofs":[items[0]["ruleProof"],items[1]["ruleProof"]]});
    assert_eq!(
        preview_once(&h, &s, apply.clone()).unwrap()["canApply"],
        true
    );
    apply["ruleProofs"].as_array_mut().unwrap().reverse();
    assert!(matches!(
        preview_once(&h, &s, apply),
        Err(Error::Query {
            code: "SOURCE_CHANGED"
        })
    ));
    assert_eq!(fs::read(root.path().join("IMG_001.JPG")).unwrap(), photo);
}

#[test]
fn batch_rename_rules_refuse_changed_files_wrong_grants_and_mismatched_inputs() {
    use std::os::unix::fs::PermissionsExt;
    let (_home, root, h, s, q) = single_fixture();
    let state = h.hub_state_read(&s).unwrap();
    let mut req = one(&h, &s, &state, &q, "batchRename");
    let mut base = req.clone();
    base.as_object_mut().unwrap().remove("action");
    base["captureDate"] = json!(true);
    let rules = |v: Value| {
        h.hub_batch_rename_rules(&s, from_value(v).unwrap())
            .map(|r| json!(r))
    };
    let result = rules(base.clone()).unwrap();
    req["newNames"] = json!(["新合同.txt"]);
    req["ruleProofs"] = json!([result["items"][0]["ruleProof"]]);
    for k in [
        "spaceId",
        "expectedRevision",
        "folderId",
        "relPath",
        "duplicate",
        "pattern",
        "replacement",
    ] {
        let mut malformed = base.clone();
        match k {
            "spaceId" => malformed[k] = json!("not-active"),
            "expectedRevision" => malformed[k] = json!(state.revision + 1),
            "folderId" => malformed["sources"][0][k] = json!("other"),
            "relPath" => malformed["sources"][0][k] = json!(["..", "合同.txt"]),
            "duplicate" => malformed["sources"] = json!([base["sources"][0], base["sources"][0]]),
            _ => malformed[k] = json!("invalid"),
        }
        assert!(rules(malformed).is_err(), "{k}");
    }
    let path = root.path().join("合同.txt");
    let mode = fs::metadata(&path).unwrap().permissions().mode();
    let change = || fs::set_permissions(&path, fs::Permissions::from_mode(mode ^ 0o100)).unwrap();
    #[cfg(target_os = "macos")]
    weave_app::browser::catalog::test_fs_events::after_metadata(&path, change);
    #[cfg(not(target_os = "macos"))]
    change();
    // 即便另取当前目录版本，旧规则凭据仍绑定首次取证时的权限。
    let refreshed = one(&h, &s, &state, &q, "batchRename");
    req["sources"] = refreshed["sources"].clone();
    assert!(matches!(
        preview_once(&h, &s, req.clone()),
        Err(Error::Query {
            code: "SOURCE_CHANGED"
        })
    ));
    events::rename(&path, root.path().join("原件.txt"));
    events::new_file(&path, b"original");
    assert!(rules(base.clone()).is_err());
    assert!(preview_once(&h, &s, req).is_err());
    let detached = h
        .hub_project_unlink_folder(&s, &q.project_id, &q.folder_id)
        .unwrap();
    base["expectedRevision"] = json!(detached.revision);
    assert!(rules(base).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"original");
    assert!(!root.path().join("新合同.txt").exists());
    assert!(h
        .hub_transfer_history(&s, &state.space_id)
        .unwrap()
        .is_empty());
}

#[test]
fn held_originals_survive_project_deletion_and_old_backup_after_unlink() {
    for action in ["forward", "reverse", "trash"] {
        let home = tempdir().unwrap();
        let root = tempdir().unwrap();
        let h = Desktop::new(home.path().into());
        let s = manage(&h);
        let before = h.hub_backup_create(&s, None).unwrap();
        let q = crate::session::workbench_hub::targets::tests::link(&h, &s, root.path());
        fs::write(root.path().join("合同.txt"), b"original").unwrap();
        events::new_file(root.path().join("b.txt"), b"second");
        let state = h.hub_state_read(&s).unwrap();
        let trash = action == "trash";
        let query = if trash {
            one(&h, &s, &state, &q, "trash")
        } else {
            request(&h, &s, &state, &q, ["b.txt", "合同.txt"])
        };
        let v = preview(&h, &s, query).unwrap();
        let id = v["batchId"].as_str().unwrap();
        if trash {
            confirm(&h, &s, &state, &v, "trash").unwrap();
        } else if action == "reverse" {
            let done = ack(&h, &s, &state, &v, "swap").unwrap();
            let undo = preview(&h, &s, history(&done, id, "undo")).unwrap();
            interrupt(&h, &s, &done, &undo, "stop");
        } else {
            interrupt(&h, &s, &state, &v, "stop");
        }
        drop(h);
        let h = Desktop::new(home.path().into());
        let s = h.current().unwrap().session;
        let prior = fs::read(h.hub_state_path(&state.space_id)).unwrap();
        let error = h.hub_project_delete(&s, &q.project_id).err();
        let expected = if trash {
            "TRANSFER_TRASH_HELD"
        } else {
            "TRANSFER_PENDING"
        };
        assert!(
            matches!(error,Some(Error::Query{code}) if code==expected),
            "{action} {error:?}"
        );
        assert_eq!(fs::read(h.hub_state_path(&state.space_id)).unwrap(), prior);
        let unrelated = h
            .hub_project_create(
                &s,
                HubProjectCreateInput {
                    name: "其他项目".into(),
                    ..Default::default()
                },
            )
            .unwrap()
            .projects
            .pop()
            .unwrap();
        h.hub_project_delete(&s, &unrelated.id).unwrap();
        h.hub_project_unlink_folder(&s, &q.project_id, &q.folder_id)
            .unwrap();
        let prior = fs::read(h.hub_state_path(&state.space_id)).unwrap();
        assert!(matches!(
            h.hub_backup_restore(&s, &before.id),
            Err(Error::Query {
                code: "TRANSFER_RESTORE_CONFLICT"
            })
        ));
        assert_eq!(fs::read(h.hub_state_path(&state.space_id)).unwrap(), prior);
        let granted = h
            .hub_project_link_folder_path(&s, &q.project_id, root.path(), None)
            .unwrap();
        let next = preview(
            &h,
            &s,
            history(&granted, id, if trash { "undo" } else { "resume" }),
        )
        .unwrap();
        assert_eq!(next["rebindings"].as_array().unwrap().len(), 1);
        ack(&h, &s, &granted, &next, "finish").unwrap();
        let name = if action == "forward" {
            "b.txt"
        } else {
            "合同.txt"
        };
        assert_eq!(fs::read(root.path().join(name)).unwrap(), b"original");
        h.hub_project_delete(&s, &q.project_id).unwrap();
    }
}

#[test]
fn rules_follow_order_alias_after_second_workspace_binding_but_prove_the_current_records() {
    use crate::session::workbench_hub::targets::collection::tests::bind_from_second_workspace;
    let (home, root, h, s, mut q) = single_fixture();
    let other = tempdir().unwrap();
    let branch = |h: &Desktop, s: &str, q: &HubTargetQuery| {
        let request = json!({"spaceId":q.space_id,"expectedRevision":q.expected_revision,"projectId":q.project_id,"folderId":q.folder_id,"relPath":[],"groupBy":"none","includeOrder":true});
        json!(h.hub_folder_page(s, from_value(request).unwrap()).unwrap())
    };
    let old = resolve(&h, &s, q.clone()).unwrap();
    let before = branch(&h, &s, &q);
    let mut order = before["orderProof"].clone();
    order["members"].as_array_mut().unwrap().reverse();
    let state = h.hub_state_read(&s).unwrap();
    let saved = h
        .hub_project_canvas_meta_save(
            &s,
            &q.project_id,
            from_value(json!({"orders":[order]})).unwrap(),
            write_guard(&state, "save-order"),
        )
        .unwrap();
    q.expected_revision = saved.revision;
    drop(h);
    bind_from_second_workspace(other.path(), root.path());
    let h = Desktop::new(home.path().into());
    let s = h.current().unwrap().session;
    let primary = resolve(&h, &s, q.clone()).unwrap();
    assert_ne!(old.stable_id, primary.stable_id);
    let read = branch(&h, &s, &q);
    let displayed = |name: &str| {
        read["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == name)
            .unwrap()["stableId"]
            .clone()
    };
    assert_eq!(displayed("合同.txt"), old.stable_id);
    let entry = |name: &str| {
        read["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == name)
            .unwrap()
    };
    assert_eq!(entry("合同.txt")["currentStableId"], primary.stable_id);
    assert!(entry("b.txt").get("currentStableId").is_none());
    let mut req = request(&h, &s, &saved, &q, ["b.txt", "合同.txt"]);
    let base = json!({"spaceId":saved.space_id,"expectedRevision":saved.revision,"sources":req["sources"],"pattern":"^(.+)$","replacement":"改-$1","captureDate":false});
    let items = json!(h
        .hub_batch_rename_rules(&s, from_value(base).unwrap())
        .unwrap())["items"]
        .clone();
    assert_eq!(items[0]["stableId"], displayed("合同.txt"));
    assert_eq!(items[1]["stableId"], displayed("b.txt"));
    assert_eq!(items[0]["stem"], "改-合同");
    req["ruleProofs"] = json!([items[0]["ruleProof"], items[1]["ruleProof"]]);
    let preview = preview_once(&h, &s, req).unwrap();
    assert_eq!(preview["canApply"], true);
    let done = ack(&h, &s, &saved, &preview, "swap").unwrap();
    q.expected_revision = done.revision;
    let after = branch(&h, &s, &q);
    let moved = after["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "b.txt")
        .unwrap();
    assert_eq!(moved["stableId"], old.stable_id);
    assert_eq!(fs::read(root.path().join("b.txt")).unwrap(), b"original");
    assert_eq!(
        h.load_hub_state_raw(&saved.space_id).unwrap().transfers
            [preview["batchId"].as_str().unwrap()]
        .singles()
        .next()
        .unwrap()
        .stable_id,
        primary.stable_id
    );
}
