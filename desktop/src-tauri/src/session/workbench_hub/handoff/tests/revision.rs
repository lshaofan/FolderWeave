use super::*;

#[test]
fn handoff_standard_code_allows_only_a_standard_and_cannot_turn_an_ordinary_item_into_one() {
    let (home, src) = (tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (st, mut q) = seed(&h, s, src.path());
    let mut st = h.load_hub_state_raw(&st.space_id).unwrap();
    q["libraryIds"] = json!(["gb"]);
    for (kind, code, allow) in [
        ("ordinary", "GB-1", false),
        ("type-standards", "GB/T 50378-2026", true),
        ("type-standards", "../T 50378-2026", false),
        ("type-standards", "/Users/A", false),
    ] {
        st.library_items = vec![from_value(
            json!({"id":"gb","title":"国家规范","typeId":kind,"code":code,"date":"1960-01-02"}),
        )
        .unwrap()];
        h.persist_hub_state(&mut st).unwrap();
        q["expectedRevision"] = json!(st.revision);
        assert_eq!(
            h.hub_handoff_preview(s, from_value(q.clone()).unwrap())
                .is_ok(),
            allow,
            "{kind} {code}"
        );
    }
}

#[test]
fn known_names_are_filtered_from_pdf_and_office_metadata() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let old = h.hub_state_read(s).unwrap();
    let st = h
        .hub_contact_upsert(
            s,
            from_value(json!({"name":"AliceMarsh"})).unwrap(),
            write_guard(&old, "person"),
        )
        .unwrap();
    let st = h.load_hub_state_raw(&st.space_id).unwrap();
    let (_, privacy) = reports::scope_checker(&st, &[], vec![], "");
    for (value, allow) in [("OpenDesign", true), ("AliceMarsh", false)] {
        let pdf = format!("%PDF-1.4\n({value}) Tj\n%%EOF");
        let xml = format!(r#"<document><p w:author="{value}">Title</p></document>"#);
        let zip =
            weave_app::archive::build_zip_bytes(&[("word/document.xml", xml.as_bytes())]).unwrap();
        for (name, bytes) in [
            ("正文.pdf", pdf.as_bytes()),
            ("元数据.docx", zip.as_slice()),
        ] {
            assert_eq!(
                targets::delivery::handoff::check_file(
                    name,
                    bytes,
                    &mut Default::default(),
                    Some(&privacy)
                )
                .is_ok(),
                allow,
                "{name} {value}"
            );
        }
    }
}

#[test]
fn delta_preserves_explicit_local_project_and_contact_unless_remapped() {
    let (home, src, peer, out) = (
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
    );
    let a = Desktop::new(home.path().into());
    let sa = &a.current().unwrap().session;
    let (st, mut q) = seed(&a, sa, src.path());
    q["projectIds"] = json!([]);
    let p = a
        .hub_handoff_preview(sa, from_value(q.clone()).unwrap())
        .unwrap();
    let full = send(&a, sa, &st, &p, out.path(), "first");
    let st = a.hub_state_read(sa).unwrap();
    q["basePackageId"] = json!(p.package_id);
    q["expectedRevision"] = json!(st.revision);
    q["tasks"][0]["dueDate"] = json!("2028-03-01");
    let d = a.hub_handoff_preview(sa, from_value(q).unwrap()).unwrap();
    let delta = send(&a, sa, &st, &d, out.path(), "changed");
    let b = Desktop::new(peer.path().into());
    let sb = &b.current().unwrap().session;
    let local = b
        .hub_project_create(sb, from_value(json!({"name":"本机甲"})).unwrap())
        .unwrap();
    let local = b
        .hub_contact_upsert(
            sb,
            from_value(json!({"name":"接收人"})).unwrap(),
            write_guard(&local, "contact"),
        )
        .unwrap();
    let p=b.hub_handoff_import_preview(sb,from_value(json!({"spaceId":local.space_id,"expectedRevision":local.revision,"text":full,"projectId":local.projects[0].id,"roleMappings":{"校核":local.contacts[0].id}})).unwrap()).unwrap();
    let first = receive(&b, sb, &local, &p, "apply-first");
    let p = read(&b, sb, &first, &delta).unwrap();
    let second = receive(&b, sb, &first, &p, "apply-second");
    assert_eq!(second.todos[0].project_id, first.todos[0].project_id);
    assert_eq!(
        second.todos[0].assignee_contact_id,
        first.todos[0].assignee_contact_id
    );
    assert_eq!(json!(p.items[0])["localAssigneeId"], local.contacts[0].id);
    let back = b.hub_backup_restore(sb, &first.backups[0].id).unwrap();
    assert!(read(&b, sb, &back, &delta).is_err());
    assert!(!read(&b, sb, &back, &full).unwrap().already_imported);
}

#[test]
fn interrupted_export_is_only_registered_after_reselecting_exact_package() {
    let (home, src, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (st, q) = seed(&h, s, src.path());
    let plan = h.hub_handoff_preview(s, from_value(q).unwrap()).unwrap();
    let input = from_value(json!({"previewId":plan.preview_id})).unwrap();
    let path = out.path().join("交接.fwhandoff");
    save::INTERRUPT.set(true);
    assert!(h
        .hub_handoff_export_to(s, &input, &write_guard(&st, "interrupted"), &path)
        .is_err());
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let history = json!(h
        .hub_handoff_history(
            s,
            from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision})).unwrap()
        )
        .unwrap());
    assert_eq!(history["entries"][0]["pending"], true);
    let text = fs::read_to_string(&path).unwrap();
    let p = read(&h, s, &st, &text).unwrap();
    assert_eq!(json!(p)["recoverExport"], true);
    assert!(p.items.is_empty());
    let state = receive(&h, s, &st, &p, "register");
    assert_eq!(state.todos.len(), 1);
    assert!(h
        .load_hub_state_raw(&state.space_id)
        .unwrap()
        .handoff
        .baseline(&plan.package_id, true)
        .is_ok());
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 1);
    assert!(
        h.hub_handoff_export_to(s, &input, &write_guard(&st, "interrupted"), &path)
            .unwrap()
            .saved
    );
}

#[test]
fn fitz_pdf_text_in_hex_or_compressed_stream_is_filtered() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let old = h.hub_state_read(s).unwrap();
    let st = h
        .hub_contact_upsert(
            s,
            from_value(json!({"name":"AliceMarsh"})).unwrap(),
            write_guard(&old, "person"),
        )
        .unwrap();
    let st = h.load_hub_state_raw(&st.space_id).unwrap();
    let (_, privacy) = reports::scope_checker(&st, &[], vec![], "");
    // 与真实 PDF 生成器相同的文字指令，并验证无私密值的普通文件。
    let allowed = |bytes: &[u8]| {
        files::check_file("审查.pdf", bytes, &mut Default::default(), Some(&privacy)).is_ok()
    };
    if let Ok(samples) = std::env::var("FW_HANDOFF_TEST_FITZ") {
        for sample in samples.split(',') {
            let (want, encoded) = sample.split_once(':').unwrap();
            assert_eq!(
                allowed(&BASE64_STANDARD.decode(encoded).unwrap()),
                want == "public"
            );
        }
    }
    for (compressed,expected,body) in [
        (false,true,"CnEKQlQKMSAwIDAgMSA0MCA3ODIgVG0KL2hlbHYgMTEgVGYgWzw0ZjcwNjU2ZTQ0NjU3MzY5Njc2ZT5dVEoKRVQKUQo="),
(false,false,"CnEKQlQKMSAwIDAgMSA0MCA3ODIgVG0KL2hlbHYgMTEgVGYgWzw0MTZjNjk2MzY1NGQ2MTcyNzM2OD5dVEoKRVQKUQo="),
(true,true,"eJzjKuRyCuEyVDAAQkMFEwMFcwsjhZBcLv2M1JwyBUNDhZA0hWgbkzRzAzNTs1QTEzNTc2MzSzNzs1S72BAvLtcQrkAuAP8ZD2U="),
(true,false,"eJzjKuRyCuEyVDAAQkMFEwMFcwsjhZBcLv2M1JwyBUNDhZA0hWgbE0OzZDNLM2MzU5MUM0NzI3NjMwu72BAvLtcQrkAuAPs3Dys=")
    ] {
        let raw=BASE64_STANDARD.decode(body).unwrap();
        let filter=if compressed {"/Filter/FlateDecode"} else {""};
        let mut doc=format!("%PDF-1.7\n6 0 obj\n<</Length {}{filter}>>\nstream\n",raw.len()).into_bytes();
        doc.extend(raw);
        doc.extend(b"\nendstream\nendobj\n%%EOF");
        assert_eq!(allowed(&doc),expected,"compressed={compressed}");
    }
}

#[test]
fn removal_preview_disambiguates_locally_without_serializing_titles_or_identifiers() {
    let (home, src, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (st, mut q) = seed(&h, s, src.path());
    let st = h
        .hub_todo_upsert(
            s,
            from_value(json!({"kind":"task","title":"独立核查"})).unwrap(),
            write_guard(&st, "more"),
        )
        .unwrap();
    q["expectedRevision"] = json!(st.revision);
    let extra = st.todos.iter().find(|t| t.title == "独立核查").unwrap();
    q["tasks"]
        .as_array_mut()
        .unwrap()
        .push(json!({"todoId":extra.id}));
    let p = h
        .hub_handoff_preview(s, from_value(q.clone()).unwrap())
        .unwrap();
    let full = send(&h, s, &st, &p, out.path(), "full");
    assert!(!full.contains(&extra.id));
    q["basePackageId"] = json!(p.package_id);
    q["tasks"] = json!([]);
    let st = h.hub_state_read(s).unwrap();
    q["expectedRevision"] = json!(st.revision);
    let p = h.hub_handoff_preview(s, from_value(q).unwrap()).unwrap();
    assert_eq!(p.items.len(), 2);
    let row = p.items.iter().find(|i| i.title == "独立核查").unwrap();
    assert_eq!(json!(row)["localTaskId"], extra.id);
    let text = send(&h, s, &st, &p, out.path(), "removed");
    for token in ["独立核查", "检查附图", extra.id.as_str()] {
        assert!(!text.contains(token))
    }
    let peer = tempdir().unwrap();
    let b = Desktop::new(peer.path().into());
    let sb = &b.current().unwrap().session;
    let blank = b.hub_state_read(sb).unwrap();
    let incoming = read(&b, sb, &blank, &full).unwrap();
    let first = receive(&b, sb, &blank, &incoming, "apply-full");
    let first = b
        .hub_contact_upsert(
            sb,
            from_value(json!({"name":"独立核查"})).unwrap(),
            write_guard(&first, "hide"),
        )
        .unwrap();
    let view = read(&b, sb, &first, &text).unwrap();
    let masked = view.items.iter().find(|v| v.key == row.key).unwrap();
    assert!(
        masked.title.is_empty()
            && masked.local_title.is_none()
            && masked.local_task_id.is_none()
            && masked.local_project_id.is_none()
    );
    assert!(view
        .items
        .iter()
        .any(|v| v.title == "检查附图" && v.local_task_id.is_some()));
}

#[test]
fn abandoned_unverified_dispatch_never_replays_or_invalidates_ordinary_imports() {
    let (home, src, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (st, q) = seed(&h, s, src.path());
    let p = h.hub_handoff_preview(s, from_value(q).unwrap()).unwrap();
    let input = from_value(json!({"previewId":p.preview_id})).unwrap();
    let request = write_guard(&st, "out");
    let path = out.path().join("发包.fwhandoff");
    fs::write(&path, b"old").unwrap();
    assert!(h.hub_handoff_export_to(s, &input, &request, &path).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"old");
    assert!(h
        .load_hub_state_raw(&st.space_id)
        .unwrap()
        .handoff
        .pending
        .is_empty());
    let path = out.path().join("retry.fwhandoff");
    save::INTERRUPT.set(true);
    assert!(h.hub_handoff_export_to(s, &input, &request, &path).is_err());
    let raw = fs::read_to_string(&path).unwrap();
    assert!(read(&h, s, &st, &format!("{raw}\n")).is_err());
    let cancel = || {
        h.hub_handoff_abandon(
            s,
            from_value(json!({"packageId":p.package_id})).unwrap(),
            write_guard(&st, "cancel"),
        )
    };
    let fresh = cancel().unwrap();
    assert_eq!(fresh.revision, cancel().unwrap().revision);
    assert_eq!(fs::read_to_string(&path).unwrap(), raw);
    assert!(h.hub_handoff_export_check(s, &input, &request).is_err());
    assert!(!read(&h, s, &fresh, &raw).unwrap().recover_export);
}
