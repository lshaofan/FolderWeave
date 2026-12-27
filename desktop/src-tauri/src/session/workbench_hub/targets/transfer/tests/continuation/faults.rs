use super::*;
use std::os::unix::fs::MetadataExt;
const NEXT: &str = "会签 V3.txt";
fn publish(c: &Case) -> (String, HubState) {
    let v = preview(&c.h, &c.s, c.req.clone()).unwrap();
    STOP.set(true);
    let status = confirm(&c.h, &c.s, &c.state, &v, "publish");
    assert!(matches!(
        status,
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    (
        v["batchId"].as_str().unwrap().into(),
        c.h.hub_state_read(&c.s).unwrap(),
    )
}

#[test]
fn directory_budget_rejects_new_file_beyond_depth_before_any_pending() {
    let mut c = setup();
    let parts = vec![String::from("a"); 128];
    let path = c.dest.path().join(parts.join("/"));
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    events::create(&path, |p| fs::create_dir(p).unwrap());
    let resolved = resolve(
        &c.h,
        &c.s,
        HubTargetQuery {
            expected_revision: c.state.revision,
            folder_id: c.req["destination"]["folderId"].as_str().unwrap().into(),
            kind: TargetKind::Folder,
            selector: Selector::Entry {
                rel_path: parts.clone(),
            },
            ..c.q.clone()
        },
    )
    .unwrap();
    c.req["destination"]["relPath"] = json!(parts);
    c.req["destination"]["catalogRevision"] = json!(resolved.catalog_revision);
    let r = preview(&c.h, &c.s, c.req);
    assert!(
        matches!(
            r,
            Err(Error::Catalog(
                weave_app::browser::catalog::CatalogError::CatalogLimit
            ))
        ),
        "{r:?}"
    );
    assert!(c
        .h
        .hub_transfer_history(&c.s, &c.state.space_id)
        .unwrap()
        .is_empty());
    assert_eq!(fs::read_dir(path).unwrap().count(), 0);
    assert_eq!(c.h.hub_state_read(&c.s).unwrap(), c.state);
}

#[test]
fn renamed_pending_copy_is_reserved_by_identity_but_other_files_can_group() {
    let c = setup();
    let (id, pending) = publish(&c);
    let file = c.dest.path().join(NEXT);
    let moved = c.dest.path().join("B.txt");
    events::rename(&file, &moved);
    events::new_file(c.dest.path().join("C.txt"), b"original");
    events::new_file(c.dest.path().join("D.txt"), b"original");
    let project = &c.q.project_id;
    let create = |a: &str, b: &str| {
        let view = versions(&c.h, &c.s, &pending, project);
        let pick = |name: &str| {
            view["files"]
                .as_array()
                .unwrap()
                .iter()
                .find(|f| f["relPath"] == json!([name]))
                .unwrap()
        };
        let files = [pick(a), pick(b)];
        let selections=files.map(|f|json!({"folderId":f["folderId"],"stableId":f["stableId"],"catalogRevision":f["catalogRevision"]}));
        let input=from_value(json!({"projectId":project,"selections":selections,"action":{"op":"create","name":"其他","members":[files[0]["stableId"],files[1]["stableId"]]}})).unwrap();
        c.h.hub_versions_edit(&c.s, input, write_guard(&pending, "test-group"))
    };
    assert!(matches!(
        create("B.txt", "C.txt"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    let done = create("C.txt", "D.txt").unwrap();
    events::rename(&moved, &file);
    let resume = preview(&c.h, &c.s, history(&done, &id, "resume")).unwrap();
    confirm(&c.h, &c.s, &done, &resume, "finish").unwrap();
}

#[test]
fn pending_regrant_rechecks_current_alias_in_native_versions() {
    let c = setup();
    let (id, _) = publish(&c);
    let copy = c.dest.path().join(NEXT);
    let ino = fs::metadata(&copy).unwrap().ino();
    c.h.hub_project_unlink_folder(&c.s, &c.q.project_id, &c.q.folder_id)
        .unwrap();
    let state =
        c.h.hub_project_link_folder_path(&c.s, &c.q.project_id, c.source.path(), None)
            .unwrap();
    let t =
        c.h.selected(&c.s, c.h.begin(&c.s).unwrap(), Some(c.source.path()))
            .unwrap()
            .unwrap();
    c.h.project_save(&c.s, &t.cursor, "工程", StorageHint::Project, false)
        .unwrap();
    let view = c.h.versions_read(&c.s, &t.cursor).unwrap();
    let ids: Vec<_> = view.files.iter().map(|f| &f.id).collect();
    c.h.versions_edit(&c.s,&t.cursor,from_value(json!({"version":1,"operationId":uuid(),"revision":view.revision,"action":{"op":"create","name":"独立版本","members":ids}})).unwrap()).unwrap();
    let result = preview(&c.h, &c.s, history(&state, &id, "resume"));
    assert!(
        matches!(
            result,
            Err(Error::Query {
                code: "VERSION_CONFLICT"
            })
        ),
        "{result:?}"
    );
    assert_eq!(fs::metadata(&copy).unwrap().ino(), ino);
    let stored = c.h.load_hub_state_raw(&state.space_id).unwrap();
    assert_eq!(
        stored.transfers[&id].steps[0].source.folder_id,
        c.q.folder_id
    );
    assert_eq!(
        stored.version_index[&c.q.project_id].groups[0]
            .members
            .len(),
        2
    );
}

#[test]
fn unproven_slot_is_never_reused_after_restart() {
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
    STOP_AFTER_RESERVE.set(true);
    assert!(matches!(
        confirm(&h, &s, &state, &p, "first"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    let vault = fs::read_dir(dest.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let slot = fs::read_dir(&vault)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let ino = fs::metadata(&slot).unwrap().ino();
    assert_eq!(fs::metadata(&slot).unwrap().len(), 0);
    drop(h);
    after_write(&slot, || fs::write(&slot, b"unknown").unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let pending = h.hub_state_read(s).unwrap();
    let r = preview(
        &h,
        s,
        history(&pending, p["batchId"].as_str().unwrap(), "resume"),
    )
    .unwrap();
    assert_eq!(r["canApply"], true, "{r:?}");
    assert_eq!(fs::read_dir(dest.path()).unwrap().count(), 1);
    let done = confirm(&h, s, &pending, &r, "resume").unwrap();
    assert_eq!(fs::read(&slot).unwrap(), b"unknown");
    assert_eq!(fs::metadata(&slot).unwrap().ino(), ino);
    let v = versions(&h, s, &done, &q.project_id);
    assert_eq!(v["groups"][0]["finalId"], req["continuation"]["baseId"]);
    assert_eq!(v["groups"][0]["members"].as_array().unwrap().len(), 3);
    assert_eq!(v["files"].as_array().unwrap().len(), 3);
    assert_eq!(
        fs::read(dest.path().join(NEXT)).unwrap(),
        fs::read(source.path().join("合同.txt")).unwrap()
    );
}

#[test]
fn suspended_staged_copy_avoids_displaced_history_and_accepts_explicit_new_name() {
    let c = setup();
    let v = preview(&c.h, &c.s, c.req.clone()).unwrap();
    let occupied = c.dest.path().join(NEXT);
    let path = occupied.clone();
    BEFORE_MOVE.set(Some(Box::new(move || events::new_file(&path, b"occupant"))));
    assert!(matches!(
        confirm(&c.h, &c.s, &c.state, &v, "first"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    let pending = c.h.hub_state_read(&c.s).unwrap();
    let mut resume = history(&pending, v["batchId"].as_str().unwrap(), "resume");
    assert_eq!(
        preview(&c.h, &c.s, resume.clone()).unwrap()["canApply"],
        false
    );
    let other = tempdir().unwrap();
    let moved = other.path().join("原件.txt");
    events::rename(&occupied, &moved);
    let status = preview(&c.h, &c.s, resume.clone());
    assert!(
        matches!(
            status,
            Err(Error::Query {
                code: "VERSION_NAME_CONFLICT"
            })
        ),
        "{status:?}"
    );
    let log = json!(c.h.hub_transfer_history(&c.s, &pending.space_id).unwrap());
    assert_eq!(log[0]["continuationDestination"]["relPath"], json!([NEXT]));
    assert!(!occupied.exists());
    resume["newName"] = json!("不能改.pdf");
    assert!(preview(&c.h, &c.s, resume.clone()).is_err());
    resume["newName"] = json!("会签 V4.txt");
    let p = preview(&c.h, &c.s, resume).unwrap();
    assert_eq!(
        p["items"][0]["destination"]["relPath"],
        json!(["会签 V4.txt"])
    );
    let done = confirm(&c.h, &c.s, &pending, &p, "resume").unwrap();
    assert_eq!(confirm(&c.h, &c.s, &c.state, &v, "first").unwrap(), done);
    assert_eq!(fs::read(moved).unwrap(), b"occupant");
    assert!(!occupied.exists());
    assert_eq!(
        fs::read(c.dest.path().join("会签 V4.txt")).unwrap(),
        b"original"
    );
    let g = &versions(&c.h, &c.s, &done, &c.q.project_id)["groups"][0];
    assert_eq!(g["members"].as_array().unwrap().len(), 3);
    assert_eq!(g["finalId"], c.req["continuation"]["baseId"]);
}

#[test]
fn cannot_redirect_published_file_and_history_is_redacted_until_same_root_is_regranted() {
    let c = setup();
    let (id, pending) = publish(&c);
    let mut req = history(&pending, &id, "resume");
    req["newName"] = json!("已发布.txt");
    let original = c.dest.path().join(NEXT);
    let moved = c.dest.path().join("已发布.txt");
    events::rename(&original, &moved);
    assert!(matches!(
        preview(&c.h, &c.s, req),
        Err(Error::Query {
            code: "SOURCE_CHANGED"
        })
    ));
    events::rename(&moved, &original);
    let folder = c.req["destination"]["folderId"].as_str().unwrap();
    let log = || json!(c.h.hub_transfer_history(&c.s, &pending.space_id).unwrap());
    c.h.hub_project_unlink_folder(&c.s, &c.q.project_id, folder)
        .unwrap();
    assert!(log()[0].get("continuationDestination").is_none());
    let regranted =
        c.h.hub_project_link_folder_path(&c.s, &c.q.project_id, c.dest.path(), None)
            .unwrap();
    let id_now = &regranted.projects[0]
        .folders
        .iter()
        .find(|f| f.id != c.q.folder_id)
        .unwrap()
        .id;
    assert_ne!(id_now, folder);
    assert_eq!(log()[0]["continuationDestination"]["folderId"], *id_now);
    let r = preview(&c.h, &c.s, history(&regranted, &id, "resume")).unwrap();
    assert_eq!(r["rebindings"][0]["folderId"], *id_now);
    let done = confirm(&c.h, &c.s, &regranted, &r, "finish").unwrap();
    assert!(log()[0].get("continuationDestination").is_none());
    assert_eq!(
        versions(&c.h, &c.s, &done, &c.q.project_id)["groups"][0]["members"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
}

#[test]
fn staged_copy_skips_independent_c03_occupant_and_can_resume_under_new_name() {
    let c = setup();
    let v = preview(&c.h, &c.s, c.req.clone()).unwrap();
    let occupied = c.dest.path().join(NEXT);
    let path = occupied.clone();
    BEFORE_MOVE.set(Some(Box::new(move || events::new_file(&path, b"occupant"))));
    assert!(matches!(
        confirm(&c.h, &c.s, &c.state, &v, "first"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    let pending = c.h.hub_state_read(&c.s).unwrap();
    let mut resume = history(&pending, v["batchId"].as_str().unwrap(), "resume");
    events::new_file(c.dest.path().join("其他.txt"), b"other");
    let tab =
        c.h.selected(&c.s, c.h.begin(&c.s).unwrap(), Some(c.dest.path()))
            .unwrap()
            .unwrap();
    c.h.project_save(&c.s, &tab.cursor, "独立工程", StorageHint::Project, false)
        .unwrap();
    let local = || c.h.versions_read(&c.s, &tab.cursor).unwrap();
    let view = local();
    let ids: Vec<_> = view.files.iter().map(|f| &f.id).collect();
    assert_eq!(ids.len(), 2);
    c.h.versions_edit(
        &c.s,
        &tab.cursor,
        from_value(json!({
            "version":1,"operationId":uuid(),"revision":view.revision,
            "action":{"op":"create","name":"独立版本","members":ids}
        }))
        .unwrap(),
    )
    .unwrap();
    let independent = local().groups;
    assert_eq!(independent.len(), 1);
    let first = preview(&c.h, &c.s, resume.clone()).unwrap();
    assert_eq!(first["canApply"], false);
    assert_eq!(first["items"][0]["conflict"], "TARGET_EXISTS");
    resume["newName"] = json!("会签 V4.txt");
    let p = preview(&c.h, &c.s, resume).unwrap();
    assert_eq!(p["canApply"], true);
    let done = confirm(&c.h, &c.s, &pending, &p, "resume").unwrap();
    assert_eq!(local().groups, independent);
    assert_eq!(fs::read(&occupied).unwrap(), b"occupant");
    assert_eq!(fs::read(c.dest.path().join("其他.txt")).unwrap(), b"other");
    assert_eq!(
        fs::read(c.source.path().join("合同.txt")).unwrap(),
        b"original"
    );
    assert_eq!(
        fs::read(c.dest.path().join("会签 V4.txt")).unwrap(),
        b"original"
    );
    let after = versions(&c.h, &c.s, &done, &c.q.project_id);
    let g = after["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["id"] == c.req["continuation"]["groupId"])
        .unwrap();
    assert_eq!(g["members"].as_array().unwrap().len(), 3);
    assert_eq!(g["finalId"], c.req["continuation"]["baseId"]);
}
