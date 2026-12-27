use super::*;
use serde_json::{from_value, json, Value};
use tempfile::{tempdir, TempDir};
fn fixture() -> (TempDir, TempDir, Desktop, String, HubTarget) {
    fixture_with(|_| {})
}
fn fixture_with(seed: impl FnOnce(&Path)) -> (TempDir, TempDir, Desktop, String, HubTarget) {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    fs::write(root.path().join("合同.txt"), b"initial").unwrap();
    // 先布置静态样本再建立目录监听。只有模拟真实编辑的测试才在取证后写入。
    seed(root.path());
    let host = Desktop::new(home.path().into());
    let s = host.current().unwrap().session;
    let q = super::super::tests::link(&host, &s, root.path());
    let target = host.hub_target_resolve(&s, q).unwrap();
    (home, root, host, s, target)
}
fn ask(t: &HubTarget, action: &str) -> Value {
    json!({"spaceId":t.space_id,"projectId":t.project_id,"folderId":t.folder_id,
        "expectedRevision":t.revision,"kind":t.kind,"stableId":t.stable_id,
        "catalogRevision":t.catalog_revision,"action":action,"operationId":Uuid::new_v4().to_string()})
}
fn prepare(h: &Desktop, s: &str, q: Value) -> Result<Request> {
    h.prepare_external(s, from_value(q).unwrap())
}
#[test]
fn external_actions_bind_to_exact_selection_and_recheck_only_the_original() {
    let (_home, root, h, s, t) = fixture();
    let q = ask(&t, "copyFile");
    let r = prepare(&h, &s, q.clone()).unwrap();
    assert_eq!(r.action, Action::CopyFile);
    assert_eq!(fs::read(&r.path).unwrap(), b"initial");
    assert!(!json!(r.target)
        .to_string()
        .contains(root.path().to_str().unwrap()));
    assert!(matches!(
        prepare(&h, &s, q),
        Err(Error::Query {
            code: "OPERATION_CONFLICT"
        })
    ));
    let p = root.path().join("合同.txt");
    let moved = root.path().join("新合同.txt");
    fs::write(&p, b"edited locally").unwrap();
    fs::rename(&p, &moved).unwrap();
    fs::write(&p, b"edited locally").unwrap();
    assert!(prepare(&h, &s, ask(&t, "open")).is_err());
    let mut check = ask(&t, "recheck");
    check.as_object_mut().unwrap().remove("operationId");
    let next = prepare(&h, &s, check).unwrap();
    assert_eq!(next.target.rel_path, ["新合同.txt"]);
    assert_eq!(next.target.stable_id, t.stable_id);
    assert_ne!(next.target.catalog_revision, t.catalog_revision);
    assert_eq!(fs::read(&next.path).unwrap(), b"edited locally");
    let outside = tempdir().unwrap();
    fs::rename(&moved, outside.path().join("old")).unwrap();
    assert!(prepare(&h, &s, ask(&t, "recheck")).is_err());
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
fn private_pasteboard_distinguishes_file_url_from_text_and_pastes_a_copy() {
    use std::ffi::{c_char, CString};
    unsafe extern "C" {
        fn FWTestPrivatePaste(
            file: *const c_char,
            destination: *const c_char,
            text: *const c_char,
        ) -> i32;
    }
    let source = tempdir().unwrap();
    let output = tempdir().unwrap();
    let path = source.path().join("合成 资料 #1.txt");
    let pasted = output.path().join("合成 资料 #1.txt");
    fs::write(&path, b"only synthetic bytes").unwrap();
    let file = CString::new(path.to_str().unwrap()).unwrap();
    let dest = CString::new(pasted.to_str().unwrap()).unwrap();
    let text = CString::new("合成 资料 #1.txt").unwrap();
    // SAFETY: 三个 CString 保持到同步调用结束；该入口只创建和释放独立的命名剪贴板。
    assert_eq!(
        unsafe { FWTestPrivatePaste(file.as_ptr(), dest.as_ptr(), text.as_ptr()) },
        0
    );
    assert_eq!(fs::read(&pasted).unwrap(), b"only synthetic bytes");
    fs::write(pasted, b"changed copy").unwrap();
    assert_eq!(fs::read(path).unwrap(), b"only synthetic bytes");
}

#[test]
fn external_refuses_scripts_untrusted_preferences_wrong_scope_and_late_revocation() {
    let (_home, _root, h, s, t) =
        fixture_with(|p| fs::write(p.join("test.command"), b"synthetic only").unwrap());
    for field in [
        "spaceId",
        "projectId",
        "folderId",
        "stableId",
        "catalogRevision",
        "operationId",
    ] {
        let mut bad = ask(&t, "copyFile");
        bad[field] = json!("invalid");
        assert!(prepare(&h, &s, bad).is_err(), "{field}");
    }
    let mut bad = ask(&t, "open");
    bad["action"] = json!("shell");
    assert!(from_value::<Query>(bad).is_err());
    let mut bad = ask(&t, "open");
    bad["path"] = json!("/tmp/outside");
    assert!(from_value::<Query>(bad).is_err());
    let req = prepare(&h, &s, ask(&t, "copyName")).unwrap();
    h.preview_prefs_save(&s,from_value(json!({"version":1,"defaultMode":"side","formatBehaviors":{"txt":{"kind":"localApp","appPath":"/Applications/Other.app"}}})).unwrap()).unwrap();
    assert!(matches!(
        prepare(&h, &s, ask(&t, "openPreferred")),
        Err(Error::Query {
            code: "APP_UNAVAILABLE"
        })
    ));
    let script = h
        .hub_target_resolve(
            &s,
            HubTargetQuery {
                space_id: t.space_id.clone(),
                project_id: t.project_id.clone(),
                folder_id: t.folder_id.clone(),
                kind: TargetKind::File,
                expected_revision: t.revision,
                selector: Selector::Entry {
                    rel_path: vec!["test.command".into()],
                },
            },
        )
        .unwrap();
    for a in ["open", "openWith", "openPreferred"] {
        assert!(matches!(
            prepare(&h, &s, ask(&script, a)),
            Err(Error::Query {
                code: "EXTERNAL_FORMAT_BLOCKED"
            })
        ));
    }
    h.hub_project_unlink_folder(&s, &t.project_id, &t.folder_id)
        .unwrap();
    assert!(req.check(&h, &s).is_err());
    assert!(prepare(&h, &s, ask(&t, "recheck")).is_err());
}

#[test]
fn legacy_copy_cannot_publish_absolute_paths_to_the_renderer() {
    let (_home, _root, h, s, t) = fixture();
    assert!(h
        .hub_project_item_copy_text(&s, &t.project_id, &t.folder_id, t.rel_path, "fullPath")
        .is_err());
}

#[test]
fn multi_selection_preserves_order_and_rechecks_every_grant_before_publication() {
    let (_home, root, h, s, t) =
        fixture_with(|p| fs::write(p.join("second.txt"), b"second").unwrap());
    let other = tempdir().unwrap();
    fs::write(other.path().join("合同.txt"), b"other").unwrap();
    let state = h
        .hub_project_link_folder_path(&s, &t.project_id, other.path(), None)
        .unwrap();
    let second = state.projects[0].folders.last().unwrap();
    let target = |folder: &str, name: &str| {
        h.hub_target_resolve(
            &s,
            HubTargetQuery {
                space_id: t.space_id.clone(),
                project_id: t.project_id.clone(),
                folder_id: folder.into(),
                kind: TargetKind::File,
                expected_revision: state.revision,
                selector: Selector::Entry {
                    rel_path: vec![name.into()],
                },
            },
        )
        .unwrap()
    };
    let a = target(&t.folder_id, "合同.txt");
    let b = target(&second.id, "合同.txt");
    let c = target(&t.folder_id, "second.txt");
    let item = |v: &HubTarget| json!({"projectId":v.project_id,"folderId":v.folder_id,"stableId":v.stable_id,"catalogRevision":v.catalog_revision,"kind":v.kind});
    let query = |action: &str, items: Vec<Value>| {
        from_value(json!({"spaceId":t.space_id,"expectedRevision":state.revision,"operationId":Uuid::new_v4().to_string(),"action":action,"items":items})).unwrap()
    };
    assert!(matches!(
        h.prepare_delivery(&s, query("copyName", vec![item(&a); 101])),
        Err(Error::Query {
            code: "TOO_MANY_ITEMS"
        })
    ));
    let mut bad = item(&c);
    bad["catalogRevision"] = json!("stale");
    assert!(h
        .prepare_delivery(&s, query("copyPath", vec![item(&a), bad]))
        .is_err());
    let request = h
        .prepare_delivery(&s, query("copyPath", vec![item(&c), item(&b), item(&a)]))
        .unwrap();
    assert_eq!(request.grants.len(), 2);
    let parts = request.text.as_deref().unwrap().lines().collect::<Vec<_>>();
    assert_eq!(parts.len(), 3);
    for (line, bytes) in parts.iter().zip(["second", "other", "initial"]) {
        assert_eq!(fs::read_to_string(line).unwrap(), bytes);
    }
    let names = h
        .prepare_delivery(&s, query("copyName", vec![item(&a), item(&b), item(&c)]))
        .unwrap();
    assert_eq!(
        names.text.as_deref(),
        Some("合同.txt\n合同.txt\nsecond.txt")
    );
    let tab = h
        .selected(&s, h.begin(&s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let peer = h.window(&h.detach(&s, &tab.cursor, None).unwrap()).unwrap();
    peer.hub_project_unlink_folder(&s, &t.project_id, &second.id)
        .unwrap();
    assert!(request.check(&h, &s).is_err());
}

#[test]
fn return_from_editor_expires_the_old_preview_and_refreshes_content() {
    let (_home, root, h, s, t) = fixture_with(|p| {
        fs::write(
            p.join("合同.pdf"),
            crate::session::workbench_hub::pdf_fixture("one").as_bytes(),
        )
        .unwrap();
        fs::write(
            p.join("相邻.pdf"),
            crate::session::workbench_hub::pdf_fixture("other").as_bytes(),
        )
        .unwrap();
    });
    let file = root.path().join("合同.pdf");
    let v = h
        .hub_target_resolve(
            &s,
            HubTargetQuery {
                space_id: t.space_id,
                project_id: t.project_id,
                folder_id: t.folder_id,
                kind: TargetKind::File,
                expected_revision: t.revision,
                selector: Selector::Entry {
                    rel_path: vec!["合同.pdf".into()],
                },
            },
        )
        .unwrap();
    let preview = || {
        h.hub_project_file_preview(&s, &v.project_id, &v.folder_id, v.rel_path.clone())
            .unwrap()
            .stream_url
            .unwrap()
    };
    let tab = h
        .selected(&s, h.begin(&s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let peer = h.window(&h.detach(&s, &tab.cursor, None).unwrap()).unwrap();
    let neighbor = peer
        .hub_project_file_preview(&s, &v.project_id, &v.folder_id, vec!["相邻.pdf".into()])
        .unwrap()
        .stream_url
        .unwrap();
    let url = preview();
    let token = url.rsplit('/').next().unwrap();
    assert!(h.resolve_preview_token(token).is_some());
    fs::write(
        &file,
        crate::session::workbench_hub::pdf_fixture("a new revision").as_bytes(),
    )
    .unwrap();
    let now = prepare(&h, &s, ask(&v, "recheck")).unwrap();
    assert_ne!(v.catalog_revision, now.target.catalog_revision);
    assert!(h.resolve_preview_token(token).is_none());
    assert!(peer
        .resolve_preview_token(neighbor.rsplit('/').next().unwrap())
        .is_some());
    let fresh = preview();
    assert_ne!(url, fresh);
    let (mut actual, _) = h
        .resolve_preview_token(fresh.rsplit('/').next().unwrap())
        .unwrap();
    let mut bytes = vec![];
    std::io::Read::read_to_end(&mut actual, &mut bytes).unwrap();
    assert_eq!(
        bytes,
        crate::session::workbench_hub::pdf_fixture("a new revision").as_bytes()
    );
}

#[test]
fn external_must_not_trim_real_record_to_its_neighbor() {
    let (_home, _root, h, s, t) =
        fixture_with(|p| fs::write(p.join(" 合同.txt"), b"other").unwrap());
    let input = h
        .hub_target_resolve(
            &s,
            HubTargetQuery {
                space_id: t.space_id,
                project_id: t.project_id,
                folder_id: t.folder_id,
                kind: TargetKind::File,
                expected_revision: t.revision,
                selector: Selector::Entry {
                    rel_path: vec![" 合同.txt".into()],
                },
            },
        )
        .unwrap();
    let selected = prepare(&h, &s, ask(&input, "copyFile")).unwrap();
    assert_eq!(fs::read(selected.path).unwrap(), b"other");
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
fn appkit_drag_source_never_grants_move_or_delete() {
    unsafe extern "C" {
        fn FWTestCopyOnlyDrag() -> bool;
    }
    // SAFETY: 不传递指针，仅查询独立拖出源所允许的操作。
    assert!(unsafe { FWTestCopyOnlyDrag() });
}

#[test]
fn preference_decisions_do_not_fall_back_to_an_external_launch() {
    let (_home, _root, h, s, t) = fixture();
    for (choice, code) in [
        ("askEachTime", "ASK_EACH_TIME"),
        ("builtin", "BUILTIN_PREVIEW"),
    ] {
        h.preview_prefs_save(
            &s,
            from_value(
                json!({"version":1,"defaultMode":"side","formatBehaviors":{"txt":{"kind":choice}}}),
            )
            .unwrap(),
        )
        .unwrap();
        assert!(
            matches!(prepare(&h,&s,ask(&t,"openPreferred")),Err(Error::Query{code:actual}) if actual==code)
        );
        let explicit = prepare(&h, &s, ask(&t, "open")).unwrap();
        assert!(explicit.preference.is_none());
    }
    let mut inner = h.active(&s).unwrap();
    inner
        .store()
        .unwrap()
        .remember_handler(&s, "txt", "test.editor", "test.editor:1:2:3")
        .unwrap();
    drop(inner);
    let grant = prepare(&h, &s, ask(&t, "openPreferred")).unwrap();
    assert_eq!(grant.preference.as_deref(), Some("test.editor:1:2:3"));
    h.preview_prefs_save(&s,from_value(json!({"version":1,"defaultMode":"side","formatBehaviors":{"txt":{"kind":"systemDefault"}}})).unwrap()).unwrap();
    assert!(grant.check(&h, &s).is_err());
}

#[test]
fn replaced_selection_and_hidden_original_are_not_deliverable() {
    let (_home, root, h, s, t) = fixture();
    let selected = prepare(&h, &s, ask(&t, "openWith")).unwrap();
    let old = tempdir().unwrap();
    let path = root.path().join("合同.txt");
    fs::rename(&path, old.path().join("原件")).unwrap();
    fs::write(&path, b"initial").unwrap();
    assert!(selected.check(&h, &s).is_err());
    assert!(prepare(&h, &s, ask(&t, "recheck")).is_err());
    let (_home, _root, h, s, t) = fixture();
    let state = h.hub_state_read(&s).unwrap();
    let meta =
        from_value(json!({"nodeStyles":{(format!("{}::合同.txt",t.folder_id)):{"hidden":true}}}))
            .unwrap();
    let hidden = h
        .hub_project_canvas_meta_save(
            &s,
            &t.project_id,
            meta,
            super::super::super::tests::write_guard(&state, "hide"),
        )
        .unwrap();
    let mut req = ask(&t, "copyPath");
    req["expectedRevision"] = json!(hidden.revision);
    assert!(matches!(
        prepare(&h, &s, req),
        Err(Error::Folder(BrowseError::AccessDenied))
    ));
}

#[test]
fn rechecked_preview_proof_rejects_different_file_and_replacement() {
    let (_home, root, h, s, t) =
        fixture_with(|p| fs::write(p.join("另一件.txt"), b"other").unwrap());
    let now = prepare(&h, &s, ask(&t, "recheck")).unwrap().target;
    let proof = json!({"spaceId":now.space_id,"expectedRevision":now.revision,"stableId":now.stable_id,"catalogRevision":now.catalog_revision});
    let check = |name: &str, p: Value| {
        h.hub_project_file_preview_checked(
            &s,
            &now.project_id,
            &now.folder_id,
            vec![name.into()],
            Some(from_value(p).unwrap()),
        )
    };
    assert!(check("合同.txt", proof.clone()).is_ok());
    assert!(check("另一件.txt", proof.clone()).is_err());
    for key in ["spaceId", "stableId", "catalogRevision"] {
        let mut bad = proof.clone();
        bad[key] = json!("invalid");
        assert!(check("合同.txt", bad).is_err(), "{key}");
    }
    let file = root.path().join("合同.txt");
    fs::rename(&file, root.path().join("移走.txt")).unwrap();
    fs::write(&file, b"initial").unwrap();
    assert!(check("合同.txt", proof).is_err());
}

#[test]
fn old_stream_refuses_an_identically_named_replacement_without_recheck() {
    let (_home, root, h, s, t) = fixture_with(|p| {
        fs::write(
            p.join("合同.pdf"),
            crate::session::workbench_hub::pdf_fixture("one").as_bytes(),
        )
        .unwrap()
    });
    let url = h
        .hub_project_file_preview(&s, &t.project_id, &t.folder_id, vec!["合同.pdf".into()])
        .unwrap()
        .stream_url
        .unwrap();
    let token = url.rsplit('/').next().unwrap();
    assert!(h.resolve_preview_token(token).is_some());
    fs::rename(root.path().join("合同.pdf"), root.path().join("原件.pdf")).unwrap();
    fs::write(
        root.path().join("合同.pdf"),
        crate::session::workbench_hub::pdf_fixture("one").as_bytes(),
    )
    .unwrap();
    assert!(h.resolve_preview_token(token).is_none());
}

#[test]
fn file_key_survives_rename_but_late_replacement_never_publishes() {
    let (_home, root, h, s, t) = fixture();
    let read =
        |name: &str| h.hub_project_file_preview(&s, &t.project_id, &t.folder_id, vec![name.into()]);
    let first = read("合同.txt").unwrap().file_key.unwrap();
    assert_eq!(first.len(), 64);
    let moved = root.path().join("新名.txt");
    fs::rename(root.path().join("合同.txt"), &moved).unwrap();
    assert_eq!(
        read("新名.txt").unwrap().file_key.as_deref(),
        Some(first.as_str())
    );
    super::super::super::tests::reads::intervene(move || {
        fs::rename(&moved, moved.with_extension("bak")).unwrap();
        fs::write(moved, b"initial").unwrap();
    });
    assert!(read("新名.txt").is_err());
    assert_ne!(read("新名.txt").unwrap().file_key.unwrap(), first);
}

thread_local! {
    pub(super) static BEFORE_CHECK:std::cell::Cell<Option<Box<dyn FnOnce()>>>=const{std::cell::Cell::new(None)};
}
#[test]
fn delayed_directory_notification_gets_one_safe_recheck_but_no_system_action_retry() {
    for action in ["recheck", "open", "copyPath", "dragOut"] {
        let (_home, root, h, s, t) = fixture();
        let neighbor = root.path().join("邻件.txt");
        BEFORE_CHECK.set(Some(Box::new(move || {
            fs::write(neighbor, b"other").unwrap()
        })));
        let input = ask(&t, action);
        let result = prepare(&h, &s, input.clone());
        if action == "recheck" {
            assert_eq!(result.unwrap().target.stable_id, t.stable_id);
        } else {
            assert!(matches!(
                result,
                Err(Error::Workspace(WorkspaceError::StaleRevision))
            ));
            assert!(matches!(
                prepare(&h, &s, input),
                Err(Error::Query {
                    code: "OPERATION_CONFLICT"
                })
            ));
        }
    }
}

#[test]
fn recheck_stops_after_two_real_changes_and_never_adopts_a_replacement() {
    let (_home, root, h, s, t) = fixture();
    let dir = root.path().to_owned();
    BEFORE_CHECK.set(Some(Box::new(move || {
        fs::write(dir.join("第一次.txt"), b"a").unwrap();
        BEFORE_CHECK.set(Some(Box::new(move || {
            fs::write(dir.join("第二次.txt"), b"b").unwrap()
        })));
    })));
    assert!(matches!(
        prepare(&h, &s, ask(&t, "recheck")),
        Err(Error::Catalog(
            weave_app::browser::catalog::CatalogError::RescanRequired
        ))
    ));
    assert!(root.path().join("第二次.txt").exists());
    let (_home, root, h, s, t) = fixture();
    let file = root.path().join("合同.txt");
    BEFORE_CHECK.set(Some(Box::new(move || {
        fs::rename(&file, file.with_extension("bak")).unwrap();
        fs::write(file, b"initial").unwrap();
    })));
    assert!(prepare(&h, &s, ask(&t, "recheck")).is_err());
}
