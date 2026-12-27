//! 通过同一原生宿主的公开窗口入口验证工作台写入和重开。
use super::*;

#[cfg(target_os = "macos")]
#[test]
fn failed_publication_leaves_the_previous_file_and_the_request_retriable() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempdir().unwrap();
    let host = Desktop::new(home.path().to_owned());
    let view = host.current().unwrap();
    let initial = host
        .hub_project_create(
            &view.session,
            HubProjectCreateInput {
                name: "失败重试".to_owned(),
                ..Default::default()
            },
        )
        .unwrap();
    let path = host.hub_state_path(&view.active_id);
    let before = fs::read(&path).unwrap();
    let dir = path.parent().unwrap();
    let mode = dir.metadata().unwrap().permissions();
    let submit = || {
        host.hub_todo_upsert(
            &view.session,
            HubTodoUpsertInput {
                title: Some("待核实".to_owned()),
                ..Default::default()
            },
            write_guard(&initial, "retry"),
        )
    };
    fs::set_permissions(dir, fs::Permissions::from_mode(0o500)).unwrap();
    let denied = submit();
    fs::set_permissions(dir, mode).unwrap();
    assert!(matches!(
        denied,
        Err(Error::Workspace(WorkspaceError::StorageError))
    ));
    assert_eq!(fs::read(&path).unwrap(), before);
    let committed = submit().unwrap();
    assert_eq!(committed.revision, initial.revision + 1);
    assert_eq!(committed.todos.len(), 1);
    assert!(serde_json::to_value(&committed)
        .unwrap()
        .get("operations")
        .is_none());
    let stored = fs::read(&path).unwrap();
    assert_eq!(submit().unwrap(), committed);
    assert_eq!(fs::read(&path).unwrap(), stored);
}

#[test]
fn restoring_a_backup_cannot_rewind_guards_or_import_another_spaces_state() {
    let home = tempdir().unwrap();
    let host = Desktop::new(home.path().to_owned());
    let view = host.current().unwrap();
    let s = &view.session;
    let original = host.hub_state_read(s).unwrap();
    let backup = host.hub_backup_create(s, None).unwrap();
    let guard = write_guard(&original, "before-restore");
    let todo = HubTodoUpsertInput {
        title: Some("恢复前".to_owned()),
        ..Default::default()
    };
    let created = host
        .hub_todo_upsert(s, todo.clone(), guard.clone())
        .unwrap();
    let restored = host.hub_backup_restore(s, &backup.id).unwrap();
    assert!(restored.todos.is_empty());
    assert_eq!(restored.revision, created.revision + 1);
    assert_eq!(
        host.hub_todo_upsert(s, todo.clone(), guard).unwrap(),
        restored
    );
    assert!(matches!(
        host.hub_todo_upsert(s, todo, write_guard(&created, "old-window")),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    let b = host.change(|store| store.create(s, "另一个空间")).unwrap();
    let b_dir = host.hub_backups_dir(&b.active_id);
    fs::create_dir_all(&b_dir).unwrap();
    fs::copy(
        host.hub_backups_dir(&view.active_id).join(&backup.filename),
        b_dir.join(&backup.filename),
    )
    .unwrap();
    assert!(matches!(
        host.hub_backup_restore(&b.session, &backup.id),
        Err(Error::Workspace(WorkspaceError::StaleSession))
    ));
    assert!(!host.hub_state_path(&b.active_id).exists());
}

#[test]
fn writes_recheck_space_mode_references_and_the_stored_header_before_replay() {
    let home = tempdir().unwrap();
    let host = Desktop::new(home.path().to_owned());
    let a = host.current().unwrap();
    let first = host
        .hub_project_create(
            &a.session,
            HubProjectCreateInput {
                name: "旧空间项目".to_owned(),
                ..Default::default()
            },
        )
        .unwrap();
    let b = host
        .change(|store| store.create(&a.session, "第二个空间"))
        .unwrap();
    let initial = host.hub_state_read(&b.session).unwrap();
    let guard = write_guard(&initial, "once");
    let todo = HubTodoUpsertInput {
        title: Some("待核实".to_owned()),
        ..Default::default()
    };
    let save = |s: &str, g: HubWriteGuard| host.hub_todo_upsert(s, todo.clone(), g);
    assert!(matches!(
        save(&a.session, guard.clone()),
        Err(Error::Workspace(WorkspaceError::StaleSession))
    ));
    assert!(matches!(
        save(&b.session, write_guard(&first, "once")),
        Err(Error::Workspace(WorkspaceError::StaleSession))
    ));
    assert!(matches!(
        save(&b.session, write_guard(&initial, " ")),
        Err(Error::Query {
            code: "INVALID_INPUT"
        })
    ));
    let path = host.hub_state_path(&b.active_id);
    assert!(!path.exists());
    let foreign = fs::read(host.hub_state_path(&a.active_id)).unwrap();
    fs::write(&path, &foreign).unwrap();
    assert!(matches!(
        save(&b.session, guard.clone()),
        Err(Error::Workspace(WorkspaceError::StaleSession))
    ));
    assert_eq!(fs::read(&path).unwrap(), foreign);
    let newer = br#"{"version":3}"#;
    fs::write(&path, newer).unwrap();
    assert!(matches!(
        save(&b.session, guard.clone()),
        Err(Error::Workspace(WorkspaceError::NewerFormat))
    ));
    assert_eq!(fs::read(&path).unwrap(), newer);
    fs::remove_file(&path).unwrap();
    let bad_inputs = [
        HubTodoUpsertInput {
            id: Some("unknown".into()),
            ..todo.clone()
        },
        HubTodoUpsertInput {
            project_id: Some(Some(first.projects[0].id.clone())),
            ..todo.clone()
        },
        HubTodoUpsertInput {
            source_note_id: Some(Some("missing".into())),
            ..todo.clone()
        },
    ];
    for bad in bad_inputs {
        assert!(matches!(
            host.hub_todo_upsert(&b.session, bad, guard.clone()),
            Err(Error::Query { code: "NOT_FOUND" })
        ));
    }
    assert!(!path.exists());
    let saved = save(&b.session, guard.clone()).unwrap();
    assert_eq!(saved.revision, 1);
    let read_only = host
        .change(|store| store.set_mode(&b.session, AccessMode::ReadOnly))
        .unwrap();
    assert!(matches!(
        save(&read_only.session, guard),
        Err(Error::Workspace(WorkspaceError::ReadOnly))
    ));
    assert_eq!(host.hub_state_read(&read_only.session).unwrap(), saved);
}

#[test]
fn canvas_two_windows_commit_once_and_replay_only_the_winning_request() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let host = Desktop::new(home.path().to_owned());
    let s = &host.current().unwrap().session;
    let page = host
        .selected(s, host.begin(s).unwrap(), Some(files.path()))
        .unwrap()
        .unwrap();
    let label = host.detach(s, &page.cursor, None).unwrap();
    let peer = host.window(&label).unwrap();
    let old = host
        .hub_project_create(
            s,
            HubProjectCreateInput {
                name: "并发画布".to_owned(),
                ..Default::default()
            },
        )
        .unwrap();
    let project = &old.projects[0].id;
    let barrier = std::sync::Barrier::new(2);
    let save = |window: &Desktop, op: &str| {
        let snapshot = window.hub_state_read(s).unwrap();
        barrier.wait();
        window.hub_project_canvas_meta_save(
            s,
            project,
            HubProjectCanvasMeta {
                hidden_exts: vec![op.to_owned()],
                node_styles: ["a", "b", "c"]
                    .into_iter()
                    .map(|id| (id.to_owned(), HubCanvasNodeMeta::default()))
                    .collect(),
                ..Default::default()
            },
            write_guard(&snapshot, op),
        )
    };
    let (a, b) = std::thread::scope(|scope| {
        let a = scope.spawn(|| save(&host, "txt"));
        let b = save(&peer, "md");
        (a.join().unwrap(), b)
    });
    let (winner, loser) = match (a, b) {
        (Ok(saved), other) | (other, Ok(saved)) => (saved, other),
        (Err(first), Err(second)) => panic!("两个窗口均保存失败：{first:?}、{second:?}"),
    };
    assert!(matches!(
        loser,
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    assert_eq!(winner.revision, old.revision + 1);
    let meta = &winner.projects[0].canvas_meta;
    let guard = write_guard(&old, &meta.hidden_exts[0]);
    let retry = serde_json::from_value(serde_json::to_value(meta).unwrap()).unwrap();
    assert_eq!(
        host.hub_project_canvas_meta_save(s, project, retry, guard.clone())
            .unwrap(),
        winner
    );
    assert!(matches!(
        peer.hub_project_canvas_meta_save(s, project, Default::default(), guard.clone()),
        Err(Error::Query {
            code: "OPERATION_CONFLICT"
        })
    ));
    assert!(matches!(
        peer.hub_todo_upsert(s, Default::default(), guard.clone()),
        Err(Error::Query {
            code: "OPERATION_CONFLICT"
        })
    ));
    host.destroy_window(&label);
    assert!(peer
        .hub_project_canvas_meta_save(s, project, meta.clone(), guard)
        .is_err());
    assert_eq!(host.hub_state_read(s).unwrap(), winner);
    assert!(fs::read_dir(files.path()).unwrap().next().is_none());
}

#[test]
fn todo_retry_survives_reopen_and_rejects_stale_or_changed_requests() {
    let home = tempdir().unwrap();
    let host = Desktop::new(home.path().to_owned());
    let s = host.current().unwrap().session;
    let old = host.hub_state_read(&s).unwrap();
    let input = HubTodoUpsertInput {
        title: Some("核实合同".to_owned()),
        ..Default::default()
    };
    let guard = write_guard(&old, "todo-1");
    let created = host
        .hub_todo_upsert(&s, input.clone(), guard.clone())
        .unwrap();
    assert_eq!(created.revision, 1);
    drop(host);
    let host = Desktop::new(home.path().to_owned());
    let s = host.current().unwrap().session;
    let replay = host
        .hub_todo_upsert(&s, input.clone(), guard.clone())
        .unwrap();
    assert_eq!(replay, created);
    assert!(matches!(
        host.hub_todo_upsert(&s, input.clone(), write_guard(&old, "stale")),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    let changed = HubTodoUpsertInput {
        due_date: Some(None),
        ..input.clone()
    };
    assert!(matches!(
        host.hub_todo_upsert(&s, changed, guard.clone()),
        Err(Error::Query {
            code: "OPERATION_CONFLICT"
        })
    ));
    assert!(matches!(
        host.hub_todo_upsert(&s, input.clone(), write_guard(&created, "todo-1")),
        Err(Error::Query {
            code: "OPERATION_CONFLICT"
        })
    ));
    let updated = host
        .hub_todo_upsert(
            &s,
            HubTodoUpsertInput {
                id: Some(created.todos[0].id.clone()),
                completed: Some(true),
                ..Default::default()
            },
            write_guard(&created, "todo-2"),
        )
        .unwrap();
    assert_eq!(updated.revision, 2);
    assert_eq!(host.hub_todo_upsert(&s, input, guard).unwrap(), updated);
    assert_eq!(host.hub_state_read(&s).unwrap().todos.len(), 1);
}

#[test]
fn hub_v1_reads_without_writing_and_returns_a_monotonic_space_revision() {
    let home = tempdir().unwrap();
    let host = Desktop::new(home.path().to_owned());
    let view = host.current().unwrap();
    let path = host.hub_state_path(&view.active_id);
    let original = format!(r#"{{"version":1,"spaceId":"{}"}}"#, view.active_id);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, &original).unwrap();
    let old = host.hub_state_read(&view.session).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    assert_eq!(serde_json::to_value(&old).unwrap()["revision"], 0);
    let state = host
        .hub_project_create(
            &view.session,
            HubProjectCreateInput {
                name: "旧空间".to_owned(),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(serde_json::to_value(&state).unwrap()["revision"], 1);
    assert_eq!(host.hub_state_read(&view.session).unwrap(), state);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "仅在显式挂载的小型隔离测试卷执行"]
fn full_test_volume_keeps_original_and_allows_retry() {
    use std::os::unix::fs::MetadataExt;
    let volume = PathBuf::from(std::env::var_os("WEAVE_TEST_TINY_VOLUME").expect("缺少隔离测试卷"))
        .canonicalize()
        .unwrap();
    let local = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.local")
        .canonicalize()
        .unwrap();
    let parent = volume.parent().unwrap();
    assert_eq!(volume.file_name().unwrap(), "volume");
    assert_eq!(parent.parent().unwrap(), local);
    assert!(parent
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("l00."));
    assert_ne!(
        volume.metadata().unwrap().dev(),
        parent.metadata().unwrap().dev()
    );
    let home = tempfile::tempdir_in(&volume).unwrap();
    let host = Desktop::new(home.path().to_owned());
    let view = host.current().unwrap();
    let initial = host
        .hub_project_create(
            &view.session,
            HubProjectCreateInput {
                name: "满盘重试".to_owned(),
                ..Default::default()
            },
        )
        .unwrap();
    let path = host.hub_state_path(&view.active_id);
    let before = fs::read(&path).unwrap();
    let submit = || {
        host.hub_todo_upsert(
            &view.session,
            HubTodoUpsertInput {
                title: Some("重试".repeat(8192)),
                ..Default::default()
            },
            write_guard(&initial, "disk-full"),
        )
    };
    let mut filler = tempfile::tempfile_in(home.path()).unwrap();
    let block = [0x5a_u8; 4096];
    let failure = (0..10_240)
        .find_map(|_| filler.write_all(&block).err())
        .expect("40 MiB 上限内未触发满盘");
    assert_eq!(failure.raw_os_error(), Some(28));
    let denied = submit();
    assert_eq!(fs::read(&path).unwrap(), before);
    drop(filler);
    assert!(matches!(
        denied,
        Err(Error::Workspace(WorkspaceError::StorageError))
    ));
    let saved = submit().unwrap();
    assert_eq!(saved.revision, initial.revision + 1);
    assert_eq!(saved.todos.len(), 1);
    assert_eq!(submit().unwrap(), saved);
}

#[test]
fn activity_tracks_committed_business_changes_without_contents_or_routine_edits() {
    let home = tempdir().unwrap();
    let host = Desktop::new(home.path().to_owned());
    let view = host.current().unwrap();
    let s = &view.session;
    let initial = host
        .hub_project_create(
            s,
            HubProjectCreateInput {
                name: "活动验证".to_owned(),
                ..Default::default()
            },
        )
        .unwrap();
    let project = &initial.projects[0].id;
    let read_disk = || {
        serde_json::from_slice::<serde_json::Value>(
            &fs::read(host.hub_state_path(&view.active_id)).unwrap(),
        )
        .unwrap()
    };
    let input = HubTodoUpsertInput {
        title: Some("不应写入事件的私有正文".into()),
        project_id: Some(Some(project.clone())),
        ..Default::default()
    };
    let submit = || {
        host.hub_todo_upsert(s, input.clone(), write_guard(&initial, "create"))
            .unwrap()
    };
    let created = submit();
    assert_eq!(submit(), created);
    let disk = read_disk();
    let event = &disk["activities"]["create"];
    assert_eq!(event["objectId"], created.todos[0].id);
    assert_eq!(event["objectKind"], "todo");
    assert_eq!(event["spaceId"], view.active_id);
    assert_eq!(event["projectId"], *project);
    assert_eq!(event["revision"], created.revision);
    assert_eq!(event["reason"], "todo.created");
    assert_eq!(event["visibility"], "private");
    assert!(event["committedAt"].as_u64().unwrap() > 0);
    assert!(!event.to_string().contains("私有正文"));
    assert!(serde_json::to_value(&created)
        .unwrap()
        .get("activities")
        .is_none());
    let backup = host.hub_backup_create(s, None).unwrap();
    let mut canvas = HubProjectCanvasMeta::default();
    canvas.free_cards.push(
        serde_json::from_value(
            serde_json::json!({"id":"card","kind":"text","content":"机密内容","x":1,"y":2}),
        )
        .unwrap(),
    );
    let added = host
        .hub_project_canvas_meta_save(s, project, canvas.clone(), write_guard(&created, "content"))
        .unwrap();
    canvas.free_cards[0].x = 150;
    canvas.free_cards[0].color = "blue".into();
    let moved = host
        .hub_project_canvas_meta_save(s, project, canvas.clone(), write_guard(&added, "move"))
        .unwrap();
    assert!(host
        .hub_project_canvas_meta_save(s, "missing", canvas, write_guard(&moved, "failed"))
        .is_err());
    let disk = read_disk();
    assert_eq!(disk["operations"].as_object().unwrap().len(), 3);
    assert_eq!(disk["activities"].as_object().unwrap().len(), 2);
    assert_eq!(disk["activities"]["content"]["objectKind"], "canvas");
    assert!(!disk["activities"].to_string().contains("机密内容"));
    assert!(disk["activities"].get("move").is_none());
    assert!(disk["activities"].get("failed").is_none());
    host.hub_backup_restore(s, &backup.id).unwrap();
    assert_eq!(read_disk()["activities"], disk["activities"]);
}

#[test]
fn late_delete_never_erases_a_newer_todo_and_success_is_replayable() {
    let home = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let blank = host.hub_state_read(s).unwrap();
    let first = host
        .hub_todo_upsert(
            s,
            HubTodoUpsertInput {
                title: Some("最初".into()),
                ..Default::default()
            },
            write_guard(&blank, "create"),
        )
        .unwrap();
    let id = &first.todos[0].id;
    let current = host
        .hub_todo_upsert(
            s,
            HubTodoUpsertInput {
                id: Some(id.clone()),
                title: Some("已更新".into()),
                ..Default::default()
            },
            write_guard(&first, "update"),
        )
        .unwrap();
    assert!(matches!(
        host.hub_todo_delete(s, id, write_guard(&first, "delete")),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    assert_eq!(host.hub_state_read(s).unwrap(), current);
    let delete = || {
        host.hub_todo_delete(s, id, write_guard(&current, "delete"))
            .unwrap()
    };
    let removed = delete();
    assert!(removed.todos.is_empty());
    assert_eq!(removed.revision, current.revision + 1);
    assert_eq!(delete(), removed);
}

#[test]
fn preferences_reject_old_windows_and_replay_once_after_restart() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let h = Desktop::new(home.path().to_owned());
    let s = &h.current().unwrap().session;
    let page = h
        .selected(s, h.begin(s).unwrap(), Some(files.path()))
        .unwrap()
        .unwrap();
    let label = h.detach(s, &page.cursor, None).unwrap();
    let peer = h.window(&label).unwrap();
    let old = peer.hub_state_read(s).unwrap();
    let mut prefs = old.prefs.clone();
    prefs.file_display.custom_rules.push("*.intern".into());
    prefs.sidebar_show_library = false;
    let g:HubWriteGuard=serde_json::from_value(serde_json::json!({"spaceId":old.space_id,"expectedRevision":old.revision,"operationId":"prefs-first"})).unwrap();
    let (saved, notify) = h
        .save_display_preferences(s, prefs.clone(), g.clone())
        .unwrap();
    assert!(notify);
    assert_eq!(saved.revision, old.revision + 1);
    let path = h.hub_state_path(&old.space_id);
    let bytes = fs::read(&path).unwrap();
    let mut stale = old.prefs.clone();
    stale.auto_backup_enabled = true;
    assert!(matches!(
        peer.save_display_preferences(s, stale.clone(), write_guard(&old, "unexpected")),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    assert!(matches!(
        peer.save_display_preferences(s, stale, g.clone()),
        Err(Error::Query {
            code: "OPERATION_CONFLICT"
        })
    ));
    assert_eq!(
        peer.save_display_preferences(s, prefs.clone(), g.clone())
            .unwrap(),
        (saved.clone(), false)
    );
    assert_eq!(bytes, fs::read(&path).unwrap());
    let mut other = prefs.clone();
    other.file_display.drop_policy = "copy".into();
    let (next, notify) = peer
        .save_display_preferences(s, other, write_guard(&saved, "drop-policy"))
        .unwrap();
    assert!(!notify);
    let (again, notify) = h
        .save_display_preferences(s, next.prefs.clone(), write_guard(&next, "same-again"))
        .unwrap();
    assert_eq!(again.revision, next.revision + 1);
    assert!(!notify);
    h.destroy_window(&label);
    drop(peer);
    drop(h);
    let h = Desktop::new(home.path().to_owned());
    let s = &h.current().unwrap().session;
    let (current, notify) = h.save_display_preferences(s, prefs, g).unwrap();
    assert!(!notify);
    assert_eq!(current.revision, again.revision);
    assert_eq!(current.prefs, again.prefs);
    assert!(!current.prefs.auto_backup_enabled);
}

#[test]
fn preferences_are_scoped_and_reset_does_not_change_members_or_enable_background_work() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().to_owned());
    let a = h.current().unwrap();
    let s = &a.session;
    let st = h
        .hub_project_create(
            s,
            HubProjectCreateInput {
                name: "甲".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let st = h
        .hub_project_update(
            s,
            &st.projects[0].id,
            serde_json::from_value(
                serde_json::json!({"members":[{"id":"m","name":"成员甲","role":"校核","note":""}]}),
            )
            .unwrap(),
        )
        .unwrap();
    let st = h
        .hub_todo_upsert(
            s,
            HubTodoUpsertInput {
                title: Some("保留任务".into()),
                ..Default::default()
            },
            write_guard(&st, "preserve"),
        )
        .unwrap();
    let mut prefs = st.prefs.clone();
    prefs.stages.swap(0, 1);
    prefs.stages[0].default_progress = 43;
    prefs.file_display.custom_rules.push("*.source".into());
    prefs.sidebar_show_todos = false;
    prefs.sidebar_show_library = false;
    prefs.sidebar_show_knowledge = false;
    let g = write_guard(&st, "first");
    let (saved, _) = h
        .save_display_preferences(s, prefs.clone(), g.clone())
        .unwrap();
    let b = h.change(|store| store.create(s, "新空间")).unwrap();
    assert!(matches!(
        h.save_display_preferences(&b.session, prefs.clone(), g),
        Err(Error::Workspace(WorkspaceError::StaleSession))
    ));
    let blank = h.hub_state_read(&b.session).unwrap();
    assert!(blank.projects.is_empty());
    assert!(blank.todos.is_empty());
    assert_eq!(blank.prefs, HubPrefs::default());
    let a = h
        .change(|store| store.switch(&b.session, &a.active_id))
        .unwrap();
    let back = h.hub_state_read(&a.session).unwrap();
    assert_eq!(back.prefs, prefs);
    assert_eq!(back.revision, saved.revision);
    let (reset, notify) = h
        .save_display_preferences(&a.session, HubPrefs::default(), write_guard(&back, "reset"))
        .unwrap();
    assert!(notify);
    assert_eq!(reset.prefs, HubPrefs::default());
    assert_eq!(reset.projects[0].members, st.projects[0].members);
    assert_eq!(reset.todos, st.todos);
    assert!(reset.backups.is_empty());
    assert!(!reset.prefs.auto_backup_enabled);
    assert!(h
        .active(&a.session)
        .unwrap()
        .windows
        .values()
        .all(|w| w.collection_watches.is_empty()));
}
