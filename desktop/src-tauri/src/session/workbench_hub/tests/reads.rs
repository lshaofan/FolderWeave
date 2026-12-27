//! 在同步读结束后、发布结果前执行真实的另一窗口操作，不依赖扫描速度或调度时机。
use super::*;

thread_local! {
    static BEFORE_REPLY: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
}

pub(in super::super) fn intervene(action: impl FnOnce() + 'static) {
    BEFORE_REPLY.with(|slot| {
        assert!(slot.replace(Some(Box::new(action))).is_none());
    });
}

pub(in super::super) fn after_io() {
    if let Some(action) = BEFORE_REPLY.with(|slot| slot.take()) {
        action();
    }
}

fn linked(host: &Desktop, root: &Path) -> (Desktop, String, String, String) {
    let s = host.current().unwrap().session;
    let page = host
        .selected(&s, host.begin(&s).unwrap(), Some(root))
        .unwrap()
        .unwrap();
    let peer = host
        .window(&host.detach(&s, &page.cursor, None).unwrap())
        .unwrap();
    let project = host
        .hub_project_create(
            &s,
            HubProjectCreateInput {
                name: "回读".into(),
                ..Default::default()
            },
        )
        .unwrap()
        .projects[0]
        .id
        .clone();
    let state = host
        .hub_project_link_folder_path(&s, &project, root, None)
        .unwrap();
    let folder = state
        .projects
        .iter()
        .find(|p| p.id == project)
        .unwrap()
        .folders[0]
        .id
        .clone();
    (peer, s, project, folder)
}

#[test]
fn late_unlink_drops_the_entire_listing_including_the_supplemental_entry() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    for n in 0..201 {
        fs::write(files.path().join(format!("{n:03}.txt")), b"private").unwrap();
    }
    let host = Desktop::new(home.path().into());
    let (peer, s, p, f) = linked(&host, files.path());
    let request = || host.hub_project_folder_entries(&s, &p, &f, vec![], false, Some("200.txt"));
    assert_eq!(request().unwrap().entries.len(), 201);
    let args = (s.clone(), p.clone(), f.clone());
    intervene(move || {
        assert!(peer.inner.try_lock().is_ok());
        peer.hub_project_unlink_folder(&args.0, &args.1, &args.2)
            .unwrap();
    });
    assert!(request().is_err());
}

#[test]
fn old_stream_url_expires_after_another_window_revokes_the_folder() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    fs::write(
        files.path().join("合同.pdf"),
        crate::session::workbench_hub::pdf_fixture("private").as_bytes(),
    )
    .unwrap();
    let host = Desktop::new(home.path().into());
    let (peer, s, p, f) = linked(&host, files.path());
    let uri = host
        .hub_project_file_preview(&s, &p, &f, vec!["合同.pdf".into()])
        .unwrap()
        .stream_url
        .unwrap();
    let token = uri.rsplit('/').next().unwrap();
    assert!(host.resolve_preview_token(token).is_some());
    peer.hub_project_unlink_folder(&s, &p, &f).unwrap();
    assert!(host.resolve_preview_token(token).is_none());
}

#[test]
fn switching_space_before_preview_reply_discards_inline_bytes_and_stream_grant() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    fs::write(files.path().join("私有.png"), b"private").unwrap();
    let host = Desktop::new(home.path().into());
    let (peer, s, p, f) = linked(&host, files.path());
    let old_session = s.clone();
    intervene(move || {
        assert!(peer.inner.try_lock().is_ok());
        peer.change(|store| store.create(&old_session, "空间二"))
            .unwrap();
    });
    let preview = host.hub_project_file_preview(&s, &p, &f, vec!["私有.png".into()]);
    assert!(matches!(
        preview,
        Err(Error::Workspace(WorkspaceError::StaleSession))
    ));
    assert!(host.lock().unwrap().preview_tokens.is_empty());
}

#[test]
fn same_name_replacement_blocks_late_summary_for_current_and_legacy_roots() {
    for legacy in [false, true] {
        let home = tempdir().unwrap();
        let files = tempdir().unwrap();
        let root = files.path().join("材料");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("合同.txt"), b"private").unwrap();
        let host = Desktop::new(home.path().into());
        let (peer, s, p, f) = linked(&host, &root);
        let path = host.hub_state_path(&host.current().unwrap().active_id);
        if legacy {
            let mut old: serde_json::Value =
                serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            old.as_object_mut().unwrap().remove("rootBindings");
            fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
        }
        let before = fs::read(&path).unwrap();
        let summary = || host.hub_project_folder_summary(&s, &p, &f, vec![], false);
        assert_eq!(summary().unwrap().recursive_file_count, 1);
        intervene(move || {
            assert!(peer.inner.try_lock().is_ok());
            fs::rename(&root, root.with_file_name("原件")).unwrap();
            fs::create_dir(&root).unwrap();
            fs::write(root.join("合同.txt"), b"replacement").unwrap();
        });
        assert!(summary().is_err());
        assert_eq!(fs::read(path).unwrap(), before);
    }
}

#[test]
fn private_path_reassignment_or_new_binding_cannot_publish_an_old_listing() {
    for private_path_changed in [false, true] {
        let home = tempdir().unwrap();
        let files = tempdir().unwrap();
        let root = files.path().join("原件");
        let next = files.path().join("替换");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&next).unwrap();
        fs::write(root.join("合同.txt"), b"private").unwrap();
        let host = Desktop::new(home.path().into());
        let (peer, s, p, f) = linked(&host, &root);
        let space = host.current().unwrap().active_id;
        let path = host.hub_state_path(&space);
        let mut old: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        old.as_object_mut().unwrap().remove("rootBindings");
        fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
        let args = (s.clone(), p.clone(), f.clone());
        intervene(move || {
            if private_path_changed {
                let mut paths = peer.load_private_paths(&space).unwrap();
                paths.insert(args.2, next);
                peer.save_private_paths(&space, &paths).unwrap();
            } else {
                peer.hub_project_link_folder_path(&args.0, &args.1, &root, None)
                    .unwrap();
            }
        });
        let listing = host.hub_project_folder_entries(&s, &p, &f, vec![], false, None);
        assert!(matches!(
            listing,
            Err(Error::Workspace(WorkspaceError::StaleRevision))
        ));
    }
}

#[test]
fn root_revocation_preflight_failure_keeps_both_documents_and_permissions() {
    for delete in [true, false] {
        let home = tempdir().unwrap();
        let files = tempdir().unwrap();
        let host = Desktop::new(home.path().into());
        let (peer, s, p, f) = linked(&host, files.path());
        let space = host.current().unwrap().active_id;
        let path = host.hub_state_path(&space);
        let private = host.hub_paths_file(&space);
        let mut doc: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        doc["revision"] = serde_json::json!((1u64 << 53) - 1);
        atomic_write_json(&path, &doc).unwrap();
        let old = (fs::read(&path).unwrap(), fs::read(&private).unwrap());
        let result = if delete {
            peer.hub_project_delete(&s, &p)
        } else {
            peer.hub_project_unlink_folder(&s, &p, &f)
        };
        assert!(matches!(
            result,
            Err(Error::Workspace(WorkspaceError::StorageError))
        ));
        assert_eq!(fs::read(path).unwrap(), old.0);
        assert_eq!(fs::read(private).unwrap(), old.1);
        assert!(host
            .hub_project_folder_entries(&s, &p, &f, vec![], false, None)
            .is_ok());
    }
}

#[test]
fn root_revocation_late_failure_revokes_access_notifies_everyone_and_retries_safely() {
    for delete in [true, false] {
        let home = tempdir().unwrap();
        let files = tempdir().unwrap();
        fs::write(files.path().join("秘密.txt"), b"untouched").unwrap();
        let host = Desktop::new(home.path().into());
        let (peer, s, p, f) = linked(&host, files.path());
        let space = host.current().unwrap().active_id;
        let path = host.hub_state_path(&space);
        let old = fs::read(&path).unwrap();
        let parent = path.parent().unwrap().to_owned();
        let displaced = home.path().join("injected-staging-failure");
        intervene(move || {
            let staged = fs::read_dir(parent)
                .unwrap()
                .flatten()
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|ext| ext == "tmp"))
                .unwrap();
            fs::rename(staged, displaced).unwrap();
        });
        let submit = || {
            if delete {
                peer.hub_project_delete(&s, &p)
            } else {
                peer.hub_project_unlink_folder(&s, &p, &f)
            }
        };
        assert!(matches!(
            submit(),
            Err(Error::Query {
                code: "ROOTS_REVOKED"
            })
        ));
        assert_eq!(fs::read(path).unwrap(), old);
        assert!(!host.load_private_paths(&space).unwrap().contains_key(&f));
        for window in [&host, &peer] {
            assert!(window
                .hub_project_folder_entries(&s, &p, &f, vec![], false, None)
                .is_err());
            let state = window.hub_state_read(&s).unwrap();
            let folder = &state.projects[0].folders[0];
            assert!(folder.display_path.is_empty());
            assert_eq!(folder.status, "offline");
        }
        let saved = submit().unwrap();
        assert!(saved
            .projects
            .iter()
            .all(|proj| proj.folders.iter().all(|folder| folder.id != f)));
        assert_eq!(
            fs::read(files.path().join("秘密.txt")).unwrap(),
            b"untouched"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn mac_reveal_checks_exit_status_and_does_not_retry_or_dispatch_unknown_actions() {
    use std::{os::unix::process::ExitStatusExt, process::ExitStatus};
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("待核对 合同.txt");
    fs::write(&file, b"synthetic").unwrap();
    for code in [0, 1, 42] {
        let mut called = 0;
        let result = run_mac_open(&file, "reveal", |cmd| {
            called += 1;
            assert_eq!(cmd.get_program(), "/usr/bin/open");
            assert_eq!(
                cmd.get_args().collect::<Vec<_>>(),
                [std::ffi::OsStr::new("-R"), file.as_os_str()]
            );
            Ok(ExitStatus::from_raw(code << 8))
        });
        assert_eq!(called, 1);
        assert_eq!(result.is_ok(), code == 0, "exit {code}");
    }
    assert!(run_mac_open(
        &file,
        "reveal",
        |_| Err(std::io::ErrorKind::NotFound.into())
    )
    .is_err());
    assert!(run_mac_open(&file, "reveal", |_| Ok(ExitStatus::from_raw(9))).is_err());
    for action in ["", "shell", "-a"] {
        assert!(run_mac_open(&file, action, |_| panic!("unexpected dispatch")).is_err());
    }
}

#[cfg(target_os = "macos")]
thread_local! {
    pub(in super::super) static BEFORE_CONVERSION:std::cell::Cell<Option<Box<dyn FnOnce()>>>=const{std::cell::Cell::new(None)};
}

#[cfg(target_os = "macos")]
#[test]
fn legacy_rtf_uses_the_pinned_contents_even_when_the_path_is_temporarily_replaced() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let file = root.path().join("合成.rtf");
    let original = root.path().join("原件.rtf");
    let replacement = root.path().join("临时件.rtf");
    let contents = format!(r"{{\rtf1\ansi VERIFIED {} }}", "A".repeat(128 * 1024));
    fs::write(&file, contents).unwrap();
    fs::write(&replacement, br"{\rtf1\ansi FOREIGN}").unwrap();
    let host = Desktop::new(home.path().into());
    let (_peer, s, p, f) = linked(&host, root.path());
    BEFORE_CONVERSION.set(Some(Box::new(move || {
        fs::rename(&file, &original).unwrap();
        fs::rename(&replacement, &file).unwrap();
        intervene(move || {
            fs::rename(&file, &replacement).unwrap();
            fs::rename(&original, &file).unwrap();
        });
    })));
    let reply = host
        .hub_project_file_preview(&s, &p, &f, vec!["合成.rtf".into()])
        .unwrap();
    assert_eq!(reply.kind, "document");
    assert!(reply.pages[0].text.starts_with("VERIFIED"));
    assert!(reply.pages[0].text.len() >= 128 * 1024);
}

#[test]
fn office_v1_serializes_geometry_panes_and_chart_series_without_losing_existing_fields() {
    use weave_preview::office::{Chart, Document, Element, Page, Series, Sheet};
    let home = tempdir().unwrap();
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("基础.txt"), "文字").unwrap();
    let h = Desktop::new(home.path().into());
    let (_peer, s, p, f) = linked(&h, dir.path());
    let base = h
        .hub_project_file_preview(&s, &p, &f, vec!["基础.txt".into()])
        .unwrap();
    let doc = Document {
        pages: vec![Page {
            page: 1,
            width: 960,
            height: 540,
            text: "标题".into(),
            elements: vec![Element {
                kind: "text".into(),
                text: "标题".into(),
                font_size: Some(24),
                x: 100,
                y: 200,
                width: 8000,
                height: 1000,
                ..Default::default()
            }],
        }],
        ..Default::default()
    };
    let reply = serde_json::json!(base.clone().office(doc));
    assert_eq!(reply["kind"], "document");
    assert_eq!(reply["pages"][0]["elements"][0]["fontSize"], 24);
    assert_eq!(reply["pages"][0]["text"], "标题");
    let sheet = Sheet {
        name: "合同".into(),
        rows: vec![vec!["单价".into()]],
        total_rows: 1,
        frozen_rows: 1,
        frozen_columns: 1,
        charts: vec![Chart {
            kind: "bar".into(),
            title: "预算".into(),
            categories: vec!["阶段甲".into()],
            series: vec![Series {
                name: "金额".into(),
                values: vec![Some(40.into())],
            }],
        }],
        ..Default::default()
    };
    let r = serde_json::json!(base.office(Document {
        sheets: vec![sheet],
        ..Default::default()
    }));
    assert_eq!(r["kind"], "table");
    assert_eq!(r["rows"], r["sheets"][0]["rows"]);
    assert_eq!(r["sheets"][0]["truncated"], false);
    assert_eq!(r["sheets"][0]["frozenColumns"], 1);
    assert_eq!(r["sheets"][0]["frozenRows"], 1);
    assert_eq!(r["sheets"][0]["charts"][0]["series"][0]["values"][0], 40);
}

#[test]
fn office_reply_keeps_column_truncation_when_all_rows_fit() {
    let home = tempdir().unwrap();
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("基础.txt"), "ok").unwrap();
    let h = Desktop::new(home.path().into());
    let (_peer, s, p, f) = linked(&h, dir.path());
    let reply = h
        .hub_project_file_preview(&s, &p, &f, vec!["基础.txt".into()])
        .unwrap()
        .office(weave_preview::office::Document {
            sheets: vec![weave_preview::office::Sheet {
                rows: vec![vec!["可见".into()]],
                total_rows: 1,
                truncated: true,
                ..Default::default()
            }],
            ..Default::default()
        });
    assert!(reply.truncated && reply.sheets[0].truncated);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "需本机 L29 只读隔离样本"]
fn technical_preview_v1_serializes_layers_spaces_and_composite() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let src = std::path::PathBuf::from(std::env::var_os("WEAVE_CAD").unwrap());
    for item in fs::read_dir(&src).unwrap() {
        let file = item.unwrap();
        fs::copy(file.path(), root.path().join(file.file_name())).unwrap();
    }
    let h = Desktop::new(home.path().into());
    let (_peer, s, p, f) = linked(&h, root.path());
    let read = |name: &str| {
        serde_json::json!(h
            .hub_project_file_preview(&s, &p, &f, vec![name.to_string()])
            .unwrap())
    };
    let hidden = read("隐去标注.dxf");
    assert_eq!(hidden["kind"], "cad");
    assert!(!hidden.to_string().contains("不出图"));
    for name in ["两张图签.dxf", "弧段折线.dxf"] {
        let unsupported = read(name);
        assert_eq!(unsupported["kind"], "unsupported");
        assert!(unsupported["cad"].is_null() && unsupported["dataUrl"].is_null());
        assert!(unsupported["summary"]
            .as_str()
            .unwrap()
            .contains("无法完整预览和测量"));
    }
    let d = read("双空间.dxf");
    assert_eq!(d["kind"], "cad");
    assert_eq!(d["cad"]["activeSpace"], "model");
    let objects = d["cad"]["entities"].as_array().unwrap();
    assert!(objects
        .iter()
        .any(|e| e["layer"] == "NOTE" && e["space"] == "layout" && e["content"] == "纸空间注释"));
    assert!(objects
        .iter()
        .any(|e| e["layer"] == "WALL" && e["type"] == "line" && e["space"] == "model"));
    assert!(d["dataUrl"]
        .as_str()
        .unwrap()
        .starts_with("data:image/svg+xml;base64,"));
    for name in ["透明区.psd", "压缩合成图.psd"] {
        let image = read(name);
        assert_eq!(image["kind"], "image");
        assert!(image["streamUrl"].is_null());
        assert_eq!(image["mimeType"], "image/png");
        assert!(image["dataUrl"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,iVBOR"));
        assert!(image["summary"].as_str().unwrap().contains("64 × 40"));
    }
    let missing = read("无合成图.psd");
    assert_eq!(missing["kind"], "unsupported");
    assert!(missing["dataUrl"].is_null());
    assert!(missing["summary"].as_str().unwrap().contains("合成图"));
}
