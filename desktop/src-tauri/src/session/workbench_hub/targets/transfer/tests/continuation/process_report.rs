use super::*;

fn step(c: &mut Case, file: &str, op: &str) -> Value {
    c.req["newName"] = json!(file);
    c.req["expectedRevision"] = json!(c.state.revision);
    let v = preview(&c.h, &c.s, c.req.clone()).unwrap();
    c.state = weave_app::browser::catalog::test_fs_events::after_rename(
        &c.dest.path().join(file),
        || confirm(&c.h, &c.s, &c.state, &v, op).unwrap(),
    );
    let files = versions(&c.h, &c.s, &c.state, &c.q.project_id);
    files["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["relPath"] == json!([file]))
        .unwrap()
        .clone()
}

fn query(c: &Case, end: &Value) -> Value {
    json!({"spaceId":c.q.space_id,"projectId":c.q.project_id,"expectedRevision":c.state.revision,
        "groupId":c.req["continuation"]["groupId"], "endId":end["stableId"],
        "cutoff":weave_app::library::standards_today().unwrap()})
}

fn report(c: &Case, q: &Value) -> Result<Value> {
    c.h.hub_process_report_preview(&c.s, from_value(q.clone()).unwrap())
        .map(|p| json!(p))
}

#[test]
fn follows_real_evidence_and_omits_paths_and_optional_content_by_default() {
    let mut c = setup();
    let end = step(&mut c, "会签 V3.txt", "copy");
    let mut q = query(&c, &end);
    let p = report(&c, &q).unwrap();
    assert_eq!(p["count"], 2);
    assert_eq!(p["deliveryCount"], 0);
    let text = p["lines"].to_string();
    assert!(
        text.contains("合同.txt") && text.contains("会签 V3.txt"),
        "{text}"
    );
    for private in [
        "b.txt",
        "核对会签页",
        "现场会议",
        "相对路径",
        "后改",
        c.source.path().to_str().unwrap(),
    ] {
        assert!(!text.contains(private), "{text}");
    }
    q["includeReasons"] = json!(true);
    q["includePaths"] = json!(true);
    let text = report(&c, &q).unwrap()["lines"].to_string();
    assert!(
        text.contains("核对会签页") && text.contains("现场会议") && text.contains("相对路径"),
        "{text}"
    );
}

fn endpoint(c: &Case, folder: &str, path: &[&str]) -> Value {
    let t =
        c.h.hub_target_resolve(
            &c.s,
            HubTargetQuery {
                expected_revision: c.state.revision,
                folder_id: folder.into(),
                kind: if path.is_empty() {
                    TargetKind::Folder
                } else {
                    TargetKind::File
                },
                selector: Selector::Entry {
                    rel_path: path.iter().map(|x| x.to_string()).collect(),
                },
                ..c.q.clone()
            },
        )
        .unwrap();
    json!({"spaceId":t.space_id,"projectId":t.project_id,"folderId":t.folder_id,"kind":t.kind,
    "stableId":t.stable_id,"catalogRevision":t.catalog_revision})
}

fn next(c: &mut Case, base: &str, file: &str, reason: &str) -> Value {
    let folder = c.req["destination"]["folderId"]
        .as_str()
        .unwrap()
        .to_owned();
    let from = endpoint(c, &folder, &[base]);
    let to = endpoint(c, &folder, &[]);
    c.req["sources"][0] = json!({"projectId":c.q.project_id,"folderId":folder,"relPath":[base],"catalogRevision":from["catalogRevision"]});
    c.req["destination"]["catalogRevision"] = to["catalogRevision"].clone();
    c.req["continuation"]["baseId"] = from["stableId"].clone();
    c.req["continuation"]["reason"] = json!(reason);
    step(c, file, &uuid())
}

fn ship(c: &mut Case, file: &str, ordinal: usize) {
    let folder = c.req["destination"]["folderId"].as_str().unwrap();
    let from = endpoint(c, folder, &[file]);
    let action = json!({"projectId":c.q.project_id,"action":{"op":"setFinal","groupId":c.req["continuation"]["groupId"],
    "recordId":from["stableId"]},"selections":[{"stableId":from["stableId"],"catalogRevision":from["catalogRevision"],"folderId":folder}]});
    c.state =
        c.h.hub_versions_edit(
            &c.s,
            from_value(action).unwrap(),
            write_guard(&c.state, &uuid()),
        )
        .unwrap();
    let dest = endpoint(c, &c.q.folder_id, &[]);
    let from = endpoint(c, folder, &[file]);
    let name = format!("交付记录{ordinal}");
    let q = json!({"spaceId":c.q.space_id,"projectId":c.q.project_id,"expectedRevision":c.state.revision,
    "selection":[from],"destination":dest,"recipient":format!("接收小组{ordinal}"),"purpose":"审核","outputName":name,"mode":"zip"});
    let p = json!(c
        .h
        .hub_delivery_preview(&c.s, from_value(q).unwrap())
        .unwrap());
    assert_eq!(p["canApply"], true, "{p}");
    c.state = weave_app::browser::catalog::test_fs_events::after_rename(
        &c.source.path().join(format!("{name}.zip")),
        || {
            c.h.hub_delivery_apply(
                &c.s,
                p["previewId"].as_str().unwrap(),
                true,
                false,
                write_guard(&c.state, &uuid()),
            )
            .unwrap()
        },
    );
}

#[test]
fn seven_steps_two_deliveries_rename_after_change_and_both_formats_share_the_reviewed_lines() {
    let mut c = setup();
    let mut end = step(&mut c, "会签 V3.txt", "v3");
    ship(&mut c, "会签 V3.txt", 3);
    for i in 4..=8 {
        end = next(
            &mut c,
            &format!("会签 V{}.txt", i - 1),
            &format!("会签 V{i}.txt"),
            &format!("校验步骤{i}"),
        );
        if i == 7 {
            ship(&mut c, "会签 V7.txt", 7);
        }
    }
    next(&mut c, "会签 V3.txt", "旁支.txt", "不相关理由");
    let q = query(&c, &end);
    drop(c.h);
    c.h = Desktop::new(c.home.path().into());
    c.s = c.h.current().unwrap().session;
    let old = c.dest.path().join("会签 V3.txt");
    let renamed = c.dest.path().join("更正.txt");
    events::rename(old, &renamed);
    after_write(&renamed, || {
        fs::write(&renamed, b"changed after delivery").unwrap()
    });
    let p = report(&c, &q).unwrap();
    assert_eq!(p["count"], 7);
    assert_eq!(p["deliveryCount"], 2);
    for private in [
        "接收小组",
        "旁支",
        "不相关理由",
        "已修改",
        "已后改",
        "相对路径",
    ] {
        assert!(!p["lines"].to_string().contains(private), "{p}");
    }
    let mut q = q;
    for flag in ["includeRecipients", "includeReasons", "includeChanges"] {
        q[flag] = json!(true);
    }
    let p = report(&c, &q).unwrap();
    let lines = p["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 11);
    assert!(lines[3].as_str().unwrap().contains("更正.txt"));
    assert!(lines[4].as_str().unwrap().contains("交付后已修改"));
    assert!(lines[4].as_str().unwrap().contains("接收小组3"));
    assert!(lines[9].as_str().unwrap().contains("接收小组7"));
    assert!(lines[10].as_str().unwrap().contains("校验步骤8"));
    assert!(!p.to_string().contains("旁支"));
    assert!(!p.to_string().contains("不相关理由"));
    let out = tempdir().unwrap();
    for format in ["docx", "pdf"] {
        let input = from_value(json!({"previewId":p["previewId"],"format":format})).unwrap();
        let guard = write_guard(&c.state, format);
        let path = out.path().join(format!("记录.{format}"));
        let first =
            c.h.hub_process_report_export_to(&c.s, &input, &guard, &path)
                .unwrap();
        assert_eq!(
            first,
            c.h.hub_process_report_export_to(
                &c.s,
                &input,
                &guard,
                &out.path().join(format!("重复.{format}"))
            )
            .unwrap()
        );
        let bytes = fs::read(path).unwrap();
        if format == "docx" {
            let doc = weave_preview::documents::extract_office_zip_preview("docx", &bytes).unwrap();
            let text = doc
                .pages
                .iter()
                .map(|p| p.text.as_str())
                .collect::<String>();
            assert!(
                text.contains("共 7 步") && text.contains("2 次交付") && text.contains("接收小组7"),
                "{text}"
            );
        } else {
            assert!(
                weave_preview::documents::inspect_pdf_bytes(&bytes, None)
                    .unwrap()
                    .page_count
                    >= 1
            );
        }
    }
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 2);
}

#[test]
fn promoted_source_id_still_counts_its_verified_final_delivery() {
    use crate::session::workbench_hub::targets::collection::tests::bind_from_second_workspace;
    let mut c = setup();
    let end = step(&mut c, "会签 V3.txt", "copy");
    let other = tempdir().unwrap();
    bind_from_second_workspace(other.path(), c.source.path());
    let src = endpoint(&c, &c.q.folder_id, &["合同.txt"]);
    assert_ne!(src["stableId"], c.req["continuation"]["baseId"]);
    let dest = endpoint(&c, c.req["destination"]["folderId"].as_str().unwrap(), &[]);
    let d = json!({"spaceId":c.q.space_id,"projectId":c.q.project_id,"expectedRevision":c.state.revision,
    "selection":[src],"destination":dest,"recipient":"接收小组","purpose":"审核","outputName":"发布","mode":"zip"});
    let p = json!(c
        .h
        .hub_delivery_preview(&c.s, from_value(d).unwrap())
        .unwrap());
    assert_eq!(p["canApply"], true, "{p}");
    c.state = weave_app::browser::catalog::test_fs_events::after_rename(
        &c.dest.path().join("发布.zip"),
        || {
            c.h.hub_delivery_apply(
                &c.s,
                p["previewId"].as_str().unwrap(),
                true,
                false,
                write_guard(&c.state, &uuid()),
            )
            .unwrap()
        },
    );
    let p = report(&c, &query(&c, &end)).unwrap();
    assert_eq!(p["deliveryCount"], 1, "{p}");
}

#[test]
fn cutoff_uses_local_evidence_dates_and_never_invents_a_missing_date() {
    let mut c = setup();
    let first = step(&mut c, "会签 V3.txt", "first");
    ship(&mut c, "会签 V3.txt", 3);
    let end = next(&mut c, "会签 V3.txt", "会签 V4.txt", "末步理由");
    let now = now_ms();
    let before = now - 4 * 86_400_000;
    let mut st = c.h.load_hub_state_raw(&c.state.space_id).unwrap();
    let locate = |row: &Value| {
        row["steps"][0]["continuation"]["registered"]["recordId"] == first["stableId"]
    };
    for b in st.transfers.values_mut() {
        let mut row = json!(b);
        if locate(&row) {
            row["steps"][0]["continuation"]["registered"]["atMs"] = json!(before);
            *b = from_value(row).unwrap();
        }
    }
    let receipt = st.deliveries.values_mut().next().unwrap();
    let mut row = json!(receipt);
    row["summary"]["createdAt"] = json!(before + 86_400_000);
    *receipt = from_value(row).unwrap();
    c.h.persist_hub_state(&mut st).unwrap();
    c.state = st;
    let mut q = query(&c, &end);
    q["cutoff"] = json!("2023-02-29");
    assert!(matches!(
        report(&c, &q),
        Err(Error::Query {
            code: "INVALID_INPUT"
        })
    ));
    let date = |ms| json!(weave_app::library::local_date_ms(ms).unwrap());
    q["cutoff"] = date(before - 86_400_000);
    assert!(matches!(
        report(&c, &q),
        Err(Error::Query {
            code: "PROCESS_EMPTY"
        })
    ));
    q["cutoff"] = date(before);
    let p = report(&c, &q).unwrap();
    assert_eq!(p["count"], 2);
    assert_eq!(p["deliveryCount"], 0);
    q["cutoff"] = date(before + 86_400_000);
    let p = report(&c, &q).unwrap();
    assert_eq!(p["count"], 2);
    assert_eq!(p["deliveryCount"], 1);
    assert!(!p["lines"].to_string().contains("会签 V4.txt"));
    for b in c.state.transfers.values_mut() {
        let mut row = json!(b);
        if locate(&row) {
            row["steps"][0]["continuation"]["registered"]["atMs"] = json!(0);
            *b = from_value(row).unwrap();
        }
    }
    c.h.persist_hub_state(&mut c.state).unwrap();
    assert!(matches!(
        report(&c, &query(&c, &end)),
        Err(Error::Query {
            code: "DATE_UNAVAILABLE"
        })
    ));
}

#[test]
fn scoped_previews_cannot_publish_after_rename_replacement_or_intervening_revision() {
    let mut c = setup();
    let end = step(&mut c, "会签 V3.txt", "copy");
    let q = query(&c, &end);
    let out = tempdir().unwrap();
    let path = out.path().join("过程.docx");
    let issue = || {
        let p = report(&c, &q).unwrap();
        from_value(json!({"previewId":p["previewId"],"format":"docx"})).unwrap()
    };
    let guard = write_guard(&c.state, "share");
    let first = issue();
    let page =
        c.h.selected(&c.s, c.h.begin(&c.s).unwrap(), Some(out.path()))
            .unwrap()
            .unwrap();
    let label = c.h.detach(&c.s, &page.cursor, None).unwrap();
    let peer = c.h.window(&label).unwrap();
    assert!(peer.hub_process_report_check(&c.s, &first, &guard).is_err());
    let old = c.source.path().join("合同.txt");
    let renamed = c.source.path().join("合同二.txt");
    events::rename(&old, &renamed);
    assert!(c
        .h
        .hub_process_report_export_to(&c.s, &first, &guard, &path)
        .is_err());
    let second = issue();
    after_write(&renamed, || fs::write(&renamed, b"updated!").unwrap());
    assert!(c
        .h
        .hub_process_report_export_to(&c.s, &second, &guard, &path)
        .is_err());
    let third = issue();
    events::rename(&renamed, out.path().join("原件.txt"));
    events::new_file(&renamed, b"updated!");
    assert!(c
        .h
        .hub_process_report_export_to(&c.s, &third, &guard, &path)
        .is_err());
    assert!(report(&c, &q).is_err());
    events::remove_file(&renamed);
    events::rename(out.path().join("原件.txt"), &renamed);
    let fourth = issue();
    peer.hub_activity_add(
        &c.s,
        from_value(json!({"projectId":c.q.project_id,"title":"更改修订"})).unwrap(),
        write_guard(&c.state, "other"),
    )
    .unwrap();
    assert!(c
        .h
        .hub_process_report_export_to(&c.s, &fourth, &guard, &path)
        .is_err());
    assert!(report(&c, &q).is_err());
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 0);
    c.h.destroy_window(&label);
}
#[test]
fn no_unrelated_member_hidden_ancestor_or_revoked_file_can_supply_a_branch() {
    let mut c = setup();
    let end = step(&mut c, "会签 V3.txt", "copy");
    let q = query(&c, &end);
    let mut unrelated = q.clone();
    unrelated["endId"] = c.req["continuation"]["baseId"].clone();
    assert!(matches!(
        report(&c, &unrelated),
        Err(Error::Query {
            code: "PROCESS_UNAVAILABLE"
        })
    ));
    let mut invalid = q.clone();
    invalid["groupId"] = json!(uuid());
    assert!(report(&c, &invalid).is_err());
    let mut invalid = q.clone();
    invalid["spaceId"] = json!(uuid());
    assert!(report(&c, &invalid).is_err());
    let p = report(&c, &q).unwrap();
    let input = from_value(json!({"previewId":p["previewId"],"format":"docx"})).unwrap();
    let g = write_guard(&c.state, "publish");
    let mut meta = HubProjectCanvasMeta::default();
    meta.node_styles.insert(
        format!("{}::", c.q.folder_id),
        HubCanvasNodeMeta {
            hidden: true,
            ..Default::default()
        },
    );
    c.state = c
        .h
        .hub_project_canvas_meta_save(&c.s, &c.q.project_id, meta, write_guard(&c.state, "hide"))
        .unwrap();
    assert!(report(&c, &query(&c, &end)).is_err());
    assert!(c.h.hub_process_report_check(&c.s, &input, &g).is_err());
    c.state =
        c.h.hub_project_unlink_folder(&c.s, &c.q.project_id, &c.q.folder_id)
            .unwrap();
    assert!(report(&c, &query(&c, &end)).is_err());
}

#[test]
fn checked_options_never_unmask_private_values_cancel_does_not_consume_or_write() {
    let mut c = setup();
    c.req["continuation"]["reason"] = json!("内部报价 ￥8,600");
    c.req["continuation"]["feedbackSource"] = json!("/客户文件/原件.docx");
    let end = step(&mut c, "会签 V3.txt", "copy");
    ship(&mut c, "会签 V3.txt", 3);
    c.state =
        c.h.hub_contact_upsert(
            &c.s,
            from_value(json!({"name":"接收小组3"})).unwrap(),
            write_guard(&c.state, "contact"),
        )
        .unwrap();
    let mut prefs = c.state.prefs.clone();
    prefs.field_labels.insert(
        "name".into(),
        HubFieldDisplay {
            label: "标题".into(),
            visibility: "hidden".into(),
        },
    );
    c.state = c.h.hub_prefs_save(&c.s, prefs).unwrap();
    let mut q = query(&c, &end);
    for option in [
        "includeReasons",
        "includeRecipients",
        "includeChanges",
        "includePaths",
    ] {
        q[option] = json!(true);
    }
    let p = report(&c, &q).unwrap();
    let text = p["lines"].to_string();
    assert!(
        text.contains("原因：已隐去") && text.contains("交付对象：已隐去"),
        "{text}"
    );
    for denied in [
        "联系",
        "接收小组3",
        "合成项目",
        "8,600",
        "客户文件",
        "原件.docx",
    ] {
        assert!(!text.contains(denied), "{text}");
    }
    let input =
        |format: &str| from_value(json!({"previewId":p["previewId"],"format":format})).unwrap();
    let out = tempdir().unwrap();
    let g = write_guard(&c.state, "save");
    let save = |format: &str| c.h.hub_process_report_check(&c.s, &input(format), &g);
    assert!(save("markdown").is_err());
    assert_eq!(save("docx").unwrap().unwrap().1, "docx");
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 0);
    let occupied = out.path().join("已有.docx");
    fs::write(&occupied, b"prior").unwrap();
    assert!(matches!(
        c.h.hub_process_report_export_to(&c.s, &input("docx"), &g, &occupied),
        Err(Error::Query {
            code: "TARGET_EXISTS"
        })
    ));
    assert_eq!(fs::read(&occupied).unwrap(), b"prior");
    let dest = out.path().join("放行.docx");
    c.h.hub_process_report_export_to(&c.s, &input("docx"), &g, &dest)
        .unwrap();
    let doc =
        weave_preview::documents::extract_office_zip_preview("docx", &fs::read(dest).unwrap())
            .unwrap();
    let doc = doc
        .pages
        .iter()
        .map(|p| p.text.as_str())
        .collect::<String>();
    for denied in ["接收小组3", "合成项目", "8,600", "客户文件", "原件.docx"] {
        assert!(!doc.contains(denied), "{doc}");
    }
    assert!(matches!(
        save("pdf"),
        Err(Error::Query {
            code: "OPERATION_CONFLICT"
        })
    ));
    let s =
        c.h.change(|store| store.set_mode(&c.s, AccessMode::ReadOnly))
            .unwrap()
            .session;
    assert!(c
        .h
        .hub_process_report_export_to(
            &s,
            &input("pdf"),
            &write_guard(&c.state, "read"),
            &out.path().join("不允许.pdf")
        )
        .is_err());
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 2);
}

fn check_both_outputs(c: &Case, p: &Value, required: &str, denied: &[&str]) {
    let check_text = |text: &str| {
        assert!(text.contains(required), "{text}");
        for item in denied {
            assert!(!text.contains(item), "{text}");
        }
    };
    check_text(&p["lines"].to_string());
    let out = tempdir().unwrap();
    for format in ["docx", "pdf"] {
        let input = from_value(json!({"previewId":p["previewId"],"format":format})).unwrap();
        let path = out.path().join(format!("记录.{format}"));
        c.h.hub_process_report_export_to(&c.s, &input, &write_guard(&c.state, &uuid()), &path)
            .unwrap();
        let bytes = fs::read(path).unwrap();
        if format == "docx" {
            let text = weave_preview::documents::extract_office_zip_preview("docx", &bytes)
                .unwrap()
                .pages
                .iter()
                .map(|p| p.text.as_str())
                .collect::<String>();
            check_text(&text);
        } else {
            assert!(
                weave_preview::documents::inspect_pdf_bytes(&bytes, None)
                    .unwrap()
                    .page_count
                    >= 1
            );
        }
    }
}

#[test]
fn process_masks_known_phone_markers_and_private_canvas_echoes_in_both_formats() {
    let mut c = setup();
    c.req["continuation"]["reason"] = json!("本次修订：联审沟通");
    c.req["continuation"]["feedbackSource"] = json!("标准补录");
    step(&mut c, "电话 010-88886666.txt", "copy");
    c.req["continuation"]["feedbackSource"] = json!("internal_审查");
    next(
        &mut c,
        "电话 010-88886666.txt",
        "稿件 V4.txt",
        "安排青岚校对",
    );
    c.req["continuation"]["feedbackSource"] = json!("（010） 8888 6666");
    let end = next(&mut c, "稿件 V4.txt", "稿件 V5.txt", "甲方复议");
    c.state =
        c.h.hub_contact_upsert(
            &c.s,
            from_value(json!({"name":"小孟","phone":"01088886666"})).unwrap(),
            write_guard(&c.state, "phone"),
        )
        .unwrap();
    let meta=from_value(json!({
        "topics":[{"id":"private","name":"联审沟通"}],
        "freeCards":[{"id":"a","kind":"topic","title":"青岚校对","content":"甲方复议"}],
        "nodeStyles":{"topic:private":{"visibility":"private"},"card:a":{"visibility":"internal","note":"标准补录"}}
    })).unwrap();
    c.state = c
        .h
        .hub_project_canvas_meta_save(&c.s, &c.q.project_id, meta, write_guard(&c.state, "meta"))
        .unwrap();
    let mut q = query(&c, &end);
    q["includeReasons"] = json!(true);
    q["includePaths"] = json!(true);
    let p = report(&c, &q).unwrap();
    let denied = [
        "010",
        "8888",
        "internal_审查",
        "青岚校对",
        "标准补录",
        "甲方复议",
        "联审沟通",
    ];
    for item in denied {
        assert!(!p.to_string().contains(item), "{p}");
    }
    check_both_outputs(&c, &p, "稿件 V5.txt", &denied);
}

fn deliver_basis(c: &mut Case) {
    let folder = c.req["destination"]["folderId"]
        .as_str()
        .unwrap()
        .to_string();
    let src = endpoint(c, &c.q.folder_id, &["合同.txt"]);
    let dest = endpoint(c, &folder, &[]);
    let d = json!({"spaceId":c.q.space_id,"projectId":c.q.project_id,"expectedRevision":c.state.revision,
        "selection":[src],"destination":dest,"recipient":"首批接收组","purpose":"审核","outputName":"首批交接","mode":"zip"});
    let p = json!(c
        .h
        .hub_delivery_preview(&c.s, from_value(d).unwrap())
        .unwrap());
    assert_eq!(p["canApply"], true, "{p}");
    c.state = weave_app::browser::catalog::test_fs_events::after_rename(
        &c.dest.path().join("首批交接.zip"),
        || {
            c.h.hub_delivery_apply(
                &c.s,
                p["previewId"].as_str().unwrap(),
                true,
                false,
                write_guard(&c.state, &uuid()),
            )
            .unwrap()
        },
    );
    c.req["destination"]["catalogRevision"] = endpoint(c, &folder, &[])["catalogRevision"].clone();
}

#[test]
fn cutoff_keeps_verified_earlier_base_delivery_without_backdating_a_continuation() {
    let mut c = setup();
    deliver_basis(&mut c);
    let end = step(&mut c, "会签 V3.txt", "copy");
    let today = now_ms();
    let before = today - 2 * 86_400_000;
    let mut st = c.h.load_hub_state_raw(&c.state.space_id).unwrap();
    let receipt = st.deliveries.values_mut().next().unwrap();
    let mut row = json!(receipt);
    row["summary"]["createdAt"] = json!(before);
    *receipt = from_value(row).unwrap();
    c.h.persist_hub_state(&mut st).unwrap();
    c.state = st;
    let date = |ms| weave_app::library::local_date_ms(ms).unwrap();
    let mut q = query(&c, &end);
    q["includeReasons"] = json!(true);
    q["includeRecipients"] = json!(true);
    q["cutoff"] = json!(date(before + 86_400_000));
    let p = report(&c, &q).unwrap();
    assert_eq!(p["count"], 1, "{p}");
    assert_eq!(p["deliveryCount"], 1);
    let text = p["lines"].to_string();
    assert!(
        text.contains(&date(before)) && text.contains("合同.txt"),
        "{text}"
    );
    let today = date(today);
    check_both_outputs(
        &c,
        &p,
        "首批接收组",
        &[&today, "首次续写", "核对会签页", "会签 V3.txt"],
    );
    q["cutoff"] = json!(today);
    let p = report(&c, &q).unwrap();
    assert_eq!(p["count"], 2);
    assert_eq!(p["deliveryCount"], 1);
}

#[test]
fn earlier_delivery_does_not_suppress_the_first_continuation_content_comparison() {
    let mut c = setup();
    deliver_basis(&mut c);
    let basis = c.source.path().join("合同.txt");
    let original = fs::read(&basis).unwrap();
    // 等长原位写入避免 truncate 与写入的两次通知之间开始下一次核验。
    let replace = |bytes: &[u8]| {
        use std::io::Write;
        assert_eq!(bytes.len(), original.len());
        after_write(&basis, || {
            let mut file = fs::OpenOptions::new().write(true).open(&basis).unwrap();
            file.write_all(bytes).unwrap();
            file.sync_all().unwrap();
        });
    };
    replace(b"changed!");
    c.req["sources"][0]["catalogRevision"] =
        endpoint(&c, &c.q.folder_id, &["合同.txt"])["catalogRevision"].clone();
    let end = step(&mut c, "会签 V3.txt", "copy");
    replace(&original);

    // 使用真实交付和续写的原件凭据，只把两个时刻分配到不同日历日。
    let today = now_ms();
    let continued = today - 86_400_000;
    let delivered = today - 2 * 86_400_000;
    let mut st = c.h.load_hub_state_raw(&c.state.space_id).unwrap();
    let receipt = st.deliveries.values_mut().next().unwrap();
    let mut row = json!(receipt);
    row["summary"]["createdAt"] = json!(delivered);
    *receipt = from_value(row).unwrap();
    let batch = st.transfers.values_mut().next().unwrap();
    let mut row = json!(batch);
    row["steps"][0]["continuation"]["registered"]["atMs"] = json!(continued);
    *batch = from_value(row).unwrap();
    c.h.persist_hub_state(&mut st).unwrap();
    c.state = st;
    let date = |ms| json!(weave_app::library::local_date_ms(ms).unwrap());
    let mut q = query(&c, &end);
    q["includeChanges"] = json!(true);
    q["cutoff"] = date(delivered);
    let first = report(&c, &q).unwrap();
    assert_eq!(first["count"], 1);
    assert_eq!(first["deliveryCount"], 1);
    assert!(!first["lines"].to_string().contains("首次续写"));
    assert!(!first["lines"].to_string().contains("已后改"));

    let marker = "已后改（与首次续写时不同）";
    q["cutoff"] = date(continued);
    let second = report(&c, &q).unwrap();
    assert!(
        second["lines"][2].as_str().unwrap().contains(marker),
        "{second}"
    );
    q["cutoff"] = date(today);
    let latest = report(&c, &q).unwrap();
    assert!(!latest["lines"].to_string().contains("交付后已修改"));
    check_both_outputs(&c, &latest, marker, &["交付后已修改"]);
    replace(b"latest!!");
    let changed = report(&c, &q).unwrap();
    assert!(changed["lines"][2].as_str().unwrap().contains(marker));
    assert!(changed["lines"][3]
        .as_str()
        .unwrap()
        .contains("交付后已修改"));
    q["includeChanges"] = json!(false);
    let off = report(&c, &q).unwrap();
    assert!(!off["lines"].to_string().contains("已后改"));
    assert!(!off["lines"].to_string().contains("交付后已修改"));
}
