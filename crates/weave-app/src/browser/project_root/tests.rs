use super::*;
use std::fs;
use tempfile::tempdir;

#[test]
fn only_the_current_root_page_yields_a_handle_and_reopening_preserves_its_key() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("设计");
    fs::create_dir_all(path.join("子目录")).unwrap();
    let (mut browser, page) = Browser::open(&path).unwrap();
    let root = browser.project_root(&page.cursor).unwrap();
    assert_eq!(root.storage, StorageHint::Project);
    assert!(root.dir.is_dir("子目录"));
    assert_eq!(root.key.len(), 64);
    assert!(root
        .key
        .bytes()
        .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')));
    let inner = browser
        .navigate(&page.cursor, "enter", Some(&page.entries[0].id))
        .unwrap();
    for cursor in [&inner.cursor, &page.cursor] {
        assert!(matches!(
            browser.project_root(cursor),
            Err(BrowseError::StalePage)
        ));
    }
    let back = browser.navigate(&inner.cursor, "up", None).unwrap();
    assert!(matches!(
        browser.project_root(&page.cursor),
        Err(BrowseError::StalePage)
    ));
    assert_eq!(browser.project_root(&back.cursor).unwrap().key, root.key);
    fs::write(path.join("another"), "资料").unwrap();
    let (reopened, new_page) = Browser::open(&path).unwrap();
    assert_eq!(
        reopened.project_root(&new_page.cursor).unwrap().key,
        root.key
    );
    assert!(!path.join(".folderweave").exists());
}

// Windows 上 cap-std 打开目录时刻意省略 FILE_SHARE_DELETE，系统原生禁止重命名已打开目录。
#[cfg(unix)]
#[test]
fn replacing_the_directory_at_the_same_path_neither_reuses_the_grant_nor_the_private_key() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("旧名");
    fs::create_dir_all(path.join(".git")).unwrap();
    let (browser, page) = Browser::open(&path).unwrap();
    let root = browser.project_root(&page.cursor).unwrap();
    fs::rename(&path, tmp.path().join("新名")).unwrap();
    fs::create_dir_all(path.join(".git")).unwrap();
    assert!(matches!(
        browser.project_root(&page.cursor),
        Err(BrowseError::VolumeOffline)
    ));
    let (new_browser, new_page) = Browser::open(&path).unwrap();
    let other = new_browser.project_root(&new_page.cursor).unwrap();
    assert_ne!(root.key, other.key);
}

#[test]
fn directly_selected_directory_is_independent_of_ancestor_repository_markers() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("根");
    let nested = path.join("资料").join("子目录");
    fs::create_dir_all(&nested).unwrap();
    let (browser, page) = Browser::open(&nested).unwrap();
    let before = browser.project_root(&page.cursor).unwrap();
    assert_eq!(before.storage, StorageHint::Project);
    fs::write(path.join(".git"), b"gitdir: ../outside").unwrap();
    let after = browser.project_root(&page.cursor).unwrap();
    assert_eq!(after.storage, before.storage);
    assert_eq!(after.key, before.key);
    assert_eq!(after.writable, before.writable);
    fs::remove_file(path.join(".git")).unwrap();
    for marker in ["HEAD", "objects", "refs", ".git"] {
        fs::create_dir(path.join(marker)).unwrap();
        let (reopened, page) = Browser::open(&nested).unwrap();
        assert_eq!(
            reopened.project_root(&page.cursor).unwrap().storage,
            StorageHint::Project
        );
    }
    assert!(!nested.join(".folderweave").exists());
}

#[test]
fn repository_and_worktree_markers_in_the_selected_root_are_rechecked_without_writes() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let marker = root.join(".git");
    let (browser, page) = Browser::open(root).unwrap();
    for directory in [false, true] {
        if directory {
            fs::remove_file(&marker).unwrap();
            fs::create_dir(&marker).unwrap();
        } else {
            fs::write(&marker, b"gitdir: ../outside").unwrap();
        }
        let before = fs::metadata(&marker).unwrap().modified().unwrap();
        assert_eq!(
            browser.project_root(&page.cursor).unwrap().storage,
            StorageHint::Private
        );
        assert_eq!(fs::metadata(&marker).unwrap().modified().unwrap(), before);
        assert!(!root.join(".folderweave").exists());
    }
}

#[cfg(target_os = "macos")]
#[test]
fn local_write_permission_is_rechecked_even_for_private_storage_without_probe_files() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("资料");
    fs::create_dir(&path).unwrap();
    let (browser, page) = Browser::open(&path).unwrap();
    for storage in [StorageHint::Project, StorageHint::Private] {
        if storage == StorageHint::Private {
            fs::create_dir(path.join(".git")).unwrap();
        }
        let stamp = fs::metadata(&path).unwrap().modified().unwrap();
        for (mode, allowed) in [(0o700, true), (0o500, false), (0o700, true)] {
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
            let root = browser.project_root(&page.cursor).unwrap();
            assert_eq!(root.storage, storage);
            assert_eq!(root.writable, allowed);
            assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), stamp);
        }
    }
}

#[cfg(unix)]
#[test]
fn an_ancestor_alias_neither_extends_repository_discovery_nor_allows_a_private_directory() {
    use std::os::unix::fs::symlink;
    let tmp = tempdir().unwrap();
    let repo = tmp.path().join("仓库");
    let outside = tmp.path().join("普通");
    fs::create_dir_all(repo.join(".git/objects")).unwrap();
    fs::create_dir_all(repo.join("嵌套/子目录")).unwrap();
    fs::create_dir_all(outside.join("子目录")).unwrap();
    for (link, target) in [
        (tmp.path().join("入口"), repo.join("嵌套")),
        (repo.join("入口"), outside),
    ] {
        symlink(target, &link).unwrap();
        let (browser, page) = Browser::open(&link.join("子目录")).unwrap();
        assert_eq!(
            browser.project_root(&page.cursor).unwrap().storage,
            StorageHint::Project
        );
    }
    let hidden = tmp.path().join("元数据");
    symlink(repo.join(".git"), &hidden).unwrap();
    let (browser, page) = Browser::open(&hidden.join("objects")).unwrap();
    assert!(matches!(
        browser.project_root(&page.cursor),
        Err(BrowseError::AccessDenied)
    ));
}

#[cfg(windows)]
#[test]
fn local_windows_root_reopens_without_creating_a_probe_and_readonly_prevents_private_writes() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("仓库");
    fs::create_dir_all(path.join(".git")).unwrap();
    let (browser, page) = Browser::open(&path).unwrap();
    let before = fs::metadata(&path).unwrap();
    let root = browser.project_root(&page.cursor).unwrap();
    assert!(
        root.writable,
        "windows volume should be writable: {}",
        windows::diagnose_volume(&root.dir)
    );
    assert_eq!(root.storage, StorageHint::Private);
    let mut locked = before.permissions();
    locked.set_readonly(true);
    fs::set_permissions(&path, locked).unwrap();
    let restricted = browser.project_root(&page.cursor);
    fs::set_permissions(&path, before.permissions()).unwrap();
    let restricted = restricted.unwrap();
    assert!(!restricted.writable);
    assert_eq!(root.key, restricted.key);
    assert_eq!(
        before.modified().unwrap(),
        fs::metadata(&path).unwrap().modified().unwrap()
    );
}

#[test]
fn a_repository_page_cannot_start_writing_locally_when_its_marker_disappears() {
    let tmp = tempdir().unwrap();
    let path = tmp.path();
    fs::create_dir_all(path.join(".git/refs/heads")).unwrap();
    fs::write(path.join(".git/HEAD"), b"ref: refs/heads/main\n").unwrap();
    let (mut browser, page) = Browser::open(path).unwrap();
    assert_eq!(page.git.unwrap().branch.as_deref(), Some("main"));
    fs::rename(path.join(".git"), path.join("moved")).unwrap();
    assert_eq!(
        browser.project_root(&page.cursor).unwrap().storage,
        StorageHint::Private
    );
    let refreshed = browser.navigate(&page.cursor, "refresh", None).unwrap();
    assert_eq!(
        browser.project_root(&refreshed.cursor).unwrap().storage,
        StorageHint::Project
    );
}

#[cfg(target_os = "macos")]
#[test]
fn restoring_an_old_timestamp_does_not_change_the_physical_location() {
    use std::time::{Duration, SystemTime};
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join(".git")).unwrap();
    let (browser, page) = Browser::open(root).unwrap();
    let before = browser.project_root(&page.cursor).unwrap();
    let old = SystemTime::now() - Duration::from_secs(86_400);
    fs::File::open(root).unwrap().set_modified(old).unwrap();
    let (reopened, new_page) = Browser::open(root).unwrap();
    let after = reopened.project_root(&new_page.cursor).unwrap();
    assert_eq!(before.location.len(), 64);
    assert_eq!(before.location, after.location);
    assert_ne!(before.key, after.key);
}

#[test]
fn mixed_case_markers_and_bare_repository_layouts_are_private() {
    let tmp = tempdir().unwrap();
    let mixed = tmp.path().join("标记");
    fs::create_dir_all(mixed.join(".GiT")).unwrap();
    let bare = tmp.path().join("裸仓");
    fs::create_dir_all(bare.join("objects")).unwrap();
    fs::create_dir(bare.join("refs")).unwrap();
    fs::write(bare.join("HEAD"), b"invalid").unwrap();
    for path in [mixed, bare] {
        let (browser, page) = Browser::open(&path).unwrap();
        assert_eq!(
            browser.project_root(&page.cursor).unwrap().storage,
            StorageHint::Private
        );
    }
}

#[cfg(unix)]
#[test]
fn dangling_repository_marker_remains_private() {
    let tmp = tempdir().unwrap();
    std::os::unix::fs::symlink("nonexistent", tmp.path().join(".git")).unwrap();
    let (browser, page) = Browser::open(tmp.path()).unwrap();
    assert_eq!(
        browser.project_root(&page.cursor).unwrap().storage,
        StorageHint::Private
    );
}
