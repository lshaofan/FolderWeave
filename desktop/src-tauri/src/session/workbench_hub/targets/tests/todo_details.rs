//! 工作台详情使用真实持久化和 IPC 的 camelCase 补丁，绝不触及系统通讯录。
use super::*;
use crate::session::workbench_hub::tests::write_guard;
use serde_json::{from_value, json, Value};

fn edit(h: &Desktop, s: &str, state: &HubState, op: &str, input: Value) -> HubState {
    let body: HubTodoUpsertInput = from_value(input).unwrap();
    let guard = write_guard(state, op);
    let saved = h.hub_todo_upsert(s, body.clone(), guard.clone()).unwrap();
    let retry = h.hub_todo_upsert(s, body, guard).unwrap();
    assert_eq!(saved.revision, retry.revision);
    assert_eq!(saved.todos, retry.todos);
    assert_eq!(saved.todos.len(), 1);
    saved
}

fn contact(h: &Desktop, s: &str) -> HubState {
    let state = h.hub_state_read(s).unwrap();
    h.hub_contact_upsert(
        s,
        from_value(json!({"name":"测试联系人","email":"hidden@example.invalid"})).unwrap(),
        write_guard(&state, "contact"),
    )
    .unwrap()
}

fn file(h: &Desktop, s: &str, q: &HubTargetQuery, name: &str) -> Value {
    let target = h
        .hub_target_resolve(
            s,
            HubTargetQuery {
                selector: Selector::Entry {
                    rel_path: vec![name.into()],
                },
                ..q.clone()
            },
        )
        .unwrap();
    json!({"spaceId":q.space_id,"projectId":q.project_id,"folderId":q.folder_id,"kind":"file","stableId":target.stable_id,"catalogRevision":target.catalog_revision})
}

fn count(h: &Desktop, s: &str, q: &HubTargetQuery, state: &HubState, expected: usize) {
    let result = h.hub_todo_targets(s,from_value(json!({"spaceId":q.space_id,"projectId":q.project_id,"folderId":q.folder_id,"expectedRevision":state.revision})).unwrap()).unwrap();
    assert_eq!(result.entries.len(), 1);
    assert_eq!(result.entries[0].todo_ids, [state.todos[0].id.clone()]);
    assert_eq!(result.entries[0].open_count, expected);
}

#[test]
fn upgrade_reopen_and_retry_keep_identity_assignment_and_subtasks() {
    let (home, root) = (tempdir().unwrap(), tempdir().unwrap());
    events::new_file(root.path().join("合同.txt"), b"original");
    events::new_file(root.path().join("附件.txt"), b"attachment");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let mut q = link(&h, s, root.path());
    let state = contact(&h, s);
    q.expected_revision = state.revision;
    let who = &state.contacts[0].id;
    let target = file(&h, s, &q, "合同.txt");
    let attachment = file(&h, s, &q, "附件.txt");
    let made = edit(
        &h,
        s,
        &state,
        "create",
        json!({"projectId":q.project_id,"title":"核对项目附件","priority":"high","dueDate":"2028-02-29","target":target,"attachments":[attachment]}),
    );
    count(&h, s, &q, &made, 1);
    let id = &made.todos[0].id;
    let mut subs = json!([{"id":"review","title":"逐项核对","done":false},{"id":"signature","title":"签章确认","done":false}]);
    let plan = edit(
        &h,
        s,
        &made,
        "plan",
        json!({"id":id,"subtasks":subs,"startDate":"2028-02-21","assigneeContactId":who}),
    );
    subs[0]["done"] = json!(true);
    let checked = edit(&h, s, &plan, "check", json!({"id":id,"subtasks":subs}));
    let upgraded = edit(
        &h,
        s,
        &checked,
        "upgrade",
        json!({"id":id,"kind":"task","weight":3,"progress":40}),
    );
    count(&h, s, &q, &upgraded, 1);
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let saved = h.hub_state_read(s).unwrap();
    assert_eq!(saved.todos, upgraded.todos);
    let t = json!(&saved.todos[0]);
    assert_eq!(t["assigneeContactId"], who.as_str());
    assert_eq!(t["startDate"], "2028-02-21");
    assert_eq!(t["dueDate"], "2028-02-29");
    assert_eq!(t["weight"], 3);
    assert_eq!(t["progress"], 40);
    assert_eq!(t["subtasks"], subs);
    assert_eq!(t["id"], id.as_str());
    assert_eq!(t["target"]["stableId"], target["stableId"]);
    assert_eq!(t["attachments"][0]["stableId"], attachment["stableId"]);
    assert!(!t.to_string().contains("catalogRevision"));
    let done = edit(&h, s, &saved, "finish", json!({"id":id,"completed":true}));
    count(&h, s, &q, &done, 0);
    assert_eq!(done.todos[0].progress, 100);
    let again = edit(&h, s, &done, "again", json!({"id":id,"completed":false}));
    assert_eq!(again.todos[0].progress, 0);
    assert!(again.todos[0].completed_at.is_none());
    count(&h, s, &q, &again, 1);
    let reset = edit(
        &h,
        s,
        &again,
        "clear",
        json!({"id":id,"startDate":null,"dueDate":null,"assigneeContactId":null,"progress":60}),
    );
    let cleared = json!(&reset.todos[0]);
    for field in ["startDate", "dueDate", "assigneeContactId"] {
        assert!(cleared[field].is_null());
    }
    assert_eq!(cleared["progress"], 60);
}

#[test]
fn note_conversion_validates_dates_replays_and_severs_removed_sources() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let make = || {
        h.hub_note_upsert(
            s,
            HubNoteUpsertInput {
                content: Some("核对便笺".into()),
                ..Default::default()
            },
            write_guard(&h.hub_state_read(s).unwrap(), &Uuid::new_v4().to_string()),
        )
        .unwrap()
    };
    let note = make();
    let nid = note.notes[0].id.as_str();
    assert!(h
        .hub_note_to_todo(
            s,
            nid,
            None,
            Some("2027-02-29"),
            Some("high"),
            Some(write_guard(&note, "bad-date"))
        )
        .is_err());
    assert_eq!(h.hub_state_read(s).unwrap().revision, note.revision);
    assert!(h
        .hub_note_to_todo(
            s,
            nid,
            Some("unknown"),
            None,
            None,
            Some(write_guard(&note, "bad-project"))
        )
        .is_err());
    let convert = || {
        h.hub_note_to_todo(
            s,
            nid,
            None,
            Some("2028-02-29"),
            Some("high"),
            Some(write_guard(&note, "convert")),
        )
        .unwrap()
    };
    let made = convert();
    assert_eq!(made.todos, convert().todos);
    let id = &made.todos[0].id;
    let now = h.hub_state_read(s).unwrap();
    let upgraded = edit(&h, s, &now, "upgrade", json!({"id":id,"kind":"task"}));
    assert_eq!(upgraded.todos[0].source_note_id.as_deref(), Some(nid));
    assert_eq!(upgraded.notes[0].converted_todo_id.as_ref(), Some(id));
    h.hub_note_delete(s, nid, write_guard(&upgraded, "delete"))
        .unwrap();
    let fresh = make();
    assert!(fresh.todos[0].source_note_id.is_none());
    assert!(fresh.notes[0].converted_todo_id.is_none());
}

#[test]
fn subtask_changes_are_durable_private_events_even_during_upgrade() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let made = edit(
        &h,
        s,
        &h.hub_state_read(s).unwrap(),
        "make",
        json!({"title":"核对合同","subtasks":[{"id":"a","title":"项目内容"}]}),
    );
    let id = &made.todos[0].id;
    let updated = edit(
        &h,
        s,
        &made,
        "upgrade",
        json!({"id":id,"kind":"task","subtasks":[{"id":"a","title":"项目内容","done":true}]}),
    );
    let event = json!(updated.activities["upgrade"]);
    assert_eq!(event["reason"], "todo.upgraded");
    assert_eq!(
        event["subtaskChanges"],
        json!([{"id":"a","action":"completed"}])
    );
    assert!(!event.to_string().contains("项目内容"));
}

#[test]
fn invalid_fields_and_stale_dates_or_contacts_do_not_write() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let state = contact(&h, s);
    let contact = &state.contacts[0].id;
    let task = edit(
        &h,
        s,
        &state,
        "task",
        json!({"title":"交付","kind":"task","startDate":"2000-02-29","dueDate":"2000-03-02","assigneeContactId":contact}),
    );
    let id = &task.todos[0].id;
    let path = h.hub_state_path(&state.space_id);
    let before = fs::read(&path).unwrap();
    let bad = |mut patch: Value| {
        patch["id"] = json!(id);
        assert!(
            h.hub_todo_upsert(
                s,
                from_value(patch.clone()).unwrap(),
                write_guard(&task, "bad")
            )
            .is_err(),
            "{patch}"
        );
        assert_eq!(fs::read(&path).unwrap(), before);
    };
    for date in [
        "1900-02-29",
        "2100-02-29",
        "2028-13-04",
        "2028-04-31",
        "2028-01-00",
        "2028-1-12",
        "2028-+1-12",
        "2028-正-1",
        "2000-02-28",
        "",
    ] {
        bad(json!({"dueDate":date}));
    }
    for patch in [
        json!({"startDate":"2000-03-03"}),
        json!({"progress":101}),
        json!({"weight":0}),
        json!({"weight":10001}),
        json!({"kind":"todo"}),
        json!({"priority":"super"}),
        json!({"completed":false,"progress":100}),
        json!({"assigneeContactId":"unknown"}),
        json!({"subtasks":[{"id":"dup","title":"a"},{"id":"dup","title":"b"}]}),
        json!({"subtasks":[{"id":"one","title":" "}]}),
    ] {
        bad(patch);
    }
    assert!(matches!(
        h.hub_contact_delete(s, contact, write_guard(&task, "remove")),
        Err(Error::Query {
            code: "CONTACT_IN_USE"
        })
    ));
    let done = edit(&h, s, &task, "done", json!({"id":id,"progress":100}));
    assert!(done.todos[0].completed && done.todos[0].completed_at.is_some());
    let open = edit(
        &h,
        s,
        &done,
        "open",
        json!({"id":id,"progress":30,"assigneeContactId":null}),
    );
    assert!(!open.todos[0].completed && open.todos[0].completed_at.is_none());
    h.hub_contact_delete(s, contact, write_guard(&open, "remove"))
        .unwrap();
}

#[test]
fn detail_is_revision_scoped_private_and_ordered_after_restart() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let made = edit(
        &h,
        s,
        &h.hub_state_read(s).unwrap(),
        "make",
        json!({"title":"待办正文","subtasks":[{"id":"a","title":"子项正文"}]}),
    );
    let id = &made.todos[0].id;
    let upgraded = edit(
        &h,
        s,
        &made,
        "upgrade",
        json!({"id":id,"kind":"task","subtasks":[{"id":"a","title":"子项正文","done":true}]}),
    );
    let renamed = edit(
        &h,
        s,
        &upgraded,
        "rename",
        json!({"id":id,"subtasks":[{"id":"a","title":"另一标题","done":false}]}),
    );
    let saved = edit(&h, s, &renamed, "remove", json!({"id":id,"subtasks":[]}));
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let request = |space: &str, rev: u64, item: &str| {
        h.hub_todo_detail(
            s,
            from_value(json!({"spaceId":space,"expectedRevision":rev,"todoId":item})).unwrap(),
        )
    };
    assert!(request("other", saved.revision, id).is_err());
    assert!(request(&saved.space_id, saved.revision - 1, id).is_err());
    assert!(request(&saved.space_id, saved.revision, "other").is_err());
    let dto = json!(request(&saved.space_id, saved.revision, id).unwrap());
    assert_eq!(dto["todoId"], id.as_str());
    assert_eq!(dto["revision"], saved.revision);
    let rows = dto["history"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    assert_eq!(
        rows[0]["subtaskChanges"],
        json!([{"id":"a","action":"removed"}])
    );
    assert_eq!(
        rows[1]["subtaskChanges"],
        json!([{"id":"a","action":"renamed"},{"id":"a","action":"reopened"}])
    );
    assert_eq!(rows[2]["reason"], "todo.upgraded");
    assert_eq!(rows[3]["reason"], "todo.created");
    assert_eq!(
        rows[3]["subtaskChanges"],
        json!([{"id":"a","action":"added"}])
    );
    assert!(rows.iter().all(|r| r["at"].as_u64().unwrap() > 0));
    assert!(!dto.to_string().contains("正文"));
}

#[test]
fn attachments_require_current_identity_and_cannot_follow_a_project_switch() {
    let (home, root) = (tempdir().unwrap(), tempdir().unwrap());
    events::new_file(root.path().join("合同.txt"), b"original");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = link(&h, s, root.path());
    let file = file(&h, s, &q, "合同.txt");
    let state = h.hub_state_read(s).unwrap();
    let mut proofless = file.clone();
    proofless.as_object_mut().unwrap().remove("catalogRevision");
    let attach = |v: Value| {
        h.hub_todo_upsert(
            s,
            from_value(json!({"title":"核对","projectId":q.project_id,"attachments":[v]})).unwrap(),
            write_guard(&state, "create"),
        )
    };
    assert!(attach(proofless.clone()).is_err());
    for (field, wrong) in [
        ("projectId", "other"),
        ("spaceId", "other"),
        ("kind", "folder"),
        ("stableId", "forged"),
    ] {
        let mut foreign = file.clone();
        foreign[field] = json!(wrong);
        assert!(attach(foreign).is_err());
    }
    let made = attach(file.clone()).unwrap();
    let id = &made.todos[0].id;
    let switched = h
        .hub_project_create(
            s,
            HubProjectCreateInput {
                name: "另一个".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let other = &switched
        .projects
        .iter()
        .find(|p| p.id != q.project_id)
        .unwrap()
        .id;
    let invalid =
        |v: Value| h.hub_todo_upsert(s, from_value(v).unwrap(), write_guard(&switched, "switch"));
    assert!(invalid(json!({"id":id,"projectId":other})).is_err());
    assert!(invalid(json!({"id":id,"projectId":null})).is_err());
    assert!(invalid(json!({"id":id,"attachments":[proofless,proofless]})).is_err());
    events::remove_file(root.path().join("合同.txt"));
    events::new_file(root.path().join("合同.txt"), b"replacement");
    assert!(invalid(json!({"id":id,"attachments":[file]})).is_err());
    let upgraded = edit(
        &h,
        s,
        &switched,
        "upgrade",
        json!({"id":id,"kind":"task","attachments":[proofless]}),
    );
    assert_eq!(upgraded.todos[0].attachments, made.todos[0].attachments);
    assert!(h
        .hub_target_resolve(
            s,
            HubTargetQuery {
                expected_revision: upgraded.revision,
                selector: Selector::Record {
                    stable_id: file["stableId"].as_str().unwrap().into()
                },
                ..q.clone()
            }
        )
        .is_err());
    let deleted = h.hub_project_delete(s, &q.project_id).unwrap();
    assert!(deleted.todos[0].attachments.is_empty() && deleted.todos[0].project_id.is_none());
    assert_eq!(
        fs::read(root.path().join("合同.txt")).unwrap(),
        b"replacement"
    );
}

#[test]
fn legacy_subtasks_gain_stable_distinct_ids_without_a_read_side_write() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let state = h.hub_state_read(s).unwrap();
    let old = json!({"version":1,"spaceId":state.space_id,"todos":[{"id":"legacy","title":"旧待办","subtasks":[{"title":"甲"},{"title":"乙","id":"legacy-0"},{"title":"丙","id":"legacy-0"}]}]});
    let path = h.hub_state_path(&state.space_id);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let bytes = serde_json::to_vec(&old).unwrap();
    fs::write(&path, &bytes).unwrap();
    let read = h.hub_state_read(s).unwrap();
    let items = &read.todos[0].subtasks;
    let ids: BTreeSet<_> = items.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids.len(), 3);
    assert_eq!(items[1].id, "legacy-0");
    assert!(!ids.contains(""));
    assert_eq!(read.todos, h.hub_state_read(s).unwrap().todos);
    assert_eq!(fs::read(&path).unwrap(), bytes);
    let saved = edit(
        &h,
        s,
        &read,
        "upgrade",
        json!({"id":"legacy","kind":"task"}),
    );
    assert_eq!(items, &saved.todos[0].subtasks);
}

#[test]
fn guarded_note_and_private_bindings_survive_import_but_never_cross_from_the_package() {
    let (home, root, exports) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    events::new_file(root.path().join("合同.txt"), b"document");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let mut q = link(&h, s, root.path());
    let people = contact(&h, s);
    let who = &people.contacts[0].id;
    let note = h
        .hub_note_upsert(
            s,
            HubNoteUpsertInput {
                content: Some("转入工作台".into()),
                ..Default::default()
            },
            write_guard(&people, "note"),
        )
        .unwrap();
    let nid = &note.notes[0].id;
    let submit = |due| {
        h.convert_note(
            s,
            nid,
            Some(&q.project_id),
            Some(due),
            None,
            write_guard(&note, "convert"),
        )
    };
    let made = submit("2028-02-29").unwrap();
    assert_eq!(made.revision, submit("2028-02-29").unwrap().revision);
    assert!(matches!(
        submit("2028-02-28"),
        Err(Error::Query {
            code: "OPERATION_CONFLICT"
        })
    ));
    assert!(h
        .convert_note(s, nid, None, None, None, write_guard(&made, "change"))
        .is_err());
    q.expected_revision = made.revision;
    let attachment = file(&h, s, &q, "合同.txt");
    let saved = edit(
        &h,
        s,
        &made,
        "link",
        json!({"id":made.todos[0].id,"kind":"task","assigneeContactId":who,"attachments":[attachment]}),
    );
    h.hub_package_export_to(s, exports.path(), &Default::default())
        .unwrap();
    let dir = fs::read_dir(exports.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let data = dir.join("data.json");
    let manifest = dir.join("folderweave-package.json");
    let json_text = fs::read_to_string(&data).unwrap();
    for secret in [
        who.as_str(),
        attachment["stableId"].as_str().unwrap(),
        "hidden@example.invalid",
        "todo.upgraded",
    ] {
        assert!(!json_text.contains(secret));
    }
    let mut package: HubPackageData = serde_json::from_str(&json_text).unwrap();
    let mut forged = saved.todos[0].clone();
    forged.id = "forged".into();
    package.todos.push(forged);
    package.todos[0].project_id = None;
    package.todos[0].updated_at += 1;
    package.notes[0].converted_todo_id = Some("forged".into());
    package.notes[0].updated_at += 1;
    let encoded = serde_json::to_vec(&package).unwrap();
    let mut doc: HubPackageManifest =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    doc.data_sha256 = weave_app::sha256_hex(&encoded);
    doc.counts = package_counts(&package);
    fs::write(data, encoded).unwrap();
    fs::write(manifest, serde_json::to_vec(&doc).unwrap()).unwrap();
    let imported = h.hub_package_import_from(s, &dir, None).unwrap();
    let local = &imported.state.todos[0];
    assert_eq!(local.assignee_contact_id.as_ref(), Some(who));
    assert_eq!(local.attachments, saved.todos[0].attachments);
    assert_eq!(local.project_id.as_ref(), Some(&q.project_id));
    assert_eq!(local.source_note_id.as_ref(), Some(nid));
    assert_eq!(
        imported.state.notes[0].converted_todo_id.as_ref(),
        Some(&local.id)
    );
    let incoming = &imported.state.todos[1];
    assert!(
        incoming.attachments.is_empty()
            && incoming.assignee_contact_id.is_none()
            && incoming.source_note_id.is_none()
    );
    let restored = h.hub_backup_restore(s, &imported.backup_id).unwrap();
    assert_eq!(restored.todos, saved.todos);
    assert_eq!(restored.activities, saved.activities);
}

#[test]
fn deleted_note_is_never_recreated_by_a_late_blur() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let make = |id| HubNoteUpsertInput {
        id,
        content: Some("原文".into()),
        ..Default::default()
    };
    let initial = h.hub_state_read(s).unwrap();
    let note = h
        .hub_note_upsert(s, make(None), write_guard(&initial, "new"))
        .unwrap();
    assert_eq!(
        note.revision,
        h.hub_note_upsert(s, make(None), write_guard(&initial, "new"))
            .unwrap()
            .revision
    );
    let id = &note.notes[0].id;
    let save = |state: &HubState, op: &str| {
        h.hub_note_upsert(s, make(Some(id.clone())), write_guard(state, op))
    };
    let updated = h
        .hub_note_upsert(
            s,
            HubNoteUpsertInput {
                id: Some(id.clone()),
                content: Some("新内容".into()),
                ..Default::default()
            },
            write_guard(&note, "save"),
        )
        .unwrap();
    assert!(matches!(
        save(&note, "late"),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    assert!(h
        .hub_note_delete(s, id, write_guard(&note, "old-delete"))
        .is_err());
    assert!(h
        .convert_note(s, id, None, None, None, write_guard(&note, "stale"))
        .is_err());
    let converted = h
        .convert_note(s, id, None, None, None, write_guard(&updated, "convert"))
        .unwrap();
    assert_eq!(converted.todos[0].title, "新内容");
    let deleted = h
        .hub_note_delete(s, id, write_guard(&converted, "delete"))
        .unwrap();
    assert_eq!(
        deleted.revision,
        h.hub_note_delete(s, id, write_guard(&converted, "delete"))
            .unwrap()
            .revision
    );
    assert!(matches!(
        save(&deleted, "late"),
        Err(Error::Query { code: "NOT_FOUND" })
    ));
    assert_eq!(h.hub_state_read(s).unwrap().revision, deleted.revision);
}

#[test]
fn legacy_inconsistent_progress_does_not_change_completion_on_upgrade() {
    for (done, old) in [(false, 100), (true, 40)] {
        for explicit in [false, true] {
            let (home, root) = (tempdir().unwrap(), tempdir().unwrap());
            events::new_file(root.path().join("合同.txt"), b"file");
            let h = Desktop::new(home.path().into());
            let s = &h.current().unwrap().session;
            let q = link(&h, s, root.path());
            let target = file(&h, s, &q, "合同.txt");
            let mut state = edit(
                &h,
                s,
                &h.hub_state_read(s).unwrap(),
                "make",
                json!({"title":"旧件","target":target,"projectId":q.project_id,"completed":done}),
            );
            state.todos[0].progress = old;
            h.persist_hub_state(&mut state).unwrap();
            let mut patch = json!({"kind":"task","id":state.todos[0].id});
            if explicit {
                patch["progress"] = json!(old);
            }
            let upgraded = edit(&h, s, &state, "upgrade", patch);
            assert_eq!(upgraded.todos[0].completed, done);
            assert_eq!(upgraded.todos[0].progress, if done { 100 } else { 0 });
            count(&h, s, &q, &upgraded, usize::from(!done));
            let manual = edit(
                &h,
                s,
                &upgraded,
                "manual",
                json!({"id":state.todos[0].id,"progress":60}),
            );
            assert!(!manual.todos[0].completed);
            assert_eq!(manual.todos[0].progress, 60);
        }
    }
}

fn upgraded_source(
    h: &Desktop,
    s: &str,
    root: &Path,
    other: &Path,
) -> (HubTargetQuery, HubState, Value, Value) {
    events::new_file(root.join("合同.txt"), b"file");
    let mut q = link(h, s, root);
    let old = file(h, s, &q, "合同.txt");
    let state = edit(
        h,
        s,
        &h.hub_state_read(s).unwrap(),
        "make",
        json!({"title":"旧编号","target":old,"attachments":[old],"projectId":q.project_id}),
    );
    q.expected_revision = state.revision;
    collection::tests::bind_from_second_workspace(other, root);
    let current = file(h, s, &q, "合同.txt");
    assert_ne!(old["stableId"], current["stableId"]);
    (q, state, old, current)
}

#[test]
fn upgraded_record_aliases_share_one_badge_and_resolve_the_original() {
    let (home, root, other) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (q, state, old, current) = upgraded_source(&h, s, root.path(), other.path());
    count(&h, s, &q, &state, 1);
    let query = record(&q, &h.hub_target_resolve(s, q.clone()).unwrap());
    let old_record = HubTargetQuery {
        selector: Selector::Record {
            stable_id: old["stableId"].as_str().unwrap().into(),
        },
        ..query
    };
    let located = json!(h.hub_target_resolve(s, old_record.clone()).unwrap());
    assert_eq!(located["stableId"], old["stableId"]);
    assert_eq!(located["currentStableId"], current["stableId"]);
    let add = |state: &HubState, input: Value, op: &str| {
        h.hub_todo_upsert(s, from_value(input).unwrap(), write_guard(state, op))
            .unwrap()
    };
    let two = add(
        &state,
        json!({"title":"新编号","projectId":q.project_id,"target":current}),
        "new",
    );
    let mut alias = old.clone();
    alias["catalogRevision"] = current["catalogRevision"].clone();
    let three = add(
        &two,
        json!({"title":"手序旧编号","projectId":q.project_id,"target":alias,"completed":true}),
        "alias",
    );
    let read = || {
        h.hub_todo_targets(s,from_value(json!({"spaceId":q.space_id,"projectId":q.project_id,"folderId":q.folder_id,"expectedRevision":three.revision})).unwrap()).unwrap()
    };
    let dto = json!(read());
    assert_eq!(dto["entries"].as_array().unwrap().len(), 1);
    let row = &dto["entries"][0];
    assert_eq!(row["stableId"], current["stableId"]);
    assert_eq!(row["aliasIds"], json!([old["stableId"]]));
    assert_eq!(row["openCount"], 2);
    assert_eq!(row["todoIds"].as_array().unwrap().len(), 3);
    events::remove_file(root.path().join("合同.txt"));
    events::new_file(root.path().join("合同.txt"), b"replacement");
    let missing = read();
    assert!(missing.entries.is_empty());
    assert_eq!(
        missing
            .unresolved
            .iter()
            .map(|r| r.todo_ids.len())
            .sum::<usize>(),
        3
    );
    assert!(h
        .hub_target_resolve(
            s,
            HubTargetQuery {
                expected_revision: three.revision,
                ..old_record
            }
        )
        .is_err());
}

#[test]
fn newly_selected_attachment_cannot_duplicate_a_retained_record_alias() {
    let (home, root, other) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (_, state, mut old, current) = upgraded_source(&h, s, root.path(), other.path());
    old.as_object_mut().unwrap().remove("catalogRevision");
    let send = |old: &Value| {
        h.hub_todo_upsert(
            s,
            from_value(json!({"id":state.todos[0].id,"attachments":[old,current]})).unwrap(),
            write_guard(&state, "duplicate"),
        )
    };
    assert!(matches!(
        send(&old),
        Err(Error::Query {
            code: "INVALID_INPUT"
        })
    ));
    old["catalogRevision"] = current["catalogRevision"].clone();
    assert!(matches!(
        send(&old),
        Err(Error::Query {
            code: "INVALID_INPUT"
        })
    ));
    assert_eq!(h.hub_state_read(s).unwrap().revision, state.revision);
}
mod documents;
