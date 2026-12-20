use super::{AccessMode, WorkspaceError, WorkspaceStore};
use serde_json::{json, to_value};
use tempfile::tempdir;

#[test]
fn first_open_uses_organize_and_reopens_the_same_space_with_a_fresh_session() {
    let dir = tempdir().unwrap();
    let private = dir.path().join("app");
    let initial = WorkspaceStore::open(&private).unwrap().current().unwrap();
    assert!(!initial.session.is_empty());
    assert!(!initial.active_id.is_empty());
    assert_eq!(
        to_value(&initial).unwrap(),
        json!({
            "session": initial.session,
            "activeId": initial.active_id,
            "spaces": [{"id": initial.active_id, "name": "默认工作空间"}],
            "mode": "organize"
        })
    );
    let reopened = WorkspaceStore::open(&private).unwrap().current().unwrap();
    assert_eq!(reopened.active_id, initial.active_id);
    assert_eq!(reopened.spaces, initial.spaces);
    assert_ne!(reopened.session, initial.session);
}

#[test]
fn switching_and_changing_mode_revoke_old_sessions_and_persist_only_the_selection_and_preferences()
{
    let dir = tempdir().unwrap();
    let mut store = WorkspaceStore::open(dir.path()).unwrap();
    let first = store.current().unwrap();
    let read_only = store
        .set_mode(&first.session, AccessMode::ReadOnly)
        .unwrap();
    assert_eq!(to_value(&read_only).unwrap()["mode"], "readOnly");
    assert_eq!(
        store.validate(&first.session),
        Err(WorkspaceError::StaleSession)
    );
    let second = store.create(&read_only.session, " 团队🚀 ").unwrap();
    assert_eq!(second.spaces.len(), 2);
    assert_eq!(second.spaces[1].name, "团队🚀");
    assert_eq!(second.spaces[1].id, second.active_id);
    assert_ne!(second.active_id, first.active_id);
    assert_eq!(second.mode, AccessMode::Organize);
    assert_eq!(
        store.validate(&read_only.session),
        Err(WorkspaceError::StaleSession)
    );
    let back = store.switch(&second.session, &first.active_id).unwrap();
    assert_eq!(back.mode, AccessMode::ReadOnly);
    assert_eq!(
        store.validate(&second.session),
        Err(WorkspaceError::StaleSession)
    );
    assert_eq!(
        store.validate(&read_only.session),
        Err(WorkspaceError::StaleSession)
    );
    assert_eq!(store.validate(&back.session), Ok(()));
    drop(store);
    let mut reopened = WorkspaceStore::open(dir.path()).unwrap();
    assert_eq!(
        reopened.validate(&back.session),
        Err(WorkspaceError::StaleSession)
    );
    let view = reopened.current().unwrap();
    assert_eq!(view.active_id, first.active_id);
    assert_eq!(view.mode, AccessMode::ReadOnly);
    assert_eq!(view.spaces, second.spaces);
}

#[test]
fn rejects_invalid_requests_before_changing_the_selection_or_revealing_space_existence() {
    let dir = tempdir().unwrap();
    let mut store = WorkspaceStore::open(dir.path()).unwrap();
    let view = store.current().unwrap();
    let session = &view.session;
    for name in ["   ", "A\nB", "N\0", &"界".repeat(65)] {
        assert_eq!(
            store.create(session, name),
            Err(WorkspaceError::InvalidName)
        );
    }
    assert_eq!(
        store.create(session, " 默认工作空间 "),
        Err(WorkspaceError::DuplicateName)
    );
    assert_eq!(
        store.switch(session, "missing"),
        Err(WorkspaceError::UnknownSpace)
    );
    for result in [
        store.switch("stale", "missing"),
        store.create("stale", "默认工作空间"),
        store.create("stale", ""),
        store.set_mode("stale", AccessMode::ReadOnly),
    ] {
        assert_eq!(
            to_value(result.unwrap_err()).unwrap(),
            json!({"code":"STALE_SESSION"})
        );
    }
    assert_eq!(store.current().unwrap(), view);
    assert!(store.create(session, &"界".repeat(64)).is_ok());
}

#[test]
fn project_registrations_and_title_hits_stay_in_the_authorized_space_after_reopening() {
    let dir = tempdir().unwrap();
    let mut store = WorkspaceStore::open(dir.path()).unwrap();
    let a = store.current().unwrap();
    store
        .register_project(&a.session, "same-id", "样例甲")
        .unwrap();
    store
        .register_project(&a.session, "only-a", "样例甲二")
        .unwrap();
    let b = store.create(&a.session, "乙").unwrap();
    assert!(store.registered_projects(&b.session).unwrap().is_empty());
    assert_eq!(
        store.search_titles(&b.session, "样例").unwrap(),
        (0, vec![])
    );
    store
        .register_project(&b.session, "same-id", "样例乙")
        .unwrap();
    assert_eq!(store.registered_projects(&b.session).unwrap(), ["same-id"]);
    assert_eq!(
        store.search_titles(&b.session, "样例").unwrap(),
        (1, vec!["样例乙".into()])
    );
    assert_eq!(
        store.register_project(&a.session, "bad", "误写"),
        Err(WorkspaceError::StaleSession)
    );
    assert_eq!(
        store.registered_projects(&a.session),
        Err(WorkspaceError::StaleSession)
    );
    assert_eq!(
        store.search_titles(&a.session, ""),
        Err(WorkspaceError::StaleSession)
    );
    let back = store.switch(&b.session, &a.active_id).unwrap();
    let locked = store.set_mode(&back.session, AccessMode::ReadOnly).unwrap();
    assert_eq!(
        store.search_titles(&back.session, "样例"),
        Err(WorkspaceError::StaleSession)
    );
    assert_eq!(store.search_titles(&locked.session, "样例").unwrap().0, 2);
    drop(store);
    let mut store = WorkspaceStore::open(dir.path()).unwrap();
    assert_eq!(
        store.search_titles(&locked.session, "样例"),
        Err(WorkspaceError::StaleSession)
    );
    let live = store.current().unwrap();
    assert_eq!(
        store.registered_projects(&live.session).unwrap(),
        ["only-a", "same-id"]
    );
    assert_eq!(
        store.search_titles(&live.session, "样例").unwrap(),
        (2, vec!["样例甲".into(), "样例甲二".into()])
    );
    assert_eq!(
        store.search_titles(&live.session, "乙").unwrap(),
        (0, vec![])
    );
}

#[test]
fn competing_instance_cannot_open_the_same_store_or_disturb_the_active_session() {
    let dir = tempdir().unwrap();
    let mut owner = WorkspaceStore::open(dir.path()).unwrap();
    let view = owner.current().unwrap();
    assert!(matches!(
        WorkspaceStore::open(dir.path()),
        Err(WorkspaceError::StorageError)
    ));
    assert_eq!(owner.current().unwrap(), view);
    owner.validate(&view.session).unwrap();
    drop(owner);
    let mut next = WorkspaceStore::open(dir.path()).unwrap();
    assert_eq!(
        next.validate(&view.session),
        Err(WorkspaceError::StaleSession)
    );
}

#[test]
fn foreign_and_damaged_databases_stay_untouched_and_report_no_private_details() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspaces.db");
    let assert_refused = || {
        let original = std::fs::read(&path).unwrap();
        let failure = WorkspaceStore::open(dir.path())
            .err()
            .expect("损坏库应拒绝打开");
        assert_eq!(to_value(failure).unwrap(), json!({"code":"STORAGE_ERROR"}));
        assert_eq!(std::fs::read(&path).unwrap(), original);
    };
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch("CREATE TABLE unrelated(private TEXT);")
        .unwrap();
    drop(db);
    assert_refused();
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch("PRAGMA user_version = 90;").unwrap();
    drop(db);
    assert_refused();
    std::fs::write(&path, b"damaged private data").unwrap();
    assert_refused();
    std::fs::write(&path, b"").unwrap();
    assert_refused();
}

#[test]
fn rejected_selection_rolls_back_new_space_and_keeps_session_valid() {
    let dir = tempdir().unwrap();
    let initial = WorkspaceStore::open(dir.path()).unwrap().current().unwrap();
    // 注入磁盘事务失败，位置在空间登记落表、当前选择尚未写入时。
    let db = rusqlite::Connection::open(dir.path().join("workspaces.db")).unwrap();
    db.execute_batch(
        "CREATE TRIGGER interrupt BEFORE UPDATE ON selection
          BEGIN SELECT RAISE(ABORT, 'private interruption'); END;",
    )
    .unwrap();
    drop(db);
    let mut store = WorkspaceStore::open(dir.path()).unwrap();
    let before = store.current().unwrap();
    assert_eq!(
        store.create(&before.session, "不应留下半条登记"),
        Err(WorkspaceError::StorageError)
    );
    assert_eq!(store.current().unwrap(), before);
    store.validate(&before.session).unwrap();
    drop(store);
    let after = WorkspaceStore::open(dir.path()).unwrap().current().unwrap();
    assert_eq!(after.active_id, initial.active_id);
    assert_eq!(after.spaces, initial.spaces);
}

#[test]
fn interrupted_sqlite_write_recovers_original_selection_and_rejects_previous_session() {
    const CHILD: &str = "FOLDERWEAVE_A05_RECOVERY_TEST";
    if let Ok(marker) = std::env::var(CHILD) {
        assert_eq!(std::fs::read_to_string("fixture-id").unwrap(), marker);
        let db = rusqlite::Connection::open_with_flags(
            "workspaces.db",
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .unwrap();
        db.execute_batch(
            "PRAGMA cache_size = 1;
             BEGIN EXCLUSIVE;
             UPDATE selection SET active_id = 'incomplete';
             INSERT INTO spaces VALUES ('incomplete', '中断', 'organize');
             INSERT INTO projects VALUES ('incomplete', 'unfinished', zeroblob(100000));",
        )
        .unwrap();
        // 不运行析构和显式回滚，由下次启动恢复热日志。
        std::process::exit(71);
    }
    let dir = tempdir().unwrap();
    let mut store = WorkspaceStore::open(dir.path()).unwrap();
    let current = store.current().unwrap();
    let before = store.create(&current.session, "上次选择").unwrap();
    drop(store);
    let marker = uuid::Uuid::new_v4().to_string();
    std::fs::write(dir.path().join("fixture-id"), &marker).unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg("workspace::tests::interrupted_sqlite_write_recovers_original_selection_and_rejects_previous_session")
        .current_dir(dir.path())
        .env(CHILD, marker)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(71));
    assert!(dir.path().join("workspaces.db-journal").exists());
    let mut reopened = WorkspaceStore::open(dir.path()).unwrap();
    let after = reopened.current().unwrap();
    assert_eq!(after.spaces, before.spaces);
    assert_eq!(after.active_id, before.active_id);
    assert_eq!(
        reopened.validate(&before.session),
        Err(WorkspaceError::StaleSession)
    );
}

#[test]
fn ambiguous_selection_does_not_recover_into_a_different_scope() {
    let dir = tempdir().unwrap();
    let mut store = WorkspaceStore::open(dir.path()).unwrap();
    let view = store.current().unwrap();
    store
        .register_project(&view.session, "first", "已授权")
        .unwrap();
    drop(store);
    let db = rusqlite::Connection::open(dir.path().join("workspaces.db")).unwrap();
    db.execute_batch("INSERT INTO selection VALUES ('dangling');")
        .unwrap();
    drop(db);
    assert!(matches!(
        WorkspaceStore::open(dir.path()),
        Err(WorkspaceError::StorageError)
    ));
}

#[cfg(unix)]
#[test]
fn redirected_private_storage_cannot_create_files_inside_a_browsed_folder() {
    use std::os::unix::fs::symlink;
    let dir = tempdir().unwrap();
    let source = dir.path().join("资料");
    std::fs::create_dir(&source).unwrap();
    let private = dir.path().join("private");
    symlink(&source, &private).unwrap();
    assert!(matches!(
        WorkspaceStore::open(&private),
        Err(WorkspaceError::StorageError)
    ));
    assert_eq!(std::fs::read_dir(&source).unwrap().count(), 0);
    let private = dir.path().join("app");
    std::fs::create_dir(&private).unwrap();
    symlink(source.join("原件"), private.join("workspaces.db")).unwrap();
    assert!(matches!(
        WorkspaceStore::open(&private),
        Err(WorkspaceError::StorageError)
    ));
    assert_eq!(std::fs::read_dir(&source).unwrap().count(), 0);
}

#[test]
fn failed_initialization_never_publishes_an_empty_store_or_clobbers_recovery_files() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspaces.db");
    let journal = dir.path().join("workspaces.db-journal");
    std::fs::create_dir(&journal).unwrap();
    assert!(matches!(
        WorkspaceStore::open(dir.path()),
        Err(WorkspaceError::StorageError)
    ));
    assert!(!path.exists());
    assert!(journal.is_dir());
    std::fs::remove_dir(journal).unwrap();
    let state = WorkspaceStore::open(dir.path()).unwrap().current().unwrap();
    assert_eq!(state.spaces.len(), 1);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn simultaneous_first_launch_publishes_one_complete_store_and_one_live_session() {
    let dir = tempdir().unwrap();
    let barrier = std::sync::Barrier::new(2);
    let mut results = std::thread::scope(|scope| {
        let launch = || {
            barrier.wait();
            WorkspaceStore::open(dir.path())
        };
        let other = scope.spawn(launch);
        [launch(), other.join().unwrap()]
    });
    let ([Ok(owner), Err(WorkspaceError::StorageError)]
    | [Err(WorkspaceError::StorageError), Ok(owner)]) = &mut results
    else {
        panic!("应只有一个宿主持有私有库");
    };
    let initial = owner.current().unwrap();
    assert_eq!(initial.spaces.len(), 1);
    drop(results);
    let recovered = WorkspaceStore::open(dir.path()).unwrap().current().unwrap();
    assert_eq!(recovered.spaces, initial.spaces);
    assert_ne!(recovered.session, initial.session);
}
