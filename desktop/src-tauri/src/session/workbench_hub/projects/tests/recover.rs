//! 项目恢复与旧数据、跨项目重新分配的交叉行为。
use super::*;

#[test]
fn inverted_legacy_dates_require_correction_before_removal() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let state = project(&h, s);
    let id = &state.projects[0].id;
    let path = h.hub_state_path(&state.space_id);
    let mut raw: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    raw["projects"][0]["startDate"] = json!("2028-03-01");
    raw["projects"][0]["dueDate"] = json!("2028-02-29");
    atomic_write_json(&path, &raw).unwrap();
    let before = fs::read(&path).unwrap();
    assert!(matches!(
        remove(&h, s, &state, id),
        Err(Error::Query {
            code: "INVALID_INPUT"
        })
    ));
    assert_eq!(fs::read(&path).unwrap(), before);
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let fixed = change(
        &h,
        s,
        &h.hub_state_read(s).unwrap(),
        "fix",
        json!({"startDate":"2028-02-28"}),
    )
    .unwrap();
    let removed = remove(&h, s, &fixed, id).unwrap();
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let restored = restore(&h, s, &removed, id).unwrap();
    assert_eq!(restored.projects, fixed.projects);
}

#[test]
fn weighted_rollup_does_not_complete_a_legacy_open_task() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = project(&h, s);
    let st = change(&h, s, &st, "manual", json!({"progress":45})).unwrap();
    let st = h
        .hub_todo_upsert(
            s,
            from_value(json!({"title":"旧任务","kind":"task","projectId":st.projects[0].id}))
                .unwrap(),
            write_guard(&st, "task"),
        )
        .unwrap();
    let path = h.hub_state_path(&st.space_id);
    let mut raw: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    raw["todos"][0]["progress"] = json!(100);
    atomic_write_json(&path, &raw).unwrap();
    let weight = change(&h, s, &st, "weighted", json!({"progressMode":"byWeight"})).unwrap();
    assert_eq!(weight.projects[0].progress, 0);
    assert!(!weight.todos[0].completed);
    assert_eq!(weight.todos[0].progress, 100);
    let manual = change(&h, s, &weight, "return", json!({"progressMode":"manual"})).unwrap();
    assert_eq!(manual.projects[0].progress, 45);
}

#[test]
fn reassigning_severs_only_the_old_project_link() {
    for choice in ["unassign", "remove", "edit"] {
        let (home, root) = (tempdir().unwrap(), tempdir().unwrap());
        fs::write(root.path().join("资料.txt"), "original").unwrap();
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let initial = project(&h, s);
        let a = &initial.projects[0].id;
        let both = project(&h, s);
        let b = &both.projects[1].id;
        let linked = h
            .hub_project_link_folder_path(s, a, root.path(), None)
            .unwrap();
        let folder = &linked.projects[0].folders[0].id;
        let q = targets::HubTargetQuery {
            space_id: linked.space_id.clone(),
            project_id: a.clone(),
            folder_id: folder.clone(),
            expected_revision: linked.revision,
            kind: targets::TargetKind::File,
            selector: targets::Selector::Entry {
                rel_path: vec!["资料.txt".into()],
            },
        };
        let target = h.hub_target_resolve(s, q).unwrap();
        let proof = json!({"projectId":a,"spaceId":linked.space_id,"folderId":folder,"kind":"file","stableId":target.stable_id,"catalogRevision":target.catalog_revision});
        let created = h
            .hub_todo_upsert(
                s,
                from_value(
                    json!({"title":"原内容","projectId":a,"target":proof,"attachments":[proof]}),
                )
                .unwrap(),
                write_guard(&linked, "todo"),
            )
            .unwrap();
        let id = &created.todos[0].id;
        let removed = remove(&h, s, &created, a).unwrap();
        let mut input = json!({"id":id,"title":"新内容","dueDate":"2028-01-01"});
        if choice != "edit" {
            input["projectId"] = json!(b);
        }
        let changed = h
            .hub_todo_upsert(s, from_value(input).unwrap(), write_guard(&removed, "edit"))
            .unwrap();
        let after = match choice {
            "unassign" => h
                .hub_todo_upsert(
                    s,
                    from_value(json!({"id":id,"projectId":null})).unwrap(),
                    write_guard(&changed, "clear"),
                )
                .unwrap(),
            "remove" => h
                .project_remove(s, b, write_guard(&changed, "remove-b"))
                .unwrap(),
            _ => changed,
        };
        drop(h);
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let restored = restore(&h, s, &after, a).unwrap();
        let t = &restored.todos[0];
        assert_eq!(t.title, "新内容");
        assert_eq!(t.due_date.as_deref(), Some("2028-01-01"));
        if choice == "edit" {
            assert_eq!(t.project_id.as_ref(), Some(a));
            assert_eq!(t.target, created.todos[0].target);
            assert_eq!(t.attachments, created.todos[0].attachments);
        } else {
            assert_eq!(t, &after.todos[0]);
            if choice == "remove" {
                let restored_b = h
                    .hub_project_restore(s, b, write_guard(&restored, "restore-b"))
                    .unwrap();
                assert_eq!(restored_b.todos[0].project_id.as_ref(), Some(b));
                assert!(
                    restored_b.todos[0].target.is_none()
                        && restored_b.todos[0].attachments.is_empty()
                );
            }
        }
    }
}

#[test]
fn preserve_missing_legacy_owner_until_explicitly_cleared() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st=h.hub_project_create(s,from_value(json!({"name":"旧项目","members":[{"id":"legacy","name":"旧联系人","role":"owner"}]})).unwrap()).unwrap();
    let path = h.hub_state_path(&st.space_id);
    let mut raw: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    raw["projects"][0]
        .as_object_mut()
        .unwrap()
        .remove("ownerContactId");
    atomic_write_json(&path, &raw).unwrap();
    let untouched = change(&h, s, &st, "pin", json!({"pinned":true})).unwrap();
    assert!(json!(untouched.projects[0]).get("ownerContactId").is_none());
    change(&h, s, &untouched, "clear", json!({"ownerContactId":null})).unwrap();
    let reopened = h.hub_state_read(s).unwrap();
    assert_eq!(
        json!(reopened.projects[0]).get("ownerContactId"),
        Some(&Value::Null)
    );
    assert_eq!(reopened.projects[0].members, st.projects[0].members);
}

#[test]
fn failed_remove_preserves_cross_window_watch_and_preview_until_commit() {
    check_watch(false);
}
#[test]
fn stop_watch_keeps_other_window_preview_active() {
    check_watch(true);
}
fn check_watch(stop: bool) {
    let (home, root) = (tempdir().unwrap(), tempdir().unwrap());
    fs::write(
        root.path().join("合同.pdf"),
        crate::session::workbench_hub::pdf_fixture("private").as_bytes(),
    )
    .unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let page = h
        .selected(s, h.begin(s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let peer = h.window(&h.detach(s, &page.cursor, None).unwrap()).unwrap();
    let st = project(&h, s);
    let p = &st.projects[0].id;
    let st = h
        .hub_project_link_folder_path(s, p, root.path(), None)
        .unwrap();
    let f = &st.projects[0].folders[0].id;
    let watch = |state: &HubState, enabled: bool, op: &str| {
        peer.hub_inbox_watch(
            s,
            from_value(json!({"projectId":p,"folderId":f,"enabled":enabled})).unwrap(),
            write_guard(state, op),
            Arc::new(|| {}),
        )
        .unwrap()
    };
    let active = watch(&st, true, "start");
    let uri = h
        .hub_project_file_preview(s, p, f, vec!["合同.pdf".into()])
        .unwrap()
        .stream_url
        .unwrap();
    let token = uri.rsplit('/').next().unwrap();
    assert!(h.resolve_preview_token(token).is_some());
    let watching = || {
        h.active(s)
            .unwrap()
            .window(&peer.label)
            .unwrap()
            .collection_watches
            .len()
    };
    assert_eq!(watching(), 1);
    if stop {
        watch(&active, false, "stop");
        assert_eq!(watching(), 0);
        assert!(h.resolve_preview_token(token).is_some());
    } else {
        let path = h.hub_state_path(&st.space_id);
        let bytes = fs::read(&path).unwrap();
        let mut doc: Value = serde_json::from_slice(&bytes).unwrap();
        doc["revision"] = json!((1_u64 << 53) - 1);
        atomic_write_json(&path, &doc).unwrap();
        let broken = h.hub_state_read(s).unwrap();
        assert!(matches!(
            remove(&h, s, &broken, p),
            Err(Error::Workspace(WorkspaceError::StorageError))
        ));
        assert_eq!(watching(), 1);
        assert!(h.resolve_preview_token(token).is_some());
        fs::write(&path, bytes).unwrap();
        let removed = remove(&h, s, &active, p).unwrap();
        assert_eq!(watching(), 0);
        restore(&h, s, &removed, p).unwrap();
        assert_eq!(watching(), 0);
        assert!(h.resolve_preview_token(token).is_none());
    }
}

#[test]
fn revoked_after_location_never_opens_a_file() {
    let (home, root) = (tempdir().unwrap(), tempdir().unwrap());
    fs::write(root.path().join("合同.txt"), b"private").unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let page = h
        .selected(s, h.begin(s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let peer = h.window(&h.detach(s, &page.cursor, None).unwrap()).unwrap();
    let st = project(&h, s);
    let p = st.projects[0].id.clone();
    let st = h
        .hub_project_link_folder_path(s, &p, root.path(), None)
        .unwrap();
    let f = st.projects[0].folders[0].id.clone();
    let session = s.to_owned();
    let id = p.clone();
    read_grant::checks::BEFORE_OPEN.set(Some(Box::new(move || {
        remove(&peer, &session, &st, &id).unwrap();
    })));
    read_grant::checks::OPENED.set(0);
    assert!(h
        .hub_project_file_preview(s, &p, &f, vec!["合同.txt".into()])
        .is_err());
    assert_eq!(read_grant::checks::OPENED.get(), 0);
    assert!(h.hub_state_read(s).unwrap().projects.is_empty());
}

#[test]
fn exchanging_projects_preserves_the_owner_decision_without_private_ids() {
    let (home, out, other) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let create = |name: &str| {
        h.hub_project_create(
            s,
            from_value(json!({"name":name,"members":[{"id":"legacy","role":"owner","name":"甲"}]}))
                .unwrap(),
        )
        .unwrap()
    };
    create("沿用");
    create("已清空");
    let st = create("已改派");
    let st = h
        .hub_contact_upsert(
            s,
            from_value(json!({"name":"乙"})).unwrap(),
            write_guard(&st, "contact"),
        )
        .unwrap();
    let owner = &st.contacts[0].id;
    let update = |st: &HubState, index: usize, value: Value, op: &str| {
        h.project_update(
            s,
            &st.projects[index].id,
            from_value(json!({"ownerContactId":value})).unwrap(),
            write_guard(st, op),
        )
        .unwrap()
    };
    let st = update(&st, 1, Value::Null, "clear");
    let st = update(&st, 2, json!(owner), "assign");
    h.hub_package_export_to(s, out.path(), &Default::default())
        .unwrap();
    let dir = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let payload = fs::read_to_string(dir.join("data.json")).unwrap();
    assert!(!payload.contains(owner));
    let check = |doc: Value| {
        let projects = &doc["projects"];
        assert!(projects[0].get("ownerContactId").is_none());
        for i in [1usize, 2] {
            assert_eq!(projects[i].get("ownerContactId"), Some(&Value::Null));
            assert_eq!(projects[i]["members"][0]["role"], "owner");
        }
    };
    let mut exported: Value = serde_json::from_str(&payload).unwrap();
    check(exported.clone());
    let dest = Desktop::new(other.path().into());
    let session = &dest.current().unwrap().session;
    let imported = dest.hub_package_import_from(session, &dir, None).unwrap();
    check(json!(imported.state));
    check(json!(dest.hub_state_read(session).unwrap()));

    // 即使包内有当前空间可识别的联系人，也不能覆盖本机已作出的选择。
    for p in exported["projects"].as_array_mut().unwrap() {
        p["ownerContactId"] = if p["name"] == "已改派" {
            Value::Null
        } else {
            json!(owner)
        };
        p["updatedAt"] = json!(p["updatedAt"].as_u64().unwrap() + 1);
        p["name"] = json!("更新项目");
    }
    let bytes = serde_json::to_vec(&exported).unwrap();
    fs::write(dir.join("data.json"), &bytes).unwrap();
    let manifest = dir.join("folderweave-package.json");
    let mut meta: HubPackageManifest =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    meta.data_sha256 = weave_app::sha256_hex(&bytes);
    atomic_write_json(&manifest, &meta).unwrap();
    let fresh_home = tempdir().unwrap();
    let fresh = Desktop::new(fresh_home.path().into());
    let fresh_import = fresh
        .hub_package_import_from(&fresh.current().unwrap().session, &dir, None)
        .unwrap();
    for project in fresh_import.state.projects {
        assert_eq!(project.details.owner_contact_id, Some(None));
    }
    let merged = h.hub_package_import_from(s, &dir, None).unwrap().state;
    for (local, new) in st.projects.iter().zip(&merged.projects) {
        assert_eq!(new.name, "更新项目");
        assert_eq!(new.details.owner_contact_id, local.details.owner_contact_id);
    }
}
