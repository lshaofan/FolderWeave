use super::super::tests::write_guard;
use super::*;
use serde_json::{from_value, json, Value};
use tempfile::tempdir;

fn project(h: &Desktop, s: &str) -> HubState {
    h.hub_project_create(
        s,
        HubProjectCreateInput {
            name: "测试工程".into(),
            ..Default::default()
        },
    )
    .unwrap()
}
fn query(st: &HubState) -> Value {
    json!({"spaceId":st.space_id,"projectId":st.projects[0].id,"expectedRevision":st.revision})
}
fn read(h: &Desktop, s: &str, query: Value) -> Value {
    json!(h.hub_activity_read(s, from_value(query).unwrap()).unwrap())
}
#[test]
fn completion_uses_original_title_and_only_committed_transitions() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = project(&h, s);
    let id = &st.projects[0].id;
    let st = h
        .project_update(
            s,
            id,
            from_value(json!({"lifecycleStatus":"inProgress","notes":"禁止导出-12345"})).unwrap(),
            write_guard(&st, "progress"),
        )
        .unwrap();
    let st = h
        .hub_todo_upsert(
            s,
            from_value(json!({"projectId":id,"title":"交付前校验","kind":"task"})).unwrap(),
            write_guard(&st, "new"),
        )
        .unwrap();
    let tid = &st.todos[0].id;
    let complete = || {
        h.hub_todo_upsert(
            s,
            from_value(json!({"id":tid,"completed":true})).unwrap(),
            write_guard(&st, "done"),
        )
        .unwrap()
    };
    let done = complete();
    assert_eq!(done.revision, complete().revision);
    let changed = h
        .hub_todo_upsert(
            s,
            from_value(json!({"id":tid,"title":"后来的名称"})).unwrap(),
            write_guard(&done, "rename"),
        )
        .unwrap();
    let touched = h.hub_project_touch(s, id).unwrap();
    assert!(h
        .hub_activity_read(s, from_value(query(&changed)).unwrap())
        .is_err());
    let result = read(&h, s, query(&touched));
    let events = result["events"].as_array().unwrap();
    assert_eq!(events.len(), 3);
    assert_eq!(events[0]["title"], "交付前校验");
    assert_eq!(events[0]["kind"], "completion");
    assert_eq!(events[0]["objectId"], *tid);
    assert_eq!(events[0]["revision"], done.revision);
    assert_eq!(events[1]["action"], "project.lifecycleChanged");
    assert_eq!(events[2]["action"], "project.created");
    assert!(!result.to_string().contains("禁止导出"));
    assert!(!json!(touched).to_string().contains("交付前校验"));
    drop(h);
    let h = Desktop::new(home.path().into());
    assert_eq!(
        result,
        read(&h, &h.current().unwrap().session, query(&touched))
    );
}

#[test]
fn manual_dates_are_inclusive_and_filtered_without_duplicate_submissions() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = project(&h, s);
    let add = |st: &HubState, day: &str, key: &str| {
        h.hub_activity_add(s,from_value(json!({"projectId":st.projects[0].id,"date":day,"title":"现场复核","reason":"核实尺寸"})).unwrap(),write_guard(st,key))
    };
    assert!(add(&st, "2025-02-29", "bad").is_err());
    let first = add(&st, "2024-03-03", "week1").unwrap();
    assert_eq!(
        first.revision,
        add(&st, "2024-03-03", "week1").unwrap().revision
    );
    assert!(add(&st, "2024-03-04", "week1").is_err());
    let last = add(&first, "2024-03-04", "week2").unwrap();
    let mut q = query(&last);
    q["kinds"] = json!(["manual"]);
    for day in ["2024-03-03", "2024-03-04"] {
        q["from"] = json!(day);
        q["to"] = json!(day);
        let v = read(&h, s, q.clone());
        assert_eq!(v["events"].as_array().unwrap().len(), 1);
        assert_eq!(v["events"][0]["date"], day);
        assert_eq!(v["events"][0]["reason"], "核实尺寸");
    }
}

#[test]
fn only_persisted_review_rounds_count_and_are_bound_to_the_correct_project() {
    use weave_app::work::{calendar::CalendarSettings, review::ReviewSession};
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = project(&h, s);
    let mut a = json!(ReviewSession::new("首轮复审", "施工", "依据一").unwrap());
    a["projectId"] = json!(st.projects[0].id);
    a["comments"] = json!([{"id":"c","status":"pending","originalText":"私密底稿","anchorRecordId":"entry","linkedTaskIds":[],"rounds":[{"round":1,"fromStatus":"raised","toStatus":"pending","actor":"不可泄漏","replyText":"禁止导出","atMs":now_ms()}]}]);
    let mut b = a.clone();
    b["projectId"] = json!("another-project");
    let doc = json!({"version":1,"workItems":[],"manualProgressPercent":0,"lifecycleStatus":"inProgress","calendarSettings":CalendarSettings::default(),"reviewSessions":[a,b]});
    atomic_write_json(
        &home
            .path()
            .join("suite-state")
            .join(format!("{}-work-suite.json", st.space_id)),
        &doc,
    )
    .unwrap();
    let mut q = query(&st);
    q["kinds"] = json!(["review"]);
    let result = read(&h, s, q);
    assert_eq!(result["events"].as_array().unwrap().len(), 1);
    let e = &result["events"][0];
    assert_eq!(e["versionId"], "依据一");
    assert_eq!(e["available"], true);
    assert!(!result.to_string().contains("不可泄漏"));
    let review = |st: &HubState| {
        let mut q = query(st);
        q["eventId"] = e["id"].clone();
        h.hub_activity_review_read(s, from_value(q).unwrap())
    };
    assert_eq!(json!(review(&st).unwrap())["round"], 1);
    let annotate = |st: &HubState, key: &str| {
        h.hub_activity_add(
            s,
            from_value(json!({
                "projectId":st.projects[0].id,"title":"审查备注","relatedEventId":e["id"]
            }))
            .unwrap(),
            write_guard(st, key),
        )
    };
    let next = annotate(&st, "annotation").unwrap();
    assert_eq!(
        read(&h, s, query(&next))["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["relatedEventId"] == e["id"])
            .count(),
        1
    );
    let mut removed = doc;
    removed["reviewSessions"] = json!([]);
    atomic_write_json(
        &home
            .path()
            .join("suite-state")
            .join(format!("{}-work-suite.json", st.space_id)),
        &removed,
    )
    .unwrap();
    assert!(review(&next).is_err());
    assert!(annotate(&next, "stale-annotation").is_err());
}

fn report(st: &HubState, format: &str) -> Value {
    let mut q = query(st);
    q["from"] = json!("2024-02-26");
    q["to"] = json!("2024-03-03");
    q["format"] = json!(format);
    q
}
#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
#[test]
fn exact_preview_three_formats_are_private_editable_and_exclusive() {
    let home = tempdir().unwrap();
    let out = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = project(&h, s);
    let st=h.hub_activity_add(s,from_value(json!({"projectId":st.projects[0].id,"title":"尺寸 <&> 现场校验","reason":"电话 138-0013-8000 /Users/someone/secret","date":"2024-02-29"})).unwrap(),write_guard(&st,"added")).unwrap();
    let mut lines = None;
    for (format, ext) in [("markdown", "md"), ("docx", "docx"), ("pdf", "pdf")] {
        let preview = json!(h
            .hub_activity_report_preview(s, from_value(report(&st, format)).unwrap())
            .unwrap());
        assert_eq!(preview["count"], 1);
        assert!(preview["lines"].to_string().contains("现场校验"));
        assert!(!preview["lines"].to_string().contains("138-"));
        assert!(!preview["lines"].to_string().contains("someone"));
        assert_eq!(
            lines.get_or_insert_with(|| preview["lines"].clone()),
            &preview["lines"]
        );
        let input = from_value(json!({"previewId":preview["previewId"]})).unwrap();
        let guard = write_guard(&st, format);
        let file = out.path().join(format!("工作小结.{ext}"));
        let occupied = out.path().join(format!("原件.{ext}"));
        fs::write(&occupied, b"unchanged").unwrap();
        assert!(matches!(
            h.hub_activity_report_export_to(s, &input, &guard, &occupied),
            Err(Error::Query {
                code: "TARGET_EXISTS"
            })
        ));
        assert_eq!(fs::read(&occupied).unwrap(), b"unchanged");
        let saved = h
            .hub_activity_report_export_to(s, &input, &guard, &file)
            .unwrap();
        let repeated = out.path().join(format!("重试.{ext}"));
        assert_eq!(
            json!(saved),
            json!(h
                .hub_activity_report_export_to(s, &input, &guard, &repeated)
                .unwrap())
        );
        assert!(!repeated.exists());
        let bytes = fs::read(file).unwrap();
        match ext {
            "md" => assert!(String::from_utf8(bytes).unwrap().contains("现场校验")),
            "docx" => assert!(
                weave_preview::documents::extract_office_zip_preview("docx", &bytes)
                    .unwrap()
                    .pages
                    .iter()
                    .any(|p| p.text.contains("尺寸 <&> 现场校验"))
            ),
            _ => assert_eq!(
                weave_preview::documents::inspect_pdf_bytes(&bytes, None)
                    .unwrap()
                    .page_count,
                1
            ),
        }
    }
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 6);
}
#[test]
fn preview_reports_zero_and_rejects_invalid_ranges_or_stale_confirmation() {
    let home = tempdir().unwrap();
    let out = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = project(&h, s);
    let mut q = report(&st, "markdown");
    let v = json!(h
        .hub_activity_report_preview(s, from_value(q.clone()).unwrap())
        .unwrap());
    assert_eq!(v["count"], 0);
    q["to"] = json!("2023-02-29");
    assert!(h
        .hub_activity_report_preview(s, from_value(q).unwrap())
        .is_err());
    h.hub_project_touch(s, &st.projects[0].id).unwrap();
    let input = from_value(json!({"previewId":v["previewId"]})).unwrap();
    let guard = write_guard(&st, "late");
    assert!(h
        .hub_activity_report_export_to(s, &input, &guard, &out.path().join("报告.md"))
        .is_err());
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 0);
}

#[test]
fn reports_filter_historical_project_names_and_sensitive_reasons() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = project(&h, s);
    let id = &st.projects[0].id;
    let stage = h
        .project_update(
            s,
            id,
            from_value(json!({"lifecycleStatus":"inProgress"})).unwrap(),
            write_guard(&st, "advance"),
        )
        .unwrap();
    let renamed = h
        .project_update(
            s,
            id,
            from_value(json!({"name":"另一个名称"})).unwrap(),
            write_guard(&stage, "rename"),
        )
        .unwrap();
    let mut prefs = renamed.prefs;
    prefs.field_labels.insert(
        "name".into(),
        HubFieldDisplay {
            label: "项目名称".into(),
            visibility: "hidden".into(),
        },
    );
    let mut changed = h.hub_prefs_save(s, prefs).unwrap();
    for (op, reason) in [
        ("cost", "报价 ￥8,600"),
        ("fullpath", "/客户档案/合同.docx"),
        ("value", "验收 5 项"),
    ] {
        changed = h
            .hub_activity_add(
                s,
                from_value(json!({"projectId":id,"title":"已核对","reason":reason})).unwrap(),
                write_guard(&changed, op),
            )
            .unwrap();
    }
    let today = weave_app::library::standards_today().unwrap();
    let formats = &[
        "markdown",
        "docx",
        #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
        "pdf",
    ];
    for format in formats {
        let mut q = report(&changed, format);
        q["from"] = json!(today);
        q["to"] = json!(today);
        let v = json!(h
            .hub_activity_report_preview(s, from_value(q).unwrap())
            .unwrap());
        assert_eq!(v["count"], 5);
        let lines = v["lines"].to_string();
        assert!(lines.contains("验收 5 项"));
        for word in ["8,600", "客户档案", "测试工程", "另一个名称"] {
            assert!(!lines.contains(word), "{format}: {word}");
        }
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
fn late_access_failure_does_not_publish_or_keep_the_temporary_report() {
    let home = tempdir().unwrap();
    let out = tempdir().unwrap();
    let path = out.path().join("报告.md");
    let result = reports::publish(home.path(), &path, "md", b"private", || {
        Err(WorkspaceError::StaleRevision.into())
    });
    assert!(matches!(
        result,
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 0);
    reports::publish(home.path(), &path, "md", b"public", || Ok(())).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"public");
}

#[test]
fn manual_evidence_is_identity_bound_and_cannot_be_attached_hidden_or_after_revocation() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    super::super::tests::events::new_file(root.path().join("证明.txt"), b"original");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = project(&h, s);
    let p = &st.projects[0].id;
    let st = h
        .hub_project_link_folder_path(s, p, root.path(), None)
        .unwrap();
    let f = &st.projects[0].folders[0].id;
    let target = h
        .hub_target_resolve(
            s,
            from_value(json!({
                "spaceId":st.space_id,"projectId":p,"folderId":f,"expectedRevision":st.revision,
                "kind":"file","selector":{"by":"entry","relPath":["证明.txt"]}
            }))
            .unwrap(),
        )
        .unwrap();
    let add = |st: &HubState, key: &str| {
        h.hub_activity_add(s,from_value(json!({
        "projectId":p,"title":"现场复查","attachments":[{"kind":"file","spaceId":st.space_id,"projectId":p,"folderId":f,"stableId":target.stable_id,"catalogRevision":target.catalog_revision}]
    })).unwrap(),write_guard(st,key))
    };
    let saved = add(&st, "evidence").unwrap();
    let events = read(&h, s, query(&saved));
    assert_eq!(
        events["events"][0]["attachments"][0]["stableId"],
        target.stable_id
    );
    assert!(!events.to_string().contains("证明.txt"));
    let hidden = h
        .hub_project_canvas_meta_save(
            s,
            p,
            HubProjectCanvasMeta {
                hidden_exts: vec!["txt".into()],
                ..Default::default()
            },
            write_guard(&saved, "hidden"),
        )
        .unwrap();
    assert!(add(&hidden, "blocked").is_err());
    assert!(!read(&h, s, query(&hidden))
        .to_string()
        .contains(&target.stable_id));
    // 旧档中的按身份隐藏不依赖当前位置，不能从历史动态重新获得该编号。
    let mut raw = h.load_hub_state_raw(&hidden.space_id).unwrap();
    let meta = &mut raw.projects[0].canvas_meta;
    meta.hidden_exts.clear();
    meta.node_styles.insert(
        format!("target:{}", target.stable_id),
        HubCanvasNodeMeta {
            hidden: true,
            ..Default::default()
        },
    );
    h.persist_hub_state(&mut raw).unwrap();
    assert!(!read(&h, s, query(&raw))
        .to_string()
        .contains(&target.stable_id));
    assert!(add(&raw, "target-hidden").is_err());
    let revoked = h.hub_project_unlink_folder(s, p, f).unwrap();
    assert!(add(&revoked, "unlinked").is_err());
    assert!(!read(&h, s, query(&revoked))
        .to_string()
        .contains(&target.stable_id));
}

#[test]
fn today_and_report_tickets_require_the_original_window_space_and_revision() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let page = h
        .selected(s, h.begin(s).unwrap(), Some(files.path()))
        .unwrap()
        .unwrap();
    let label = h.detach(s, &page.cursor, None).unwrap();
    let peer = h.window(&label).unwrap();
    let st = project(&h, s);
    let today = h
        .hub_activity_today(s, from_value(query(&st)).unwrap())
        .unwrap();
    assert_eq!(today.today, read(&h, s, query(&st))["today"]);
    let mut wrong = query(&st);
    wrong["spaceId"] = json!("foreign");
    assert!(h.hub_activity_today(s, from_value(wrong).unwrap()).is_err());
    let v = json!(h
        .hub_activity_report_preview(s, from_value(report(&st, "markdown")).unwrap())
        .unwrap());
    let input = from_value(json!({"previewId":v["previewId"]})).unwrap();
    let guard = write_guard(&st, "wrong-window");
    assert!(peer.hub_activity_report_check(s, &input, &guard).is_err());
    peer.hub_activity_add(
        s,
        from_value(json!({"projectId":st.projects[0].id,"title":"他窗写入"})).unwrap(),
        write_guard(&st, "peer"),
    )
    .unwrap();
    assert!(h
        .hub_activity_today(s, from_value(query(&st)).unwrap())
        .is_err());
    assert!(h.hub_activity_report_check(s, &input, &guard).is_err());
    h.destroy_window(&label);
}

#[test]
fn hidden_fields_and_known_contacts_match_normalized_text_but_not_event_dates() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_project_create(s, from_value(json!({
        "name":"青岚  二期","code":"园区  乙","startDate":"2024-02-29","dueDate":"2024-03-01"
    })).unwrap()).unwrap();
    let st = h
        .hub_contact_upsert(
            s,
            from_value(json!({"name":"联系人  小孟","customFields":{"其他":"代号  琥珀"}}))
                .unwrap(),
            write_guard(&st, "person"),
        )
        .unwrap();
    let mut prefs = st.prefs;
    for key in ["name", "code", "startDate", "dueDate"] {
        prefs.field_labels.insert(
            key.into(),
            HubFieldDisplay {
                label: key.into(),
                visibility: "hidden".into(),
            },
        );
    }
    let mut st = h.hub_prefs_save(s, prefs).unwrap();
    for (op, reason) in [
        ("name", "落实青岚　二期"),
        ("code", "园区 乙"),
        ("start", "开工 2024-02-29"),
        ("due", "截止 2024-03-01"),
        ("contact", "联系人 小孟确认"),
        ("custom", "代号 琥珀确认"),
    ] {
        st=h.hub_activity_add(s,from_value(json!({"projectId":st.projects[0].id,"title":"校对","date":"2024-02-29","reason":reason})).unwrap(),write_guard(&st,op)).unwrap();
    }
    let lines = json!(h
        .hub_activity_report_preview(s, from_value(report(&st, "markdown")).unwrap())
        .unwrap())["lines"]
        .clone();
    assert_eq!(lines[0], "已隐去 · 工作小结");
    assert_eq!(lines.as_array().unwrap().len(), 8);
    for line in &lines.as_array().unwrap()[2..] {
        assert_eq!(line, "2024-02-29　手动记录　校对　已隐去");
    }
}

#[test]
fn lifecycle_update_after_removing_a_stage_preserves_the_unassigned_project() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = project(&h, s);
    let p = &st.projects[0];
    let mut prefs = st.prefs;
    prefs.stages.retain(|stage| stage.id != p.stage_id);
    assert!(!prefs.stages.is_empty());
    let st = h.hub_prefs_save(s, prefs).unwrap();
    let changed = h
        .project_update(
            s,
            &p.id,
            from_value(json!({"lifecycleStatus":"inProgress"})).unwrap(),
            write_guard(&st, "change"),
        )
        .unwrap();
    assert_eq!(changed.projects[0].stage_id, p.stage_id);
    let events = read(&h, s, query(&changed));
    assert_eq!(events["events"][0]["reason"], "未归类 · 进行中");
    assert!(h
        .project_update(
            s,
            &p.id,
            from_value(json!({"stageId":"unknown"})).unwrap(),
            write_guard(&changed, "bad-stage")
        )
        .is_err());
    assert_eq!(h.hub_state_read(s).unwrap().revision, changed.revision);
}

#[test]
fn real_review_transition_records_time_and_uses_the_comment_basis() {
    use weave_app::work::{calendar::CalendarSettings, review::ReviewSession};
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = project(&h, s);
    let mut a = json!(ReviewSession::new("审查", "施工", "整场快照").unwrap());
    a["projectId"] = json!(st.projects[0].id);
    a["comments"] = json!([{"id":"c","status":"pending","originalText":"意见","anchorRecordId":"entry","linkedTaskIds":[],"pinnedSnapshotId":"意见快照","rounds":[{"round":1,"fromStatus":"raised","toStatus":"pending","actor":"旧用户","replyText":"旧记录","atMs":0}]}]);
    let doc = json!({"version":1,"workItems":[],"manualProgressPercent":0,"lifecycleStatus":"inProgress","calendarSettings":CalendarSettings::default(),"reviewSessions":[a]});
    let path = home
        .path()
        .join("suite-state")
        .join(format!("{}-work-suite.json", st.space_id));
    atomic_write_json(&path, &doc).unwrap();
    let mut q = query(&st);
    q["kinds"] = json!(["review"]);
    assert_eq!(read(&h, s, q.clone())["events"], json!([]));
    let start = now_ms();
    h.work_review_comment_transition(
        s,
        "",
        a["id"].as_str().unwrap(),
        "c",
        "inProgress",
        Some("复核"),
    )
    .unwrap();
    let got = read(&h, s, q.clone());
    let rows = got["events"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert!((start..=now_ms()).contains(&rows[0]["at"].as_u64().unwrap()));
    assert_eq!(rows[0]["versionId"], "意见快照");
    let mut lookup = query(&st);
    lookup["eventId"] = rows[0]["id"].clone();
    let detail = json!(h
        .hub_activity_review_read(s, from_value(lookup.clone()).unwrap())
        .unwrap());
    assert_eq!(detail["submittedSnapshotId"], "意见快照");
    let mut doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    doc["reviewSessions"][0]["submittedSnapshotId"] = json!("下一场");
    atomic_write_json(&path, &doc).unwrap();
    assert_eq!(got, read(&h, s, q));
    doc["reviewSessions"][0]["comments"][0]["pinnedSnapshotId"] = json!("另一依据");
    atomic_write_json(&path, &doc).unwrap();
    assert!(h
        .hub_activity_review_read(s, from_value(lookup).unwrap())
        .is_err());
}

#[test]
fn nested_permissions_cannot_bypass_hidden_evidence_after_unlink_either_direction() {
    use super::super::tests::events;
    for selected_parent in [false, true] {
        let home = tempdir().unwrap();
        let root = tempdir().unwrap();
        let child = root.path().join("子");
        fs::create_dir(&child).unwrap();
        events::new_file(child.join("甲.txt"), b"sample");
        events::new_file(root.path().join("乙.txt"), b"other");
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let st = project(&h, s);
        let p = &st.projects[0].id;
        let st = h
            .hub_project_link_folder_path(s, p, root.path(), None)
            .unwrap();
        let parent_id = &st.projects[0].folders[0].id;
        let st = h.hub_project_link_folder_path(s, p, &child, None).unwrap();
        let child_id = &st.projects[0]
            .folders
            .iter()
            .find(|f| &f.id != parent_id)
            .unwrap()
            .id;
        let (selected, blocked, path, hidden) = if selected_parent {
            (parent_id, child_id, vec!["子", "甲.txt"], "甲.txt")
        } else {
            (child_id, parent_id, vec!["甲.txt"], "子")
        };
        let target = |folder: &str, path: Vec<&str>| {
            let t=h.hub_target_resolve(s,from_value(json!({
                "spaceId":st.space_id,"projectId":p,"folderId":folder,"expectedRevision":st.revision,
                "kind":"file","selector":{"by":"entry","relPath":path}
            })).unwrap()).unwrap();
            json!({"spaceId":st.space_id,"projectId":p,"folderId":folder,"kind":"file","stableId":t.stable_id,"catalogRevision":t.catalog_revision})
        };
        let attachment = target(selected, path);
        let sibling = target(parent_id, vec!["乙.txt"]);
        let add = |st: &HubState, key: &str, evidence: &Value| {
            h.hub_activity_add(
                s,
                from_value(json!({"projectId":p,"title":"确认","attachments":[evidence]})).unwrap(),
                write_guard(st, key),
            )
        };
        let st = add(&st, "attach", &attachment).unwrap();
        let attached = |st: &HubState| {
            read(&h, s, query(st))
                .to_string()
                .contains(attachment["stableId"].as_str().unwrap())
        };
        assert!(attached(&st));
        let mut meta = HubProjectCanvasMeta::default();
        meta.node_styles.insert(
            format!("{blocked}::{hidden}"),
            HubCanvasNodeMeta {
                hidden: true,
                ..Default::default()
            },
        );
        let st = h
            .hub_project_canvas_meta_save(s, p, meta, write_guard(&st, "hide"))
            .unwrap();
        assert!(!attached(&st));
        assert!(add(&st, "hidden", &attachment).is_err());
        let st = h.hub_project_unlink_folder(s, p, blocked).unwrap();
        assert!(!attached(&st));
        assert!(add(&st, "revoked", &attachment).is_err());
        if selected_parent {
            let st = add(&st, "other", &sibling).unwrap();
            assert!(read(&h, s, query(&st))
                .to_string()
                .contains(sibling["stableId"].as_str().unwrap()));
        }
    }
}

#[test]
fn outward_report_masks_phone_variants_and_restricted_canvas_text_but_keeps_versions() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h
        .hub_project_create(s, from_value(json!({"name":"Internal_方案"})).unwrap())
        .unwrap();
    let st = h
        .hub_contact_upsert(
            s,
            from_value(json!({"name":"小孟","phone":"01088886666"})).unwrap(),
            write_guard(&st, "contact"),
        )
        .unwrap();
    let meta=from_value(json!({
        "topics":[{"id":"secret","name":"澜山水坝"}],
        "freeCards":[{"id":"a","kind":"topic","title":"机房草案","content":"甲方复议"}],
        "nodeStyles":{"topic:secret":{"visibility":"private"},"card:a":{"visibility":"internal","note":"议价空间"}}
    })).unwrap();
    let mut st = h
        .hub_project_canvas_meta_save(s, &st.projects[0].id, meta, write_guard(&st, "meta"))
        .unwrap();
    for reason in [
        "(010) 8888-6666",
        "电话 010-88886666",
        "internal_审查",
        "资料澜山水坝",
        "复核机房草案",
        "甲方复议",
        "议价空间",
        "终稿 2024-02-29 V12.3",
    ] {
        let op = Uuid::new_v4().to_string();
        st=h.hub_activity_add(s,from_value(json!({"projectId":st.projects[0].id,"title":"校对","date":"2024-02-29","reason":reason})).unwrap(),write_guard(&st,&op)).unwrap();
    }
    let lines = json!(h
        .hub_activity_report_preview(s, from_value(report(&st, "markdown")).unwrap())
        .unwrap())["lines"]
        .clone();
    assert_eq!(lines[0], "已隐去 · 工作小结", "{lines}");
    assert_eq!(
        lines
            .as_array()
            .unwrap()
            .iter()
            .filter(|l| l.as_str().unwrap().ends_with("校对　已隐去"))
            .count(),
        7,
        "{lines}"
    );
    assert!(lines.to_string().contains("2024-02-29 V12.3"));
}
