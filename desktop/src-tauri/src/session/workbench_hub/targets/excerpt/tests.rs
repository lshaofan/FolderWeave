use super::super::*;
use serde_json::{json, Value};
use tempfile::tempdir;
#[test]
fn preview_has_a_version_bound_to_the_same_file_and_exact_contents() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let file = root.path().join("合同.txt");
    fs::write(&file, "第一稿").unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = tests::link(&h, s, root.path());
    let read = || {
        json!(h
            .hub_project_file_preview(s, &q.project_id, &q.folder_id, vec!["合同.txt".into()])
            .unwrap())
    };
    let original = read();
    let version = original["sourceVersion"].clone();
    assert_eq!(version.as_str().map(str::len), Some(64));
    assert_eq!(read()["sourceVersion"], version);
    let stamp = fs::metadata(&file).unwrap().modified().unwrap();
    fs::write(&file, "第二稿").unwrap();
    fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(stamp)
        .unwrap();
    let next = read();
    assert_eq!(next["fileKey"], original["fileKey"]);
    assert_ne!(next["sourceVersion"], version);
    assert_ne!(next["sourceVersion"], Value::Null);
}
use crate::session::workbench_hub::tests::{events, write_guard};
use serde_json::from_value;
fn input(h: &Desktop, s: &str, q: &HubTargetQuery, name: &str, anchor: Value, text: &str) -> Value {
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
    let preview = json!(h
        .hub_project_file_preview(s, &q.project_id, &q.folder_id, target.rel_path.clone())
        .unwrap());
    json!({"projectId":q.project_id,"cardId":Uuid::new_v4(),"x":2,"y":3,"source":{"spaceId":q.space_id,"projectId":q.project_id,"folderId":q.folder_id,"kind":"file","stableId":target.stable_id,"catalogRevision":target.catalog_revision},"sourceVersion":preview["sourceVersion"],"anchor":anchor,"excerpt":text})
}
fn pin(h: &Desktop, s: &str, state: &HubState, input: &Value, id: &str) -> Result<HubState> {
    h.hub_excerpt_pin(
        s,
        from_value(input.clone()).unwrap(),
        write_guard(state, id),
    )
}
fn view(h: &Desktop, s: &str, state: &HubState, input: &Value) -> Value {
    json!(h.hub_excerpt_read(s,from_value(json!({"spaceId":state.space_id,"expectedRevision":state.revision,"projectId":input["projectId"],"cardId":input["cardId"]})).unwrap()).unwrap())
}
#[test]
fn guarded_pin_keeps_evidence_private_and_follows_only_the_original() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let file = root.path().join("合同.txt");
    events::new_file(&file, "摘要\n原件证据");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = tests::link(&h, s, root.path());
    let st = h.hub_state_read(s).unwrap();
    let req = input(
        &h,
        s,
        &q,
        "合同.txt",
        json!({"type":"codeLineRange","startLine":2,"endLine":2}),
        "原件证据",
    );
    let mut invalid = req.clone();
    invalid["anchor"]["endLine"] = json!(3);
    assert!(pin(&h, s, &st, &invalid, "bad").is_err());
    let saved = pin(&h, s, &st, &req, "pin").unwrap();
    assert_eq!(pin(&h, s, &st, &req, "pin").unwrap(), saved);
    assert!(pin(&h, s, &st, &invalid, "pin").is_err());
    assert_eq!(
        json!(saved.projects[0].canvas_meta.free_cards)[0]["kind"],
        "excerpt"
    );
    assert!(!json!(&saved).to_string().contains("原件证据"));
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let detail = view(&h, s, &saved, &req);
    assert_eq!(detail["status"], "current");
    assert_eq!(detail["sourceVersion"], req["sourceVersion"]);
    assert_eq!(detail["anchor"], req["anchor"]);
    assert_eq!(
        detail["sha256"],
        weave_app::sha256_hex("摘要\n原件证据".as_bytes())
    );
    let moved = root.path().join("改名.txt");
    events::rename(&file, &moved);
    assert_eq!(
        view(&h, s, &saved, &req)["target"]["relPath"],
        json!(["改名.txt"])
    );
    #[cfg(target_os = "macos")]
    weave_app::browser::catalog::test_fs_events::after_write(&moved, || {
        fs::write(&moved, "新稿").unwrap()
    });
    #[cfg(not(target_os = "macos"))]
    fs::write(&moved, "新稿").unwrap();
    let changed = view(&h, s, &saved, &req);
    assert_eq!(changed["status"], "changed");
    assert_eq!(changed["excerpt"], "原件证据");
    assert!(changed.get("target").is_none());
    let other = tempdir().unwrap();
    events::rename(&moved, other.path().join("移出"));
    events::new_file(&moved, "摘要\n原件证据");
    let missing = view(&h, s, &saved, &req);
    assert_eq!(missing, json!({"status":"missing"}));
    let revoked = h
        .hub_project_unlink_folder(s, &q.project_id, &q.folder_id)
        .unwrap();
    assert_eq!(view(&h, s, &revoked, &req), json!({"status":"unavailable"}));
}

#[test]
#[ignore = "需显式提供隔离合成的七种格式样本"]
fn seven_native_formats_preserve_their_precise_anchors() {
    let home = tempdir().unwrap();
    let dir = tempdir().unwrap();
    let source = PathBuf::from(std::env::var_os("WEAVE_TEST_EXCERPT_FIXTURES").unwrap());
    let examples = [
        (
            "三页文档.pdf",
            json!({"type":"pdfPageRect","page":3,"x":0.1,"y":0.1,"width":0.5,"height":0.5}),
        ),
        (
            "会签表.xlsx",
            json!({"type":"sheetCellRange","sheet":"核定明细","startCell":"C5","endCell":"D5"}),
        ),
        (
            "分期说明.docx",
            json!({"type":"pdfPageRect","page":2,"x":0,"y":0,"width":1,"height":1}),
        ),
        ("项目计划.pptx", json!({"type":"slideIndex","slide":2})),
        (
            "六秒视频.mp4",
            json!({"type":"mediaTimeRange","startMs":1000,"endMs":4500}),
        ),
        (
            "工程记录.md",
            json!({"type":"markdownHeading","heading":"终审","paragraphIndex":2}),
        ),
        (
            "蓝绿区域.png",
            json!({"type":"imageRect","x":0.5,"y":0.1,"width":0.5,"height":0.9}),
        ),
    ];
    for (name, _) in &examples {
        events::create(dir.path().join(name), |d| {
            fs::copy(source.join(name), d).unwrap();
        });
    }
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let mut q = tests::link(&h, s, dir.path());
    for (idx, (name, anchor)) in examples.iter().enumerate() {
        let initial = h.hub_state_read(s).unwrap();
        q.expected_revision = initial.revision;
        let req = input(&h, s, &q, name, anchor.clone(), "");
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        if name.ends_with(".pdf") {
            let page = |n: u32, version: &Value| {
                let mut query = req["source"].clone();
                query.as_object_mut().unwrap().remove("kind");
                query["sourceVersion"] = version.clone();
                query["page"] = json!(n);
                query["expectedRevision"] = json!(initial.revision);
                h.hub_excerpt_pdf_page(s, from_value(query).unwrap())
                    .map(|r| json!(r))
            };
            let v = &req["sourceVersion"];
            let first = page(1, v).unwrap();
            let last = page(3, v).unwrap();
            assert_eq!(last["pageCount"], 3);
            assert_eq!(last["page"], 3);
            assert!(last["imageDataUrl"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,iVBOR"));
            assert_ne!(first["imageDataUrl"], last["imageDataUrl"]);
            assert!(
                page(0, v).is_err() && page(4, v).is_err() && page(2, &json!("wrong")).is_err()
            );
        }
        let saved = pin(&h, s, &initial, &req, &format!("p{idx}"))
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let detail = view(&h, s, &saved, &req);
        assert_eq!(detail["status"], "current", "{name}");
        assert_eq!(detail["target"]["relPath"], json!([name]));
        assert_eq!(
            detail["sha256"],
            weave_app::sha256_hex(&fs::read(dir.path().join(name)).unwrap())
        );
        assert_eq!(
            from_value::<weave_app::annotations::SourceAnchor>(anchor.clone()).unwrap(),
            from_value(detail["anchor"].clone()).unwrap()
        );
        eprintln!("verified {name}");
    }
}
fn save(h: &Desktop, s: &str, st: &HubState, meta: Value, id: &str) -> Result<HubState> {
    h.hub_project_canvas_meta_save(
        s,
        &st.projects[0].id,
        from_value(meta).unwrap(),
        write_guard(st, id),
    )
}
#[test]
fn knowledge_cards_follow_only_the_selected_live_page_and_never_cache_body() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    tests::link(&h, s, root.path());
    let mut st = h.hub_state_read(s).unwrap();
    for (idx, text) in ["第一", "第二"].iter().enumerate() {
        st = h
            .knowledge_upsert(
                s,
                from_value(json!({"title":"同名","content":text})).unwrap(),
                write_guard(&st, &format!("note{idx}")),
            )
            .unwrap();
    }
    let id = st.knowledge_page_id.clone().unwrap();
    let pin = |id: &str| json!({"freeCards":[{"kind":"knowledge","id":"k","refKnowledgeId":id,"title":"旧名","content":"旧快照"}]});
    assert!(save(&h, s, &st, pin("missing"), "missing").is_err());
    let st = save(&h, s, &st, pin(&id), "pin").unwrap();
    let card = &st.projects[0].canvas_meta.free_cards[0];
    assert_eq!(card.ref_knowledge_id.as_ref(), Some(&id));
    assert!(card.content.is_empty() && card.title.is_empty());
    let st = h
        .knowledge_upsert(
            s,
            from_value(json!({"id":id,"title":"新标题","content":"侧栏新增"})).unwrap(),
            write_guard(&st, "edit"),
        )
        .unwrap();
    assert_eq!(
        st.knowledge_pages
            .iter()
            .find(|p| p.title == "新标题")
            .unwrap()
            .id,
        id
    );
    assert_eq!(
        st.knowledge_pages
            .iter()
            .find(|p| p.title == "同名")
            .unwrap()
            .content,
        "第一"
    );
    let st = h
        .knowledge_trash(s, &id, false, write_guard(&st, "trash"))
        .unwrap();
    assert!(!json!(st.projects).to_string().contains("旧快照"));
    let st = h
        .knowledge_delete(s, &id, write_guard(&st, "delete"))
        .unwrap();
    assert!(st.projects[0].canvas_meta.free_cards[0]
        .ref_knowledge_id
        .is_none());
}
#[test]
fn only_pin_can_create_a_live_card_and_only_window_history_can_bring_it_back() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    events::new_file(root.path().join("合同.txt"), "本地摘录");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = tests::link(&h, s, root.path());
    let st = h.hub_state_read(s).unwrap();
    let mut req = input(
        &h,
        s,
        &q,
        "合同.txt",
        json!({"type":"codeLineRange","startLine":1,"endLine":1}),
        "本地摘录",
    );
    req["imageDataUrl"] = json!("https://example.invalid/evil.png");
    assert!(pin(&h, s, &st, &req, "url").is_err());
    req["imageDataUrl"]=json!("data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=");
    let st = pin(&h, s, &st, &req, "pin").unwrap();
    assert_eq!(view(&h, s, &st, &req)["imageDataUrl"], req["imageDataUrl"]);
    let meta = json!(st.projects[0].canvas_meta);
    let mut proof = view(&h, s, &st, &req);
    let undo = save(&h, s, &st, json!({}), "undo-pin").unwrap();
    assert!(undo.projects[0].canvas_meta.free_cards.is_empty());
    let st = save(&h, s, &undo, meta.clone(), "redo-pin").unwrap();
    proof["target"]["revision"] = json!(st.revision);
    assert_eq!(view(&h, s, &st, &req), proof);
    let mut spoof = meta.clone();
    spoof["freeCards"][0]["content"] = json!("泄露");
    assert!(save(&h, s, &st, spoof, "spoof").is_err());
    let mut forged = meta.clone();
    forged["freeCards"][0]["id"] = json!(Uuid::new_v4());
    assert!(save(&h, s, &st, forged, "fake").is_err());
    let removed = save(&h, s, &st, json!({}), "remove").unwrap();
    let restored = save(&h, s, &removed, meta.clone(), "undo").unwrap();
    assert_eq!(view(&h, s, &restored, &req)["status"], "current");
    let out = tempdir().unwrap();
    h.hub_package_export_to(s, out.path(), &Default::default())
        .unwrap();
    let dir = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let package = fs::read_to_string(dir.join("data.json")).unwrap();
    assert!(!package.contains("本地摘录") && !package.contains(req["cardId"].as_str().unwrap()));
    h.hub_backup_create(s, None).unwrap();
    let backup = fs::read_dir(h.hub_backups_dir(&st.space_id))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let backup = fs::read_to_string(backup).unwrap();
    assert!(
        !backup.contains("本地摘录") && !backup.contains(req["imageDataUrl"].as_str().unwrap())
    );
    let removed = save(&h, s, &restored, json!({}), "again").unwrap();
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    assert!(save(&h, s, &removed, meta, "revive").is_err());
}

#[test]
fn format_changes_require_review_and_disconnected_anchors_never_return_another_file() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    events::new_file(root.path().join("合同.txt"), "本地摘录");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = tests::link(&h, s, root.path());
    let st = h.hub_state_read(s).unwrap();
    let req = input(
        &h,
        s,
        &q,
        "合同.txt",
        json!({"type":"codeLineRange","startLine":1,"endLine":1}),
        "本地摘录",
    );
    let saved = pin(&h, s, &st, &req, "pin").unwrap();
    events::rename(root.path().join("合同.txt"), root.path().join("合同.pdf"));
    let answer = view(&h, s, &saved, &req);
    assert_eq!(answer["status"], "changed");
    assert!(answer.get("target").is_none());
}
#[test]
fn captured_sources_never_outlive_authorization_or_the_displayed_revision() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let file = root.path().join("合同.txt");
    events::new_file(&file, "本地摘录");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let page = h
        .selected(s, h.begin(s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let peer = h.window(&h.detach(s, &page.cursor, None).unwrap()).unwrap();
    let q = tests::link(&h, s, root.path());
    let st = h.hub_state_read(s).unwrap();
    let req = input(
        &h,
        s,
        &q,
        "合同.txt",
        json!({"type":"codeLineRange","startLine":1,"endLine":1}),
        "本地摘录",
    );
    let mut invalid = req.clone();
    invalid["sourceVersion"] = json!("0".repeat(64));
    assert!(matches!(
        pin(&h, s, &st, &invalid, "stale"),
        Err(Error::Query {
            code: "SOURCE_CHANGED"
        })
    ));
    invalid["source"]["spaceId"] = json!("other");
    assert!(matches!(
        pin(&h, s, &st, &invalid, "wrong"),
        Err(Error::Query {
            code: "INVALID_INPUT"
        })
    ));
    let saved = pin(&h, s, &st, &req, "pin").unwrap();
    let mut meta = json!(&saved.projects[0].canvas_meta);
    meta["hiddenExts"] = json!(["txt"]);
    let hidden = save(&h, s, &saved, meta, "hide").unwrap();
    assert_eq!(view(&h, s, &hidden, &req), json!({"status":"unavailable"}));
    let active = save(
        &h,
        s,
        &hidden,
        json!(&saved.projects[0].canvas_meta),
        "show",
    )
    .unwrap();
    let query = json!({"spaceId":active.space_id,"expectedRevision":active.revision,"projectId":q.project_id,"cardId":req["cardId"]});
    let other_s = s.clone();
    crate::session::workbench_hub::tests::reads::intervene(move || {
        peer.hub_project_unlink_folder(&other_s, &q.project_id, &q.folder_id)
            .unwrap();
    });
    assert!(h.hub_excerpt_read(s, from_value(query).unwrap()).is_err());
    let after = h.hub_state_read(s).unwrap();
    assert_eq!(after.revision, active.revision + 1);
    assert_eq!(view(&h, s, &after, &req), json!({"status":"unavailable"}));
    assert_eq!(fs::read_to_string(file).unwrap(), "本地摘录");
}

#[test]
fn in_place_same_size_rewrite_during_preview_never_publishes_mixed_content() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let file = root.path().join("合同.txt");
    events::new_file(&file, "第一稿");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = tests::link(&h, s, root.path());
    let st = h.hub_state_read(s).unwrap();
    let request = input(
        &h,
        s,
        &q,
        "合同.txt",
        json!({"type":"codeLineRange","startLine":1,"endLine":1}),
        "第一稿",
    );
    let saved = pin(&h, s, &st, &request, "original").unwrap();
    let mtime = fs::metadata(&file).unwrap().modified().unwrap();
    crate::session::workbench_hub::tests::reads::intervene(move || {
        let rewrite = || {
            fs::write(&file, "第二稿").unwrap();
            fs::File::options()
                .write(true)
                .open(&file)
                .unwrap()
                .set_modified(mtime)
                .unwrap();
        };
        #[cfg(target_os = "macos")]
        weave_app::browser::catalog::test_fs_events::after_write(&file, rewrite);
        #[cfg(not(target_os = "macos"))]
        rewrite();
    });
    assert!(matches!(
        h.hub_project_file_preview(s, &q.project_id, &q.folder_id, vec!["合同.txt".into()]),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    let detail = view(&h, s, &saved, &request);
    assert_eq!(detail["status"], "changed");
    assert_eq!(detail["excerpt"], "第一稿");
    assert!(detail.get("target").is_none());
}

#[test]
fn selected_text_offset_is_utf16_and_only_applies_to_the_exact_range() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    events::new_file(root.path().join("证据.txt"), "开头\r\n乙😀\r\n乙😀乙");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = tests::link(&h, s, root.path());
    let st = h.hub_state_read(s).unwrap();
    let mut req = input(
        &h,
        s,
        &q,
        "证据.txt",
        json!({"type":"codeLineRange","startLine":2,"endLine":3}),
        "乙",
    );
    req["textOffset"] = json!(7);
    let saved = pin(&h, s, &st, &req, "offset").unwrap();
    assert_eq!(view(&h, s, &saved, &req)["textOffset"], 7);
    for bad in [2, 3, 5, 8, 99] {
        req["cardId"] = json!(Uuid::new_v4());
        req["textOffset"] = json!(bad);
        assert!(pin(&h, s, &saved, &req, "offset2").is_err());
    }
    assert_eq!(h.hub_state_read(s).unwrap().revision, saved.revision);
}

fn image_query(h: &Desktop, s: &str, q: &HubTargetQuery, name: &str) -> Value {
    let value = input(
        h,
        s,
        q,
        name,
        json!({"type":"imageRect","x":0,"y":0,"width":1,"height":1}),
        "",
    );
    let mut query = value["source"].clone();
    query.as_object_mut().unwrap().remove("kind");
    query["sourceVersion"] = value["sourceVersion"].clone();
    query["expectedRevision"] = json!(h.hub_state_read(s).unwrap().revision);
    query
}
#[test]
fn image_pixels_are_bound_to_one_file_version_and_reject_svg_and_other_content() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let bytes=BASE64_STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=").unwrap();
    events::new_file(root.path().join("原件.png"), &bytes);
    events::new_file(root.path().join("伪.png"), "<svg/>");
    events::new_file(root.path().join("伪.svg"), &bytes);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = tests::link(&h, s, root.path());
    let read = |query: Value| h.hub_excerpt_image(s, from_value(query).unwrap());
    let mut query = image_query(&h, s, &q, "原件.png");
    let reply = json!(read(query.clone()).unwrap());
    assert!(reply["imageDataUrl"]
        .as_str()
        .unwrap()
        .starts_with("data:image/png;base64,"));
    query["sourceVersion"] = json!("过期");
    assert!(read(query).is_err());
    for name in ["伪.png", "伪.svg"] {
        assert!(read(image_query(&h, s, &q, name)).is_err());
    }
}
#[test]
#[ignore = "须提供隔离的真实大于 2MiB 的 PNG 样本"]
fn large_image_for_canvas_excerpts() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let data = fs::read(std::env::var_os("WEAVE_TEST_LARGE_PNG").unwrap()).unwrap();
    assert!(data.len() > 2 * 1024 * 1024);
    events::new_file(root.path().join("大图.png"), data);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = tests::link(&h, s, root.path());
    let query = image_query(&h, s, &q, "大图.png");
    let response = json!(h.hub_excerpt_image(s, from_value(query).unwrap()).unwrap());
    let bytes = BASE64_STANDARD
        .decode(
            response["imageDataUrl"]
                .as_str()
                .unwrap()
                .strip_prefix("data:image/png;base64,")
                .unwrap(),
        )
        .unwrap();
    let image = weave_preview::media::inspect_image_header(&bytes).unwrap();
    assert!(image.width > 500 && image.height > 500);
}

#[test]
fn media_anchor_with_unknown_duration_fails_without_a_card() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    events::new_file(root.path().join("未知.mp4"), b"\0\0\0\x10ftypisom0000");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = tests::link(&h, s, root.path());
    let st = h.hub_state_read(s).unwrap();
    let req = input(
        &h,
        s,
        &q,
        "未知.mp4",
        json!({"type":"mediaTimeRange","startMs":1,"endMs":2}),
        "片段",
    );
    assert!(pin(&h, s, &st, &req, "unknown").is_err());
    assert_eq!(h.hub_state_read(s).unwrap().revision, st.revision);
}

#[test]
#[ignore = "须指定隔离的一秒视频，moov 位于 8 MiB 之后"]
fn media_anchor_checks_tail_metadata_on_save_and_before_old_cards_jump() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let data = fs::read(std::env::var_os("WEAVE_TEST_TAIL_MP4").unwrap()).unwrap();
    assert!(data.windows(4).position(|b| b == b"moov").unwrap() > 8 * 1024 * 1024);
    events::new_file(root.path().join("片段.mp4"), data);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = tests::link(&h, s, root.path());
    let st = h.hub_state_read(s).unwrap();
    let bad = json!({"type":"mediaTimeRange","startMs":1100,"endMs":2900});
    let mut req = input(&h, s, &q, "片段.mp4", bad.clone(), "一秒视频");
    assert!(pin(&h, s, &st, &req, "pastEnd").is_err());
    req["anchor"] = json!({"type":"mediaTimeRange","startMs":100,"endMs":1000});
    let saved = pin(&h, s, &st, &req, "actual").unwrap();
    assert_eq!(view(&h, s, &saved, &req)["status"], "current");
    let stored = h.hub_state_path(&st.space_id);
    let mut raw: Value = serde_json::from_slice(&fs::read(&stored).unwrap()).unwrap();
    raw["excerpts"][req["cardId"].as_str().unwrap()]["anchor"] = bad.clone();
    atomic_write_json(&stored, &raw).unwrap();

    let reply = view(&h, s, &saved, &req);
    assert_eq!(reply["status"], "changed");
    assert!(reply["target"].is_null() && reply["sourceVersion"].is_null());
    assert_eq!(reply["excerpt"], "一秒视频");
    assert_eq!(reply["anchor"], bad);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "指定只读 L28 样本目录，核验生产隔离解析与摘录回跳"]
fn offline_office_pin_round_trip() {
    let home = tempdir().unwrap();
    let dir = tempdir().unwrap();
    let source = PathBuf::from(std::env::var_os("WEAVE_OFFICE_SAMPLES").unwrap());
    let examples = [
        (
            "分期说明.doc",
            json!({"type":"pdfPageRect","page":2,"x":0,"y":0,"width":1,"height":1}),
        ),
        ("项目计划.ppt", json!({"type":"slideIndex","slide":3})),
        (
            "会签表.xls",
            json!({"type":"sheetCellRange","sheet":"核定明细","startCell":"C5","endCell":"D5"}),
        ),
        (
            "审批.ofd",
            json!({"type":"pdfPageRect","page":2,"x":0,"y":0,"width":1,"height":1}),
        ),
    ];
    for (name, _) in &examples {
        events::create(dir.path().join(name), |d| {
            fs::copy(source.join(name), d).unwrap();
        });
    }
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let mut q = tests::link(&h, s, dir.path());
    for (idx, (name, anchor)) in examples.iter().enumerate() {
        let initial = h.hub_state_read(s).unwrap();
        q.expected_revision = initial.revision;
        let req = input(&h, s, &q, name, anchor.clone(), "");
        let saved = pin(&h, s, &initial, &req, &format!("office-{idx}"))
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let detail = view(&h, s, &saved, &req);
        assert_eq!(detail["status"], "current", "{name}");
        assert_eq!(
            from_value::<weave_app::annotations::SourceAnchor>(anchor.clone()).unwrap(),
            from_value(detail["anchor"].clone()).unwrap()
        );
        assert_eq!(
            detail["sha256"],
            weave_app::sha256_hex(&fs::read(dir.path().join(name)).unwrap())
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "只读的隔离边界夹具"]
fn offline_office_limits_and_invalid_anchors() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let src = PathBuf::from(std::env::var_os("WEAVE_LIMITS").unwrap());
    for item in fs::read_dir(src).unwrap() {
        let f = item.unwrap();
        events::create(root.path().join(f.file_name()), |d| {
            fs::copy(f.path(), d).unwrap();
        });
    }
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = tests::link(&h, s, root.path());
    let initial = h.hub_state_read(s).unwrap();
    let read = |name: &str| {
        h.hub_project_file_preview(s, &q.project_id, &q.folder_id, vec![name.into()])
            .unwrap()
    };
    assert!(read("远列.xlsx").truncated);
    assert!(!read("空表.xlsx").truncated);
    assert!(read("混合.xlsx").sheets[0].truncated);
    let book = read("多表.xlsx");
    assert!(book.truncated && book.sheets.len() == 32);
    for name in ["悬空序号.xlsx", "共享超限.xlsx"] {
        assert_eq!(read(name).kind, "unsupported");
    }
    assert_eq!(read("苹果日期.xlsx").rows[0][0], "1904-01-02");
    let slide = read("组合图形.pptx");
    assert!(!slide.pages[0].text.is_empty() && slide.pages[0].elements.is_empty());
    let ofd = read("长审批.ofd");
    assert!(ofd.truncated);
    assert_eq!(ofd.page_count, Some(201));
    assert_eq!(ofd.pages.len(), 200);
    for (name, anchor) in [
        (
            "长审批.ofd",
            json!({"type":"pdfPageRect","page":201,"x":0,"y":0,"width":1,"height":1}),
        ),
        (
            "混合.xlsx",
            json!({"type":"sheetCellRange","sheet":"Sheet","startCell":"BI1","endCell":"BI1"}),
        ),
        (
            "悬空序号.xlsx",
            json!({"type":"sheetCellRange","sheet":"Sheet","startCell":"A1","endCell":"A1"}),
        ),
    ] {
        let req = input(&h, s, &q, name, anchor, "");
        assert!(pin(&h, s, &initial, &req, "out-of-range").is_err());
    }
    assert_eq!(h.hub_state_read(s).unwrap().revision, initial.revision);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "指定隔离的旧版文档与幻灯片"]
fn offline_office_old_doc_projection_requires_review() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let source = PathBuf::from(std::env::var_os("WEAVE_OFFICE_SAMPLES").unwrap());
    for name in ["分期说明.doc", "项目计划.ppt", "项目计划.pptx"] {
        events::create(root.path().join(name), |p| {
            fs::copy(source.join(name), p).unwrap();
        });
    }
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = tests::link(&h, s, root.path());
    let st = h.hub_state_read(s).unwrap();
    let area = json!({"type":"pdfPageRect","page":1,"x":0,"y":0,"width":1,"height":1});
    for file in ["项目计划.ppt", "项目计划.pptx"] {
        let wrong = input(&h, s, &q, file, area.clone(), "留档");
        assert!(pin(&h, s, &st, &wrong, "wrong-page").is_err());
    }
    let req = input(&h, s, &q, "分期说明.doc", area, "自定义摘要");
    let saved = pin(&h, s, &st, &req, "page").unwrap();
    assert_eq!(view(&h, s, &saved, &req)["status"], "current");
    let stored = h.hub_state_path(&st.space_id);
    let mut raw: Value = serde_json::from_slice(&fs::read(&stored).unwrap()).unwrap();
    raw["excerpts"][req["cardId"].as_str().unwrap()]
        .as_object_mut()
        .unwrap()
        .remove("projectionVersion");
    atomic_write_json(&stored, &raw).unwrap();
    let reply = view(&h, s, &saved, &req);
    assert_eq!(reply["status"], "changed");
    assert!(reply["target"].is_null());
    assert_eq!(reply["excerpt"], "自定义摘要");
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "带 lastRenderedPageBreak 的合成旧版分页样本"]
fn offline_office_old_rendered_docx_does_not_jump_from_b_to_c() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let dir = PathBuf::from(std::env::var_os("WEAVE_OFFICE_SAMPLES").unwrap());
    let name = "渲染分页.docx";
    events::create(root.path().join(name), |p| {
        fs::copy(dir.parent().unwrap().join("rows28").join(name), p).unwrap();
    });
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = tests::link(&h, s, root.path());
    let st = h.hub_state_read(s).unwrap();
    let preview = h
        .hub_project_file_preview(s, &q.project_id, &q.folder_id, vec![name.into()])
        .unwrap();
    assert_eq!(preview.pages.len(), 2);
    assert!(preview.pages[1].text.contains('C'));
    let req = input(
        &h,
        s,
        &q,
        name,
        json!({"type":"pdfPageRect","page":2,"x":0,"y":0,"width":1,"height":1}),
        "B",
    );
    let saved = pin(&h, s, &st, &req, "docx-page").unwrap();
    assert_eq!(view(&h, s, &saved, &req)["status"], "current");
    let stored = h.hub_state_path(&st.space_id);
    let mut raw: Value = serde_json::from_slice(&fs::read(&stored).unwrap()).unwrap();
    raw["excerpts"][req["cardId"].as_str().unwrap()]
        .as_object_mut()
        .unwrap()
        .remove("projectionVersion");
    atomic_write_json(&stored, &raw).unwrap();
    let reply = view(&h, s, &saved, &req);
    assert_eq!(reply["status"], "changed");
    assert!(reply["target"].is_null() && reply["sourceVersion"].is_null());
    assert_eq!(reply["excerpt"], "B");
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "指定隔离的 CAD/PSD 基准件与已核验的本地转换器"]
fn technical_preview_anchors_are_space_scoped_and_preserve_the_source() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let source = PathBuf::from(std::env::var_os("WEAVE_CAD").unwrap());
    let examples = [
        (
            "矩形.dxf",
            json!({"type":"cadCoordLayer","x":25.0,"y":130.0,"zoom":1.0,"layer":"NOTE"}),
        ),
        (
            "矩形.dwg",
            json!({"type":"cadCoordLayer","x":25.0,"y":130.0,"zoom":1.2,"layer":"WALL","space":"model","hiddenLayers":[]}),
        ),
        (
            "双空间.dxf",
            json!({"type":"cadCoordLayer","x":4.0,"y":5.0,"zoom":2.0,"layer":"WALL","space":"layout","hiddenLayers":["NOTE"]}),
        ),
        (
            "透明区.psd",
            json!({"type":"imageRect","x":0.5,"y":0.0,"width":0.5,"height":1.0}),
        ),
    ];
    for (name, _) in &examples {
        events::create(root.path().join(name), |dst| {
            fs::copy(source.join(name), dst).unwrap();
        });
    }
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let mut q = tests::link(&h, s, root.path());
    let mut saved = h.hub_state_read(s).unwrap();
    let mut pinned = vec![];
    for (i, (name, anchor)) in examples.into_iter().enumerate() {
        q.expected_revision = saved.revision;
        let mut request = input(&h, s, &q, name, anchor, "图纸核对");
        request["imageDataUrl"]=json!("data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=");
        if i < 2 {
            let mut bad = request.clone();
            bad["anchor"] = json!({"type":"imageRect","x":0.1,"y":0.1,"width":0.5,"height":0.5});
            assert!(pin(&h, s, &saved, &bad, "bad-image-cad").is_err(), "{name}");
        }
        if i == 2 {
            for (k, v) in [
                ("hiddenLayers", json!(["WALL"])),
                ("hiddenLayers", json!(["NOTE", "NOTE"])),
                ("hiddenLayers", json!(["不存在"])),
                (
                    "hiddenLayers",
                    json!((1..=1025).map(|n| n.to_string()).collect::<Vec<_>>()),
                ),
                ("space", json!("paper-unknown")),
                ("layer", json!("假图层")),
                ("zoom", json!(0)),
                ("x", json!(250.0)),
            ] {
                let mut bad = request.clone();
                bad["anchor"][k] = v;
                assert!(pin(&h, s, &saved, &bad, "invalid-cad").is_err(), "{k}");
            }
        }
        saved = pin(&h, s, &saved, &request, &format!("pin-technical-{i}")).unwrap();
        pinned.push((name, request));
    }
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    for (name, req) in &pinned {
        let result = view(&h, s, &saved, req);
        assert_eq!(result["status"], "current");
        assert_eq!(result["anchor"], req["anchor"]);
        assert_eq!(result["imageDataUrl"], req["imageDataUrl"]);
        assert_eq!(
            result["sha256"],
            weave_app::sha256_hex(&fs::read(source.join(name)).unwrap())
        );
        assert_eq!(
            fs::read(source.join(name)).unwrap(),
            fs::read(root.path().join(name)).unwrap()
        );
    }
    let stored = h.hub_state_path(&saved.space_id);
    let mut raw: Value = serde_json::from_slice(&fs::read(&stored).unwrap()).unwrap();
    for (_, req) in pinned.iter().take(2) {
        raw["excerpts"][req["cardId"].as_str().unwrap()]["anchor"] =
            json!({"type":"imageRect","x":0.1,"y":0.1,"width":0.5,"height":0.5});
    }
    atomic_write_json(&stored, &raw).unwrap();
    for (_, req) in pinned.iter().take(2) {
        let detail = view(&h, s, &saved, req);
        assert_eq!(detail["status"], "changed");
        assert!(detail["target"].is_null());
    }
    let last = root.path().join("改名后图纸.dxf");
    events::rename(root.path().join("双空间.dxf"), &last);
    assert_eq!(
        view(&h, s, &saved, &pinned[2].1)["target"]["relPath"],
        json!(["改名后图纸.dxf"])
    );
    weave_app::browser::catalog::test_fs_events::after_write(&last, || {
        fs::write(&last, b"new").unwrap()
    });
    let old = view(&h, s, &saved, &pinned[2].1);
    assert_eq!(old["status"], "changed");
    assert!(old["target"].is_null());
    let revoked = h
        .hub_project_unlink_folder(s, &q.project_id, &q.folder_id)
        .unwrap();
    for (_, req) in pinned {
        assert_eq!(view(&h, s, &revoked, &req), json!({"status":"unavailable"}));
    }
}
