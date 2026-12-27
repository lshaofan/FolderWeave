use super::*;

fn edit(h: &Desktop, s: &str, state: &HubState, op: &str, input: Value) -> Result<HubState> {
    h.hub_project_relation(s, from_value(input).unwrap(), write_guard(state, op))
}
fn at<'a>(st: &'a HubState, id: &str) -> &'a HubProject {
    st.projects.iter().find(|p| p.id == id).unwrap()
}
fn created(st: &HubState) -> String {
    json!(st)["relatedProjectId"].as_str().unwrap().to_owned()
}

#[test]
fn guarded_children_inherit_selectively_reopen_and_roll_up_direct_children_once() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let initial = project(&h, s);
    let a = &initial.projects[0].id;
    let root = change(
        &h,
        s,
        &initial,
        "root",
        json!({"department":"甲单位","location":"南区","progressMode":"bySubprojects"}),
    )
    .unwrap();
    let input = json!({"op":"create","name":"子甲","parentId":a,"inherit":{"department":true,"members":true}});
    let child = edit(&h, s, &root, "child", input.clone()).unwrap();
    let b = created(&child);
    assert_eq!(created(&edit(&h, s, &root, "child", input).unwrap()), b);
    assert!(edit(
        &h,
        s,
        &root,
        "child",
        json!({"op":"create","name":"乙","parentId":a})
    )
    .is_err());
    assert!(edit(
        &h,
        s,
        &root,
        "stale",
        json!({"op":"create","name":"乙","parentId":a})
    )
    .is_err());
    let pb = at(&child, &b);
    assert_eq!(json!(pb)["parentId"], *a);
    assert_eq!(json!(pb)["location"], "");
    assert_eq!(pb.department, "甲单位");
    assert_eq!(pb.members[0].name, "旧成员");
    assert!(pb.folders.is_empty() && pb.canvas_meta == HubProjectCanvasMeta::default());
    let child = h
        .project_update(
            s,
            &b,
            from_value(json!({"progressMode":"bySubprojects"})).unwrap(),
            write_guard(&child, "mode"),
        )
        .unwrap();
    let grand = edit(
        &h,
        s,
        &child,
        "grand",
        json!({"op":"create","name":"孙","parentId":b}),
    )
    .unwrap();
    let c = created(&grand);
    let sibling = edit(
        &h,
        s,
        &grand,
        "second",
        json!({"op":"create","name":"子乙","parentId":a,"inherit":{"location":true}}),
    )
    .unwrap();
    let d = created(&sibling);
    assert_eq!(json!(at(&sibling, &d))["location"], "南区");
    assert!(at(&sibling, &d).members.is_empty());
    let patch = |st: &HubState, id: &str, n| {
        h.project_update(
            s,
            id,
            from_value(json!({"progress":n})).unwrap(),
            write_guard(st, id),
        )
        .unwrap()
    };
    let st = patch(&patch(&sibling, &c, 80), &d, 20);
    assert_eq!(at(&st, a).progress, 50);
    assert_eq!(at(&st, &b).progress, 80);
    assert!(json!(at(&st, a))["progressBasis"]
        .as_str()
        .unwrap()
        .contains("2 个子项目"));
    let before = fs::read(h.hub_state_path(&st.space_id)).unwrap();
    for (p, id) in [(&c, a), (a, a), (&b, &d)] {
        assert!(edit(
            &h,
            s,
            &st,
            "bad",
            json!({"op":"attach","projectId":id,"parentId":p})
        )
        .is_err());
    }
    assert_eq!(before, fs::read(h.hub_state_path(&st.space_id)).unwrap());
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    assert_eq!(at(&h.hub_state_read(s).unwrap(), a).progress, 50);
    let detached = edit(
        &h,
        s,
        &st,
        "detach",
        json!({"op":"detach","parentId":a,"projectId":b}),
    )
    .unwrap();
    assert!(json!(at(&detached, &b))["parentId"].is_null());
    assert_eq!(at(&detached, a).progress, 20);
    assert_eq!(at(&detached, &b).progress, 80);
    let back = edit(
        &h,
        s,
        &detached,
        "attach",
        json!({"op":"attach","projectId":b,"parentId":a}),
    )
    .unwrap();
    assert_eq!(at(&back, a).progress, 50);
}

#[test]
fn removal_parks_children_and_restore_never_steals_a_relinked_child() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let initial = project(&h, s);
    let a = &initial.projects[0].id;
    let bstate = edit(
        &h,
        s,
        &initial,
        "first",
        json!({"op":"create","name":"同名","parentId":a}),
    )
    .unwrap();
    let b = created(&bstate);
    let cstate = edit(
        &h,
        s,
        &bstate,
        "second",
        json!({"op":"create","name":"同名","parentId":a}),
    )
    .unwrap();
    let c = created(&cstate);
    let removed = h
        .project_remove(s, a, write_guard(&cstate, "remove"))
        .unwrap();
    assert!(json!(at(&removed, &b))["parentId"].is_null());
    let linked = edit(
        &h,
        s,
        &removed,
        "attach",
        json!({"op":"attach","projectId":b,"parentId":c}),
    )
    .unwrap();
    let restored = h
        .hub_project_restore(s, a, write_guard(&linked, "restore"))
        .unwrap();
    assert_eq!(json!(at(&restored, &b))["parentId"], c);
    assert_eq!(json!(at(&restored, &c))["parentId"], *a);
}

#[test]
fn exchange_validates_the_incoming_and_merged_trees_before_backup_and_omits_removed_parent() {
    let home = tempdir().unwrap();
    let out = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = project(&h, s);
    let a = &st.projects[0].id;
    let st = edit(
        &h,
        s,
        &st,
        "child",
        json!({"op":"create","name":"子","parentId":a}),
    )
    .unwrap();
    let b = created(&st);
    h.hub_package_export_to(s, out.path(), &Default::default())
        .unwrap();
    let dir = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let manifest = dir.join("folderweave-package.json");
    let data = dir.join("data.json");
    let source: Value = serde_json::from_slice(&fs::read(&data).unwrap()).unwrap();
    let bytes = fs::read(h.hub_state_path(&st.space_id)).unwrap();
    for parent in [json!(b), json!("missing")] {
        let mut next = source.clone();
        next["projects"][0]["updatedAt"] = json!(at(&st, a).updated_at + 1000);
        next["projects"][0]["parentId"] = parent;
        next["projects"][1]["updatedAt"] = json!(0);
        next["projects"][1]["parentId"] = Value::Null;
        let payload = serde_json::to_vec(&next).unwrap();
        fs::write(&data, &payload).unwrap();
        let mut meta: HubPackageManifest =
            serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
        meta.data_sha256 = weave_app::sha256_hex(&payload);
        fs::write(&manifest, serde_json::to_vec(&meta).unwrap()).unwrap();
        assert!(h.hub_package_import_from(s, &dir, None).is_err());
        assert_eq!(bytes, fs::read(h.hub_state_path(&st.space_id)).unwrap());
        assert_eq!(h.hub_state_read(s).unwrap().backups.len(), st.backups.len());
    }
    h.project_remove(s, a, write_guard(&st, "remove")).unwrap();
    let out = tempdir().unwrap();
    h.hub_package_export_to(s, out.path(), &Default::default())
        .unwrap();
    let dir = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let source: Value = serde_json::from_slice(&fs::read(dir.join("data.json")).unwrap()).unwrap();
    assert!(source["projects"][0]["parentId"].is_null());
    let other_home = tempdir().unwrap();
    let other = Desktop::new(other_home.path().into());
    let os = &other.current().unwrap().session;
    let imported = other.hub_package_import_from(os, &dir, None).unwrap().state;
    assert!(at(&imported, &b).details.parent_id.is_none());
}

#[test]
fn inheritance_copies_selected_project_roles_without_moving_or_duplicating_assignments() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = project(&h, s);
    let a = &st.projects[0].id;
    let st = h
        .hub_contact_upsert(
            s,
            from_value(json!({"name":"负责人"})).unwrap(),
            write_guard(&st, "contact"),
        )
        .unwrap();
    let owner = &st.contacts[0].id;
    let st = change(&h, s, &st, "owner", json!({"ownerContactId":owner})).unwrap();
    let st = h
        .hub_contact_assign(
            s,
            from_value(json!({"contactId":owner,"projectId":a,"role":"负责人","kind":"project"}))
                .unwrap(),
            write_guard(&st, "assign"),
        )
        .unwrap();
    let st = edit(
        &h,
        s,
        &st,
        "create",
        json!({"op":"create","name":"子","parentId":a,"inherit":{"members":true}}),
    )
    .unwrap();
    let b = created(&st);
    assert_eq!(at(&st, &b).details.owner(), Some(owner.as_str()));
    assert_eq!(st.contact_assignments.len(), 2);
    assert_ne!(st.contact_assignments[0].id, st.contact_assignments[1].id);
    let st = edit(
        &h,
        s,
        &st,
        "detach",
        json!({"op":"detach","parentId":a,"projectId":b}),
    )
    .unwrap();
    let st = edit(
        &h,
        s,
        &st,
        "again",
        json!({"op":"attach","parentId":a,"projectId":b,"inherit":{"members":true}}),
    )
    .unwrap();
    assert_eq!(st.contact_assignments.len(), 2);
    assert_eq!(
        st.contact_assignments
            .iter()
            .filter(|role| role.project_id == b && role.contact_id == *owner)
            .count(),
        1
    );
}

mod recovery;
