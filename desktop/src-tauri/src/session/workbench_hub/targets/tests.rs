use super::*;
use crate::session::workbench_hub::tests::events;
use tempfile::tempdir;

pub(super) fn link(host: &Desktop, s: &str, root: &Path) -> HubTargetQuery {
    let project = host
        .hub_project_create(
            s,
            HubProjectCreateInput {
                name: "合成项目".into(),
                ..Default::default()
            },
        )
        .unwrap()
        .projects
        .pop()
        .unwrap();
    let state = host
        .hub_project_link_folder_path(s, &project.id, root, None)
        .unwrap();
    let folder = &state
        .projects
        .iter()
        .find(|p| p.id == project.id)
        .unwrap()
        .folders[0];
    HubTargetQuery {
        space_id: state.space_id,
        project_id: project.id,
        folder_id: folder.id.clone(),
        expected_revision: state.revision,
        kind: TargetKind::File,
        selector: Selector::Entry {
            rel_path: vec!["合同.txt".into()],
        },
    }
}

fn record(query: &HubTargetQuery, target: &HubTarget) -> HubTargetQuery {
    HubTargetQuery {
        selector: Selector::Record {
            stable_id: target.stable_id.clone(),
        },
        ..query.clone()
    }
}

#[test]
fn real_catalog_preserves_file_and_folder_ids_after_rename_and_restart() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path();
    fs::write(root.join("合同.txt"), b"contract").unwrap();
    fs::create_dir(root.join("甲")).unwrap();
    fs::create_dir(root.join("乙")).unwrap();
    fs::copy(root.join("合同.txt"), root.join("甲/合同.txt")).unwrap();
    fs::write(root.join("乙/合同.txt"), b"other").unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = link(&host, s, root);
    let first = host.hub_target_resolve(s, q.clone()).unwrap();
    assert!(!serde_json::to_string(&first)
        .unwrap()
        .contains(root.to_str().unwrap()));
    for name in ["甲", "乙"] {
        let mut other = q.clone();
        other.selector = Selector::Entry {
            rel_path: vec![name.into(), "合同.txt".into()],
        };
        assert_ne!(
            host.hub_target_resolve(s, other).unwrap().stable_id,
            first.stable_id
        );
    }
    let dir = HubTargetQuery {
        kind: TargetKind::Folder,
        selector: Selector::Entry {
            rel_path: vec!["甲".into()],
        },
        ..q.clone()
    };
    let folder = host.hub_target_resolve(s, dir.clone()).unwrap();
    drop(host);
    events::rename(root.join("甲"), root.join("新目录"));
    events::rename(root.join("合同.txt"), root.join("新目录/改名.txt"));
    events::new_file(root.join("合同.txt"), b"replacement");
    let reopened = Desktop::new(home.path().into());
    let s = &reopened.current().unwrap().session;
    let found = reopened.hub_target_resolve(s, record(&q, &first)).unwrap();
    assert_eq!(found.rel_path, ["新目录", "改名.txt"]);
    assert_eq!(found.stable_id, first.stable_id);
    assert_eq!(
        reopened
            .hub_target_resolve(s, record(&dir, &folder))
            .unwrap()
            .rel_path,
        ["新目录"]
    );
    assert_eq!(fs::read(root.join("新目录/改名.txt")).unwrap(), b"contract");
    assert_eq!(fs::read_dir(root).unwrap().count(), 3);
}

#[test]
fn replaced_entries_hard_links_and_missing_records_do_not_adopt_a_path() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let original = files.path().join("合同.txt");
    events::new_file(&original, b"original");
    let q = link(&host, s, files.path());
    let first = host.hub_target_resolve(s, q.clone()).unwrap();
    let resolve = || host.hub_target_resolve(s, record(&q, &first));
    events::create(files.path().join("副本.txt"), |copy| {
        fs::hard_link(&original, copy).unwrap()
    });
    assert!(matches!(resolve(), Err(Error::Query { code: "AMBIGUOUS" })));
    events::remove_file(files.path().join("副本.txt"));
    events::rename(&original, outside.path().join("原件.txt"));
    let missing = resolve();
    assert!(
        matches!(missing, Err(Error::Query { code: "NOT_FOUND" })),
        "{missing:?}"
    );
    events::new_file(&original, b"original");
    let result = resolve();
    assert!(
        matches!(result, Err(Error::Query { code: "AMBIGUOUS" })),
        "{result:?}"
    );
    assert!(matches!(
        host.hub_target_resolve(s, q),
        Err(Error::Query { code: "AMBIGUOUS" })
    ));
}

#[test]
fn revoked_space_old_bindings_and_replaced_roots_require_explicit_authorization() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path().join("同名目录");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("合同.txt"), b"original").unwrap();
    let host = Desktop::new(home.path().into());
    let initial = host.current().unwrap();
    let s = &host
        .change(|store| store.set_mode(&initial.session, AccessMode::Manage))
        .unwrap()
        .session;
    let mut q = link(&host, s, &root);
    let old = host.hub_target_resolve(s, q.clone()).unwrap();
    let path = host.hub_state_path(&q.space_id);
    let mut legacy: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    legacy.as_object_mut().unwrap().remove("rootBindings");
    let bytes = serde_json::to_vec(&legacy).unwrap();
    fs::write(&path, &bytes).unwrap();
    assert!(matches!(
        host.hub_target_resolve(s, q.clone()),
        Err(Error::Query { code: "UNBOUND" })
    ));
    assert_eq!(fs::read(&path).unwrap(), bytes);
    let selected = host
        .hub_project_link_folder_path(s, &q.project_id, &root, None)
        .unwrap();
    assert!(matches!(
        host.hub_target_resolve(s, q.clone()),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    q.expected_revision = selected.revision;
    assert_eq!(
        host.hub_target_resolve(s, q.clone()).unwrap().stable_id,
        old.stable_id
    );
    fs::rename(&root, files.path().join("原目录")).unwrap();
    assert!(matches!(
        host.hub_target_resolve(s, q.clone()),
        Err(Error::Folder(BrowseError::VolumeOffline))
    ));
    fs::create_dir(&root).unwrap();
    fs::write(root.join("合同.txt"), b"original").unwrap();
    assert!(matches!(
        host.hub_target_resolve(s, q.clone()),
        Err(Error::Query {
            code: "IDENTITY_CHANGED"
        })
    ));
    let redacted = &host.hub_state_read(s).unwrap().projects[0].folders[0];
    assert_eq!(redacted.status, "offline");
    assert!(redacted.display_path.is_empty());
    assert!(matches!(
        host.hub_project_folder_entries(s, &q.project_id, &q.folder_id, vec![], false, None),
        Err(Error::Query {
            code: "IDENTITY_CHANGED"
        })
    ));
    assert!(matches!(
        host.hub_project_open_folder(s, &q.project_id, &q.folder_id),
        Err(Error::Query {
            code: "IDENTITY_CHANGED"
        })
    ));
    assert!(matches!(
        host.hub_project_folder_create_item(
            s,
            &q.project_id,
            &q.folder_id,
            vec![],
            "folder",
            "越权"
        ),
        Err(Error::Query {
            code: "IDENTITY_CHANGED"
        })
    ));
    assert!(!root.join("越权").exists());
    q.expected_revision = host
        .hub_project_link_folder_path(s, &q.project_id, &root, None)
        .unwrap()
        .revision;
    assert!(matches!(
        host.hub_target_resolve(s, record(&q, &old)),
        Err(Error::Query { code: "NOT_FOUND" })
    ));
    let fresh = host.hub_target_resolve(s, q.clone()).unwrap();
    assert_ne!(fresh.stable_id, old.stable_id);
    let other = link(&host, s, &root);
    assert!(matches!(
        host.hub_target_resolve(s, record(&other, &fresh)),
        Err(Error::Query { code: "NOT_FOUND" })
    ));
    let mut wrong = other.clone();
    wrong.folder_id = q.folder_id.clone();
    assert!(matches!(
        host.hub_target_resolve(s, wrong),
        Err(Error::Query { code: "NOT_FOUND" })
    ));
    host.hub_project_unlink_folder(s, &other.project_id, &other.folder_id)
        .unwrap();
    assert!(host.hub_target_resolve(s, other).is_err());
    let b = host.change(|store| store.create(s, "空间 B")).unwrap();
    assert!(matches!(
        host.hub_target_resolve(&b.session, q.clone()),
        Err(Error::Workspace(WorkspaceError::StaleSession))
    ));
    assert!(matches!(
        host.hub_target_resolve(s, q),
        Err(Error::Workspace(WorkspaceError::StaleSession))
    ));
}

#[cfg(target_os = "macos")]
#[test]
fn access_denied_returns_no_path_and_no_symlink_or_traversal_can_be_selected() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let root = files.path();
    fs::write(outside.path().join("合同.txt"), b"private").unwrap();
    symlink(outside.path(), root.join("越界")).unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let mut q = link(&host, s, root);
    for segment in ["..", "/绝对路径", "越界"] {
        q.selector = Selector::Entry {
            rel_path: vec![segment.into(), "合同.txt".into()],
        };
        assert!(host.hub_target_resolve(s, q.clone()).is_err());
    }
    let mode = fs::metadata(root).unwrap().permissions();
    fs::set_permissions(root, fs::Permissions::from_mode(0o000)).unwrap();
    let denied = host.hub_target_resolve(s, q).unwrap_err();
    let redacted = host.hub_state_read(s);
    fs::set_permissions(root, mode).unwrap();
    let folder = &redacted.unwrap().projects[0].folders[0];
    assert_eq!(folder.status, "offline");
    assert!(folder.display_path.is_empty());
    assert_eq!(
        serde_json::to_value(denied).unwrap(),
        serde_json::json!({"code":"ACCESS_DENIED"})
    );
}

#[test]
fn current_selection_ignores_old_missing_row_but_record_never_follows_a_replacement() {
    let mut q: HubTargetQuery = serde_json::from_value(serde_json::json!({
        "spaceId":"space", "projectId":"project", "folderId":"folder", "expectedRevision":1,
        "kind":"file", "selector":{"by":"entry","relPath":["合同.txt"]}
    }))
    .unwrap();
    let old = Entry {
        id: "old".into(),
        path: vec!["合同.txt".into()],
        kind: "file".into(),
        state: "missing".into(),
        size: Some(3),
        modified_ms: None,
    };
    let new = Entry {
        id: "new".into(),
        state: "present".into(),
        ..old.clone()
    };
    let rows = [old, new];
    assert_eq!(q.select(&rows, str::to_owned).unwrap().id, "new");
    q.selector = Selector::Record {
        stable_id: "old".into(),
    };
    assert!(matches!(
        q.select(&rows, str::to_owned),
        Err(Error::Query { code: "NOT_FOUND" })
    ));
}

#[test]
fn opening_a_folder_does_not_invalidate_a_draft_or_silently_overwrite_another_window() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = link(&host, s, files.path());
    let state = host.hub_state_read(s).unwrap();
    let page = host
        .hub_project_open_folder(s, &q.project_id, &q.folder_id)
        .unwrap();
    assert_eq!(host.hub_state_read(s).unwrap(), state);
    let saved = host
        .hub_todo_upsert(
            s,
            HubTodoUpsertInput {
                title: Some("返回保存".into()),
                ..Default::default()
            },
            super::super::tests::write_guard(&state, "first"),
        )
        .unwrap();
    let peer = host
        .window(&host.detach(s, &page.cursor, None).unwrap())
        .unwrap();
    let update = |id: &str, title: &str, window: &Desktop| {
        window.hub_todo_upsert(
            s,
            HubTodoUpsertInput {
                id: Some(saved.todos[0].id.clone()),
                title: Some(title.into()),
                ..Default::default()
            },
            super::super::tests::write_guard(&saved, id),
        )
    };
    let fresh = update("second", "其他窗口", &peer).unwrap();
    assert!(matches!(
        update("third", "过期窗口", &host),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    assert_eq!(host.hub_state_read(s).unwrap(), fresh);
}

#[test]
fn organize_can_edit_metadata_but_only_manage_can_change_originals() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path();
    fs::write(root.join("合同.txt"), b"original").unwrap();
    fs::create_dir(root.join("归档")).unwrap();
    let host = Desktop::new(home.path().into());
    let view = host.current().unwrap();
    assert_eq!(view.mode, AccessMode::Organize);
    let s = &view.session;
    let q = link(&host, s, root);
    let p = &q.project_id;
    let f = &q.folder_id;
    let state = host.hub_state_read(s).unwrap();
    let saved = host
        .hub_todo_upsert(
            s,
            HubTodoUpsertInput {
                title: Some("本机待办".into()),
                project_id: Some(Some(p.clone())),
                ..Default::default()
            },
            super::super::tests::write_guard(&state, "metadata"),
        )
        .unwrap();
    let pick = host
        .hub_register_parent_pick(s, root.to_path_buf())
        .unwrap();
    let denied =
        |error: Error| assert!(matches!(error, Error::Workspace(WorkspaceError::ReadOnly)));
    denied(
        host.hub_project_create_folder(s, p, &pick.token, "新目录", vec![])
            .unwrap_err(),
    );
    for kind in ["folder", "txt", "md", "csv"] {
        denied(
            host.hub_project_folder_create_item(s, p, f, vec![], kind, "新建")
                .unwrap_err(),
        );
    }
    denied(
        host.hub_project_item_move(s, p, f, vec!["合同.txt".into()], f, vec!["归档".into()])
            .unwrap_err(),
    );
    denied(
        host.hub_project_item_trash(s, p, f, vec!["合同.txt".into()])
            .unwrap_err(),
    );
    assert_eq!(host.hub_state_read(s).unwrap(), saved);
    assert_eq!(fs::read(root.join("合同.txt")).unwrap(), b"original");
    assert_eq!(fs::read_dir(root).unwrap().count(), 2);
    assert!(fs::read_dir(root.join("归档")).unwrap().next().is_none());
    let manage = host
        .change(|store| store.set_mode(s, AccessMode::Manage))
        .unwrap();
    assert!(matches!(
        host.hub_project_folder_create_item(&manage.session, p, f, vec![], "txt", "新建"),
        Err(Error::Query {
            code: "PREVIEW_REQUIRED"
        })
    ));
    assert!(!root.join("新建.txt").exists());
    fs::write(root.join("新建.txt"), b"original").unwrap();
    assert!(matches!(
        host.hub_project_item_move(
            &manage.session,
            p,
            f,
            vec!["新建.txt".into()],
            f,
            vec!["归档".into()],
        ),
        Err(Error::Query {
            code: "PREVIEW_REQUIRED"
        })
    ));
    assert!(root.join("新建.txt").is_file());
    assert!(!root.join("归档/新建.txt").exists());
    host.change(|store| store.set_mode(&manage.session, AccessMode::Organize))
        .unwrap();
    assert!(matches!(
        host.hub_project_folder_create_item(&manage.session, p, f, vec![], "txt", "旧会话"),
        Err(Error::Workspace(WorkspaceError::StaleSession))
    ));
    assert!(!root.join("旧会话.txt").exists());
}

#[cfg(target_os = "macos")]
#[test]
fn exclusive_writes_do_not_follow_or_replace_dangling_destinations() {
    use std::os::unix::fs::symlink;
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path();
    let host = Desktop::new(home.path().into());
    let init = host.current().unwrap();
    let s = &host
        .change(|store| store.set_mode(&init.session, AccessMode::Manage))
        .unwrap()
        .session;
    let q = link(&host, s, root);
    fs::write(root.join("合同.txt"), b"keep").unwrap();
    fs::create_dir(root.join("归档")).unwrap();
    let destination = root.join("归档/合同.txt");
    let missing = root.join("不存在");
    symlink(&missing, &destination).unwrap();
    let p = &q.project_id;
    let f = &q.folder_id;
    assert!(host
        .hub_project_folder_create_item(s, p, f, vec!["归档".into()], "txt", "合同")
        .is_err());
    assert!(!missing.exists());
    assert!(host
        .hub_project_item_move(s, p, f, vec!["合同.txt".into()], f, vec!["归档".into()])
        .is_err());
    assert_eq!(fs::read_link(&destination).unwrap(), missing);
    assert_eq!(fs::read(root.join("合同.txt")).unwrap(), b"keep");
}

#[test]
fn manage_still_refuses_git_roots_nested_repositories_and_reserved_names() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path();
    let host = Desktop::new(home.path().into());
    let init = host.current().unwrap();
    let s = &host
        .change(|store| store.set_mode(&init.session, AccessMode::Manage))
        .unwrap()
        .session;
    let q = link(&host, s, root);
    let p = &q.project_id;
    let f = &q.folder_id;
    fs::create_dir(root.join("仓库")).unwrap();
    fs::create_dir(root.join("仓库/.git")).unwrap();
    fs::write(root.join("合同.txt"), b"original").unwrap();
    let nested = || vec!["仓库".to_owned()];
    assert!(host
        .hub_project_folder_create_item(s, p, f, nested(), "txt", "新建")
        .is_err());
    assert!(host
        .hub_project_folder_create_item(s, p, f, vec![], "folder", ".Git")
        .is_err());
    assert!(host
        .hub_project_item_move(s, p, f, vec!["合同.txt".into()], f, nested())
        .is_err());
    let pick = host.hub_register_parent_pick(s, root.join("仓库")).unwrap();
    assert!(host
        .hub_project_create_folder(s, p, &pick.token, "文件夹", vec![])
        .is_err());
    fs::write(root.join(".git"), b"gitdir: missing").unwrap();
    assert!(host
        .hub_project_folder_create_item(s, p, f, vec![], "txt", "新建")
        .is_err());
    assert!(host
        .hub_project_item_trash(s, p, f, vec!["合同.txt".into()])
        .is_err());
    assert_eq!(fs::read(root.join(".git")).unwrap(), b"gitdir: missing");
    assert_eq!(fs::read(root.join("合同.txt")).unwrap(), b"original");
    assert_eq!(fs::read_dir(root.join("仓库")).unwrap().count(), 1);
    assert_eq!(fs::read_dir(root).unwrap().count(), 3);
}

fn selected_input(target: &HubTarget) -> HubTodoUpsertInput {
    serde_json::from_value(serde_json::json!({
        "title":"核实合同","priority":"high","dueDate":"2027-01-01","projectId":target.project_id,
        "target":{"spaceId":target.space_id,"projectId":target.project_id,"folderId":target.folder_id,"kind":target.kind,"stableId":target.stable_id,"catalogRevision":target.catalog_revision}
    })).unwrap()
}

#[test]
fn file_todo_persists_only_identity_and_rejects_a_changed_catalog_on_save() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path();
    fs::write(root.join("合同.txt"), b"source").unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = link(&host, s, root);
    let selected = host.hub_target_resolve(s, q.clone()).unwrap();
    let state = host.hub_state_read(s).unwrap();
    let guard = super::super::tests::write_guard(&state, "new-todo");
    fs::rename(root.join("合同.txt"), root.join("已改名.txt")).unwrap();
    assert!(matches!(
        host.hub_todo_upsert(s, selected_input(&selected), guard.clone()),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    assert_eq!(host.hub_state_read(s).unwrap(), state);
    let current = host.hub_target_resolve(s, record(&q, &selected)).unwrap();
    let created = host
        .hub_todo_upsert(s, selected_input(&current), guard.clone())
        .unwrap();
    let item = serde_json::to_value(&created.todos[0]).unwrap();
    assert_eq!(
        item["target"],
        serde_json::json!({
            "spaceId":q.space_id, "projectId":q.project_id, "folderId":q.folder_id,
            "kind":"file", "stableId":selected.stable_id
        })
    );
    assert_eq!(item["priority"], "high");
    assert_eq!(item["dueDate"], "2027-01-01");
    drop(host);
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    fs::remove_file(root.join("已改名.txt")).unwrap();
    assert_eq!(
        host.hub_todo_upsert(s, selected_input(&current), guard)
            .unwrap()
            .todos,
        created.todos
    );
}

#[test]
fn reconnect_requires_exact_predecessor_and_same_project() {
    use super::super::tests::write_guard;
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path();
    events::new_file(root.join("合同.txt"), b"first");
    events::new_file(root.join("新件.txt"), b"second");
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let mut q = link(&host, s, root);
    let other = host
        .hub_project_create(
            s,
            HubProjectCreateInput {
                name: "第二个项目".into(),
                ..Default::default()
            },
        )
        .unwrap();
    q.expected_revision = other.revision;
    let first = host.hub_target_resolve(s, q.clone()).unwrap();
    let mut create = selected_input(&first);
    let guard = write_guard(&other, "create");
    create.project_id = Some(Some(
        other
            .projects
            .iter()
            .find(|p| p.id != q.project_id)
            .unwrap()
            .id
            .clone(),
    ));
    assert!(host.hub_todo_upsert(s, create, guard.clone()).is_err());
    let created = host
        .hub_todo_upsert(s, selected_input(&first), guard)
        .unwrap();
    q.expected_revision = created.revision;
    events::remove_file(root.join("合同.txt"));
    let missing = host.hub_todo_targets(s, batch(&q, &created)).unwrap();
    assert!(missing.entries.is_empty());
    assert_eq!(missing.unresolved[0].code, "NOT_FOUND");
    q.selector = Selector::Entry {
        rel_path: vec!["新件.txt".into()],
    };
    let next = host.hub_target_resolve(s, q.clone()).unwrap();
    let guard = write_guard(&created, "reconnect");
    let mut reconnect = selected_input(&next);
    reconnect.id = Some(created.todos[0].id.clone());
    assert!(host
        .hub_todo_upsert(s, reconnect.clone(), guard.clone())
        .is_err());
    reconnect.reconnect_from = Some(reconnect.target.as_ref().unwrap().target.clone());
    assert!(host
        .hub_todo_upsert(s, reconnect.clone(), guard.clone())
        .is_err());
    let mut raw = serde_json::to_value(&reconnect).unwrap();
    raw["reconnectFrom"] = serde_json::to_value(&created.todos[0].target).unwrap();
    reconnect = serde_json::from_value(raw).unwrap();
    let mut forged = reconnect.clone();
    forged.target.as_mut().unwrap().target.kind = TargetKind::Folder;
    assert!(host.hub_todo_upsert(s, forged, guard.clone()).is_err());
    let mut forged = reconnect.clone();
    forged.target.as_mut().unwrap().target.space_id = "another".into();
    assert!(host.hub_todo_upsert(s, forged, guard.clone()).is_err());
    assert!(host
        .hub_todo_upsert(
            s,
            HubTodoUpsertInput {
                id: reconnect.id.clone(),
                project_id: Some(None),
                ..Default::default()
            },
            guard.clone()
        )
        .is_err());
    assert_eq!(host.hub_state_read(s).unwrap(), created);
    let saved = host
        .hub_todo_upsert(s, reconnect.clone(), guard.clone())
        .unwrap();
    assert_eq!(
        saved.todos[0].target.as_ref().unwrap().stable_id,
        next.stable_id
    );
    assert_eq!(
        host.hub_todo_upsert(s, reconnect, guard).unwrap().revision,
        saved.revision
    );
}

fn batch(q: &HubTargetQuery, state: &HubState) -> TodoTargetsQuery {
    TodoTargetsQuery {
        space_id: q.space_id.clone(),
        project_id: q.project_id.clone(),
        folder_id: q.folder_id.clone(),
        expected_revision: state.revision,
    }
}

#[test]
fn badges_follow_renamed_ancestors_and_exclude_completed_and_legacy_todos() {
    use super::super::tests::write_guard;
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path();
    for name in ["甲", "乙"] {
        fs::create_dir(root.join(name)).unwrap();
        fs::write(root.join(name).join("合同.txt"), b"source").unwrap();
    }
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let mut q = link(&host, s, root);
    q.selector = Selector::Entry {
        rel_path: vec!["甲".into(), "合同.txt".into()],
    };
    let selected = host.hub_target_resolve(s, q.clone()).unwrap();
    let state = host.hub_state_read(s).unwrap();
    let state = host
        .hub_todo_upsert(s, selected_input(&selected), write_guard(&state, "file"))
        .unwrap();
    let id = state.todos[0].id.clone();
    q.kind = TargetKind::Folder;
    q.expected_revision = state.revision;
    q.selector = Selector::Entry {
        rel_path: vec!["甲".into()],
    };
    let folder = host.hub_target_resolve(s, q.clone()).unwrap();
    let state = host
        .hub_todo_upsert(s, selected_input(&folder), write_guard(&state, "folder"))
        .unwrap();
    let state = host
        .hub_todo_upsert(
            s,
            HubTodoUpsertInput {
                title: Some("合同.txt".into()),
                project_id: Some(Some(q.project_id.clone())),
                ..Default::default()
            },
            write_guard(&state, "legacy"),
        )
        .unwrap();
    assert!(state.todos[2].target.is_none());
    let rows = host.hub_todo_targets(s, batch(&q, &state)).unwrap();
    assert_eq!(rows.entries.len(), 2);
    let file = rows
        .entries
        .iter()
        .find(|e| e.kind == TargetKind::File)
        .unwrap();
    assert_eq!(file.rel_path, ["甲", "合同.txt"]);
    assert_eq!(file.todo_ids, std::slice::from_ref(&id));
    assert_eq!(file.open_count, 1);
    drop(host);
    events::rename(root.join("甲"), root.join("改名"));
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let rows = host.hub_todo_targets(s, batch(&q, &state)).unwrap();
    assert!(rows.unresolved.is_empty());
    assert!(rows.entries.iter().all(|e| e.rel_path[0] == "改名"));
    assert_eq!(rows.entries.len(), 2);
    let done = host
        .hub_todo_upsert(
            s,
            HubTodoUpsertInput {
                id: Some(id),
                completed: Some(true),
                ..Default::default()
            },
            write_guard(&state, "done"),
        )
        .unwrap();
    assert!(host.hub_todo_targets(s, batch(&q, &state)).is_err());
    let rows = host.hub_todo_targets(s, batch(&q, &done)).unwrap();
    assert_eq!(
        rows.entries
            .iter()
            .find(|e| e.kind == TargetKind::File)
            .unwrap()
            .open_count,
        0
    );
    assert_eq!(
        rows.entries
            .iter()
            .find(|e| e.kind == TargetKind::Folder)
            .unwrap()
            .open_count,
        1
    );
    events::create(root.join("链接.txt"), |link| {
        fs::hard_link(root.join("改名/合同.txt"), link).unwrap()
    });
    let rows = host.hub_todo_targets(s, batch(&q, &done)).unwrap();
    assert_eq!(rows.entries.len(), 1);
    assert_eq!(rows.unresolved[0].code, "AMBIGUOUS");
    assert!(!serde_json::to_string(&rows.unresolved)
        .unwrap()
        .contains("合同"));
}

#[test]
fn todo_target_json_and_root_group_are_scoped_and_revocable() {
    use super::super::tests::write_guard;
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let mut q = link(&host, s, root);
    q.kind = TargetKind::Folder;
    q.selector = Selector::Entry { rel_path: vec![] };
    let selected = host.hub_target_resolve(s, q.clone()).unwrap();
    let mut raw = serde_json::to_value(selected_input(&selected)).unwrap();
    raw["target"]["relPath"] = serde_json::json!(["private"]);
    assert!(serde_json::from_value::<HubTodoUpsertInput>(raw).is_err());
    let state = host.hub_state_read(s).unwrap();
    let saved = host
        .hub_todo_upsert(s, selected_input(&selected), write_guard(&state, "root"))
        .unwrap();
    let saved = host
        .hub_todo_upsert(s, selected_input(&selected), write_guard(&saved, "another"))
        .unwrap();
    let query:TodoTargetsQuery=serde_json::from_value(serde_json::json!({"spaceId":q.space_id,"projectId":q.project_id,"folderId":q.folder_id,"expectedRevision":saved.revision})).unwrap();
    let rows = host.hub_todo_targets(s, query.clone()).unwrap();
    let wire = serde_json::to_value(rows).unwrap();
    assert_eq!(wire["entries"][0]["relPath"], serde_json::json!([]));
    assert_eq!(wire["entries"][0]["openCount"], 2);
    assert_eq!(wire["entries"][0]["todoIds"].as_array().unwrap().len(), 2);
    assert_eq!(wire["catalogRevision"], selected.catalog_revision);
    assert!(!wire.to_string().contains(root.to_str().unwrap()));
    let read_only = host
        .change(|store| store.set_mode(s, AccessMode::ReadOnly))
        .unwrap();
    let s = &read_only.session;
    assert!(matches!(
        host.hub_todo_upsert(s, selected_input(&selected), write_guard(&saved, "blocked")),
        Err(Error::Workspace(WorkspaceError::ReadOnly))
    ));
    assert_eq!(
        host.hub_todo_targets(s, query.clone())
            .unwrap()
            .entries
            .len(),
        1
    );
    let writable = host
        .change(|store| store.set_mode(s, AccessMode::Organize))
        .unwrap();
    let s = &writable.session;
    let removed = host
        .hub_project_unlink_folder(s, &q.project_id, &q.folder_id)
        .unwrap();
    assert!(host.hub_todo_targets(s, batch(&q, &removed)).is_err());
    let edited = host
        .hub_todo_upsert(
            s,
            HubTodoUpsertInput {
                id: Some(removed.todos[0].id.clone()),
                title: Some("授权已撤回".into()),
                ..Default::default()
            },
            write_guard(&removed, "edit"),
        )
        .unwrap();
    assert_eq!(edited.todos[0].target, saved.todos[0].target);
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);
}

#[test]
fn package_never_transfers_a_todo_binding_but_private_backup_preserves_it() {
    use super::super::tests::write_guard;
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let export = tempdir().unwrap();
    let root = files.path();
    fs::write(root.join("合同.txt"), b"source").unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = link(&host, s, root);
    let selected = host.hub_target_resolve(s, q.clone()).unwrap();
    let original = host.hub_state_read(s).unwrap();
    let saved = host
        .hub_todo_upsert(
            s,
            selected_input(&selected),
            write_guard(&original, "create"),
        )
        .unwrap();
    host.hub_package_export_to(s, export.path(), &HubPackageExportOptions::default())
        .unwrap();
    let dir = fs::read_dir(export.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let data = dir.join("data.json");
    let manifest = dir.join("folderweave-package.json");
    let mut package: HubPackageData = serde_json::from_slice(&fs::read(&data).unwrap()).unwrap();
    assert!(package.todos[0].target.is_none());
    assert_eq!(package.todos[0].title, "核实合同");
    assert_eq!(package.todos[0].project_id, saved.todos[0].project_id);
    let mut forged = saved.todos[0].clone();
    forged.id = "imported".into();
    package.todos.push(forged);
    package.todos[0].project_id = None;
    package.todos[0].updated_at += 1;
    package.todos[0].title = "来自包".into();
    let bytes = serde_json::to_vec(&package).unwrap();
    let mut doc: HubPackageManifest =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    doc.data_sha256 = weave_app::sha256_hex(&bytes);
    doc.counts = package_counts(&package);
    fs::write(&data, bytes).unwrap();
    fs::write(manifest, serde_json::to_vec(&doc).unwrap()).unwrap();
    let imported = host.hub_package_import_from(s, &dir, None).unwrap();
    assert_eq!(imported.state.todos[0].title, "来自包");
    assert_eq!(imported.state.todos[0].target, saved.todos[0].target);
    assert_eq!(
        imported.state.todos[0].project_id,
        saved.todos[0].project_id
    );
    assert!(imported.state.todos[1].target.is_none());
    let restored = host.hub_backup_restore(s, &imported.backup_id).unwrap();
    assert_eq!(restored.todos, saved.todos);
    assert_eq!(
        host.hub_todo_targets(s, batch(&q, &restored))
            .unwrap()
            .entries[0]
            .open_count,
        1
    );
}

#[test]
fn include_name_only_supplements_one_already_visible_child_after_truncation() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = link(&host, s, root);
    for n in 0..200 {
        fs::write(root.join(format!("{n:03}.txt")), b"").unwrap();
    }
    fs::write(root.join("Z合同.txt"), b"source").unwrap();
    fs::write(root.join(".hidden.txt"), b"private").unwrap();
    #[cfg(unix)]
    events::create(root.join("zlink.txt"), |link| {
        std::os::unix::fs::symlink(root.join("Z合同.txt"), link).unwrap()
    });
    let query = |name: Option<&str>| {
        host.hub_project_folder_entries(s, &q.project_id, &q.folder_id, vec![], false, name)
    };
    let normal = query(None).unwrap();
    assert_eq!(normal.total_count, 201);
    assert!(normal.truncated);
    assert_eq!(normal.entries.len(), 200);
    let included = query(Some("Z合同.txt")).unwrap();
    assert_eq!(included.entries.len(), 201);
    assert_eq!(included.entries[..200], normal.entries);
    assert_eq!(included.entries[200].rel_path, ["Z合同.txt"]);
    assert_eq!(included.total_count, normal.total_count);
    assert_eq!(included.truncated, normal.truncated);
    for name in [
        "z合同.txt",
        "000.txt",
        "missing",
        "zlink.txt",
        ".hidden.txt",
    ] {
        assert_eq!(query(Some(name)).unwrap(), normal);
    }
    for name in [
        "",
        "..",
        ".",
        "../Z合同.txt",
        "Z\\合同.txt",
        "/absolute",
        "a:b",
        "\0",
    ] {
        assert!(matches!(
            query(Some(name)),
            Err(Error::Query {
                code: "INVALID_INPUT"
            })
        ));
    }
}

#[test]
fn only_current_verified_replacement_can_be_offered_for_manual_reconnection() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let root = files.path();
    events::new_file(root.join("合同.txt"), b"source");
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = link(&host, s, root);
    let prior = host.hub_target_resolve(s, q.clone()).unwrap();
    events::rename(root.join("合同.txt"), outside.path().join("原件.txt"));
    events::new_file(root.join("合同.txt"), b"source");
    events::new_file(root.join("副本.txt"), b"source");
    let (scan, graph) = host.scan_root(s, &q).unwrap();
    let scope = q.scope(&scan.root.1).unwrap();
    let rows: Vec<_> = scan
        .view
        .records
        .iter()
        .filter(|e| e.path == ["合同.txt"])
        .collect();
    assert_eq!(rows.len(), 2);
    let wanted = rows.iter().map(|r| r.id.clone()).collect();
    let files = graph.resolve_reference_candidates(&wanted).unwrap();
    let verified = files.verified_record_ids(&wanted);
    assert_eq!(verified.len(), 1);
    let selected = verified.iter().next().unwrap();
    assert_ne!(record_identity(&scope, selected), prior.stable_id);
    assert!(matches!(
        host.hub_target_resolve(s, record(&q, &prior)),
        Err(Error::Query { code: "AMBIGUOUS" })
    ));
}

mod reference_reads;
mod references;
mod todo_details;
