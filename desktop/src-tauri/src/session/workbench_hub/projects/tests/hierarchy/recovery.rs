use super::*;

#[test]
fn inherit_members_uses_only_the_parents_active_owner_and_never_loses_prior_people() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let initial = project(&h, s);
    let plain = &initial.projects[0].id;
    let add = |name: &str| {
        h.hub_project_create(
            s,
            from_value(json!({"name":name,"members":[{"id":"legacy","name":name,"role":"owner"}]}))
                .unwrap(),
        )
        .unwrap()
    };
    let st = add("甲");
    let legacy = &st.projects.iter().find(|p| p.name == "甲").unwrap().id;
    let st = add("乙");
    let kid = &st.projects.iter().find(|p| p.name == "乙").unwrap().id;
    let mut state = h
        .project_update(
            s,
            kid,
            from_value(json!({"ownerContactId":null})).unwrap(),
            write_guard(&st, "clear"),
        )
        .unwrap();
    for (i, parent) in [plain, legacy, legacy].into_iter().enumerate() {
        state = edit(
            &h,
            s,
            &state,
            &format!("a{i}"),
            json!({"op":"attach","parentId":parent,"projectId":kid,"inherit":{"members":true}}),
        )
        .unwrap();
        let child = at(&state, kid);
        assert!(child.members.iter().any(|m| m.name == "乙"));
        if i == 0 {
            assert_eq!(child.details.owner_contact_id, Some(None));
        } else {
            assert_eq!(child.details.owner_contact_id, None);
            assert_eq!(
                child
                    .members
                    .iter()
                    .filter(|m| m.role == "owner")
                    .map(|m| m.name.as_str())
                    .collect::<Vec<_>>(),
                ["甲"]
            );
            assert_eq!(child.members.iter().filter(|m| m.name == "甲").count(), 1);
        }
        state = edit(
            &h,
            s,
            &state,
            &format!("d{i}"),
            json!({"op":"detach","parentId":parent,"projectId":kid}),
        )
        .unwrap();
    }
    let state = h
        .project_update(
            s,
            legacy,
            from_value(json!({"ownerContactId":null})).unwrap(),
            write_guard(&state, "parent-cleared"),
        )
        .unwrap();
    edit(
        &h,
        s,
        &state,
        "reattach",
        json!({"op":"attach","parentId":legacy,"projectId":kid,"inherit":{"members":true}}),
    )
    .unwrap();
    drop(h);
    let fresh = Desktop::new(home.path().into());
    let restored = fresh
        .hub_state_read(&fresh.current().unwrap().session)
        .unwrap();
    let child = at(&restored, kid);
    assert_eq!(child.details.owner_contact_id, Some(None));
    assert_eq!(child.members.iter().filter(|m| m.name == "甲").count(), 1);
    assert!(child.members.iter().any(|m| m.name == "乙"));
}

fn from_package(h: &Desktop, s: &str, dir: &Path, doc: &Value) -> Result<HubState> {
    let manifest = dir.join("folderweave-package.json");
    let bytes = serde_json::to_vec(doc).unwrap();
    let mut meta: HubPackageManifest =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    meta.data_sha256 = weave_app::sha256_hex(&bytes);
    fs::write(dir.join("data.json"), bytes).unwrap();
    fs::write(&manifest, serde_json::to_vec(&meta).unwrap()).unwrap();
    h.hub_package_import_from(s, dir, None).map(|r| r.state)
}
fn package(h: &Desktop, s: &str, out: &Path) -> (PathBuf, Value) {
    h.hub_package_export_to(s, out, &Default::default())
        .unwrap();
    let dir = fs::read_dir(out).unwrap().next().unwrap().unwrap().path();
    let doc = serde_json::from_slice(&fs::read(dir.join("data.json")).unwrap()).unwrap();
    (dir, doc)
}
#[test]
fn legacy_exchange_keeps_local_parent_and_location_while_explicit_detach_clears_them() {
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
        "create",
        json!({"op":"create","name":"乙","parentId":a}),
    )
    .unwrap();
    let b = created(&st);
    let st = h
        .project_update(
            s,
            &b,
            from_value(json!({"location":"东区"})).unwrap(),
            write_guard(&st, "location"),
        )
        .unwrap();
    let (dir, mut doc) = package(&h, s, out.path());
    let kid = &mut doc["projects"][1];
    kid["updatedAt"] = json!(at(&st, &b).updated_at + 1000);
    kid["name"] = json!("乙改");
    kid.as_object_mut().unwrap().remove("parentId");
    kid.as_object_mut().unwrap().remove("location");
    let merged = from_package(&h, s, &dir, &doc).unwrap();
    assert_eq!(at(&merged, &b).name, "乙改");
    assert_eq!(at(&merged, &b).details.parent_id.as_ref(), Some(a));
    assert_eq!(at(&merged, &b).details.location, "东区");
    doc["projects"][0]["parentId"] = json!(b);
    doc["projects"][0]["updatedAt"] = json!(at(&merged, a).updated_at + 2000);
    doc["projects"][1]["updatedAt"] = json!(at(&merged, &b).updated_at + 2000);
    assert!(matches!(
        from_package(&h, s, &dir, &doc),
        Err(Error::Query {
            code: "PROJECT_CYCLE"
        })
    ));
    assert_eq!(h.hub_state_read(s).unwrap().revision, merged.revision);
    doc["projects"][1]["parentId"] = Value::Null;
    doc["projects"][1]["location"] = json!("");
    let detached = from_package(&h, s, &dir, &doc).unwrap();
    assert!(at(&detached, &b).details.parent_id.is_none());
    assert_eq!(at(&detached, &b).details.location, "");
    assert_eq!(at(&detached, a).details.parent_id.as_ref(), Some(&b));
    let out = tempdir().unwrap();
    let (_, new_doc) = package(&h, s, out.path());
    assert_eq!(new_doc["projects"][1].get("parentId"), Some(&Value::Null));
}
#[test]
fn parked_parent_backup_restores_safely_both_before_and_after_parent_recovery() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let out = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = project(&h, s);
    let a = &st.projects[0].id;
    let st = h
        .hub_project_link_folder_path(s, a, root.path(), None)
        .unwrap();
    let folder = &at(&st, a).folders[0].id;
    let st = edit(
        &h,
        s,
        &st,
        "child",
        json!({"op":"create","name":"乙","parentId":a}),
    )
    .unwrap();
    let b = created(&st);
    let (dir, doc) = package(&h, s, out.path());
    h.project_remove(s, a, write_guard(&st, "remove")).unwrap();
    let snap = h.hub_backup_create(s, None).unwrap();
    let still_parked = h.hub_backup_restore(s, &snap.id).unwrap();
    assert!(at(&still_parked, &b).details.parent_id.is_none());
    let active = h
        .hub_project_restore(s, a, write_guard(&still_parked, "restore"))
        .unwrap();
    assert_eq!(at(&active, &b).details.parent_id.as_ref(), Some(a));
    assert_eq!(at(&active, a).folders[0].status, "available");
    let restored = h.hub_backup_restore(s, &snap.id).unwrap();
    assert!(restored.removed_projects.is_empty());
    assert!(restored.projects.iter().all(|p| &p.id != a));
    assert!(at(&restored, &b).details.parent_id.is_none());
    assert!(!h
        .load_private_paths(&restored.space_id)
        .unwrap()
        .contains_key(folder));
    let imported = from_package(&h, s, &dir, &doc).unwrap();
    assert_eq!(at(&imported, a).folders[0].status, "offline");
}
