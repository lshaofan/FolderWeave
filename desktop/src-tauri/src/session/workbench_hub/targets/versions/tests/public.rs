use super::*;
use crate::session::workbench_hub::tests::events;
fn relation(h: &Desktop, s: &str, st: &HubState, body: Value, op: &str) -> Result<HubState> {
    h.hub_project_relation(s, from_value(body).unwrap(), write_guard(st, op))
}
fn read(h: &Desktop, s: &str, st: &HubState, child: &str) -> Result<Value> {
    h.hub_project_public(
        s,
        from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision,"projectId":child}))
            .unwrap(),
    )
    .map(|reply| json!(reply)["items"].clone())
}
fn share(p: &str, c: &str, g: &str, f: &File, mode: &str) -> Value {
    let mut input = select(f);
    for (k, v) in [
        ("op", "share"),
        ("mode", mode),
        ("parentId", p),
        ("projectId", c),
        ("groupId", g),
    ] {
        input[k] = json!(v);
    }
    input
}

#[test]
fn public_final_and_fixed_members_are_read_only_in_the_child_and_fail_closed() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let outside = tempdir().unwrap();
    events::new_file(root.path().join("原稿.txt"), b"original");
    events::new_file(root.path().join("新版.txt"), b"new");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = super::super::super::tests::link(&h, s, root.path());
    let p = &q.project_id;
    let st = relation(
        &h,
        s,
        &h.hub_state_read(s).unwrap(),
        json!({"op":"create","name":"子项","parentId":p}),
        "child",
    )
    .unwrap();
    let c = st.related_project_id.as_ref().unwrap();
    let view = h.hub_versions_read(s, query(&st, p)).unwrap();
    let a = view
        .files
        .iter()
        .find(|f| f.rel_path == ["原稿.txt"])
        .unwrap();
    let b = view
        .files
        .iter()
        .find(|f| f.rel_path == ["新版.txt"])
        .unwrap();
    let st = edit(
        &h,
        s,
        &st,
        p,
        json!({"op":"create","name":"共用组","members":[a.stable_id,b.stable_id]}),
        vec![select(a), select(b)],
        "group",
    )
    .unwrap();
    let view = h.hub_versions_read(s, query(&st, p)).unwrap();
    let g = &view.groups[0].group.id;
    let set = |file: &File| json!({"op":"setFinal","groupId":g,"recordId":file.stable_id});
    let first = edit(&h, s, &st, p, set(a), vec![select(a)], "first").unwrap();
    assert!(relation(&h, s, &first, share(p, c, g, b, "follow"), "wrong").is_err());
    assert!(relation(&h, s, &first, share(c, p, g, a, "fixed"), "reverse").is_err());
    let follow = relation(&h, s, &first, share(p, c, g, a, "follow"), "follow").unwrap();
    assert_eq!(
        relation(&h, s, &first, share(p, c, g, a, "follow"), "follow")
            .unwrap()
            .revision,
        follow.revision
    );
    assert!(relation(&h, s, &first, share(p, c, g, a, "fixed"), "follow").is_err());
    let both = relation(&h, s, &follow, share(p, c, g, a, "fixed"), "fixed").unwrap();
    assert!(relation(&h, s, &both, share(p, c, g, a, "fixed"), "duplicate").is_err());
    assert!(edit(
        &h,
        s,
        &both,
        c,
        set(b),
        vec![select(b)],
        "cannot-write-parent"
    )
    .is_err());
    // 同物理根在子项独立授权，也不能混用两份授权或父项目的组号。
    let both = h
        .hub_project_link_folder_path(s, c, root.path(), None)
        .unwrap();
    let child_view = h.hub_versions_read(s, query(&both, c)).unwrap();
    let other = child_view
        .files
        .iter()
        .find(|f| f.rel_path == a.rel_path)
        .unwrap();
    assert_ne!(a.stable_id, other.stable_id);
    assert!(relation(&h, s, &both, share(p, c, g, other, "fixed"), "wrong-scope").is_err());
    assert!(edit(
        &h,
        s,
        &both,
        c,
        set(other),
        vec![select(other)],
        "wrong-group"
    )
    .is_err());
    let mut meta = HubProjectCanvasMeta::default();
    meta.node_styles.insert(
        format!("{}::", q.folder_id),
        HubCanvasNodeMeta {
            hidden: true,
            ..Default::default()
        },
    );
    let (hidden, notify) = h
        .save_canvas_visibility(s, p, meta, write_guard(&both, "hide"))
        .unwrap();
    assert!(notify);
    assert!(read(&h, s, &hidden, c)
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .all(|row| row["target"].is_null() && row["groupName"].is_null()));
    assert!(relation(&h, s, &hidden, share(p, c, g, b, "fixed"), "hidden").is_err());
    let (shown, notify) = h
        .save_canvas_visibility(
            s,
            p,
            HubProjectCanvasMeta::default(),
            write_guard(&hidden, "show"),
        )
        .unwrap();
    assert!(notify);
    let (unchanged, notify) = h
        .save_canvas_visibility(
            s,
            p,
            HubProjectCanvasMeta::default(),
            write_guard(&shown, "layout"),
        )
        .unwrap();
    assert!(!notify);
    let mut prefs = unchanged.prefs.clone();
    prefs.file_display.custom_rules.push("*.txt".into());
    let (blocked, notify) = h
        .save_display_preferences(s, prefs, write_guard(&unchanged, "hide-display"))
        .unwrap();
    assert!(notify);
    assert!(read(&h, s, &blocked, c)
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .all(|item| item["groupName"].is_null() && item["target"].is_null()));
    let (both, notify) = h
        .save_display_preferences(
            s,
            unchanged.prefs.clone(),
            write_guard(&blocked, "restore-display"),
        )
        .unwrap();
    assert!(notify);
    assert_eq!(read(&h, s, &both, c).unwrap()[0]["status"], "available");
    let out = tempdir().unwrap();
    let snap = h.hub_backup_create(s, None).unwrap();
    h.hub_package_export_to(s, out.path(), &Default::default())
        .unwrap();
    let dir = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let data = dir.join("data.json");
    let manifest = dir.join("folderweave-package.json");
    let mut doc: Value = serde_json::from_slice(&fs::read(&data).unwrap()).unwrap();
    assert!(!doc.to_string().contains("publicMaterials"));
    let doc_child = doc["projects"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|p| p["id"] == *c)
        .unwrap();
    doc_child["updatedAt"] = json!(now_ms() + 1000);
    doc_child["publicMaterials"] = json!([]);
    doc_child.as_object_mut().unwrap().remove("parentId");
    let bytes = serde_json::to_vec(&doc).unwrap();
    fs::write(&data, &bytes).unwrap();
    let mut meta: HubPackageManifest =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    meta.data_sha256 = weave_app::sha256_hex(&bytes);
    fs::write(&manifest, serde_json::to_vec(&meta).unwrap()).unwrap();
    let imported = h.hub_package_import_from(s, &dir, None).unwrap().state;
    assert_eq!(
        read(&h, s, &imported, c).unwrap().as_array().unwrap().len(),
        2
    );
    let both = h.hub_backup_restore(s, &snap.id).unwrap();
    assert_eq!(
        read(&h, s, &both, c).unwrap()[0]["target"]["stableId"],
        a.stable_id
    );
    let switched = edit(&h, s, &both, p, set(b), vec![select(b)], "next").unwrap();
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    assert!(read(&h, s, &both, c).is_err());
    let rows = read(&h, s, &switched, c).unwrap();
    assert_eq!(rows[0]["groupName"], "共用组");
    assert_eq!(rows[0]["status"], "available");
    assert_eq!(rows[0]["target"]["projectId"], *p);
    assert_eq!(rows[0]["target"]["stableId"], b.stable_id);
    assert_eq!(rows[1]["target"]["stableId"], a.stable_id);
    assert!(!rows.to_string().contains(root.path().to_str().unwrap()));
    let cleared = edit(
        &h,
        s,
        &switched,
        p,
        json!({"op":"setFinal","groupId":g,"recordId":null}),
        vec![],
        "unset",
    )
    .unwrap();
    let rows = read(&h, s, &cleared, c).unwrap();
    assert_eq!(rows[0]["status"], "noFinal");
    assert_eq!(rows[1]["status"], "available");
    let path = root.path().join("原稿.txt");
    events::rename(&path, outside.path().join("移出.txt"));
    events::new_file(&path, b"original");
    let rows = read(&h, s, &cleared, c).unwrap();
    assert_eq!(rows[1]["status"], "unavailable");
    assert!(rows[1]["target"].is_null());
    let revoked = h.hub_project_unlink_folder(s, p, &q.folder_id).unwrap();
    let rows = read(&h, s, &revoked, c).unwrap();
    assert!(rows
        .as_array()
        .unwrap()
        .iter()
        .all(|item| item["target"].is_null() && item["groupName"].is_null()));
    let removed = relation(
        &h,
        s,
        &revoked,
        json!({"op":"unshare","projectId":c,"parentId":p,"id":rows[0]["id"]}),
        "remove",
    )
    .unwrap();
    assert_eq!(
        read(&h, s, &removed, c).unwrap().as_array().unwrap().len(),
        1
    );
    let detached = relation(
        &h,
        s,
        &removed,
        json!({"op":"detach","projectId":c,"parentId":p}),
        "detach",
    )
    .unwrap();
    assert_eq!(read(&h, s, &detached, c).unwrap(), json!([]));
    assert_eq!(
        fs::read(outside.path().join("移出.txt")).unwrap(),
        b"original"
    );
}

#[test]
fn public_native_group_follows_real_c03_final_without_creating_a_hub_group() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    events::new_file(root.path().join("一.txt"), b"1");
    events::new_file(root.path().join("二.txt"), b"2");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let page = h
        .selected(s, h.begin(s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let cursor = &page.cursor;
    h.project_save(s, cursor, "独立工程", StorageHint::Project, false)
        .unwrap();
    let q = super::super::super::tests::link(&h, s, root.path());
    let p = &q.project_id;
    let st = relation(
        &h,
        s,
        &h.hub_state_read(s).unwrap(),
        json!({"op":"create","name":"子项","parentId":p}),
        "child",
    )
    .unwrap();
    let c = st.related_project_id.as_ref().unwrap();
    let native = h.versions_read(s, cursor).unwrap();
    let action = |revision: &str, action: Value| {
        h.versions_edit(s,cursor,from_value(json!({"version":1,"operationId":Uuid::new_v4(),"revision":revision,"action":action})).unwrap()).unwrap()
    };
    let ids: Vec<_> = native.files.iter().map(|f| f.id.clone()).collect();
    action(
        &native.revision,
        json!({"op":"create","name":"独立组","members":ids}),
    );
    let native = h.versions_read(s, cursor).unwrap();
    let set = |n: usize| json!({"op":"setFinal","groupId":native.groups[0].id,"recordId":ids[n]});
    action(&native.revision, set(0));
    let view = h.hub_versions_read(s, query(&st, p)).unwrap();
    let g = &view.groups[0].group;
    let a = view
        .files
        .iter()
        .find(|f| Some(&f.stable_id) == g.final_id.as_ref())
        .unwrap();
    let before = snapshot(root.path());
    let saved = relation(&h, s, &st, share(p, c, &g.id, a, "follow"), "share").unwrap();
    assert_eq!(
        read(&h, s, &saved, c).unwrap()[0]["target"]["stableId"],
        a.stable_id
    );
    assert_eq!(before, snapshot(root.path()));
    assert!(h
        .load_hub_state_raw(&st.space_id)
        .unwrap()
        .version_index
        .is_empty());
    let now = h.versions_read(s, cursor).unwrap();
    action(&now.revision, set(1));
    assert_eq!(
        read(&h, s, &saved, c).unwrap()[0]["target"]["stableId"],
        g.members[1]
    );
    let ro = h
        .change(|store| store.set_mode(s, AccessMode::ReadOnly))
        .unwrap();
    let rows = read(&h, &ro.session, &saved, c).unwrap();
    assert_eq!(rows[0]["target"]["stableId"], g.members[1]);
    assert!(matches!(
        relation(
            &h,
            &ro.session,
            &saved,
            json!({"op":"unshare","projectId":c,"parentId":p,"id":rows[0]["id"]}),
            "ro"
        ),
        Err(Error::Workspace(WorkspaceError::ReadOnly))
    ));
}
