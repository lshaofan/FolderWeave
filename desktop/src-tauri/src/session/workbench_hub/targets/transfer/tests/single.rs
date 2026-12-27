use super::*;
fn single_fixture() -> Fixture {
    fixture_with_out(|out| events::create(out, |dir| fs::create_dir(dir).unwrap()))
}

fn one(h: &Desktop, s: &str, state: &HubState, q: &HubTargetQuery, action: &str) -> Value {
    let mut request = ask(h, s, state, q, &["合同.txt"], action);
    request.as_object_mut().unwrap().remove("destination");
    request
}

#[test]
fn managed_trash_restores_the_same_record_after_restart_even_if_another_file_takes_its_name() {
    let (home, root, h, s, q) = single_fixture();
    let source = resolve(&h, &s, q.clone()).unwrap();
    let initial = h.hub_state_read(&s).unwrap();
    let initial=h.hub_todo_upsert(&s,from_value(json!({"title":"核实","projectId":q.project_id,
            "target":{"spaceId":source.space_id,"projectId":q.project_id,"folderId":q.folder_id,"kind":"file","stableId":source.stable_id,"catalogRevision":source.catalog_revision}})).unwrap(),write_guard(&initial,"todo")).unwrap();
    let v = preview(&h, &s, one(&h, &s, &initial, &q, "trash")).unwrap();
    assert_eq!(v["impact"]["todos"], 1);
    assert_eq!(v["trash"]["mode"], "managed");
    assert_eq!(v["trash"]["retentionDays"], 30);
    let id = v["batchId"].as_str().unwrap();
    let path = root.path().join("合同.txt");
    assert_eq!(fs::read(&path).unwrap(), b"original");
    let done = confirm(&h, &s, &initial, &v, "trash").unwrap();
    assert_eq!(confirm(&h, &s, &initial, &v, "trash").unwrap(), done);
    assert!(!path.exists());
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let list = json!(h.hub_transfer_history(s, &done.space_id).unwrap());
    assert!(list[0]["trash"]["trashedAtMs"].is_number());
    let mut proof = HubTargetQuery {
        selector: Selector::Record {
            stable_id: source.stable_id.clone(),
        },
        ..q.clone()
    };
    proof.expected_revision = done.revision;
    assert!(resolve(&h, s, proof.clone()).is_err());
    events::new_file(&path, b"occupant");
    let mut request = history(&done, id, "undo");
    let blocked = preview(&h, s, request.clone()).unwrap();
    assert_eq!(blocked["items"][0]["conflict"], "TARGET_EXISTS");
    assert!(resolve(&h, s, proof.clone()).is_err());
    request["newName"] = json!("找回.txt");
    let restore = preview(&h, s, request).unwrap();
    let undone = confirm(&h, s, &done, &restore, "restore").unwrap();
    let dest = root.path().join("找回.txt");
    assert_eq!(undone.todos, initial.todos);
    assert_eq!(fs::read(&dest).unwrap(), b"original");
    assert_eq!(fs::read(&path).unwrap(), b"occupant");
    proof.expected_revision = undone.revision;
    assert_eq!(resolve(&h, s, proof).unwrap().rel_path, ["找回.txt"]);
    let redo = preview(&h, s, history(&undone, id, "redo")).unwrap();
    assert_eq!(redo["trash"]["original"]["relPath"], json!(["找回.txt"]));
    assert!(redo["trash"]["trashedAtMs"].is_null());
    let redone = confirm(&h, s, &undone, &redo, "again").unwrap();
    let list = json!(h.hub_transfer_history(s, &redone.space_id).unwrap());
    assert_eq!(list[0]["trash"]["original"]["relPath"], json!(["找回.txt"]));
    assert!(list[0]["trash"]["trashedAtMs"].is_number());
    assert!(!dest.exists());
    assert_eq!(fs::read(path).unwrap(), b"occupant");
}
#[test]
fn rename_requires_protected_snapshot_explicit_consent_and_holds_record_across_redo() {
    let (home, root, h, s, q) = single_fixture();
    let source = resolve(&h, &s, q.clone()).unwrap();
    let initial = h.hub_state_read(&s).unwrap();
    let mut req = one(&h, &s, &initial, &q, "rename");
    req["newName"] = json!("交付.txt");
    let v = preview(&h, &s, req.clone()).unwrap();
    assert_eq!(v["requiresSnapshot"], true);
    assert_eq!(v["requiresApfsAck"], true);
    assert_eq!(v["initializePrivateProject"], true);
    assert!(confirm(&h, &s, &initial, &v, "noack").is_err());
    assert!(root.path().join("合同.txt").exists());
    assert!(!root.path().join(".folderweave").exists());
    assert!(!home
        .path()
        .join("spaces")
        .join(&initial.space_id)
        .join("projects")
        .exists());

    let id = v["batchId"].as_str().unwrap();
    assert!(matches!(
        h.apply_transfer_confirmed(
            &s,
            write_guard(&initial, "skip"),
            v["previewId"].as_str().unwrap(),
            true,
            true,
            false
        ),
        Err(Error::Query {
            code: "SNAPSHOT_INIT_REQUIRED"
        })
    ));
    let done = ack(&h, &s, &initial, &v, "rename").unwrap();
    assert_eq!(ack(&h, &s, &initial, &v, "rename").unwrap(), done);
    assert!(!root.path().join(".folderweave").exists());
    assert_eq!(fs::read(root.path().join("交付.txt")).unwrap(), b"original");
    assert!(!root.path().join("合同.txt").exists());
    let mut proof = HubTargetQuery {
        selector: Selector::Record {
            stable_id: source.stable_id.clone(),
        },
        expected_revision: done.revision,
        ..q.clone()
    };
    assert_eq!(
        resolve(&h, &s, proof.clone()).unwrap().rel_path,
        ["交付.txt"]
    );
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let undo = preview(&h, s, history(&done, id, "undo")).unwrap();
    assert_eq!(undo["requiresSnapshot"], false);
    assert!(confirm(&h, s, &done, &undo, "noack").is_err());
    let undone = ack(&h, s, &done, &undo, "undo").unwrap();
    let redo = preview(&h, s, history(&undone, id, "redo")).unwrap();
    assert_eq!(redo["initializePrivateProject"], false);
    let redone = ack(&h, s, &undone, &redo, "redo").unwrap();
    proof.expected_revision = redone.revision;
    assert_eq!(resolve(&h, s, proof).unwrap().rel_path, ["交付.txt"]);
    let mut inner = h.active(s).unwrap();
    let browser =
        Browser::scan_verified(root.path(), &Browser::probe_root(root.path()).unwrap()).unwrap();
    let view = inner
        .store()
        .unwrap()
        .snapshots_read(s, &browser, browser.cursor())
        .unwrap();
    assert_eq!(view.snapshots.len(), 2);
    assert!(view
        .snapshots
        .iter()
        .all(|e| e.protected && e.sha256 == weave_app::sha256_hex(b"original")));
}
fn ack(h: &Desktop, s: &str, state: &HubState, p: &Value, op: &str) -> Result<HubState> {
    h.apply_transfer_confirmed(
        s,
        write_guard(state, op),
        p["previewId"].as_str().unwrap(),
        true,
        true,
        p["initializePrivateProject"] == true,
    )
}

#[test]
fn case_only_rename_recovers_the_middle_and_does_not_create_a_second_snapshot() {
    let (home, root, h, s, q) = single_fixture();
    let state = h.hub_state_read(&s).unwrap();
    let mut req = one(&h, &s, &state, &q, "rename");
    req["newName"] = json!("合同.TXT");
    let v = preview(&h, &s, req).unwrap();
    let id = v["batchId"].as_str().unwrap();
    STOP.set(true);
    assert!(matches!(
        ack(&h, &s, &state, &v, "case"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    assert!(!root.path().join("合同.txt").exists());
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let pending = h.hub_state_read(s).unwrap();
    let r = preview(&h, s, history(&pending, id, "resume")).unwrap();
    assert_eq!(r["canApply"], true);
    let done = ack(&h, s, &pending, &r, "resume").unwrap();
    assert!(fs::read_dir(root.path())
        .unwrap()
        .any(|e| e.unwrap().file_name() == "合同.TXT"));
    let back = preview(&h, s, history(&done, id, "undo")).unwrap();
    ack(&h, s, &done, &back, "undo").unwrap();
    assert!(fs::read_dir(root.path())
        .unwrap()
        .any(|e| e.unwrap().file_name() == "合同.txt"));
    let browser =
        Browser::scan_verified(root.path(), &Browser::probe_root(root.path()).unwrap()).unwrap();
    let view = h
        .active(s)
        .unwrap()
        .store()
        .unwrap()
        .snapshots_read(s, &browser, browser.cursor())
        .unwrap();
    assert_eq!(view.snapshots.len(), 1);
}

#[test]
fn rename_and_trash_reject_replacement_revocation_and_unmanaged_paths() {
    for action in ["rename", "trash"] {
        for mode in ["replace", "revoke", "git", "links", "directory", "readonly"] {
            let (_home, root, h, s, q) = single_fixture();
            let state = h.hub_state_read(&s).unwrap();
            let mut req = one(&h, &s, &state, &q, action);
            if action == "rename" {
                req["newName"] = json!("改名.txt");
            }
            if mode == "directory" {
                req["sources"][0]["relPath"] = json!(["out"]);
                assert!(preview(&h, &s, req).is_err());
                continue;
            }
            let v = preview(&h, &s, req).unwrap();
            let path = root.path().join("合同.txt");
            match mode {
                "replace" => {
                    fs::rename(&path, root.path().join("原件")).unwrap();
                    fs::write(&path, b"replacement").unwrap();
                }
                "revoke" => {
                    h.hub_project_unlink_folder(&s, &q.project_id, &q.folder_id)
                        .unwrap();
                }
                "git" => fs::create_dir(root.path().join(".git")).unwrap(),
                "links" => fs::hard_link(&path, root.path().join("link")).unwrap(),
                "readonly" => {
                    h.change(|st| st.set_mode(&s, AccessMode::ReadOnly))
                        .unwrap();
                }
                _ => unreachable!(),
            }
            assert!(
                ack(&h, &s, &state, &v, "invalidated").is_err(),
                "{action}: {mode}"
            );
            assert_eq!(
                fs::read(path).unwrap(),
                if mode == "replace" {
                    &b"replacement"[..]
                } else {
                    &b"original"[..]
                }
            );
            assert!(!root.path().join("改名.txt").exists());
        }
    }
}

#[test]
fn legacy_trash_requires_preview_and_temporary_filter_never_shows_private_files() {
    let (_home, root, h, s, q) = single_fixture();
    assert!(matches!(
        h.hub_project_item_trash(&s, &q.project_id, &q.folder_id, vec!["合同.txt".into()]),
        Err(Error::Query {
            code: "PREVIEW_REQUIRED"
        })
    ));
    let hidden = root
        .path()
        .join(format!(".folderweave-recovery-{}", uuid()));
    events::create(&hidden, |path| fs::create_dir(path).unwrap());
    for name in ["draft.BAK", "~$文档.docx", "draft.tmp"] {
        events::new_file(root.path().join(name), b"original");
    }
    let read = |show| {
        h.hub_project_folder_entries(&s, &q.project_id, &q.folder_id, vec![], show, None)
            .unwrap()
            .entries
            .into_iter()
            .map(|r| r.name)
            .collect::<Vec<_>>()
    };
    let normal = read(false);
    let shown = read(true);
    assert_eq!(read(false), normal);
    for name in ["draft.BAK", "~$文档.docx", "draft.tmp"] {
        assert!(!normal.contains(&name.into()));
        assert!(shown.contains(&name.into()));
        assert_eq!(fs::read(root.path().join(name)).unwrap(), b"original");
    }
    assert!(!shown.iter().any(|v| v.starts_with(".folderweave")));
    let state = h.hub_state_read(&s).unwrap();
    let mut request = one(&h, &s, &state, &q, "rename");
    for invalid in [
        "../evil",
        "NUL.txt",
        "LPT¹.txt",
        ".gitignore",
        "bad.tmp",
        "同名.bak",
        "合同.txt",
    ] {
        request["newName"] = json!(invalid);
        assert!(preview(&h, &s, request.clone()).is_err(), "{invalid}");
    }
    assert_eq!(fs::read(root.path().join("合同.txt")).unwrap(), b"original");
}

#[test]
fn occupied_or_locked_source_is_not_relocated_or_snapshotted() {
    for action in ["rename", "trash"] {
        let (_home, root, h, s, q) = single_fixture();
        let initial = h.hub_state_read(&s).unwrap();
        let mut req = one(&h, &s, &initial, &q, action);
        if action == "rename" {
            req["newName"] = json!("b.txt");
            let occupied = preview(&h, &s, req.clone()).unwrap();
            assert_eq!(occupied["items"][0]["conflict"], "TARGET_EXISTS");
            req["newName"] = json!("改名.txt");
        }
        let v = preview(&h, &s, req).unwrap();
        let file = fs::File::open(root.path().join("合同.txt")).unwrap();
        file.try_lock().unwrap();
        assert!(ack(&h, &s, &initial, &v, "lock").is_err());
        assert_eq!(h.hub_state_read(&s).unwrap(), initial);
        assert_eq!(fs::read(root.path().join("合同.txt")).unwrap(), b"original");
        assert_eq!(fs::read(root.path().join("b.txt")).unwrap(), b"second");
    }
}

#[test]
fn interrupted_trash_supports_explicit_alternate_parent_and_redacts_history_on_revoke() {
    let (home, root, h, s, q) = single_fixture();
    let state = h.hub_state_read(&s).unwrap();
    let mut ask = one(&h, &s, &state, &q, "trash");
    ask["retentionDays"] = json!(0);
    assert!(preview(&h, &s, ask.clone()).is_err());
    ask["retentionDays"] = json!(95);
    let p = preview(&h, &s, ask).unwrap();
    let id = p["batchId"].as_str().unwrap();
    STOP.set(true);
    assert!(matches!(
        confirm(&h, &s, &state, &p, "trash"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let pending = h.hub_state_read(s).unwrap();
    let r = preview(&h, s, history(&pending, id, "resume")).unwrap();
    assert_eq!(r["items"][0]["completed"], true);
    let done = confirm(&h, s, &pending, &r, "resume").unwrap();
    let mut undo = history(&done, id, "undo");
    let dest = resolve(
        &h,
        s,
        HubTargetQuery {
            kind: TargetKind::Folder,
            selector: Selector::Entry {
                rel_path: vec!["out".into()],
            },
            expected_revision: done.revision,
            ..q.clone()
        },
    )
    .unwrap();
    undo["destination"] = json!({"projectId":dest.project_id,"folderId":dest.folder_id,"relPath":dest.rel_path,"catalogRevision":dest.catalog_revision});
    let u = preview(&h, s, undo).unwrap();
    let back = confirm(&h, s, &done, &u, "restore").unwrap();
    assert_eq!(
        fs::read(root.path().join("out/合同.txt")).unwrap(),
        b"original"
    );
    let view = json!(h.hub_transfer_history(s, &back.space_id).unwrap());
    assert_eq!(view[0]["trash"]["retentionDays"], 95);
    assert_eq!(view[0]["trash"]["original"]["relPath"], json!(["合同.txt"]));
    h.hub_project_unlink_folder(s, &q.project_id, &q.folder_id)
        .unwrap();
    let redacted = json!(h.hub_transfer_history(s, &back.space_id).unwrap());
    assert!(redacted[0].get("trash").is_none());
    assert!(!redacted.to_string().contains("合同.txt"));
}

#[test]
fn existing_c04_owner_is_reused_and_broken_snapshot_blocks_rename_resume() {
    let (_home, root, h, s, q) = single_fixture();
    let tab = h
        .selected(&s, h.begin(&s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    h.project_save(&s, &tab.cursor, "原工程", StorageHint::Project, false)
        .unwrap();
    let state = h.hub_state_read(&s).unwrap();
    let mut req = one(&h, &s, &state, &q, "rename");
    req["newName"] = json!("交付.txt");
    let p = preview(&h, &s, req).unwrap();
    assert_eq!(p["initializePrivateProject"], false);
    let from = root.path().join("合同.txt");
    let to = root.path().join("交付.txt");
    let target = to.clone();
    BEFORE_MOVE.set(Some(Box::new(move || {
        events::new_file(target, b"external")
    })));
    assert!(matches!(
        ack(&h, &s, &state, &p, "late"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    assert_eq!(fs::read(&from).unwrap(), b"original");
    assert_eq!(fs::read(&to).unwrap(), b"external");
    events::rename(&to, root.path().join("占位"));
    let hash = weave_app::sha256_hex(b"original");
    let blob = root.path().join(".folderweave/snapshots").join(hash);
    assert_eq!(fs::read(&blob).unwrap(), b"original");
    after_write(&blob, || fs::write(&blob, b"tampered").unwrap());
    let current = h.hub_state_read(&s).unwrap();
    let resume = preview(
        &h,
        &s,
        history(&current, p["batchId"].as_str().unwrap(), "resume"),
    )
    .unwrap();
    assert!(ack(&h, &s, &current, &resume, "refuse").is_err());
    assert!(from.exists());
    assert!(!to.exists());
}

#[test]
fn pending_creation_and_single_reserve_the_same_entity_in_both_directions() {
    for create_pending in [true, false] {
        let (_home, root, h, s, q) = single_fixture();
        let state = h.hub_state_read(&s).unwrap();
        let mut create = ask(&h, &s, &state, &q, &[], "create");
        create["create"] = json!({"kind":"txt","name":"新增"});
        let v = preview(&h, &s, create).unwrap();
        let path = root.path().join("out/新增.txt");
        let moved = root.path().join("改名.txt");
        STOP.set(create_pending);
        let created = confirm(&h, &s, &state, &v, "create");
        if create_pending {
            assert!(matches!(
                created,
                Err(Error::Query {
                    code: "TRANSFER_PENDING"
                })
            ));
        } else {
            created.unwrap();
        }
        events::rename(&path, &moved);
        let next = h.hub_state_read(&s).unwrap();
        let mut trash = one(&h, &s, &next, &q, "trash");
        trash["sources"][0]["relPath"] = json!(["改名.txt"]);
        let other = if create_pending {
            preview(&h, &s, trash)
        } else {
            let t = preview(&h, &s, trash).unwrap();
            let (src, dst) = (moved.clone(), path.clone());
            BEFORE_MOVE.set(Some(Box::new(move || events::rename(src, dst))));
            assert!(matches!(
                confirm(&h, &s, &next, &t, "trash"),
                Err(Error::Query {
                    code: "TRANSFER_PENDING"
                })
            ));
            let fresh = h.hub_state_read(&s).unwrap();
            preview(
                &h,
                &s,
                history(&fresh, v["batchId"].as_str().unwrap(), "undo"),
            )
        };
        assert!(
            matches!(
                other,
                Err(Error::Query {
                    code: "TRANSFER_PENDING"
                })
            ),
            "{create_pending} {other:?}"
        );
        assert_eq!(
            fs::read(if create_pending { moved } else { path }).unwrap(),
            b""
        );
    }
}

#[test]
fn pending_reverse_can_redirect_only_if_original_remains_in_the_vault() {
    let (home, root, h, s, q) = single_fixture();
    let source = resolve(&h, &s, q.clone()).unwrap();
    let state = h.hub_state_read(&s).unwrap();
    let v = preview(&h, &s, one(&h, &s, &state, &q, "trash")).unwrap();
    let id = v["batchId"].as_str().unwrap();
    let done = confirm(&h, &s, &state, &v, "trash").unwrap();
    let u = preview(&h, &s, history(&done, id, "undo")).unwrap();
    let prior = root.path().join("合同.txt");
    let occupant = prior.clone();
    BEFORE_MOVE.set(Some(Box::new(move || {
        events::new_file(occupant, b"late occupant")
    })));
    assert!(matches!(
        confirm(&h, &s, &done, &u, "restore"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let pending = h.hub_state_read(s).unwrap();
    let mut request = history(&pending, id, "resume");
    let conflict = preview(&h, s, request.clone()).unwrap();
    assert_eq!(conflict["items"][0]["conflict"], "TARGET_EXISTS");
    request["newName"] = json!("新位置.txt");
    request["destination"] = ask(&h, s, &pending, &q, &[], "copy")["destination"].clone();
    let redirect = preview(&h, s, request).unwrap();
    assert_eq!(redirect["reverse"], true);
    assert_eq!(
        redirect["items"][0]["destination"]["relPath"],
        json!(["out", "新位置.txt"])
    );
    STOP.set(true);
    assert!(matches!(
        confirm(&h, s, &pending, &redirect, "redirect"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    let published = h.hub_state_read(s).unwrap();
    let mut wrong = history(&published, id, "resume");
    wrong["newName"] = json!("不应改向.txt");
    assert!(preview(&h, s, wrong).is_err());
    let resume = preview(&h, s, history(&published, id, "resume")).unwrap();
    assert_eq!(resume["items"][0]["completed"], true);
    let back = confirm(&h, s, &published, &resume, "finish").unwrap();
    assert_eq!(confirm(&h, s, &done, &u, "restore").unwrap(), back);
    assert_eq!(fs::read(prior).unwrap(), b"late occupant");
    let restored = resolve(
        &h,
        s,
        HubTargetQuery {
            expected_revision: back.revision,
            selector: Selector::Record {
                stable_id: source.stable_id,
            },
            ..q
        },
    )
    .unwrap();
    assert_eq!(restored.rel_path, ["out", "新位置.txt"]);
    assert_eq!(
        fs::read(root.path().join("out/新位置.txt")).unwrap(),
        b"original"
    );
}

#[test]
fn moved_restore_parent_offers_only_a_reverified_destination_in_the_original_root() {
    let (_home, root, h, s, q) = single_fixture();
    events::rename(
        root.path().join("合同.txt"),
        root.path().join("out/合同.txt"),
    );
    let state = h.hub_state_read(&s).unwrap();
    let mut request = one(&h, &s, &state, &q, "trash");
    request["sources"][0]["relPath"] = json!(["out", "合同.txt"]);
    let v = preview(&h, &s, request).unwrap();
    let id = v["batchId"].as_str().unwrap();
    let done = confirm(&h, &s, &state, &v, "trash").unwrap();
    events::rename(root.path().join("out"), root.path().join("moved"));
    let mut undo = history(&done, id, "undo");
    let result = preview(&h, &s, undo.clone());
    assert!(
        matches!(
            result,
            Err(Error::Query {
                code: "RESTORE_PARENT_UNAVAILABLE"
            })
        ),
        "{result:?}"
    );
    let other = tempdir().unwrap();
    let granted = h
        .hub_project_link_folder_path(&s, &q.project_id, other.path(), None)
        .unwrap();
    undo["expectedRevision"] = json!(granted.revision);
    let alt = granted.projects[0]
        .folders
        .iter()
        .find(|f| f.id != q.folder_id)
        .unwrap();
    let mut dest = ask(&h, &s, &granted, &q, &[], "copy")["destination"].clone();
    dest["relPath"] = json!([]);
    undo["destination"] = dest.clone();
    undo["destination"]["folderId"] = json!(alt.id);
    assert!(preview(&h, &s, undo.clone()).is_err());
    undo["destination"] = dest;
    let redirected = preview(&h, &s, undo).unwrap();
    assert!(redirected["trash"].is_object(), "{redirected:?}");
    confirm(&h, &s, &granted, &redirected, "restore").unwrap();
    assert_eq!(fs::read(root.path().join("合同.txt")).unwrap(), b"original");
    assert_eq!(fs::read_dir(other.path()).unwrap().count(), 0);
}

#[test]
fn single_impact_counts_older_space_ids_before_and_after_restore() {
    let (_home, root, h, s, q) = single_fixture();
    let initial = h.hub_state_read(&s).unwrap();
    let source = resolve(&h, &s, q.clone()).unwrap();
    let target = json!({"spaceId":source.space_id,"projectId":q.project_id,"folderId":q.folder_id,"kind":"file","stableId":source.stable_id,"catalogRevision":source.catalog_revision});
    let meta = json!({"freeCards":[{"id":"t","kind":"topic","title":"主题","x":1,"y":1},{"id":"ref","kind":"reference","reference":target,"x":2,"y":2}],
        "links":[{"id":"abc","label":"引用","fromKey":format!("target:{}",source.stable_id),"fromTarget":target,"toKey":"card:t","direction":"forward","shape":"elbow","width":3,"dashed":true,"color":"#123456","fromPort":"left","toPort":"top","hidden":false}]});
    let with_links = h
        .hub_project_canvas_meta_save(
            &s,
            &q.project_id,
            from_value(meta).unwrap(),
            write_guard(&initial, "links"),
        )
        .unwrap();
    let state = h
        .hub_todo_upsert(
            &s,
            from_value(json!({"title":"核实","projectId":q.project_id,"target":target})).unwrap(),
            write_guard(&with_links, "todo"),
        )
        .unwrap();
    let other = tempdir().unwrap();
    super::super::super::collection::tests::bind_from_second_workspace(other.path(), root.path());
    let current = resolve(
        &h,
        &s,
        HubTargetQuery {
            expected_revision: state.revision,
            ..q.clone()
        },
    )
    .unwrap();
    assert_ne!(current.stable_id, source.stable_id);
    let check = |v: &Value| {
        assert_eq!(v["impact"]["links"], 1);
        assert_eq!(v["impact"]["references"], 1);
        assert_eq!(v["impact"]["todos"], 1);
    };
    let mut rename = one(&h, &s, &state, &q, "rename");
    rename["newName"] = json!("改名.txt");
    check(&preview(&h, &s, rename).unwrap());
    let trash = preview(&h, &s, one(&h, &s, &state, &q, "trash")).unwrap();
    check(&trash);
    let done = confirm(&h, &s, &state, &trash, "trash").unwrap();
    let undo = preview(
        &h,
        &s,
        history(&done, trash["batchId"].as_str().unwrap(), "undo"),
    )
    .unwrap();
    check(&undo);
    let restored = confirm(&h, &s, &done, &undo, "restore").unwrap();
    check(&preview(&h, &s, one(&h, &s, &restored, &q, "trash")).unwrap());
}

#[test]
fn renamed_file_regranted_after_interruption_replays_with_a_fresh_snapshot() {
    let (home, root, h, s, q) = single_fixture();
    let state = h.hub_state_read(&s).unwrap();
    let mut ask = one(&h, &s, &state, &q, "rename");
    ask["newName"] = json!("交付.txt");
    let p = preview(&h, &s, ask).unwrap();
    let id = p["batchId"].as_str().unwrap();
    STOP.set(true);
    assert!(matches!(
        ack(&h, &s, &state, &p, "rename"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    h.hub_project_unlink_folder(&s, &q.project_id, &q.folder_id)
        .unwrap();
    let granted = h
        .hub_project_link_folder_path(&s, &q.project_id, root.path(), None)
        .unwrap();
    let resume = preview(&h, &s, history(&granted, id, "resume")).unwrap();
    assert_eq!(resume["rebindings"][0]["previousFolderId"], q.folder_id);
    let done = ack(&h, &s, &granted, &resume, "resume").unwrap();
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let undo = preview(&h, s, history(&done, id, "undo")).unwrap();
    let back = ack(&h, s, &done, &undo, "undo").unwrap();
    let redo = preview(&h, s, history(&back, id, "redo")).unwrap();
    assert_eq!(redo["initializePrivateProject"], false);
    ack(&h, s, &back, &redo, "redo").unwrap();
    let browser =
        Browser::scan_verified(root.path(), &Browser::probe_root(root.path()).unwrap()).unwrap();
    let view = h
        .active(s)
        .unwrap()
        .store()
        .unwrap()
        .snapshots_read(s, &browser, browser.cursor())
        .unwrap();
    assert_eq!(view.snapshots.len(), 2);
    assert!(view.snapshots.iter().all(|v| v.protected));
    assert_eq!(fs::read(root.path().join("交付.txt")).unwrap(), b"original");
}

#[test]
fn completed_trash_needs_unique_same_root_regrant_before_explicit_restore() {
    let (home, root, h, s, q) = single_fixture();
    let state = h.hub_state_read(&s).unwrap();
    let v = preview(&h, &s, one(&h, &s, &state, &q, "trash")).unwrap();
    let id = v["batchId"].as_str().unwrap();
    confirm(&h, &s, &state, &v, "trash").unwrap();
    let unbound = h
        .hub_project_unlink_folder(&s, &q.project_id, &q.folder_id)
        .unwrap();
    assert!(preview(&h, &s, history(&unbound, id, "undo")).is_err());
    let other = tempdir().unwrap();
    let wrong = h
        .hub_project_link_folder_path(&s, &q.project_id, other.path(), None)
        .unwrap();
    assert!(preview(&h, &s, history(&wrong, id, "undo")).is_err());
    let hidden = json!(h.hub_transfer_history(&s, &wrong.space_id).unwrap());
    assert!(hidden[0].get("trash").is_none());
    let granted = h
        .hub_project_link_folder_path(&s, &q.project_id, root.path(), None)
        .unwrap();
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let folder = &granted.projects[0]
        .folders
        .iter()
        .find(|f| f.id != wrong.projects[0].folders[0].id)
        .unwrap()
        .id;
    assert_ne!(folder, &q.folder_id);
    let history_view = json!(h.hub_transfer_history(s, &granted.space_id).unwrap());
    assert_eq!(history_view[0]["trash"]["original"]["folderId"], *folder);
    let undo = preview(&h, s, history(&granted, id, "undo")).unwrap();
    assert_eq!(undo["rebindings"][0]["previousFolderId"], q.folder_id);
    assert_eq!(undo["rebindings"][0]["folderId"], *folder);
    assert_eq!(undo["trash"]["original"]["folderId"], *folder);
    assert!(!root.path().join("合同.txt").exists());
    assert_eq!(
        h.load_hub_state_raw(&granted.space_id).unwrap().transfers[id]
            .destination
            .folder_id,
        q.folder_id
    );
    let back = confirm(&h, s, &granted, &undo, "undo").unwrap();
    assert_eq!(fs::read(root.path().join("合同.txt")).unwrap(), b"original");
    assert_eq!(fs::read_dir(other.path()).unwrap().count(), 0);
    assert_eq!(
        h.load_hub_state_raw(&back.space_id).unwrap().transfers[id]
            .destination
            .folder_id,
        *folder
    );
    let redo = preview(&h, s, history(&back, id, "redo")).unwrap();
    assert_eq!(redo["rebindings"], json!([]));
    confirm(&h, s, &back, &redo, "retrash").unwrap();
}
mod batch;

#[test]
fn hidden_trash_activity_is_anonymous_on_screen_and_in_reports() {
    let (_home, _root, h, s, q) = single_fixture();
    let before = h.hub_state_read(&s).unwrap();
    let v = preview(&h, &s, one(&h, &s, &before, &q, "trash")).unwrap();
    let mut st = confirm(&h, &s, &before, &v, "trash").unwrap();
    let read = |st: &HubState| {
        json!(h.hub_activity_read(&s,from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision,"projectId":q.project_id,"kinds":["file"]})).unwrap()).unwrap())
    };
    assert!(read(&st).to_string().contains("合同.txt"));
    for (key, meta) in [
        ("extension", json!({"hiddenExts":["txt"]})),
        (
            "root",
            json!({"nodeStyles":{format!("{}::",q.folder_id):{"hidden":true}}}),
        ),
    ] {
        let mut canvas = json!(HubProjectCanvasMeta::default());
        for (k, v) in meta.as_object().unwrap() {
            canvas[k] = v.clone();
        }
        st = h
            .hub_project_canvas_meta_save(
                &s,
                &q.project_id,
                from_value(canvas).unwrap(),
                write_guard(&st, key),
            )
            .unwrap();
        let data = read(&st);
        assert_eq!(data["events"].as_array().unwrap().len(), 1);
        assert_eq!(data["events"][0]["available"], false);
        assert!(!data.to_string().contains("合同.txt"));
        let report=json!(h.hub_activity_report_preview(&s,from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision,"projectId":q.project_id,"from":data["today"],"to":data["today"],"format":"markdown","kinds":["file"]})).unwrap()).unwrap());
        assert_eq!(report["count"], 1);
        assert!(!report.to_string().contains("合同.txt"));
    }
}
