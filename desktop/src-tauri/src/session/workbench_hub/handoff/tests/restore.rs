use super::*;

struct Pair {
    _a: tempfile::TempDir,
    _b: tempfile::TempDir,
    _src: tempfile::TempDir,
    out: tempfile::TempDir,
    a: Desktop,
    b: Desktop,
    sa: String,
    sb: String,
    q: Value,
    full: String,
}
impl Pair {
    fn new() -> Self {
        let (home, peer, src, out) = (
            tempdir().unwrap(),
            tempdir().unwrap(),
            tempdir().unwrap(),
            tempdir().unwrap(),
        );
        let a = Desktop::new(home.path().into());
        let b = Desktop::new(peer.path().into());
        let sa = a.current().unwrap().session;
        let sb = b.current().unwrap().session;
        let (st, mut q) = seed(&a, &sa, src.path());
        let p = a
            .hub_handoff_preview(&sa, from_value(q.clone()).unwrap())
            .unwrap();
        let full = send(&a, &sa, &st, &p, out.path(), "first");
        q["basePackageId"] = json!(p.package_id);
        Self {
            a,
            b,
            sa,
            sb,
            q,
            full,
            out,
            _a: home,
            _b: peer,
            _src: src,
        }
    }
    fn first(&self) -> HubState {
        let local = self.b.hub_state_read(&self.sb).unwrap();
        let p = read(&self.b, &self.sb, &local, &self.full).unwrap();
        receive(&self.b, &self.sb, &local, &p, "receive")
    }
    fn delta(&self, rename: bool, deadline: bool) -> String {
        let mut st = self.a.hub_state_read(&self.sa).unwrap();
        if rename {
            st = self
                .a
                .hub_project_update(
                    &self.sa,
                    &st.projects[0].id,
                    from_value(json!({"name":"发出方调整"})).unwrap(),
                )
                .unwrap()
        }
        let mut q = self.q.clone();
        q["expectedRevision"] = json!(st.revision);
        if deadline {
            q["tasks"][0]["dueDate"] = json!("2028-03-14")
        }
        let p = self
            .a
            .hub_handoff_preview(&self.sa, from_value(q).unwrap())
            .unwrap();
        send(&self.a, &self.sa, &st, &p, self.out.path(), "next")
    }
}

#[test]
fn manual_snapshot_before_receive_rewinds_baseline() {
    let x = Pair::new();
    let m = x.b.hub_backup_create(&x.sb, None).unwrap();
    let first = x.first();
    let d = x.delta(false, true);
    assert!(read(&x.b, &x.sb, &first, &d).is_ok());
    let back = x.b.hub_backup_restore(&x.sb, &m.id).unwrap();
    assert!(back.todos.is_empty());
    assert!(!read(&x.b, &x.sb, &back, &x.full).unwrap().already_imported);
    assert!(read(&x.b, &x.sb, &back, &d).is_err());
}

#[test]
fn manual_and_package_backups_restore_verified_attachment_chain() {
    let x = Pair::new();
    let st = x.first();
    let pre = st.backups[0].id.clone();
    let ordinary = x.b.hub_backup_create(&x.sb, None).unwrap();
    let pkg = tempdir().unwrap();
    x.b.hub_package_export_to(&x.sb, pkg.path(), &Default::default())
        .unwrap();
    let dir = fs::read_dir(pkg.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let auto =
        x.b.hub_package_import_from(&x.sb, &dir, None)
            .unwrap()
            .backup_id;
    drop(x.b);
    let b = Desktop::new(x._b.path().into());
    let sb = &b.current().unwrap().session;
    for (i, snap) in [&ordinary.id, &auto].into_iter().enumerate() {
        let before = b.hub_backup_restore(sb, &pre).unwrap();
        assert!(!read(&b, sb, &before, &x.full).unwrap().already_imported);
        let restored = b.hub_backup_restore(sb, snap).unwrap();
        assert!(read(&b, sb, &restored, &x.full).unwrap().already_imported);
        let env = Envelope::decode(&x.full).unwrap();
        let task = env
            .package
            .rows
            .iter()
            .find(|r| r.kind() == Kind::Task)
            .unwrap()
            .item("added", None);
        let file = &task.attachments[0];
        let input=from_value(json!({"packageId":env.package.package_id,"todoId":restored.todos[0].id,"attachmentId":file.id})).unwrap();
        let target = x.out.path().join(format!("proof{i}.txt"));
        b.hub_handoff_attachment_export_to(
            sb,
            &input,
            &write_guard(&restored, &format!("extract{i}")),
            &target,
        )
        .unwrap();
        assert_eq!(fs::read(target).unwrap(), b"design sample");
    }
    b.hub_backup_restore(sb, &pre).unwrap();
    let path = b.hub_backups_dir(&st.space_id).join(ordinary.filename);
    let mut bytes = fs::read(&path).unwrap();
    bytes.push(b' ');
    fs::write(&path, bytes).unwrap();
    assert!(b.hub_backup_restore(sb, &ordinary.id).is_err());
}

#[test]
fn explicit_mapping_survives_removal_of_unused_received_project() {
    let x = Pair::new();
    let local =
        x.b.hub_project_create(&x.sb, from_value(json!({"name":"本地乙"})).unwrap())
            .unwrap();
    let own = &local.projects[0].id;
    let preview=x.b.hub_handoff_import_preview(&x.sb,from_value(json!({"spaceId":local.space_id,"expectedRevision":local.revision,"text":x.full,"projectId":own})).unwrap()).unwrap();
    let st = receive(&x.b, &x.sb, &local, &preview, "accept");
    let removed = st.projects.iter().find(|p| &p.id != own).unwrap();
    let st = x.b.hub_project_delete(&x.sb, &removed.id).unwrap();
    let d = x.delta(false, true);
    let p = read(&x.b, &x.sb, &st, &d).unwrap();
    assert_eq!(p.items[0].local_project_id.as_ref(), Some(own));
    let updated = receive(&x.b, &x.sb, &st, &p, "accept-later");
    assert_eq!(updated.todos[0].project_id.as_ref(), Some(own));
    assert_eq!(updated.todos[0].due_date.as_deref(), Some("2028-03-14"));
}

fn project_conflict(deadline: bool) {
    let x = Pair::new();
    let st = x.first();
    let st =
        x.b.hub_project_update(
            &x.sb,
            &st.projects[0].id,
            from_value(json!({"name":"接收方调整"})).unwrap(),
        )
        .unwrap();
    let d = x.delta(true, deadline);
    let p = read(&x.b, &x.sb, &st, &d).unwrap();
    let copy = p.items.iter().find(|i| i.kind == Kind::Project).unwrap();
    assert_eq!(copy.change, "conflict");
    let task = p.items.iter().find(|i| i.kind == Kind::Task).unwrap();
    assert_eq!(task.change, "conflict");
    assert_eq!(json!(task)["sourceProjectKey"], copy.key);
    assert!(task.local_project_id.is_none());
    let updated = receive(&x.b, &x.sb, &st, &p, "copy");
    assert_eq!(updated.projects.len(), 2);
    assert_eq!(updated.todos.len(), 2);
    let project = updated
        .projects
        .iter()
        .find(|p| p.name == "发出方调整")
        .unwrap();
    let new_task = updated
        .todos
        .iter()
        .find(|t| t.project_id.as_ref() == Some(&project.id))
        .unwrap();
    let input=from_value(json!({"packageId":p.package_id,"todoId":new_task.id,"attachmentId":task.attachments[0].id})).unwrap();
    let file = x.out.path().join("copy.txt");
    x.b.hub_handoff_attachment_export_to(
        &x.sb,
        &input,
        &write_guard(&updated, "copy-attachment"),
        &file,
    )
    .unwrap();
    assert_eq!(fs::read(file).unwrap(), b"design sample");
    for p in &updated.projects {
        let t = updated
            .todos
            .iter()
            .find(|t| t.project_id.as_ref() == Some(&p.id))
            .unwrap();
        let due = if p.name == "发出方调整" && deadline {
            "2028-03-14"
        } else {
            "2027-05-04"
        };
        assert_eq!(t.due_date.as_deref(), Some(due));
    }
}
#[test]
fn changed_task_follows_project_copy() {
    project_conflict(true)
}
#[test]
fn unchanged_task_follows_project_copy() {
    project_conflict(false)
}

#[test]
fn office_decodes_xml_entities_in_text_attributes_and_properties() {
    let t = tempdir().unwrap();
    let h = Desktop::new(t.path().into());
    let s = &h.current().unwrap().session;
    let old = h.hub_state_read(s).unwrap();
    let st = h
        .hub_contact_upsert(
            s,
            from_value(json!({"name":"R&D Studio"})).unwrap(),
            write_guard(&old, "person"),
        )
        .unwrap();
    let st = h.load_hub_state_raw(&st.space_id).unwrap();
    let (_, privacy) = reports::scope_checker(&st, &[], vec![], "");
    for entity in ["&amp;", "&#38;", "&#x26;"] {
        for (value, ok) in [("D Studio", false), ("D Public", true)] {
            for (body, attr, prop) in [
                (true, false, false),
                (false, true, false),
                (false, false, true),
            ] {
                let text = if body {
                    format!("<r><t>R{entity}</t></r><r><t>{value}</t></r>")
                } else {
                    "".into()
                };
                let author = if attr {
                    format!(" w:author=\"R{entity}{value}\"")
                } else {
                    "".into()
                };
                let xml = format!(r#"<document><p{author}>{text}</p></document>"#);
                let extra = if prop {
                    format!("<creator>R{entity}{value}</creator>")
                } else {
                    "<creator/>".into()
                };
                let zip = weave_app::archive::build_zip_bytes(&[
                    ("word/document.xml", xml.as_bytes()),
                    ("docProps/core.xml", extra.as_bytes()),
                ])
                .unwrap();
                assert_eq!(
                    files::check_file("核验.docx", &zip, &mut Default::default(), Some(&privacy))
                        .is_ok(),
                    ok,
                    "{xml} {extra}"
                );
            }
        }
    }
}

#[test]
fn legacy_backup_requires_local_proof_only_when_a_receive_chain_exists() {
    let x = Pair::new();
    let initial = x.b.hub_backup_create(&x.sb, None).unwrap();
    let st = x.b.hub_state_read(&x.sb).unwrap();
    let index = x._b.path().join("hub-state").join(format!(
        ".handoff-{}.backups",
        sha256_hex(st.space_id.as_bytes())
    ));
    fs::remove_file(&index).unwrap();
    assert!(x.b.hub_backup_restore(&x.sb, &initial.id).is_ok());
    let first = x.first();
    let old = x.b.hub_backup_restore(&x.sb, &initial.id).unwrap();
    assert!(!read(&x.b, &x.sb, &old, &x.full).unwrap().already_imported);
    let active = x.b.hub_backup_restore(&x.sb, &first.backups[0].id).unwrap();
    assert!(active.todos.is_empty());
    let again = read(&x.b, &x.sb, &active, &x.full).unwrap();
    receive(&x.b, &x.sb, &active, &again, "reaccept");
    let mut marks: Value = serde_json::from_slice(&fs::read(&index).unwrap()).unwrap();
    marks[&initial.id]["head"] = json!(first.backups[0].id);
    fs::write(&index, serde_json::to_vec(&marks).unwrap()).unwrap();
    assert!(
        x.b.hub_backup_restore(&x.sb, &initial.id).is_err(),
        "不得重定向旧备份的接收链头"
    );
    fs::remove_file(index).unwrap();
    assert!(x.b.hub_backup_restore(&x.sb, &initial.id).is_err());
}

#[test]
fn manual_backup_switches_between_two_receives_of_the_same_package_by_checkpoint() {
    let x = Pair::new();
    let first = x.first();
    let pre = first.backups[0].id.clone();
    let m = x.b.hub_backup_create(&x.sb, None).unwrap();
    let back = x.b.hub_backup_restore(&x.sb, &pre).unwrap();
    let plan = read(&x.b, &x.sb, &back, &x.full).unwrap();
    let again = receive(&x.b, &x.sb, &back, &plan, "second-attempt");
    assert_ne!(first.todos[0].id, again.todos[0].id);
    let n = x.b.hub_backup_create(&x.sb, None).unwrap();
    for (snap, expected) in [(&m, &first), (&n, &again)] {
        let st = x.b.hub_backup_restore(&x.sb, &snap.id).unwrap();
        let historic = json!(x
            .b
            .hub_handoff_history(
                &x.sb,
                from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision})).unwrap()
            )
            .unwrap());
        assert!(historic["entries"][0]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["localId"] == expected.todos[0].id
                && v["attachments"][0]["name"] == "附件.txt"));
    }
}

#[test]
fn reactivating_a_received_chain_verifies_all_private_files() {
    for replace in [true, false] {
        let x = Pair::new();
        let st = x.first();
        let ordinary = x.b.hub_backup_create(&x.sb, None).unwrap();
        let back = x.b.hub_backup_restore(&x.sb, &st.backups[0].id).unwrap();
        let path = fs::read_dir(x._b.path().join("hub-handoff-files"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let original = fs::read(&path).unwrap();
        if replace {
            fs::write(&path, b"other payload").unwrap()
        } else {
            fs::remove_file(&path).unwrap()
        }
        assert!(x.b.hub_backup_restore(&x.sb, &ordinary.id).is_err());
        let current = x.b.hub_state_read(&x.sb).unwrap();
        assert_eq!(back.revision, current.revision);
        assert!(current.todos.is_empty());
        assert!(
            !read(&x.b, &x.sb, &current, &x.full)
                .unwrap()
                .already_imported
        );
        if replace {
            assert_eq!(fs::read(&path).unwrap(), b"other payload")
        } else {
            assert!(!path.exists())
        }
        fs::write(path, original).unwrap();
        assert!(x.b.hub_backup_restore(&x.sb, &ordinary.id).is_ok());
    }
}

#[test]
fn office_rejects_generic_contacts_in_decoded_attributes_but_allows_namespaces() {
    for (author, clean) in [
        ("outside&#64;example.com", false),
        ("138&#45;0013&#45;8000", false),
        ("Reviewer", true),
    ] {
        let xml = format!(
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:ins w:author="{author}"/></w:document>"#
        );
        let zip =
            weave_app::archive::build_zip_bytes(&[("word/document.xml", xml.as_bytes())]).unwrap();
        assert_eq!(
            files::check_file("文档.docx", &zip, &mut Default::default(), None).is_ok(),
            clean,
            "{xml}"
        );
    }
}

#[test]
fn completed_local_task_and_unmodified_incoming_task_split_with_project() {
    let x = Pair::new();
    let st = x.first();
    let original = &st.todos[0].id;
    let st =
        x.b.hub_project_update(
            &x.sb,
            &st.projects[0].id,
            from_value(json!({"name":"接收方改名"})).unwrap(),
        )
        .unwrap();
    let st =
        x.b.hub_todo_upsert(
            &x.sb,
            from_value(json!({"id":original,"title":"本地独立核实","completed":true})).unwrap(),
            write_guard(&st, "done"),
        )
        .unwrap();
    let delta = x.delta(true, false);
    let preview = read(&x.b, &x.sb, &st, &delta).unwrap();
    let task = preview
        .items
        .iter()
        .find(|item| item.kind == Kind::Task)
        .unwrap();
    assert_eq!(task.title, "检查附图");
    assert_eq!(task.local_title.as_deref(), Some("本地独立核实"));
    assert_eq!(task.change, "conflict");
    let fork = receive(&x.b, &x.sb, &st, &preview, "fork");
    assert_eq!(fork.todos.len(), 2);
    for t in &fork.todos {
        let own = &t.id == original;
        assert_eq!(t.completed, own);
        assert_eq!(
            t.title,
            if own {
                "本地独立核实"
            } else {
                "检查附图"
            }
        );
        let key = if own {
            &x.q["basePackageId"]
        } else {
            &json!(preview.package_id)
        };
        let input = from_value(
            json!({"packageId":key,"todoId":t.id,"attachmentId":task.attachments[0].id}),
        )
        .unwrap();
        let path = x.out.path().join(format!("file-{own}.txt"));
        x.b.hub_handoff_attachment_export_to(
            &x.sb,
            &input,
            &write_guard(&x.b.hub_state_read(&x.sb).unwrap(), &format!("asset-{own}")),
            &path,
        )
        .unwrap();
        assert_eq!(fs::read(path).unwrap(), b"design sample");
    }
}

#[test]
fn touching_project_does_not_duplicate_the_project_or_pending_tasks() {
    let x = Pair::new();
    let st = x.first();
    let st = x.b.hub_project_touch(&x.sb, &st.projects[0].id).unwrap();
    let delta = x.delta(true, false);
    let p = read(&x.b, &x.sb, &st, &delta).unwrap();
    assert_eq!(p.items.len(), 1);
    assert_eq!(p.items[0].change, "changed");
    let updated = receive(&x.b, &x.sb, &st, &p, "update");
    assert_eq!(updated.projects.len(), 1);
    assert_eq!(updated.todos.len(), 1);
}

#[test]
fn deleted_explicit_target_can_be_remapped_without_stealing_local_task() {
    for deadline in [true, false] {
        let x = Pair::new();
        let own =
            x.b.hub_project_create(&x.sb, from_value(json!({"name":"原本地"})).unwrap())
                .unwrap()
                .projects[0]
                .id
                .clone();
        let st =
            x.b.hub_project_create(&x.sb, from_value(json!({"name":"新本地"})).unwrap())
                .unwrap();
        let other = st.projects.iter().find(|p| p.id != own).unwrap().id.clone();
        let mapped = |st: &HubState, text: &str, id: &str| {
            x.b.hub_handoff_import_preview(&x.sb,from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision,"text":text,"projectId":id})).unwrap())
        };
        let p = mapped(&st, &x.full, &own).unwrap();
        let st = receive(&x.b, &x.sb, &st, &p, "accept");
        let source = st
            .projects
            .iter()
            .find(|p| p.id != own && p.id != other)
            .unwrap();
        x.b.hub_project_update(
            &x.sb,
            &source.id,
            from_value(json!({"name":"本地修改"})).unwrap(),
        )
        .unwrap();
        let st = x.b.hub_project_delete(&x.sb, &own).unwrap();
        let d = x.delta(true, deadline);
        assert!(read(&x.b, &x.sb, &st, &d).is_err());
        assert!(mapped(&st, &d, &own).is_err());
        let p = mapped(&st, &d, &other).unwrap();
        let task = p.items.iter().find(|i| i.kind == Kind::Task).unwrap();
        assert_eq!(task.local_project_id.as_ref(), Some(&other));
        assert_eq!(task.change, "conflict");
        let fork = receive(&x.b, &x.sb, &st, &p, "fork");
        assert_eq!(fork.todos.len(), 2);
        assert!(fork
            .todos
            .iter()
            .any(|t| t.id == st.todos[0].id && t.project_id.is_none()));
        assert!(fork
            .todos
            .iter()
            .any(|t| t.id != st.todos[0].id && t.project_id.as_ref() == Some(&other)));
    }
}

#[test]
fn legacy_unchanged_tasks_use_verified_baseline_without_snapshot() {
    let x = Pair::new();
    let st = x.first();
    let mut raw = x.b.load_hub_state_raw(&st.space_id).unwrap();
    let row = raw.handoff.tasks.values().next().unwrap();
    assert!(!serde_json::to_string(row)
        .unwrap()
        .contains(&BASE64_STANDARD.encode(b"design sample")));
    raw.handoff.tasks.clear();
    x.b.persist_hub_state(&mut raw).unwrap();
    let st =
        x.b.hub_project_update(
            &x.sb,
            &st.projects[0].id,
            from_value(json!({"name":"本地早期"})).unwrap(),
        )
        .unwrap();
    let d = x.delta(true, false);
    let p = read(&x.b, &x.sb, &st, &d).unwrap();
    let fork = receive(&x.b, &x.sb, &st, &p, "old");
    assert_eq!(fork.todos.len(), 2);
}

#[test]
fn unselected_tasks_do_not_follow_a_project_split_and_unselected_project_is_not_recreated() {
    for omit_tasks in [false, true] {
        let mut x = Pair::new();
        let st = x.first();
        let st =
            x.b.hub_project_update(
                &x.sb,
                &st.projects[0].id,
                from_value(json!({"name":"本地留存"})).unwrap(),
            )
            .unwrap();
        if omit_tasks {
            x.q["tasks"] = json!([]);
        } else {
            x.q["projectIds"] = json!([]);
        }
        let d = x.delta(true, false);
        let p = read(&x.b, &x.sb, &st, &d).unwrap();
        let updated = receive(&x.b, &x.sb, &st, &p, "changed-selection");
        assert_eq!(updated.todos[0], st.todos[0]);
        if omit_tasks {
            assert_eq!(updated.todos.len(), 1);
            assert_eq!(updated.projects.len(), 2);
        } else {
            assert_eq!(updated.projects.len(), 1);
            assert_eq!(updated.todos.len(), 2);
            assert!(updated.todos.iter().any(|t| t.project_id.is_none()));
        }
    }
}

#[test]
fn ordinary_snapshot_restoring_deleted_task_checks_existing_chain_asset() {
    let x = Pair::new();
    let st = x.first();
    let pre = st.backups[0].id.clone();
    let active = x.b.hub_backup_create(&x.sb, None).unwrap();
    let removed =
        x.b.hub_todo_delete(&x.sb, &st.todos[0].id, write_guard(&st, "remove"))
            .unwrap();
    let empty = x.b.hub_backup_create(&x.sb, None).unwrap();
    let asset = fs::read_dir(x._b.path().join("hub-handoff-files"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::remove_file(&asset).unwrap();
    assert!(matches!(
        x.b.hub_backup_restore(&x.sb, &active.id),
        Err(Error::Query {
            code: "HANDOFF_CHECKSUM"
        })
    ));
    let unchanged = x.b.hub_state_read(&x.sb).unwrap();
    assert!(unchanged.todos.is_empty());
    assert_eq!(unchanged.revision, removed.revision);
    assert!(!asset.exists());
    let reset = x.b.hub_backup_restore(&x.sb, &pre).unwrap();
    assert!(reset.todos.is_empty());
    assert!(x
        .b
        .hub_backup_restore(&x.sb, &empty.id)
        .unwrap()
        .todos
        .is_empty());
    assert!(!asset.exists());
}

#[test]
fn older_snapshot_checks_superseded_asset_but_latest_snapshot_only_needs_the_replacement() {
    let x = Pair::new();
    let st = x.first();
    let pre = st.backups[0].id.clone();
    let old = x.b.hub_backup_create(&x.sb, None).unwrap();
    let asset = fs::read_dir(x._b.path().join("hub-handoff-files"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    // 先等夹具本次写入通知到达，避免它在增量预检已订阅后才使目录证明失效。
    let source = x._src.path().join("附件.txt");
    let replace = || fs::write(&source, b"updated design file").unwrap();
    #[cfg(target_os = "macos")]
    weave_app::browser::catalog::test_fs_events::after_write(&source, replace);
    #[cfg(not(target_os = "macos"))]
    replace();
    let d = x.delta(false, true);
    let p = read(&x.b, &x.sb, &st, &d).unwrap();
    assert_eq!(
        p.items[0].attachments[0].sha256,
        sha256_hex(b"updated design file")
    );
    let updated = receive(&x.b, &x.sb, &st, &p, "update");
    assert_eq!(updated.todos[0].id, st.todos[0].id);
    let current = x.b.hub_backup_create(&x.sb, None).unwrap();
    fs::write(&asset, b"foreign bytes").unwrap();
    assert!(matches!(
        x.b.hub_backup_restore(&x.sb, &old.id),
        Err(Error::Query {
            code: "HANDOFF_CHECKSUM"
        })
    ));
    assert_eq!(
        x.b.hub_state_read(&x.sb).unwrap().revision,
        updated.revision
    );
    x.b.hub_backup_restore(&x.sb, &pre).unwrap();
    let latest = x.b.hub_backup_restore(&x.sb, &current.id).unwrap();
    assert_eq!(latest.todos[0].due_date.as_deref(), Some("2028-03-14"));
    let input=from_value(json!({"packageId":p.package_id,"todoId":latest.todos[0].id,"attachmentId":p.items[0].attachments[0].id})).unwrap();
    let file = x.out.path().join("new-file.txt");
    x.b.hub_handoff_attachment_export_to(&x.sb, &input, &write_guard(&latest, "new-file"), &file)
        .unwrap();
    assert_eq!(fs::read(file).unwrap(), b"updated design file");
    assert_eq!(fs::read(&asset).unwrap(), b"foreign bytes");
}

#[test]
fn ordinary_snapshot_never_accepts_a_payload_only_digest_for_a_received_chain() {
    let x = Pair::new();
    let st = x.first();
    let saved = x.b.hub_backup_create(&x.sb, None).unwrap();
    let path = x.b.hub_backups_dir(&st.space_id).join(&saved.filename);
    let index = x._b.path().join("hub-state").join(format!(
        ".handoff-{}.backups",
        sha256_hex(st.space_id.as_bytes())
    ));
    let original = fs::read(&index).unwrap();
    let mut marks: Value = serde_json::from_slice(&original).unwrap();
    let mark = &mut marks[&saved.id];
    let original_head = mark["head"].clone();
    assert!(original_head.is_string());
    let bound = mark["hash"].clone();
    let raw = json!(sha256_hex(&fs::read(path).unwrap()));
    for (head, hash) in [
        (Value::Null, bound),
        (Value::Null, raw.clone()),
        (original_head, raw),
    ] {
        marks[&saved.id] = json!({"head":head,"hash":hash});
        fs::write(&index, serde_json::to_vec(&marks).unwrap()).unwrap();
        assert!(matches!(
            x.b.hub_backup_restore(&x.sb, &saved.id),
            Err(Error::Query {
                code: "HANDOFF_CHECKSUM"
            })
        ));
        let current = x.b.hub_state_read(&x.sb).unwrap();
        assert_eq!(current.revision, st.revision);
        assert!(
            read(&x.b, &x.sb, &current, &x.full)
                .unwrap()
                .already_imported
        );
    }
    fs::write(index, original).unwrap();
    let restored = x.b.hub_backup_restore(&x.sb, &saved.id).unwrap();
    assert!(
        read(&x.b, &x.sb, &restored, &x.full)
            .unwrap()
            .already_imported
    );
}
