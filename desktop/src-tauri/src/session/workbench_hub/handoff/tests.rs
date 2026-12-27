use super::super::tests::{events, write_guard};
use super::*;
use serde_json::{from_value, json, Value};
use tempfile::tempdir;

fn seed(h: &Desktop, s: &str, root: &Path) -> (HubState, Value) {
    events::new_file(root.join("附件.txt"), b"design sample");
    let st = h
        .hub_project_create(s, from_value(json!({"name":"复核项目"})).unwrap())
        .unwrap();
    let st = h
        .hub_project_link_folder_path(s, &st.projects[0].id, root, None)
        .unwrap();
    let p = &st.projects[0];
    let f = &p.folders[0];
    let t=h.hub_target_resolve(s,from_value(json!({"spaceId":st.space_id,"projectId":p.id,"folderId":f.id,"expectedRevision":st.revision,"kind":"file","selector":{"by":"entry","relPath":["附件.txt"]}})).unwrap()).unwrap();
    let file = json!({"spaceId":st.space_id,"projectId":p.id,"folderId":f.id,"kind":"file","catalogRevision":t.catalog_revision,"stableId":t.stable_id});
    let st=h.hub_todo_upsert(s,from_value(json!({"kind":"task","title":"检查附图","projectId":p.id,"dueDate":"2027-05-04","attachments":[file]})).unwrap(),write_guard(&st,"seed")).unwrap();
    let q = json!({"spaceId":st.space_id,"expectedRevision":st.revision,"tasks":[{"todoId":st.todos[0].id,"role":"校核","attachmentIds":[t.stable_id]}],"projectIds":[st.projects[0].id]});
    (st, q)
}

#[test]
fn preview_only_contains_selected_public_details() {
    let (home, root) = (tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (st, q) = seed(&h, s, root.path());
    let v = json!(h.hub_handoff_preview(s, from_value(q).unwrap()).unwrap());
    assert_eq!(v["kind"], "full");
    let task = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["kind"] == "task")
        .unwrap();
    assert_eq!(task["role"], "校核");
    assert_eq!(task["attachments"][0]["name"], "附件.txt");
    assert_eq!(task["dueDate"], "2027-05-04");
    assert_eq!(task["localTaskId"], st.todos[0].id);
    assert_eq!(task["localProjectId"], st.projects[0].id);
    assert_eq!(v.to_string().matches(&st.todos[0].id).count(), 1);
    assert_eq!(h.hub_state_read(s).unwrap().revision, st.revision);
}

#[test]
fn full_roundtrip_retains_both_tasks_and_private_attachment_and_replays() {
    let (sender, receiver, source, out) = (
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
    );
    let a = Desktop::new(sender.path().into());
    let b = Desktop::new(receiver.path().into());
    let sa = &a.current().unwrap().session;
    let sb = &b.current().unwrap().session;
    let (st, q) = seed(&a, sa, source.path());
    let p = a.hub_handoff_preview(sa, from_value(q).unwrap()).unwrap();
    let dest = out.path().join("交接.fwhandoff");
    let export: Export = from_value(json!({"previewId":p.preview_id})).unwrap();
    let save = || a.hub_handoff_export_to(sa, &export, &write_guard(&st, "send"), &dest);
    let saved = save().unwrap();
    assert_eq!(saved.package_id, p.package_id);
    assert_eq!(save().unwrap().package_id, p.package_id);
    let text = fs::read_to_string(&dest).unwrap();
    assert!(!text.contains(&st.todos[0].id));
    let blank = b.hub_state_read(sb).unwrap();
    let other = b
        .hub_todo_upsert(
            sb,
            from_value(json!({"kind":"task","title":"检查附图"})).unwrap(),
            write_guard(&blank, "own"),
        )
        .unwrap();
    let import = |st: &HubState| {
        b.hub_handoff_import_preview(
            sb,
            from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision,"text":text}))
                .unwrap(),
        )
        .unwrap()
    };
    let preview = import(&other);
    assert!(preview.items.iter().any(|x| x.change == "conflict"));
    let apply = |both| {
        b.hub_handoff_apply(
            sb,
            from_value(json!({"previewId":preview.preview_id,"keepBoth":both})).unwrap(),
            write_guard(&other, "receive"),
        )
    };
    assert!(matches!(
        apply(false),
        Err(Error::Query {
            code: "HANDOFF_CONFLICT"
        })
    ));
    let received = apply(true).unwrap();
    assert_eq!(received.state.todos.len(), 2);
    assert_eq!(apply(true).unwrap().state.revision, received.state.revision);
    assert!(import(&received.state).already_imported);
    assert!(!json!(received.state).to_string().contains("design sample"));
    let task = received
        .state
        .todos
        .iter()
        .find(|v| v.id != other.todos[0].id)
        .unwrap();
    assert_eq!(
        task.project_id.as_ref(),
        Some(&received.state.projects[0].id)
    );
    let file = &preview
        .items
        .iter()
        .find(|i| i.kind == Kind::Task)
        .unwrap()
        .attachments[0];
    let bytes = out.path().join("另存.txt");
    drop(b);
    let b = Desktop::new(receiver.path().into());
    let sb = &b.current().unwrap().session;
    let input =
        from_value(json!({"packageId":p.package_id,"todoId":task.id,"attachmentId":file.id}))
            .unwrap();
    b.hub_handoff_attachment_export_to(
        sb,
        &input,
        &write_guard(&received.state, "save-attachment"),
        &bytes,
    )
    .unwrap();
    assert_eq!(fs::read(bytes).unwrap(), b"design sample");
    assert_eq!(
        fs::read(source.path().join("附件.txt")).unwrap(),
        b"design sample"
    );
}

fn send(h: &Desktop, s: &str, st: &HubState, p: &Preview, out: &Path, op: &str) -> String {
    let path = out.join(format!("{op}.fwhandoff"));
    let input = from_value(json!({"previewId":p.preview_id})).unwrap();
    h.hub_handoff_export_to(s, &input, &write_guard(st, op), &path)
        .unwrap();
    fs::read_to_string(path).unwrap()
}
fn read(h: &Desktop, s: &str, st: &HubState, text: &str) -> Result<Preview> {
    h.hub_handoff_import_preview(
        s,
        from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision,"text":text}))
            .unwrap(),
    )
}
fn receive(h: &Desktop, s: &str, st: &HubState, p: &Preview, op: &str) -> HubState {
    h.hub_handoff_apply(
        s,
        from_value(json!({"previewId":p.preview_id,"keepBoth":true})).unwrap(),
        write_guard(st, op),
    )
    .unwrap()
    .state
}
#[test]
fn delta_needs_the_exact_baseline_and_explicit_role_then_keeps_both_after_divergence() {
    let (sender, receiver, source, out) = (
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
    );
    let a = Desktop::new(sender.path().into());
    let b = Desktop::new(receiver.path().into());
    let sa = &a.current().unwrap().session;
    let sb = &b.current().unwrap().session;
    let (st, mut q) = seed(&a, sa, source.path());
    let p = a
        .hub_handoff_preview(sa, from_value(q.clone()).unwrap())
        .unwrap();
    let full = send(&a, sa, &st, &p, out.path(), "full");
    let blank = b.hub_state_read(sb).unwrap();
    let other = b
        .hub_contact_upsert(
            sb,
            from_value(json!({"name":"乙方核对人"})).unwrap(),
            write_guard(&blank, "person"),
        )
        .unwrap();
    let mut st = a.hub_state_read(sa).unwrap();
    q["basePackageId"] = json!(p.package_id);
    q["expectedRevision"] = json!(st.revision);
    let same = a
        .hub_handoff_preview(sa, from_value(q.clone()).unwrap())
        .unwrap();
    assert!(!same.can_apply);
    q["tasks"][0]["dueDate"] = Value::Null;
    let next = a
        .hub_handoff_preview(sa, from_value(q.clone()).unwrap())
        .unwrap();
    assert_eq!(next.items.len(), 1);
    assert_eq!(next.items[0].change, "changed");
    let delta = send(&a, sa, &st, &next, out.path(), "delta");
    assert!(matches!(
        read(&b, sb, &other, &delta),
        Err(Error::Query {
            code: "HANDOFF_BASE_MISMATCH"
        })
    ));
    let mapped = |st: &HubState, text: &str, id: &str| {
        b.hub_handoff_import_preview(sb,from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision,"text":text,"roleMappings":{"校核":id}})).unwrap())
    };
    let contact = &other.contacts[0].id;
    assert!(mapped(&other, &full, "foreign").is_err());
    let pf = mapped(&other, &full, contact).unwrap();
    let first = receive(&b, sb, &other, &pf, "import");
    assert_eq!(first.todos[0].assignee_contact_id.as_ref(), Some(contact));
    let pd = mapped(&first, &delta, contact).unwrap();
    assert_eq!(pd.items[0].change, "changed");
    let second = receive(&b, sb, &first, &pd, "import-next");
    assert_eq!(second.todos[0].id, first.todos[0].id);
    assert!(second.todos[0].due_date.is_none());
    let own = b
        .hub_todo_upsert(
            sb,
            from_value(json!({"id":second.todos[0].id,"title":"独立更改"})).unwrap(),
            write_guard(&second, "edit"),
        )
        .unwrap();
    st = a.hub_state_read(sa).unwrap();
    q["basePackageId"] = json!(next.package_id);
    q["expectedRevision"] = json!(st.revision);
    q["tasks"][0]["dueDate"] = json!("2027-06-01");
    let later = a
        .hub_handoff_preview(sa, from_value(q.clone()).unwrap())
        .unwrap();
    let update = send(&a, sa, &st, &later, out.path(), "later");
    let preview = read(&b, sb, &own, &update).unwrap();
    assert_eq!(preview.items[0].change, "conflict");
    let result = receive(&b, sb, &own, &preview, "both");
    assert_eq!(result.todos.len(), 2);
    assert!(result.todos.iter().any(|t| t.title == "独立更改"));
    let receipt=b.hub_handoff_receipt_preview(sb,from_value(json!({"spaceId":result.space_id,"expectedRevision":result.revision,"packageId":later.package_id})).unwrap()).unwrap();
    let msg = send(&b, sb, &result, &receipt, out.path(), "receipt");
    for private in [
        "校核",
        "乙方核对人",
        "附件.txt",
        "检查附图",
        "独立更改",
        contact,
    ] {
        assert!(!msg.contains(private))
    }
    st = a.hub_state_read(sa).unwrap();
    let receipt = read(&a, sa, &st, &msg).unwrap();
    assert_eq!(
        receipt.receipt_for.as_deref(),
        Some(later.package_id.as_str())
    );
    let acknowledged = receive(&a, sa, &st, &receipt, "ack");
    assert_eq!(acknowledged.todos, st.todos);
    assert!(read(&a, sa, &acknowledged, &msg).unwrap().already_imported);
    q["basePackageId"] = json!(later.package_id);
    q["expectedRevision"] = json!(acknowledged.revision);
    q["tasks"] = json!([]);
    q["projectIds"] = json!([]);
    let removed = a.hub_handoff_preview(sa, from_value(q).unwrap()).unwrap();
    assert!(removed.items.iter().all(|i| i.change == "removed"));
    let deletion = send(&a, sa, &acknowledged, &removed, out.path(), "remove");
    let st = b.hub_state_read(sb).unwrap();
    let preview = read(&b, sb, &st, &deletion).unwrap();
    assert_eq!(preview.items.len(), 2);
    assert_eq!(
        receive(&b, sb, &st, &preview, "remove-import").todos,
        st.todos
    );
}

#[test]
fn invalid_version_checksum_payload_or_attachment_never_get_a_ticket() {
    let (sender, receiver, source, out) = (
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
    );
    let a = Desktop::new(sender.path().into());
    let b = Desktop::new(receiver.path().into());
    let sa = &a.current().unwrap().session;
    let sb = &b.current().unwrap().session;
    let (st, q) = seed(&a, sa, source.path());
    let p = a.hub_handoff_preview(sa, from_value(q).unwrap()).unwrap();
    let text = send(&a, sa, &st, &p, out.path(), "safe");
    let blank = b.hub_state_read(sb).unwrap();
    assert!(matches!(
        read(
            &b,
            sb,
            &blank,
            &text.replace("\"version\":1", "\"version\":99")
        ),
        Err(Error::Query {
            code: "HANDOFF_VERSION"
        })
    ));
    assert!(matches!(
        read(&b, sb, &blank, &text.replace("检查附图", "伪造标题")),
        Err(Error::Query {
            code: "HANDOFF_CHECKSUM"
        })
    ));
    assert!(read(
        &b,
        sb,
        &blank,
        &text.replace("\"version\":1", "\"version\":1,\"version\":1")
    )
    .is_err());
    for (path, value) in [
        ("/rows/1/body/attachments/0/info/name", "../原件.txt"),
        ("/rows/1/body/attachments/0/info/name", "脚本.command"),
        ("/rows/1/body/attachments/0/data", "YQ=="),
        ("/rows/1/body/dueDate", "2027-02-29"),
        ("/rows/1/title", "/用户/绝密"),
        ("/rows/1/body/role", "内部人员"),
    ] {
        let mut v: Value = serde_json::from_str(&text).unwrap();
        *v["package"].pointer_mut(path).unwrap() = json!(value);
        let package: Package = from_value(v["package"].clone()).unwrap();
        v["checksum"] = json!(digest(&package).unwrap());
        assert!(read(&b, sb, &blank, &v.to_string()).is_err(), "{path}");
    }
    assert!(read(&b, sb, &blank, &format!("{text}unk")).is_err());
    assert_eq!(b.hub_state_read(sb).unwrap().revision, blank.revision);
}

#[test]
fn unchanged_names_cannot_bypass_hidden_target_or_changed_bytes() {
    let (home, source, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (st, mut q) = seed(&h, s, source.path());
    let p = h
        .hub_handoff_preview(s, from_value(q.clone()).unwrap())
        .unwrap();
    let dest = out.path().join("包.fwhandoff");
    let op = from_value(json!({"previewId":p.preview_id})).unwrap();
    let export = || h.hub_handoff_export_to(s, &op, &write_guard(&st, "checked"), &dest);
    fs::write(&dest, b"occupied").unwrap();
    assert!(matches!(
        export(),
        Err(Error::Query {
            code: "TARGET_EXISTS"
        })
    ));
    assert_eq!(fs::read(&dest).unwrap(), b"occupied");
    fs::remove_file(&dest).unwrap();
    let source_path = source.path().join("附件.txt");
    fs::write(&source_path, b"change sample").unwrap();
    assert!(export().is_err());
    assert!(!dest.exists());
    let mut raw = h.load_hub_state_raw(&st.space_id).unwrap();
    let id = &st.todos[0].attachments[0].stable_id;
    raw.projects[0].canvas_meta.node_styles.insert(
        format!("target:{id}"),
        from_value(json!({"visibility":"internal"})).unwrap(),
    );
    h.persist_hub_state(&mut raw).unwrap();
    q["expectedRevision"] = json!(raw.revision);
    assert!(h
        .hub_handoff_preview(s, from_value(q.clone()).unwrap())
        .is_err());
    q["tasks"][0]["attachmentIds"] = json!([]);
    assert!(h.hub_handoff_preview(s, from_value(q).unwrap()).is_ok());
}

#[test]
fn private_role_and_malformed_values_never_leave_workspace() {
    let (home, root) = (tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (st, mut q) = seed(&h, s, root.path());
    let added = h
        .hub_contact_upsert(
            s,
            from_value(json!({"name":"严老师","phone":"01088886666"})).unwrap(),
            write_guard(&st, "contact"),
        )
        .unwrap();
    q["expectedRevision"] = json!(added.revision);
    for bad in [
        "会审 严老师",
        "会审 010-88886666",
        "内部组",
        "../组",
        "\u{202E}附件",
        " 复核 ",
    ] {
        q["tasks"][0]["role"] = json!(bad);
        assert!(
            h.hub_handoff_preview(s, from_value(q.clone()).unwrap())
                .is_err(),
            "unexpectedly allowed {bad}"
        );
    }
}

#[test]
fn failed_backup_rolls_back_assets_and_same_guard_retries_with_unchanged_state() {
    let (sender, receiver, source, out) = (
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
    );
    let a = Desktop::new(sender.path().into());
    let b = Desktop::new(receiver.path().into());
    let sa = &a.current().unwrap().session;
    let sb = &b.current().unwrap().session;
    let (st, q) = seed(&a, sa, source.path());
    let p = a.hub_handoff_preview(sa, from_value(q).unwrap()).unwrap();
    let text = send(&a, sa, &st, &p, out.path(), "full");
    let empty = b.hub_state_read(sb).unwrap();
    let incoming = read(&b, sb, &empty, &text).unwrap();
    let submit = || {
        b.hub_handoff_apply(
            sb,
            from_value(json!({"previewId":incoming.preview_id,"keepBoth":true})).unwrap(),
            write_guard(&empty, "retry"),
        )
    };
    let dir = b.hub_backups_dir(&empty.space_id);
    fs::create_dir_all(dir.parent().unwrap()).unwrap();
    fs::write(&dir, b"obstruction").unwrap();
    assert!(submit().is_err());
    assert_eq!(b.hub_state_read(sb).unwrap().revision, empty.revision);
    assert_eq!(
        fs::read_dir(receiver.path().join("hub-handoff-files"))
            .unwrap()
            .count(),
        0
    );
    fs::remove_file(dir).unwrap();
    let done = submit().unwrap();
    assert_eq!(done.state.todos.len(), 1);
    assert_eq!(
        fs::read_dir(receiver.path().join("hub-handoff-files"))
            .unwrap()
            .count(),
        1
    );
    let backup = &done.state.backups[0];
    let backup_bytes =
        fs::read_to_string(b.hub_backups_dir(&empty.space_id).join(&backup.filename)).unwrap();
    assert!(!backup_bytes.contains("design sample"));
    assert!(!backup_bytes.contains("handoff"));
    let st = b.hub_backup_restore(sb, &backup.id).unwrap();
    assert!(st.todos.is_empty());
    let history = json!(b
        .hub_handoff_history(
            sb,
            from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision})).unwrap()
        )
        .unwrap());
    assert!(history["entries"][0]["items"][0]["localId"].is_null());
    assert!(!history.to_string().contains("附件.txt"));
    let renewed = read(&b, sb, &st, &text).unwrap();
    assert!(!renewed.already_imported);
    assert!(submit().is_err());
    assert_eq!(history["entries"][0]["rolledBack"], true);
    let fresh = receive(&b, sb, &st, &renewed, "confirm-again");
    assert_eq!(fresh.todos.len(), 1);
    assert_eq!(
        fs::read_dir(receiver.path().join("hub-handoff-files"))
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn visible_metadata_only_and_stale_or_foreign_ticket_rejected() {
    let (sender, receiver, source, out) = (
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
    );
    let a = Desktop::new(sender.path().into());
    let b = Desktop::new(receiver.path().into());
    let sa = &a.current().unwrap().session;
    let sb = &b.current().unwrap().session;
    let (st, mut q) = seed(&a, sa, source.path());
    let mut raw = a.load_hub_state_raw(&st.space_id).unwrap();
    raw.projects[0].department = "私有哨兵".into();
    raw.knowledge_pages.push(HubKnowledgePage {
        id: "page-local".into(),
        created_at: 1,
        updated_at: 1,
        title: "会签说明".into(),
        content: "公开正文".into(),
        cover: Some("隐藏封面".into()),
        ..Default::default()
    });
    raw.library_items.push(from_value(json!({"id":"standard-local","title":"示例规范","code":"GB-1","date":"1960-02-29","typeId":"type-standards","attachedFileName":"隐藏附件","notes":"隐去资料备注"})).unwrap());
    a.persist_hub_state(&mut raw).unwrap();
    q["expectedRevision"] = json!(raw.revision);
    q["knowledgeIds"] = json!(["page-local"]);
    q["libraryIds"] = json!(["standard-local"]);
    let p = a.hub_handoff_preview(sa, from_value(q).unwrap()).unwrap();
    let text = send(&a, sa, &raw, &p, out.path(), "meta");
    for marker in [
        "私有哨兵",
        "隐藏封面",
        "隐藏附件",
        "隐去资料备注",
        "page-local",
        "standard-local",
    ] {
        assert!(!text.contains(marker))
    }
    let blank = b.hub_state_read(sb).unwrap();
    let pre = read(&b, sb, &blank, &text).unwrap();
    b.lock()
        .unwrap()
        .windows
        .insert("other".into(), Window::default());
    let other = b.window("other").unwrap();
    let apply = |host: &Desktop, s: &str| {
        host.hub_handoff_apply(
            s,
            from_value(json!({"previewId":pre.preview_id,"keepBoth":true})).unwrap(),
            write_guard(&blank, "x"),
        )
    };
    assert!(apply(&other, sb).is_err());
    let moved = other
        .hub_project_create(sb, from_value(json!({"name":"修订变化"})).unwrap())
        .unwrap();
    assert!(apply(&b, sb).is_err());
    let ready = read(&b, sb, &moved, &text).unwrap();
    let done = receive(&b, sb, &moved, &ready, "good");
    assert_eq!(done.knowledge_pages[0].content, "公开正文");
    assert!(done.knowledge_pages[0].cover.is_none());
    assert_eq!(done.library_items[0].date, "1960-02-29");
    assert!(done.library_items[0].attached_file_name.is_none());
    assert_eq!(done.library_items[0].validity, "unverified");
    let ro = b
        .change(|store| store.set_mode(sb, AccessMode::ReadOnly))
        .unwrap();
    assert!(matches!(
        apply(&b, &ro.session),
        Err(Error::Workspace(WorkspaceError::ReadOnly))
    ));
    assert!(read(&b, sb, &done, &text).is_err());
}

#[test]
fn crash_before_commit_cleans_only_the_proven_new_object_in_writable_mode() {
    let (sender, receiver, source, out) = (
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
    );
    let a = Desktop::new(sender.path().into());
    let b = Desktop::new(receiver.path().into());
    let sa = &a.current().unwrap().session;
    let sb = &b.current().unwrap().session;
    let (st, q) = seed(&a, sa, source.path());
    let p = a.hub_handoff_preview(sa, from_value(q).unwrap()).unwrap();
    let text = send(&a, sa, &st, &p, out.path(), "full");
    let empty = b.hub_state_read(sb).unwrap();
    let incoming = read(&b, sb, &empty, &text).unwrap();
    let input = from_value(json!({"previewId":incoming.preview_id,"keepBoth":true})).unwrap();
    incoming::INTERRUPT.set(true);
    assert!(b
        .hub_handoff_apply(sb, input, write_guard(&empty, "retry"))
        .is_err());
    let dir = receiver.path().join("hub-handoff-files");
    let path = fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
    fs::write(dir.join("unrelated"), b"pre-existing").unwrap();
    let _ = b
        .change(|store| store.set_mode(sb, AccessMode::ReadOnly))
        .unwrap();
    drop(b);
    let b = Desktop::new(receiver.path().into());
    let sb = &b.current().unwrap().session;
    assert!(b.hub_state_read(sb).unwrap().todos.is_empty());
    assert!(path.exists());
    let view = b
        .change(|store| store.set_mode(sb, AccessMode::Organize))
        .unwrap();
    let sb = &view.session;
    let restored = b.hub_state_read(sb).unwrap();
    assert_eq!(restored.revision, empty.revision);
    assert!(!path.exists(), "未发布资产在重启后必须按清单回收");
    assert_eq!(fs::read(dir.join("unrelated")).unwrap(), b"pre-existing");
    let ready = read(&b, sb, &restored, &text).unwrap();
    let result = receive(&b, sb, &restored, &ready, "retry");
    assert_eq!(result.todos.len(), 1);
    assert_eq!(fs::read(path).unwrap(), b"design sample");
}

#[test]
fn interrupted_file_replaced_with_identical_bytes_is_never_claimed_or_deleted() {
    let (home, out) = (tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let package = uuid();
    let bytes = b"the same";
    let asset = Asset {
        info: Attachment {
            id: sha256_hex(b"test"),
            name: "草图.txt".into(),
            size: bytes.len(),
            sha256: sha256_hex(bytes),
        },
        object_id: String::new(),
        package_id: package.clone(),
    };
    let mut hold = pending::Journal::begin(&h, &st, &package).unwrap();
    let id = hold.write(&asset, &st, bytes).unwrap();
    std::mem::forget(hold);
    let path = home.path().join("hub-handoff-files").join(id);
    fs::rename(&path, out.path().join("old")).unwrap();
    fs::write(&path, bytes).unwrap();
    assert!(matches!(
        recover(&h, &st),
        Err(Error::Query {
            code: "HANDOFF_STAGING_REMAINS"
        })
    ));
    assert!(pending::Journal::begin(&h, &st, &package).is_err());
    let other = uuid();
    let mut next = pending::Journal::begin(&h, &st, &other).unwrap();
    let other_asset = Asset {
        package_id: other.clone(),
        ..asset
    };
    next.write(&other_asset, &st, bytes).unwrap();
    next.verify().unwrap();
    drop(next);
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(fs::read(out.path().join("old")).unwrap(), bytes);
}

#[test]
fn selected_office_attachment_must_not_reveal_known_contact_across_runs() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let old = h.hub_state_read(s).unwrap();
    let st = h
        .hub_contact_upsert(
            s,
            from_value(json!({"name":"严老师"})).unwrap(),
            write_guard(&old, "contact"),
        )
        .unwrap();
    let st = h.load_hub_state_raw(&st.space_id).unwrap();
    let (_, privacy) = reports::scope_checker(&st, &[], vec![], "");
    let mut p = Package {
        package_id: uuid(),
        kind: Mode::Full,
        base_package_id: None,
        base_checksum: None,
        receipt_for: None,
        receipt_checksum: None,
        rows: vec![],
        removed: vec![],
    };
    for (text, allowed) in [("设计复核", true), ("严</t><t>老师", false)] {
        let xml = format!("<document><t>{text}</t></document>");
        let data =
            weave_app::archive::build_zip_bytes(&[("word/document.xml", xml.as_bytes())]).unwrap();
        p.rows = vec![Row {
            key: sha256_hex(b"sample"),
            title: "核查件".into(),
            body: Body::Task {
                task_kind: "task".into(),
                priority: "low".into(),
                completed: false,
                progress: 0,
                start_date: None,
                due_date: None,
                role: None,
                project_key: None,
                subtasks: vec![],
                attachments: vec![File {
                    info: Attachment {
                        id: sha256_hex(b"test"),
                        name: "草案.docx".into(),
                        size: data.len(),
                        sha256: sha256_hex(&data),
                    },
                    data: BASE64_STANDARD.encode(data),
                }],
            },
        }];
        assert_eq!(p.validate(Some(&privacy)).is_ok(), allowed);
    }
}

mod revision;

mod restore;
