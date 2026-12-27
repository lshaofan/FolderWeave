use super::*;

#[test]
fn milestone_and_task_fall_back_to_the_only_date_including_direct_calendar_edits() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (st, _, [a, b, _]) = make(&h, s);
    let plan = |due: &str, milestone: bool| {
        preview(
            &h,
            s,
            &st,
            json!([
                {"kind":"todo","id":a,"dueDate":"2028-03-01"},
                {"kind":"todo","id":b,"dependencies":[a],"milestone":milestone,"dueDate":due}
            ]),
        )
        .unwrap()
    };
    for milestone in [true, false] {
        let rejected = plan("2028-02-28", milestone);
        assert_eq!(
            rejected["conflicts"],
            json!([{
                "predecessorId":a,"successorId":b,"predecessorDueDate":"2028-03-01","successorStartDate":"2028-02-28","delayDays":2
            }])
        );
        assert!(matches!(
            apply(&h, s, &st, "no", &rejected),
            Err(Error::Query {
                code: "SCHEDULE_CONFLICT"
            })
        ));
    }
    let ready = plan("2028-03-01", true);
    assert_eq!(ready["conflicts"], json!([]));
    let saved = apply(&h, s, &st, "same", &ready).unwrap();
    for change in [
        json!({"id":a,"dueDate":"2028-03-02"}),
        json!({"id":b,"dueDate":"2028-02-29"}),
    ] {
        assert!(matches!(
            update(&h, s, &saved, "calendar", change),
            Err(Error::Query {
                code: "SCHEDULE_CONFLICT"
            })
        ));
    }
    assert_eq!(h.hub_state_read(s).unwrap().revision, saved.revision);
}

#[test]
fn legacy_import_preserves_unknown_edges_and_milestones_but_respects_explicit_removal() {
    let home = tempdir().unwrap();
    let out = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (st, _, [a, b, c]) = scheduled(&h, s);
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
    let mut doc: Value = serde_json::from_slice(&fs::read(&data).unwrap()).unwrap();
    let import = |doc: &Value| {
        let raw = serde_json::to_vec(doc).unwrap();
        fs::write(&data, &raw).unwrap();
        let mut meta: HubPackageManifest =
            serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
        meta.data_sha256 = weave_app::sha256_hex(&raw);
        fs::write(&manifest, serde_json::to_vec(&meta).unwrap()).unwrap();
        h.hub_package_import_from(s, &dir, None).map(|r| r.state)
    };
    let row = |doc: &Value, id: &str| {
        doc["todos"]
            .as_array()
            .unwrap()
            .iter()
            .position(|t| t["id"] == id)
            .unwrap()
    };
    let ai = row(&doc, &a);
    let ci = row(&doc, &c);
    for t in doc["todos"].as_array_mut().unwrap() {
        t["updatedAt"] = json!(t["updatedAt"].as_u64().unwrap() + 100);
        t.as_object_mut().unwrap().remove("dependencies");
        t.as_object_mut().unwrap().remove("milestone");
    }
    doc["todos"][ci]["title"] = json!("验收改");
    let merged = import(&doc).unwrap();
    assert_eq!(get(&merged, &c).title, "验收改");
    assert_eq!(
        get(&merged, &c).dependencies.as_slice(),
        std::slice::from_ref(&b)
    );
    assert!(get(&merged, &c).milestone);
    assert_eq!(
        get(&merged, &b).dependencies.as_slice(),
        std::slice::from_ref(&a)
    );
    let mut cycle = doc.clone();
    cycle["todos"][ai]["dependencies"] = json!([c]);
    cycle["todos"][ai]["updatedAt"] = json!(get(&merged, &a).updated_at + 100);
    assert!(import(&cycle).is_err());
    assert_eq!(h.hub_state_read(s).unwrap().revision, merged.revision);
    doc["todos"][ci]["dependencies"] = json!([]);
    doc["todos"][ci]["updatedAt"] = json!(get(&merged, &c).updated_at + 100);
    let cleared = import(&doc).unwrap();
    assert!(get(&cleared, &c).dependencies.is_empty() && get(&cleared, &c).milestone);
    doc["todos"][ci]["milestone"] = json!(false);
    doc["todos"][ci]["updatedAt"] = json!(get(&cleared, &c).updated_at + 100);
    let last = import(&doc).unwrap();
    assert!(!get(&last, &c).milestone);
    assert_eq!(last.revision, st.revision + 3);
}

#[test]
fn parked_dates_identify_only_recoverable_edges_and_missing_milestones_until_fixed() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (st, p, [a, b, c]) = scheduled(&h, s);
    let st = h.project_remove(s, &p, write_guard(&st, "remove")).unwrap();
    let st = update(&h, s, &st, "move", json!({"id":a,"dueDate":"2028-03-02"})).unwrap();
    let st = update(
        &h,
        s,
        &st,
        "clear",
        json!({"id":c,"startDate":null,"dueDate":null}),
    )
    .unwrap();
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let current = h.hub_state_read(s).unwrap();
    assert_eq!(current.revision, st.revision);
    let summary = &json!(&current.removed_projects)[0];
    assert_eq!(
        summary["scheduleConflicts"],
        json!([{"predecessorId":a,"successorId":b,"predecessorDueDate":"2028-03-02","successorStartDate":"2028-02-29","delayDays":2}])
    );
    assert_eq!(summary["missingMilestoneTodoIds"], json!([c]));
    assert!(!summary.to_string().contains("验收"));
    let restore = |st: &HubState| h.hub_project_restore(s, &p, write_guard(st, "restore"));
    assert!(matches!(
        restore(&current),
        Err(Error::Query {
            code: "SCHEDULE_CONFLICT"
        })
    ));
    let moved = update(
        &h,
        s,
        &current,
        "fix",
        json!({"id":b,"startDate":"2028-03-02"}),
    )
    .unwrap();
    assert!(json!(moved.removed_projects)[0]
        .get("scheduleConflicts")
        .is_none());
    assert!(matches!(
        restore(&moved),
        Err(Error::Query {
            code: "SCHEDULE_CONFLICT"
        })
    ));
    let fixed = update(
        &h,
        s,
        &moved,
        "fix-milestone",
        json!({"id":c,"dueDate":"2028-03-03"}),
    )
    .unwrap();
    assert!(json!(fixed.removed_projects)[0]
        .get("missingMilestoneTodoIds")
        .is_none());
    let restored = restore(&fixed).unwrap();
    assert!(get(&restored, &c).milestone);
    assert_eq!(get(&restored, &c).dependencies, [b]);
}
#[test]
fn changed_assignment_never_projects_the_former_date_or_revives_old_dependencies() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (st, p, [a, b, c]) = scheduled(&h, s);
    let st = h.project_remove(s, &p, write_guard(&st, "remove")).unwrap();
    let st = update(&h, s, &st, "move", json!({"id":a,"dueDate":"2028-03-02"})).unwrap();
    let st = update(&h, s, &st, "clear", json!({"id":c,"dueDate":null})).unwrap();
    let st = h
        .hub_todo_delete(s, &c, write_guard(&st, "delete"))
        .unwrap();
    let st = update(
        &h,
        s,
        &st,
        "same-title",
        json!({"kind":"task","title":"验收"}),
    )
    .unwrap();
    assert!(json!(&st.removed_projects)[0]
        .get("missingMilestoneTodoIds")
        .is_none());
    let st = h
        .hub_project_create(s, from_value(json!({"name":"其他"})).unwrap())
        .unwrap();
    let st = update(
        &h,
        s,
        &st,
        "move-to-another",
        json!({"id":a,"projectId":st.projects[0].id}),
    )
    .unwrap();
    assert!(json!(&st.removed_projects)[0]
        .get("scheduleConflicts")
        .is_none());
    let st = h
        .hub_project_restore(s, &p, write_guard(&st, "restore"))
        .unwrap();
    assert!(get(&st, &b).dependencies.is_empty());
    assert!(!st.todos.iter().any(|t| t.milestone));
}

#[test]
fn existing_due_only_conflicts_remain_locatable_and_can_be_repaired_independently() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (_, _, [a, b, c]) = make(&h, s);
    let st = h
        .hub_project_create(s, from_value(json!({"name":"乙"})).unwrap())
        .unwrap();
    let other = &st.projects[1].id;
    let st = update(
        &h,
        s,
        &st,
        "second",
        json!({"title":"第二前置","kind":"task","projectId":other}),
    )
    .unwrap();
    let st = update(
        &h,
        s,
        &st,
        "second-successor",
        json!({"title":"第二后继","kind":"task","projectId":other}),
    )
    .unwrap();
    let e = &st.todos.iter().find(|t| t.title == "第二前置").unwrap().id;
    let f = &st.todos.iter().find(|t| t.title == "第二后继").unwrap().id;
    let path = h.hub_state_path(&st.space_id);
    let mut doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for t in doc["todos"].as_array_mut().unwrap() {
        if t["id"] == a || t["id"] == *e {
            t["dueDate"] = json!("2028-03-01");
        }
        if t["id"] == b || t["id"] == *f {
            t["dependencies"] = if t["id"] == b { json!([a]) } else { json!([e]) };
            t["dueDate"] = json!("2028-02-29");
        }
    }
    atomic_write_json(&path, &doc).unwrap();
    let loaded = h.hub_state_read(s).unwrap();
    assert_eq!(
        json!(loaded)["scheduleConflicts"].as_array().unwrap().len(),
        2
    );
    let edit = update(&h, s, &loaded, "edit", json!({"id":c,"title":"无关改动"})).unwrap();
    let ready = preview(
        &h,
        s,
        &edit,
        json!([{"kind":"todo","id":b,"dueDate":"2028-03-01"}]),
    )
    .unwrap();
    assert_eq!(ready["conflicts"], json!([]));
    let first = apply(&h, s, &edit, "fix", &ready).unwrap();
    assert_eq!(json!(first)["scheduleConflicts"][0]["successorId"], *f);
    assert!(update(
        &h,
        s,
        &first,
        "regression",
        json!({"id":b,"dueDate":"2028-02-29"})
    )
    .is_err());
    let done = update(
        &h,
        s,
        &first,
        "fix-other",
        json!({"id":f,"dueDate":"2028-03-01"}),
    )
    .unwrap();
    assert!(json!(done).get("scheduleConflicts").is_none());
    assert_eq!(done, h.hub_state_read(s).unwrap());
}

#[test]
fn legacy_conflicts_must_be_fixed_before_creating_backups_and_exchange_packages() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let source = tempdir().unwrap();
    h.hub_package_export_to(s, source.path(), &Default::default())
        .unwrap();
    let pkg = fs::read_dir(source.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let (st, _, [a, b, _]) = make(&h, s);
    let path = h.hub_state_path(&st.space_id);
    let mut doc = json!(st);
    for t in doc["todos"].as_array_mut().unwrap() {
        if t["id"] == a {
            t["dueDate"] = json!("2028-03-01");
        }
        if t["id"] == b {
            t["dependencies"] = json!([a]);
            t["dueDate"] = json!("2028-02-29");
        }
    }
    atomic_write_json(&path, &doc).unwrap();
    let dest = tempdir().unwrap();
    let backup = h.hub_backup_create(s, None);
    let export = h.hub_package_export_to(s, dest.path(), &Default::default());
    let import = h.hub_package_import_from(s, &pkg, None);
    assert_eq!([backup.is_ok(), export.is_ok(), import.is_ok()], [false; 3]);
    for err in [backup.err(), export.err(), import.err()] {
        assert!(matches!(
            err,
            Some(Error::Query {
                code: "SCHEDULE_CONFLICT"
            })
        ));
    }
    assert!(fs::read_dir(dest.path()).unwrap().next().is_none());
    let current = h.hub_state_read(s).unwrap();
    assert!(current.backups.is_empty());
    assert_eq!(current.revision, st.revision);
    update(
        &h,
        s,
        &current,
        "fix",
        json!({"id":b,"dueDate":"2028-03-01"}),
    )
    .unwrap();
    let record = h.hub_backup_create(s, None).unwrap();
    h.hub_backup_restore(s, &record.id).unwrap();
    h.hub_package_export_to(s, dest.path(), &Default::default())
        .unwrap();
    h.hub_package_import_from(s, &pkg, None).unwrap();
}
