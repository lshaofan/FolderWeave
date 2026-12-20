use super::*;
use std::fs;
use tempfile::tempdir;
use weave_app::browser::StorageHint;

fn select(host: &Desktop, session: &str, root: &Path) -> String {
    let ticket = host.begin(session).unwrap();
    host.selected(session, ticket, Some(root))
        .unwrap()
        .unwrap()
        .cursor
        .clone()
}

#[test]
fn first_save_is_explicit_and_reopens_from_the_same_picker_after_restart() {
    let app = tempdir().unwrap();
    let root = tempdir().unwrap();
    let original = root.path().join("设计.txt");
    fs::write(&original, "资料").unwrap();
    let modified = original.metadata().unwrap().modified().unwrap();
    let host = Desktop::new(app.path().to_owned());
    let s = host.current().unwrap().session;
    let cursor = select(&host, &s, root.path());
    let empty = host.project_current(&s, &cursor).unwrap();
    assert!(empty.can_save && empty.project.is_none());
    assert_eq!(empty.storage, StorageHint::Project);
    host.close(&s).unwrap();
    assert_eq!(root.path().read_dir().unwrap().count(), 1);
    assert!(!app.path().join("spaces").exists());

    let cursor = select(&host, &s, root.path());
    let result = host
        .project_save(&s, &cursor, " 装修图纸 ", empty.storage, false)
        .unwrap();
    assert!(!result.can_save);
    let saved = result.project.unwrap();
    assert_eq!(saved.topic, "装修图纸");
    assert_eq!(saved.format_version, 1);
    drop(host);

    let next = Desktop::new(app.path().to_owned());
    let session = next.current().unwrap().session;
    let cursor = select(&next, &session, root.path());
    let reopened = next
        .project_current(&session, &cursor)
        .unwrap()
        .project
        .unwrap();
    assert_eq!(reopened.id, saved.id);
    assert_eq!(reopened.topic, saved.topic);
    assert_eq!(fs::read_to_string(&original).unwrap(), "资料");
    assert_eq!(original.metadata().unwrap().modified().unwrap(), modified);
}

fn snapshot(root: &Path) -> Vec<(PathBuf, std::time::SystemTime, Vec<u8>)> {
    fn visit(path: &Path, files: &mut Vec<(PathBuf, std::time::SystemTime, Vec<u8>)>) {
        let time = path.metadata().unwrap().modified().unwrap();
        if path.is_file() {
            files.push((path.to_owned(), time, fs::read(path).unwrap()));
        } else {
            files.push((path.to_owned(), time, vec![]));
            for entry in path.read_dir().unwrap() {
                visit(&entry.unwrap().path(), files);
            }
        }
    }
    let mut files = Vec::new();
    visit(root, &mut files);
    files.sort();
    files
}

#[test]
fn git_save_and_reopen_are_private_to_the_current_space() {
    let app = tempdir().unwrap();
    let root = tempdir().unwrap();
    let repo = root.path();
    fs::create_dir(repo.join(".git")).unwrap();
    fs::write(repo.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::write(repo.join(".gitignore"), "output/\n").unwrap();
    fs::write(repo.join("记录.md"), "初稿").unwrap();
    let before = snapshot(repo);
    let host = Desktop::new(app.path().to_owned());
    let first = host.current().unwrap();
    let s = &first.session;
    let cursor = select(&host, s, repo);
    let empty = host.project_current(s, &cursor).unwrap();
    assert_eq!(empty.storage, StorageHint::Private);
    assert!(!app.path().join("spaces").exists());
    let saved = host
        .project_save(s, &cursor, "首个主题", empty.storage, false)
        .unwrap()
        .project
        .unwrap();
    let second = host.change(|store| store.create(s, "法务")).unwrap();
    let cursor = select(&host, &second.session, repo);
    assert!(host
        .project_current(&second.session, &cursor)
        .unwrap()
        .project
        .is_none());
    host.change(|store| store.switch(&second.session, &first.active_id))
        .unwrap();
    drop(host);

    let host = Desktop::new(app.path().to_owned());
    let s = host.current().unwrap().session;
    let cursor = select(&host, &s, repo);
    assert_eq!(
        host.project_current(&s, &cursor).unwrap().project,
        Some(saved)
    );
    assert_eq!(before, snapshot(repo));
}

#[test]
fn stale_requests_read_only_and_changed_storage_never_initialize() {
    use weave_app::workspace::AccessMode;
    let app = tempdir().unwrap();
    let root = tempdir().unwrap();
    let host = Desktop::new(app.path().to_owned());
    let s = host.current().unwrap().session;
    let cursor = select(&host, &s, root.path());
    let next = host.navigate(&s, &cursor, "refresh", None).unwrap();
    assert!(matches!(
        host.project_save(&s, &cursor, "旧页", StorageHint::Project, false),
        Err(Error::Project(ProjectError::Root(BrowseError::StalePage)))
    ));
    fs::create_dir(root.path().join(".git")).unwrap();
    assert!(matches!(
        host.project_save(&s, &next.cursor, "位置变化", StorageHint::Project, false),
        Err(Error::Project(ProjectError::StorageChanged))
    ));
    let read = host
        .change(|store| store.set_mode(&s, AccessMode::ReadOnly))
        .unwrap();
    assert!(matches!(
        host.project_save(&s, &next.cursor, "旧权限", StorageHint::Private, false),
        Err(Error::Workspace(WorkspaceError::StaleSession))
    ));
    let cursor = select(&host, &read.session, root.path());
    assert!(
        !host
            .project_current(&read.session, &cursor)
            .unwrap()
            .can_save
    );
    assert!(matches!(
        host.project_save(&read.session, &cursor, "只读", StorageHint::Private, false),
        Err(Error::Project(ProjectError::ReadOnly))
    ));
    assert!(!root.path().join(".folderweave").exists());
    assert!(!app.path().join("spaces").exists());
}

#[test]
fn concurrent_requests_publish_one_topic_and_never_overwrite_the_winner() {
    let app = tempdir().unwrap();
    let root = tempdir().unwrap();
    let host = Desktop::new(app.path().to_owned());
    let session = host.current().unwrap().session;
    let cursor = select(&host, &session, root.path());
    let gate = std::sync::Barrier::new(2);
    let results = std::thread::scope(|scope| {
        let save = |topic| {
            gate.wait();
            host.project_save(&session, &cursor, topic, StorageHint::Project, false)
        };
        let a = scope.spawn(move || save("第一窗口"));
        let b = save("第二窗口");
        [a.join().unwrap(), b]
    });
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, Err(Error::Project(ProjectError::AlreadyExists))))
            .count(),
        1
    );
    let saved = results.into_iter().find_map(|r| r.ok()).unwrap();
    assert_eq!(
        host.project_current(&session, &cursor).unwrap().project,
        saved.project
    );
    assert_eq!(root.path().read_dir().unwrap().count(), 1);
}

#[cfg(target_os = "macos")]
#[test]
fn backdating_a_private_project_never_offers_to_initialize_it_again() {
    let app = tempdir().unwrap();
    let root = tempdir().unwrap();
    fs::create_dir(root.path().join(".git")).unwrap();
    let host = Desktop::new(app.path().to_owned());
    let s = host.current().unwrap().session;
    let cursor = select(&host, &s, root.path());
    host.project_save(&s, &cursor, "已有主题", StorageHint::Private, false)
        .unwrap();
    let before = snapshot(&app.path().join("spaces"));
    let created = root.path().metadata().unwrap().created().unwrap();
    fs::File::open(root.path())
        .unwrap()
        .set_modified(created - std::time::Duration::from_secs(86400))
        .unwrap();
    assert_ne!(root.path().metadata().unwrap().created().unwrap(), created);
    let cursor = select(&host, &s, root.path());
    assert!(matches!(
        host.project_current(&s, &cursor),
        Err(Error::Project(ProjectError::IdentityChanged))
    ));
    assert!(host
        .project_save(&s, &cursor, "不应创建", StorageHint::Private, false)
        .is_err());
    assert_eq!(before, snapshot(&app.path().join("spaces")));
}

#[test]
fn private_choice_for_a_selected_subfolder_never_writes_to_the_source() {
    let app = tempdir().unwrap();
    let repo = tempdir().unwrap();
    let child = repo.path().join("资料");
    fs::create_dir(&child).unwrap();
    fs::create_dir(repo.path().join(".git")).unwrap();
    let before = snapshot(repo.path());
    let host = Desktop::new(app.path().to_owned());
    let s = host.current().unwrap().session;
    let cursor = select(&host, &s, &child);
    let empty = host.project_current(&s, &cursor).unwrap();
    assert_eq!(empty.storage, StorageHint::Project);
    let result = host
        .project_save(&s, &cursor, "本机", empty.storage, true)
        .unwrap();
    assert_eq!(result.storage, StorageHint::Private);
    let cursor = select(&host, &s, &child);
    let reopened = host.project_current(&s, &cursor).unwrap();
    assert_eq!(reopened.storage, StorageHint::Private);
    assert_eq!(reopened.project, result.project);
    assert_eq!(before, snapshot(repo.path()));
}

#[test]
fn independent_browsers_compete_for_one_project_and_reopen_the_winner() {
    let source = tempdir().unwrap();
    let home_a = tempdir().unwrap();
    let home_b = tempdir().unwrap();
    let clients = [home_a.path(), home_b.path()].map(|app| {
        let host = Desktop::new(app.to_owned());
        let session = host.current().unwrap().session;
        let cursor = select(&host, &session, source.path());
        assert!(host.project_current(&session, &cursor).unwrap().can_save);
        (host, session, cursor)
    });
    let gate = std::sync::Barrier::new(2);
    let results = std::thread::scope(|scope| {
        let tasks = [0, 1].map(|i| {
            let gate = &gate;
            let (host, session, cursor) = &clients[i];
            scope.spawn(move || {
                gate.wait();
                host.project_save(
                    session,
                    cursor,
                    ["甲", "乙"][i],
                    StorageHint::Project,
                    false,
                )
            })
        });
        tasks.map(|task| task.join().unwrap())
    });
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, Err(Error::Project(ProjectError::AlreadyExists))))
            .count(),
        1
    );
    let winner = results.into_iter().find_map(|r| r.ok()).unwrap();
    for (host, session, cursor) in clients {
        assert_eq!(
            host.project_current(&session, &cursor).unwrap().project,
            winner.project
        );
    }
    assert_eq!(source.path().read_dir().unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn a_redirected_private_parent_is_rejected_and_retry_uses_only_the_original_space() {
    let app = tempdir().unwrap();
    let repo = tempdir().unwrap();
    let unrelated = tempdir().unwrap();
    fs::create_dir(repo.path().join(".git")).unwrap();
    let before = snapshot(repo.path());
    let host = Desktop::new(app.path().to_owned());
    let s = host.current().unwrap().session;
    let cursor = select(&host, &s, repo.path());
    let link = app.path().join("spaces");
    std::os::unix::fs::symlink(unrelated.path(), &link).unwrap();
    assert!(host
        .project_save(&s, &cursor, "重试", StorageHint::Private, false)
        .is_err());
    assert_eq!(unrelated.path().read_dir().unwrap().count(), 0);
    fs::remove_file(link).unwrap();
    let result = host
        .project_save(&s, &cursor, "重试", StorageHint::Private, false)
        .unwrap();
    assert_eq!(result.project.unwrap().topic, "重试");
    assert_eq!(before, snapshot(repo.path()));
}

#[cfg(target_os = "macos")]
#[test]
fn private_saves_recheck_the_application_volume_before_creating_any_directories() {
    use std::os::unix::fs::PermissionsExt;
    let app = tempdir().unwrap();
    let source = tempdir().unwrap();
    fs::create_dir(source.path().join(".git")).unwrap();
    let host = Desktop::new(app.path().to_owned());
    let s = host.current().unwrap().session;
    let cursor = select(&host, &s, source.path());
    assert!(host.project_current(&s, &cursor).unwrap().can_save);
    let permissions = app.path().metadata().unwrap().permissions();
    fs::set_permissions(app.path(), fs::Permissions::from_mode(0o500)).unwrap();
    let view = host.project_current(&s, &cursor).unwrap();
    let denied = host.project_save(&s, &cursor, "权限复核", StorageHint::Private, false);
    fs::set_permissions(app.path(), permissions).unwrap();
    assert!(!view.can_save);
    assert!(matches!(
        denied,
        Err(Error::Project(ProjectError::ReadOnly))
    ));
    assert!(!app.path().join("spaces").exists());
    assert!(host
        .project_save(&s, &cursor, "权限复核", StorageHint::Private, false)
        .is_ok());
}

#[test]
fn opening_another_project_keeps_the_first_cursor_bound_to_its_own_directory() {
    let home = tempdir().unwrap();
    let first = tempdir().unwrap();
    let second = tempdir().unwrap();
    let host = Desktop::new(home.path().to_owned());
    let session = host.current().unwrap().session;
    let a = select(&host, &session, first.path());
    let b = select(&host, &session, second.path());
    assert_ne!(a, b);
    host.project_save(&session, &a, "甲", StorageHint::Project, false)
        .unwrap();
    assert!(host
        .project_current(&session, &b)
        .unwrap()
        .project
        .is_none());
    assert!(first.path().join(".folderweave/project.db").exists());
    assert!(!second.path().join(".folderweave").exists());
}
