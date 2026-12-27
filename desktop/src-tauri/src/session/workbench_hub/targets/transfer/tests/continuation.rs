use super::*;
mod faults;
mod process_report;

struct Case {
    home: tempfile::TempDir,
    source: tempfile::TempDir,
    dest: tempfile::TempDir,
    h: Desktop,
    s: String,
    state: HubState,
    q: HubTargetQuery,
    req: Value,
}
fn versions(h: &Desktop, s: &str, state: &HubState, project: &str) -> Value {
    json!(h.hub_versions_read(s,from_value(json!({"spaceId":state.space_id,"projectId":project,"expectedRevision":state.revision,"jobId":uuid(),"offset":0})).unwrap()).unwrap())
}
fn setup() -> Case {
    let (home, source, h, s, q) =
        fixture_with_out(|out| events::create(out, |d| fs::create_dir(d).unwrap()));
    let dest = tempdir().unwrap();
    let initial = h
        .hub_project_link_folder_path(&s, &q.project_id, dest.path(), None)
        .unwrap();
    let folder = initial.projects[0]
        .folders
        .iter()
        .find(|f| f.id != q.folder_id)
        .unwrap()
        .id
        .clone();
    let p = &q.project_id;
    let files = versions(&h, &s, &initial, p);
    let file = |name: &str| {
        files["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["relPath"][0] == name)
            .unwrap()
            .clone()
    };
    let (first, base) = (file("b.txt"), file("合同.txt"));
    let choice = |f: &Value| json!({"stableId":f["stableId"],"folderId":f["folderId"],"catalogRevision":f["catalogRevision"]});
    let edit = |state: &HubState, action: Value, selections: Value, op: &str| {
        h.hub_versions_edit(
            &s,
            from_value(json!({"projectId":p,"action":action,"selections":selections})).unwrap(),
            write_guard(state, op),
        )
        .unwrap()
    };
    let state = edit(
        &initial,
        json!({"op":"create","name":"合同组","members":[first["stableId"],base["stableId"]]}),
        json!([choice(&first), choice(&base)]),
        "group",
    );
    let before = versions(&h, &s, &state, p);
    let group = before["groups"][0]["id"].clone();
    let state = edit(
        &state,
        json!({"op":"setFinal","groupId":group,"recordId":base["stableId"]}),
        json!([choice(&base)]),
        "final",
    );
    let baseline = versions(&h, &s, &state, p);
    let from = baseline["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["stableId"] == base["stableId"])
        .unwrap();
    let to = resolve(
        &h,
        &s,
        HubTargetQuery {
            folder_id: folder.clone(),
            kind: TargetKind::Folder,
            expected_revision: state.revision,
            selector: Selector::Entry { rel_path: vec![] },
            ..q.clone()
        },
    )
    .unwrap();
    let req = json!({"spaceId":state.space_id,"expectedRevision":state.revision,"action":"copy",
                 "sources":[{"projectId":p,"folderId":q.folder_id,"relPath":["合同.txt"],"catalogRevision":from["catalogRevision"]}],
                 "destination":{"projectId":p,"folderId":folder,"relPath":[],"catalogRevision":to.catalog_revision},"newName":"会签 V3.txt",
                 "continuation":{"groupId":group,"baseId":base["stableId"],"reason":"核对会签页","feedbackSource":"现场会议"}});
    Case {
        home,
        source,
        dest,
        h,
        s,
        state,
        q,
        req,
    }
}

#[test]
fn continue_across_folders_appends_only_after_success_and_retains_final() {
    let Case {
        home,
        source,
        dest,
        h,
        s,
        state,
        q,
        req,
    } = setup();
    let v = preview(&h, &s, req.clone()).unwrap();
    assert_eq!(v["continuation"], true);
    assert_eq!(
        v["items"][0]["destination"]["relPath"],
        json!(["会签 V3.txt"])
    );
    assert_eq!(fs::read_dir(dest.path()).unwrap().count(), 0);
    let after = confirm(&h, &s, &state, &v, "continue").unwrap();
    assert_eq!(confirm(&h, &s, &state, &v, "continue").unwrap(), after);
    assert_eq!(
        fs::read(source.path().join("合同.txt")).unwrap(),
        b"original"
    );
    assert_eq!(
        fs::read(dest.path().join("会签 V3.txt")).unwrap(),
        b"original"
    );
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let view = versions(&h, s, &after, &q.project_id);
    let g = &view["groups"][0];
    assert_eq!(g["finalId"], req["continuation"]["baseId"]);
    assert_eq!(g["members"].as_array().unwrap().len(), 3);
    let added = &g["members"][2];
    assert_ne!(*added, g["finalId"]);
    assert_eq!(g["continuations"][0]["recordId"], *added);
    assert_eq!(g["continuations"][0]["baseId"], g["finalId"]);
    assert_eq!(g["continuations"][0]["reason"], "核对会签页");
    assert_eq!(g["continuations"][0]["feedbackSource"], "现场会议");
    assert!(view["files"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["stableId"] == *added && f["relPath"] == json!(["会签 V3.txt"])));
    let log = json!(h.hub_transfer_history(s, &state.space_id).unwrap());
    assert_eq!(log[0]["continuation"], true);
    assert!(preview(
        &h,
        s,
        history(&after, v["batchId"].as_str().unwrap(), "undo")
    )
    .is_err());
}

fn assert_empty(view: &Value) {
    assert_eq!(view["groups"][0]["members"].as_array().unwrap().len(), 2);
    assert_eq!(view["groups"][0]["continuations"], json!([]));
}
#[test]
fn published_before_registration_resumes_once_after_restart_without_losing_the_original() {
    use std::os::unix::fs::MetadataExt;
    let Case {
        home,
        source,
        dest,
        h,
        s,
        state,
        q,
        req,
    } = setup();
    let v = preview(&h, &s, req.clone()).unwrap();
    let id = v["batchId"].as_str().unwrap();
    STOP.set(true);
    assert!(matches!(
        confirm(&h, &s, &state, &v, "publish"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    let path = dest.path().join("会签 V3.txt");
    let ino = fs::metadata(&path).unwrap().ino();
    assert_eq!(fs::read(&path).unwrap(), b"original");
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let pending = h.hub_state_read(s).unwrap();
    assert!(matches!(
        confirm(&h, s, &state, &v, "publish"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    let before = versions(&h, s, &pending, &q.project_id);
    assert_empty(&before);
    assert!(!before.to_string().contains("现场会议"));
    let resume = preview(&h, s, history(&pending, id, "resume")).unwrap();
    assert_eq!(resume["continuation"], true);
    assert_eq!(resume["items"][0]["completed"], true);
    let done = confirm(&h, s, &pending, &resume, "finish").unwrap();
    assert_eq!(confirm(&h, s, &state, &v, "publish").unwrap(), done);
    assert_eq!(confirm(&h, s, &pending, &resume, "finish").unwrap(), done);
    let view = versions(&h, s, &done, &q.project_id);
    let g = &view["groups"][0];
    assert_eq!(g["finalId"], req["continuation"]["baseId"]);
    assert_eq!(g["continuations"].as_array().unwrap().len(), 1);
    assert_eq!(g["members"].as_array().unwrap().len(), 3);
    assert_eq!(fs::metadata(&path).unwrap().ino(), ino);
    assert_eq!(
        fs::read(source.path().join("合同.txt")).unwrap(),
        b"original"
    );
    assert_eq!(view["files"].as_array().unwrap().len(), 3);
    assert!(!json!(done).to_string().contains("现场会议"));
}

#[test]
fn same_root_non_final_is_a_valid_basis_but_derived_fields_require_both_visible_members() {
    let Case {
        source,
        ref h,
        ref s,
        ref state,
        q,
        mut req,
        ..
    } = setup();
    let initial = versions(h, s, state, &q.project_id);
    let previous = &initial["groups"][0]["members"][0];
    req["continuation"]["baseId"] = previous.clone();
    req["sources"][0]["relPath"] = json!(["b.txt"]);
    req["destination"] = req["sources"][0].clone();
    req["destination"]["relPath"] = json!(["out"]);
    let v = preview(h, s, req).unwrap();
    let done = confirm(h, s, state, &v, "non-final").unwrap();
    assert_eq!(
        fs::read(source.path().join("out/会签 V3.txt")).unwrap(),
        b"second"
    );
    let read = |state| versions(h, s, state, &q.project_id);
    let view = read(&done);
    let g = &view["groups"][0];
    assert_eq!(g["continuations"][0]["baseId"], *previous);
    assert_eq!(g["finalId"], initial["groups"][0]["finalId"]);
    events::rename(source.path().join("b.txt"), source.path().join(".b.txt"));
    assert!(!read(&done).to_string().contains("现场会议"));
    events::rename(source.path().join(".b.txt"), source.path().join("b.txt"));
    let input=from_value(json!({"projectId":q.project_id,"action":{"op":"remove","groupId":g["id"],"recordId":previous}})).unwrap();
    let removed = h
        .hub_versions_edit(s, input, write_guard(&done, "remove"))
        .unwrap();
    assert_eq!(read(&removed)["groups"][0]["continuations"], json!([]));
}

#[test]
fn unlinked_or_replaced_copy_never_projects_private_feedback() {
    for revoke in [false, true] {
        let c = setup();
        let v = preview(&c.h, &c.s, c.req.clone()).unwrap();
        let mut done = confirm(&c.h, &c.s, &c.state, &v, "child").unwrap();
        if revoke {
            done =
                c.h.hub_project_unlink_folder(&c.s, &c.q.project_id, &c.q.folder_id)
                    .unwrap();
        } else {
            let other = tempdir().unwrap();
            let path = c.dest.path().join("会签 V3.txt");
            events::rename(&path, other.path().join("原稿.txt"));
            events::new_file(path, b"original");
        }
        let view = versions(&c.h, &c.s, &done, &c.q.project_id);
        assert_eq!(view["groups"][0]["continuations"], json!([]));
    }
}

#[test]
fn pending_protects_group_project_and_destination_membership_until_resume() {
    let c = setup();
    let v = preview(&c.h, &c.s, c.req).unwrap();
    STOP.set(true);
    assert!(matches!(
        confirm(&c.h, &c.s, &c.state, &v, "publish"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    let pending = c.h.hub_state_read(&c.s).unwrap();
    let p = &c.q.project_id;
    events::new_file(c.dest.path().join("其他.txt"), "other");
    let view = versions(&c.h, &c.s, &pending, p);
    let g = &view["groups"][0];
    let files: Vec<_> = view["files"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["folderId"] != c.q.folder_id)
        .collect();
    assert_eq!(files.len(), 2);
    let selections:Vec<_>=files.iter().map(|f|json!({"folderId":f["folderId"],"stableId":f["stableId"],"catalogRevision":f["catalogRevision"]})).collect();
    let input=from_value(json!({"projectId":p,"selections":selections,"action":{"op":"create","name":"另一版本组","members":[files[0]["stableId"],files[1]["stableId"]]}})).unwrap();
    assert!(matches!(
        c.h.hub_versions_edit(&c.s, input, write_guard(&pending, "other")),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    let remove=from_value(json!({"projectId":p,"action":{"op":"remove","groupId":g["id"],"recordId":g["members"][0]}})).unwrap();
    assert!(matches!(
        c.h.hub_versions_edit(&c.s, remove, write_guard(&pending, "remove")),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    assert!(matches!(
        c.h.hub_project_delete(&c.s, p),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    let resume = preview(
        &c.h,
        &c.s,
        history(&pending, v["batchId"].as_str().unwrap(), "resume"),
    )
    .unwrap();
    confirm(&c.h, &c.s, &pending, &resume, "finish").unwrap();
}

#[test]
fn rejected_requests_and_replaced_basis_cannot_publish_or_register() {
    let c = setup();
    for (field, value) in [
        ("/continuation/groupId", json!("project:fake")),
        ("/continuation/baseId", json!("0".repeat(64))),
        ("/continuation/reason", json!("   ")),
        ("/continuation/feedbackSource", json!("乙".repeat(257))),
        ("/sources/0/relPath", json!(["b.txt"])),
        ("/sources/0/catalogRevision", json!("stale")),
        ("/destination/projectId", json!(uuid())),
        ("/newName", json!("../bad.txt")),
        ("/newName", json!("副本.docx")),
        ("/action", json!("move")),
    ] {
        let mut request = c.req.clone();
        *request.pointer_mut(field).unwrap() = value;
        assert!(preview_once(&c.h, &c.s, request).is_err(), "{field}");
    }
    let mut bad = c.req.clone();
    bad.as_object_mut().unwrap().remove("continuation");
    assert!(preview(&c.h, &c.s, bad).is_err());
    let mut collision = c.req.clone();
    collision["destination"] = collision["sources"][0].clone();
    collision["destination"]["relPath"] = json!([]);
    collision["newName"] = json!("b.txt");
    let occupied = preview(&c.h, &c.s, collision).unwrap();
    assert_eq!(occupied["canApply"], false);
    assert_eq!(occupied["items"][0]["conflict"], "TARGET_EXISTS");
    let p = preview(&c.h, &c.s, c.req).unwrap();
    let name = c.source.path().join("合同.txt");
    events::rename(&name, c.source.path().join("原稿.txt"));
    events::new_file(&name, b"original");
    assert!(confirm(&c.h, &c.s, &c.state, &p, "old-proof").is_err());
    assert_eq!(fs::read_dir(c.dest.path()).unwrap().count(), 0);
    assert_empty(&versions(&c.h, &c.s, &c.state, &c.q.project_id));
}
#[test]
fn revoked_during_preview_and_pending_replacement_fail_closed() {
    for after_publish in [false, true] {
        let c = setup();
        let view = preview(&c.h, &c.s, c.req.clone()).unwrap();
        if !after_publish {
            let next =
                c.h.hub_project_unlink_folder(
                    &c.s,
                    &c.q.project_id,
                    c.req["destination"]["folderId"].as_str().unwrap(),
                )
                .unwrap();
            assert!(confirm(&c.h, &c.s, &c.state, &view, "revoked").is_err());
            assert_empty(&versions(&c.h, &c.s, &next, &c.q.project_id));
            assert_eq!(fs::read_dir(c.dest.path()).unwrap().count(), 0);
        } else {
            STOP.set(true);
            assert!(matches!(
                confirm(&c.h, &c.s, &c.state, &view, "publish"),
                Err(Error::Query {
                    code: "TRANSFER_PENDING"
                })
            ));
            let pending = c.h.hub_state_read(&c.s).unwrap();
            let path = c.dest.path().join("会签 V3.txt");
            events::rename(&path, c.dest.path().join("原副本.txt"));
            events::new_file(&path, b"original");
            let r = preview(
                &c.h,
                &c.s,
                history(&pending, view["batchId"].as_str().unwrap(), "resume"),
            )
            .unwrap();
            assert_eq!(r["canApply"], false);
            assert_eq!(r["items"][0]["conflict"], "SOURCE_CHANGED");
            assert_empty(&versions(&c.h, &c.s, &pending, &c.q.project_id));
        }
    }
}

#[test]
fn late_c03_registration_is_not_a_writable_shadow_group() {
    let c = setup();
    let tab =
        c.h.selected(&c.s, c.h.begin(&c.s).unwrap(), Some(c.source.path()))
            .unwrap()
            .unwrap();
    c.h.project_save(&c.s, &tab.cursor, "独立工程", StorageHint::Project, false)
        .unwrap();
    let view = c.h.versions_read(&c.s, &tab.cursor).unwrap();
    let before = versions(&c.h, &c.s, &c.state, &c.q.project_id);
    let mut req = c.req;
    req["sources"][0]["catalogRevision"] = before["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["stableId"] == req["continuation"]["baseId"])
        .unwrap()["catalogRevision"]
        .clone();
    let issued = preview(&c.h, &c.s, req.clone()).unwrap();
    let ids: Vec<_> = view.files.iter().map(|f| &f.id).collect();
    c.h.versions_edit(&c.s,&tab.cursor,from_value(json!({"version":1,"operationId":uuid(),"revision":view.revision,"action":{"op":"create","name":"独立版本","members":ids}})).unwrap()).unwrap();
    assert!(confirm(&c.h, &c.s, &c.state, &issued, "late").is_err());
    let local = versions(&c.h, &c.s, &c.state, &c.q.project_id);
    let native = local["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["source"] == "project")
        .unwrap();
    assert_eq!(native["continuations"], json!([]));
    assert!(preview(&c.h, &c.s, req.clone()).is_err());
    req["continuation"]["groupId"] = native["id"].clone();
    assert!(preview(&c.h, &c.s, req).is_err());
    assert_eq!(fs::read_dir(c.dest.path()).unwrap().count(), 0);
    assert_eq!(
        c.h.versions_read(&c.s, &tab.cursor).unwrap().groups.len(),
        1
    );
}

#[test]
fn undo_or_backup_cannot_orphan_registered_copy_and_replay() {
    let c = setup();
    let old = c.h.hub_backup_create(&c.s, None).unwrap();
    let view = preview(&c.h, &c.s, c.req).unwrap();
    let done = confirm(&c.h, &c.s, &c.state, &view, "continue").unwrap();
    assert!(matches!(
        c.h.hub_backup_restore(&c.s, &old.id),
        Err(Error::Query {
            code: "TRANSFER_RESTORE_CONFLICT"
        })
    ));
    assert_eq!(
        confirm(&c.h, &c.s, &c.state, &view, "continue").unwrap(),
        done
    );
    let after = c.h.hub_backup_create(&c.s, None).unwrap();
    let restored = c.h.hub_backup_restore(&c.s, &after.id).unwrap();
    let recovered = versions(&c.h, &c.s, &restored, &c.q.project_id);
    assert_eq!(
        recovered["groups"][0]["continuations"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn third_member_root_conflict_blocks_copy_before_writing() {
    let c = setup();
    let other = tempdir().unwrap();
    fs::write(other.path().join("合同1.txt"), b"1").unwrap();
    events::new_file(other.path().join("合同2.txt"), b"2");
    let p = &c.q.project_id;
    let state =
        c.h.hub_project_link_folder_path(&c.s, p, other.path(), None)
            .unwrap();
    let before = versions(&c.h, &c.s, &state, p);
    let f = before["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["relPath"] == json!(["合同1.txt"]))
        .unwrap();
    let add=from_value(json!({"projectId":p,"action":{"op":"add","groupId":c.req["continuation"]["groupId"],"members":[f["stableId"]]},
        "selections":[{"folderId":f["folderId"],"stableId":f["stableId"],"catalogRevision":f["catalogRevision"]}]})).unwrap();
    let updated =
        c.h.hub_versions_edit(&c.s, add, write_guard(&state, "third"))
            .unwrap();
    let tab =
        c.h.selected(&c.s, c.h.begin(&c.s).unwrap(), Some(other.path()))
            .unwrap()
            .unwrap();
    c.h.project_save(&c.s, &tab.cursor, "其他工程", StorageHint::Project, false)
        .unwrap();
    let native = c.h.versions_read(&c.s, &tab.cursor).unwrap();
    let mut req = c.req;
    req["expectedRevision"] = json!(updated.revision);
    let issued = preview(&c.h, &c.s, req.clone()).unwrap();
    let ids: Vec<_> = native.files.iter().map(|f| &f.id).collect();
    c.h.versions_edit(&c.s,&tab.cursor,from_value(json!({"version":1,"operationId":uuid(),"revision":native.revision,"action":{"op":"create","name":"独立版本","members":ids}})).unwrap()).unwrap();
    assert!(matches!(
        confirm(&c.h, &c.s, &updated, &issued, "late"),
        Err(Error::Query {
            code: "VERSION_CONFLICT"
        })
    ));
    assert!(matches!(
        preview(&c.h, &c.s, req),
        Err(Error::Query {
            code: "VERSION_CONFLICT"
        })
    ));
    assert_eq!(fs::read_dir(c.dest.path()).unwrap().count(), 0);
}

#[test]
fn registration_interruption_keeps_the_verified_catalog_id_without_fabricating_membership() {
    let Case {
        home,
        source,
        dest,
        h,
        s,
        state,
        q,
        req,
    } = setup();
    let p = preview(&h, &s, req.clone()).unwrap();
    STOP_AFTER_REGISTRATION.set(true);
    assert!(matches!(
        confirm(&h, &s, &state, &p, "register"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let pending = h.hub_state_read(s).unwrap();
    let before = versions(&h, s, &pending, &q.project_id);
    assert_empty(&before);
    let copy = before["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["folderId"] == req["destination"]["folderId"])
        .unwrap();
    let resume = preview(
        &h,
        s,
        history(&pending, p["batchId"].as_str().unwrap(), "resume"),
    )
    .unwrap();
    assert_eq!(resume["items"][0]["completed"], true);
    let after = confirm(&h, s, &pending, &resume, "finish").unwrap();
    assert_eq!(confirm(&h, s, &state, &p, "register").unwrap(), after);
    let view = versions(&h, s, &after, &q.project_id);
    assert_eq!(view["groups"][0]["members"][2], copy["stableId"]);
    assert_eq!(
        view["groups"][0]["continuations"][0]["recordId"],
        copy["stableId"]
    );
    assert_eq!(
        fs::read(source.path().join("合同.txt")).unwrap(),
        fs::read(dest.path().join("会签 V3.txt")).unwrap()
    );
}

#[test]
fn continuation_requires_manage_and_only_the_first_concurrent_confirmation_writes() {
    for mode in [AccessMode::Organize, AccessMode::ReadOnly] {
        let c = setup();
        let p = preview(&c.h, &c.s, c.req.clone()).unwrap();
        let now = c.h.change(|store| store.set_mode(&c.s, mode)).unwrap();
        assert!(confirm(&c.h, &c.s, &c.state, &p, "stale").is_err());
        assert!(preview_once(&c.h, &now.session, c.req).is_err());
        assert_eq!(fs::read_dir(c.dest.path()).unwrap().count(), 0);
    }
    let c = setup();
    let tab =
        c.h.selected(&c.s, c.h.begin(&c.s).unwrap(), Some(c.source.path()))
            .unwrap()
            .unwrap();
    let peer =
        c.h.window(&c.h.detach(&c.s, &tab.cursor, None).unwrap())
            .unwrap();
    let v = preview(&c.h, &c.s, c.req.clone()).unwrap();
    let mut other = c.req;
    other["newName"] = json!("第二次.txt");
    let stale = preview(&peer, &c.s, other).unwrap();
    let written = confirm(&c.h, &c.s, &c.state, &v, "first").unwrap();
    assert!(matches!(
        confirm(&peer, &c.s, &c.state, &stale, "first"),
        Err(Error::Query {
            code: "OPERATION_CONFLICT"
        })
    ));
    assert!(matches!(
        confirm(&peer, &c.s, &c.state, &stale, "second"),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    assert!(!c.dest.path().join("第二次.txt").exists());
    assert_eq!(
        versions(&peer, &c.s, &written, &c.q.project_id)["groups"][0]["continuations"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn group_transfer_budget_is_enforced_before_copy_not_after_reopen() {
    let c = setup();
    let mut req = c.req;
    req["continuation"]["reason"] = json!("验".repeat(512));
    req["continuation"]["feedbackSource"] = json!("审".repeat(256));
    let v = preview(&c.h, &c.s, req.clone()).unwrap();
    confirm(&c.h, &c.s, &c.state, &v, "first").unwrap();
    // 合成已有的长说明历史。离线成员将来可能全部恢复，不能只按当前可见条目预算。
    let mut state = c.h.load_hub_state_raw(&c.state.space_id).unwrap();
    let batch = json!(state.transfers[v["batchId"].as_str().unwrap()]);
    let group = state.version_index.get_mut(&c.q.project_id).unwrap();
    let template = group.targets[&group.groups[0].members[2]].clone();
    for i in 0..220 {
        let stable_id = format!("{i:064x}");
        let mut row = batch.clone();
        let id = uuid();
        row["id"] = json!(id);
        row["steps"][0]["continuation"]["registered"]["recordId"] = json!(stable_id);
        state.transfers.insert(id, from_value(row).unwrap());
        group.groups[0].members.push(stable_id.clone());
        group.targets.insert(
            stable_id.clone(),
            TodoTarget {
                stable_id,
                ..template.clone()
            },
        );
    }
    c.h.persist_hub_state(&mut state).unwrap();
    req["expectedRevision"] = json!(state.revision);
    req["newName"] = json!("超限.txt");
    req["destination"]["catalogRevision"] = json!(
        resolve(
            &c.h,
            &c.s,
            HubTargetQuery {
                expected_revision: state.revision,
                folder_id: template.folder_id,
                kind: TargetKind::Folder,
                selector: Selector::Entry { rel_path: vec![] },
                ..c.q
            }
        )
        .unwrap()
        .catalog_revision
    );
    let file = c.h.hub_state_path(&state.space_id);
    let stored = fs::read(&file).unwrap();
    let result = preview_once(&c.h, &c.s, req);
    assert!(
        matches!(
            result,
            Err(Error::Catalog(
                weave_app::browser::catalog::CatalogError::CatalogLimit
            ))
        ),
        "{result:?}"
    );
    assert!(!c.dest.path().join("超限.txt").exists());
    assert_eq!(stored, fs::read(file).unwrap());
    let view = versions(&c.h, &c.s, &state, &state.projects[0].id);
    assert_eq!(view["groups"][0]["members"].as_array().unwrap().len(), 223);
    assert_eq!(
        view["groups"][0]["continuations"].as_array().unwrap().len(),
        1
    );
}
