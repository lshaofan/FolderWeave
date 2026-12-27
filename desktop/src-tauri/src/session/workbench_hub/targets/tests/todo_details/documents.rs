//! 从真实导出件和本地快照改造输入。包的完整性校验成功后仍须做业务校验。
use super::*;

fn documents(backup: bool) {
    let (home, out) = (tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let state = edit(
        &h,
        s,
        &h.hub_state_read(s).unwrap(),
        "make",
        json!({"title":"现有任务","kind":"task","priority":"urgent","startDate":"2028-02-28","dueDate":"2028-02-29","weight":10000,"progress":70}),
    );
    let original = h.hub_state_path(&state.space_id);
    let bytes = fs::read(&original).unwrap();
    let snap = h.hub_backup_create(s, None).unwrap();
    let backups = h.hub_backups_dir(&state.space_id);
    let snapshot = fs::read_dir(&backups)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    h.hub_package_export_to(s, out.path(), &Default::default())
        .unwrap();
    let dir = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let manifest = dir.join("folderweave-package.json");
    let path = if backup {
        snapshot
    } else {
        dir.join("data.json")
    };
    let doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let load = |todo: Value| {
        let mut next = doc.clone();
        let state = if backup {
            &mut next["state"]
        } else {
            &mut next
        };
        state["todos"][0] = todo;
        let data = serde_json::to_vec(&next).unwrap();
        fs::write(&path, &data).unwrap();
        if backup {
            h.hub_backup_restore(s, &snap.id)
        } else {
            let mut meta: HubPackageManifest =
                serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
            meta.data_sha256 = weave_app::sha256_hex(&data);
            fs::write(&manifest, serde_json::to_vec(&meta).unwrap()).unwrap();
            h.hub_package_import_from(s, &dir, None).map(|r| r.state)
        }
    };
    let mut incoming = json!(state.todos[0]);
    incoming["title"] = json!("更新任务");
    incoming["updatedAt"] = json!(state.todos[0].updated_at + 1);
    for (key, bad) in [
        ("startDate", json!("2028-03-01")),
        ("dueDate", json!("2027-02-29")),
        ("startDate", json!("2028-02-30")),
        ("startDate", json!("2028-+2-28")),
        ("weight", json!(0)),
        ("weight", json!(10001)),
        ("weightExcluded", json!(true)),
        ("dependencies", json!(["missing"])),
        ("milestone", json!(true)),
        ("progress", json!(101)),
        ("kind", json!("schedule")),
        ("priority", json!("critical")),
        ("title", json!("  ")),
        ("id", json!("")),
        (
            "subtasks",
            json!([{"id":"a","title":"甲"},{"id":"b/c","title":"乙"}]),
        ),
        (
            "subtasks",
            json!([{"id":"a","title":"甲"},{"id":"b","title":"  "}]),
        ),
        ("subtasks", json!([{"id":"b".repeat(161),"title":"乙"}])),
        ("subtasks", json!([{"id":"b","title":"乙\n丙"}])),
    ] {
        let mut item = incoming.clone();
        item[key] = bad.clone();
        let expected = if backup {
            "INVALID_INPUT"
        } else {
            "CORRUPTED_PACKAGE"
        };
        assert!(
            matches!(load(item), Err(Error::Query {code}) if code == expected),
            "unexpected result for {key}={bad}"
        );
        assert_eq!(fs::read(&original).unwrap(), bytes);
        assert_eq!(fs::read_dir(&backups).unwrap().count(), 1);
    }
    let accepted = load(incoming.clone()).unwrap();
    assert_eq!(accepted.todos[0].title, "更新任务");
    assert_eq!(accepted.todos[0].weight, 10000);
    for key in [
        "startDate",
        "dueDate",
        "weight",
        "priority",
        "kind",
        "attachments",
        "assigneeContactId",
    ] {
        incoming.as_object_mut().unwrap().remove(key);
    }
    incoming["subtasks"] = json!([
        {"id":"b".repeat(160),"title":"甲"},
        {"title":"乙"},
        {"id":"b".repeat(160),"title":"丙"}
    ]);
    for (done, progress) in [(true, 30), (false, 100)] {
        incoming["updatedAt"] = json!(incoming["updatedAt"].as_u64().unwrap() + 1);
        incoming["completed"] = json!(done);
        incoming["progress"] = json!(progress);
        let legacy = load(incoming.clone()).unwrap();
        let row = &legacy.todos[0];
        assert_eq!((row.completed, row.progress), (done, progress));
        assert_eq!(row.weight, 1);
        assert_eq!(row.priority, "medium");
        assert_eq!(row.kind, "todo");
    }
    let recovered = h.hub_state_read(s).unwrap();
    let row = &recovered.todos[0];
    let mut items = row.subtasks.clone();
    assert_eq!(items[0].id, "b".repeat(160));
    assert_eq!(
        items
            .iter()
            .map(|item| &item.id)
            .collect::<BTreeSet<_>>()
            .len(),
        3
    );
    assert!(items.iter().all(|item| !item.id.is_empty()));
    items[1].done = true;
    let edited = edit(
        &h,
        s,
        &recovered,
        "toggle",
        json!({"id": row.id,"subtasks":items}),
    );
    assert_eq!(edited.todos[0].subtasks, items);
}

#[test]
fn backup_rechecks_task_fields_before_replacing_live_state() {
    documents(true);
}
#[test]
fn checksummed_package_rechecks_task_fields_before_merging() {
    documents(false);
}

#[test]
fn conversion_without_guard_cannot_use_the_new_content() {
    let home = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let state = host.hub_state_read(s).unwrap();
    let note = host
        .hub_note_upsert(
            s,
            from_value(json!({"content":"第一版"})).unwrap(),
            write_guard(&state, "note"),
        )
        .unwrap();
    let id = &note.notes[0].id;
    let changed = host
        .hub_note_upsert(
            s,
            from_value(json!({"id":id,"content":"另窗变更"})).unwrap(),
            write_guard(&note, "edit"),
        )
        .unwrap();
    for guard in [None, Some(write_guard(&note, "old"))] {
        let conversion = host.hub_note_to_todo(s, id, None, None, None, guard);
        assert!(matches!(
            conversion,
            Err(Error::Workspace(WorkspaceError::StaleRevision))
        ));
        assert_eq!(host.hub_state_read(s).unwrap().revision, changed.revision);
        assert!(host.hub_state_read(s).unwrap().todos.is_empty());
    }
    let converted = host
        .hub_note_to_todo(
            s,
            id,
            None,
            None,
            None,
            Some(write_guard(&changed, "latest")),
        )
        .unwrap();
    assert_eq!(converted.todos[0].title, "另窗变更");
}

#[test]
fn backup_checks_private_attachment_set_and_keeps_unbound_targets_offline() {
    let (home, root, other_root) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    events::new_file(root.path().join("合同.txt"), b"original");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let other = link(&h, s, other_root.path());
    let q = link(&h, s, root.path());
    let proof = file(&h, s, &q, "合同.txt");
    let saved = edit(
        &h,
        s,
        &h.hub_state_read(s).unwrap(),
        "make",
        json!({"title":"附件核对","projectId":q.project_id,"attachments":[proof]}),
    );
    let attachment = json!(saved.todos[0].attachments[0]);
    let current = h
        .hub_project_unlink_folder(s, &q.project_id, &q.folder_id)
        .unwrap();
    let original = h.hub_state_path(&q.space_id);
    let bytes = fs::read(&original).unwrap();
    let snap = h.hub_backup_create(s, None).unwrap();
    let backups = h.hub_backups_dir(&q.space_id);
    let path = fs::read_dir(&backups)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let load = |items: Value| {
        let mut next = doc.clone();
        next["state"]["todos"][0]["attachments"] = items;
        fs::write(&path, serde_json::to_vec(&next).unwrap()).unwrap();
        h.hub_backup_restore(s, &snap.id)
    };
    let reject = |items: Value| {
        assert!(matches!(
            load(items),
            Err(Error::Query {
                code: "INVALID_INPUT"
            })
        ));
        assert_eq!(fs::read(&original).unwrap(), bytes);
    };
    let mut many = vec![attachment.clone()];
    for i in 1..34 {
        let mut extra = attachment.clone();
        extra["stableId"] = json!(format!("{i:064x}"));
        many.push(extra);
    }
    reject(json!(many));
    many.pop();
    reject(json!(many));
    many.pop();
    reject(json!([attachment, attachment]));
    for (field, bad) in [
        ("spaceId", "foreign"),
        ("projectId", &other.project_id),
        ("kind", "folder"),
        ("folderId", ""),
        ("folderId", &other.folder_id),
        ("stableId", "short"),
        ("stableId", &"z".repeat(64)),
    ] {
        let mut bad_item = attachment.clone();
        bad_item[field] = json!(bad);
        reject(json!([bad_item]));
    }
    let restored = load(json!(many)).unwrap();
    assert_eq!(restored.todos[0].attachments.len(), 32);
    assert_eq!(
        restored.todos[0].attachments[0],
        current.todos[0].attachments[0]
    );
    let reduced = edit(
        &h,
        s,
        &restored,
        "reduce",
        json!({"id":saved.todos[0].id,"attachments":[attachment]}),
    );
    assert_eq!(reduced.todos[0].attachments, saved.todos[0].attachments);
    assert!(reduced
        .projects
        .iter()
        .find(|p| p.id == q.project_id)
        .unwrap()
        .folders
        .is_empty());
}
