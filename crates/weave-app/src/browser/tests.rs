use super::*;
use std::{fs, path::PathBuf};
use tempfile::tempdir;

#[test]
fn opens_only_the_first_level_without_initializing_or_editing_the_source() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("画册");
    fs::create_dir(&root).unwrap();
    for name in [".GiT", ".folderweave", "目录"] {
        fs::create_dir(root.join(name)).unwrap();
        fs::write(root.join(name).join("下层"), "hidden").unwrap();
    }
    fs::write(root.join("设计稿"), "abc").unwrap();
    let before = inventory(&root);
    let (browser, page) = Browser::open(&root).unwrap();
    let page = serde_json::to_value(page).unwrap();
    assert_eq!(page["breadcrumbs"], serde_json::json!(["画册"]));
    assert_eq!(page["page"], 1);
    assert_eq!(page["hasNext"], false);
    let entries = page["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    let folder = entries.iter().find(|row| row["name"] == "目录").unwrap();
    assert_eq!(folder["kind"], "folder");
    assert!(folder["size"].is_null());
    let file = entries.iter().find(|row| row["name"] == "设计稿").unwrap();
    assert_eq!(file["kind"], "file");
    assert_eq!(file["size"], 3);
    drop(browser);
    assert_eq!(inventory(&root), before);
}

fn inventory(path: &Path) -> Vec<(PathBuf, std::time::SystemTime, Vec<u8>)> {
    let mut items = vec![(
        path.to_owned(),
        fs::metadata(path).unwrap().modified().unwrap(),
        if path.is_file() {
            fs::read(path).unwrap()
        } else {
            Vec::new()
        },
    )];
    if path.is_dir() {
        for entry in fs::read_dir(path).unwrap() {
            items.extend(inventory(&entry.unwrap().path()));
        }
    }
    items.sort();
    items
}

#[test]
fn traverses_a_directory_by_page_and_expires_old_cursors() {
    fn assert_send<T: Send>() {}
    assert_send::<Browser>();
    let tmp = tempdir().unwrap();
    let expected: std::collections::BTreeSet<_> = (0..275).map(|i| format!("第{i}份")).collect();
    for name in &expected {
        fs::write(tmp.path().join(name), b"").unwrap();
    }
    let (mut browser, mut page) = Browser::open(tmp.path()).unwrap();
    assert!(page.has_next);
    let first_len = page.entries.len();
    assert!((1..=128).contains(&first_len));
    let mut actual = std::collections::BTreeSet::new();
    loop {
        for row in &page.entries {
            assert!(actual.insert(row.name.clone()));
        }
        if !page.has_next {
            break;
        }
        let next = browser.navigate(&page.cursor, "next", None).unwrap();
        assert_eq!(next.page, page.page + 1);
        assert_eq!(
            browser.navigate(&page.cursor, "refresh", None).unwrap_err(),
            BrowseError::StalePage
        );
        page = next;
    }
    assert_eq!(actual, expected);
    assert_eq!(
        browser.navigate(&page.cursor, "next", None).unwrap_err(),
        BrowseError::StalePage
    );
    let back = browser.navigate(&page.cursor, "previous", None).unwrap();
    assert_eq!(back.page, page.page - 1);
    assert_eq!(back.entries.len(), first_len);
    let again = browser.navigate(&back.cursor, "next", None).unwrap();
    assert_eq!(again.entries[0].name, page.entries[0].name);
    let start = browser.navigate(&again.cursor, "refresh", None).unwrap();
    assert_eq!(start.page, 1);
}

// Windows 打开的目录句柄可能禁止重命名。此处仅模拟 Unix 下的断开和重连。
#[cfg(unix)]
#[test]
fn original_volume_can_return_but_another_root_cannot_inherit_the_grant() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("disk");
    let offline = tmp.path().join("offline");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("original"), "").unwrap();
    let (mut browser, page) = Browser::open(&root).unwrap();
    fs::rename(&root, &offline).unwrap();
    assert_eq!(
        browser.navigate(&page.cursor, "refresh", None).unwrap_err(),
        BrowseError::VolumeOffline
    );
    fs::create_dir(&root).unwrap();
    fs::write(root.join("unrelated"), "").unwrap();
    assert_eq!(
        browser.navigate(&page.cursor, "refresh", None).unwrap_err(),
        BrowseError::VolumeOffline
    );
    fs::rename(&root, tmp.path().join("another")).unwrap();
    fs::rename(&offline, &root).unwrap();
    let refreshed = browser.navigate(&page.cursor, "refresh", None).unwrap();
    assert_eq!(refreshed.entries[0].name, "original");
}

#[cfg(unix)]
#[test]
fn rejects_a_link_chosen_as_root_even_when_it_points_to_the_previous_root() {
    use std::os::unix::fs::symlink;
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("root");
    let moved = tmp.path().join("moved");
    fs::create_dir(&root).unwrap();
    let (mut browser, page) = Browser::open(&root).unwrap();
    fs::rename(&root, &moved).unwrap();
    symlink(&moved, &root).unwrap();
    assert!(matches!(
        Browser::open(&root),
        Err(BrowseError::LinkBlocked)
    ));
    assert_eq!(
        browser.navigate(&page.cursor, "refresh", None).unwrap_err(),
        BrowseError::LinkBlocked
    );
}

#[test]
fn only_current_opaque_folder_id_can_descend_and_up_stops_at_root() {
    let tmp = tempdir().unwrap();
    let child = tmp.path().join("目录");
    fs::create_dir(&child).unwrap();
    fs::write(child.join("原件"), "test").unwrap();
    let before = inventory(tmp.path());
    let (mut browser, first) = Browser::open(tmp.path()).unwrap();
    for invalid in ["目录", "..", "../other", "/"] {
        assert_eq!(
            browser
                .navigate(&first.cursor, "enter", Some(invalid))
                .unwrap_err(),
            BrowseError::StalePage
        );
    }
    assert_eq!(
        browser.navigate(&first.cursor, "up", None).unwrap_err(),
        BrowseError::StalePage
    );
    let id = &first.entries[0].id;
    let page = browser.navigate(&first.cursor, "enter", Some(id)).unwrap();
    assert_eq!(page.breadcrumbs.len(), 2);
    assert_eq!(page.breadcrumbs[1], "目录");
    assert_eq!(page.entries[0].name, "原件");
    let back = browser.navigate(&page.cursor, "up", None).unwrap();
    assert_eq!(back.breadcrumbs, first.breadcrumbs);
    assert_eq!(
        browser
            .navigate(&back.cursor, "enter", Some(id))
            .unwrap_err(),
        BrowseError::StalePage
    );
    drop(browser);
    assert_eq!(inventory(tmp.path()), before);
}

#[cfg(unix)]
#[test]
fn external_and_cyclic_links_and_swapped_directories_never_open() {
    use std::os::unix::fs::symlink;
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("root");
    let child = root.join("child");
    let outside = tmp.path().join("outside");
    fs::create_dir_all(&child).unwrap();
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("secret"), "secret").unwrap();
    symlink(&outside, root.join("external")).unwrap();
    symlink("loop", root.join("loop")).unwrap();
    let (mut browser, page) = Browser::open(&root).unwrap();
    assert_eq!(page.entries.len(), 3);
    for row in &page.entries {
        if row.name != "child" {
            assert_eq!(row.kind, "link");
            assert_eq!(row.size, None);
            assert_eq!(
                browser
                    .navigate(&page.cursor, "enter", Some(&row.id))
                    .unwrap_err(),
                BrowseError::LinkBlocked
            );
        }
    }
    let id = &page
        .entries
        .iter()
        .find(|row| row.name == "child")
        .unwrap()
        .id;
    fs::rename(&child, root.join("saved")).unwrap();
    fs::create_dir(&child).unwrap();
    assert_eq!(
        browser
            .navigate(&page.cursor, "enter", Some(id))
            .unwrap_err(),
        BrowseError::StalePage
    );
    fs::remove_dir(&child).unwrap();
    symlink(&outside, &child).unwrap();
    assert_eq!(
        browser
            .navigate(&page.cursor, "enter", Some(id))
            .unwrap_err(),
        BrowseError::LinkBlocked
    );
}

#[cfg(unix)]
#[test]
fn revoked_directory_access_stops_even_an_in_progress_listing() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("root");
    fs::create_dir(&root).unwrap();
    for i in 0..175 {
        fs::write(root.join(i.to_string()), "").unwrap();
    }
    let (mut browser, page) = Browser::open(&root).unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o111)).unwrap();
    if fs::read_dir(&root).is_ok() {
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        eprintln!("当前账号可绕过权限位，无法模拟拒权");
        return;
    }
    let denied = Browser::open(&root);
    let next = browser.navigate(&page.cursor, "next", None);
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(matches!(denied, Err(BrowseError::AccessDenied)));
    assert_eq!(next.unwrap_err(), BrowseError::AccessDenied);
    assert!(browser.navigate(&page.cursor, "refresh", None).is_ok());
}

#[test]
fn management_directories_cannot_be_selected_as_roots() {
    let tmp = tempdir().unwrap();
    for name in [".git", ".FolderWeave"] {
        let root = tmp.path().join(name).join("metadata");
        fs::create_dir_all(&root).unwrap();
        for path in [&*root, root.parent().unwrap()] {
            assert!(matches!(
                Browser::open(path),
                Err(BrowseError::AccessDenied)
            ));
        }
    }
}

#[test]
fn a_missing_child_invalidates_the_entry_but_not_the_root_grant() {
    let tmp = tempdir().unwrap();
    let child = tmp.path().join("临时");
    fs::create_dir(&child).unwrap();
    let (mut browser, page) = Browser::open(tmp.path()).unwrap();
    fs::remove_dir(&child).unwrap();
    let err = browser
        .navigate(&page.cursor, "enter", Some(&page.entries[0].id))
        .unwrap_err();
    assert_eq!(
        serde_json::to_value(err).unwrap(),
        serde_json::json!({"code":"STALE_PAGE"})
    );
    let refreshed = browser.navigate(&page.cursor, "refresh", None).unwrap();
    assert!(refreshed.entries.is_empty());
    assert!(!refreshed.has_next);
}

#[cfg(any(unix, windows))]
#[test]
fn disconnected_devices_are_distinct_from_generic_read_errors() {
    #[cfg(unix)]
    let (offline, read_error) = ([libc::ENXIO, libc::ENODEV], libc::EIO);
    #[cfg(windows)]
    let (offline, read_error) = ([15, 20, 21, 55, 1112, 1167], 1117);
    for code in offline {
        let error = BrowseError::from(io::Error::from_raw_os_error(code));
        assert_eq!(
            serde_json::to_value(error).unwrap(),
            serde_json::json!({"code": "VOLUME_OFFLINE"}),
            "设备错误码 {code}"
        );
    }
    assert_eq!(
        BrowseError::from(io::Error::from_raw_os_error(read_error)),
        BrowseError::ReadFailed
    );
}

#[test]
fn malformed_repository_never_falls_back_to_project_storage_or_follows_a_pointer() {
    let root = tempdir().unwrap();
    let (_, first) = Browser::open(root.path()).unwrap();
    assert_eq!(
        serde_json::to_value(first).unwrap()["storageHint"],
        "project"
    );
    fs::write(root.path().join(".git"), "gitdir: ../../somewhere\n").unwrap();
    let before = inventory(root.path());
    let (mut browser, first) = Browser::open(root.path()).unwrap();
    let page = serde_json::to_value(&first).unwrap();
    assert_eq!(page["git"]["kind"], "unavailable");
    assert_eq!(page["storageHint"], "private");
    assert!(browser
        .navigate(&first.cursor, "showIgnored", None)
        .is_err());
    assert_eq!(before, inventory(root.path()));
}

#[test]
fn fork_keeps_location_and_private_directories_hidden_with_independent_cursors() {
    let tmp = tempdir().unwrap();
    let child = tmp.path().join("资料");
    fs::create_dir(&child).unwrap();
    fs::create_dir(child.join(format!(".folderweave-recovery-{}", Uuid::new_v4()))).unwrap();
    let private = child.join(format!(
        ".folderweave-init-{}-{}",
        "a".repeat(64),
        Uuid::new_v4()
    ));
    fs::create_dir(&private).unwrap();
    assert!(matches!(
        Browser::open(&private),
        Err(BrowseError::AccessDenied)
    ));
    fs::write(child.join(".folderweaveignore"), b"unrelated").unwrap();
    fs::write(child.join("封面.jpg"), b"image").unwrap();
    let (mut browser, root) = Browser::open(tmp.path()).unwrap();
    let entered = browser
        .navigate(&root.cursor, "enter", Some(&root.entries[0].id))
        .unwrap();
    let shown = browser
        .navigate(&entered.cursor, "showIgnored", None)
        .unwrap();
    assert_eq!(shown.entries.len(), 1);
    let (mut fork, copy) = browser.fork().unwrap();
    assert_eq!(copy.breadcrumbs, entered.breadcrumbs);
    assert_ne!(copy.cursor, browser.cursor());
    assert!(copy.show_ignored);
    let up = fork.navigate(&copy.cursor, "up", None).unwrap();
    assert_eq!(
        fork.navigate(&up.cursor, "up", None).unwrap_err(),
        BrowseError::StalePage
    );
    assert_eq!(browser.cursor(), shown.cursor);
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn global_rules_are_applied_before_pagination_and_do_not_initialize_new_roots() {
    use crate::workspace::WorkspaceStore;
    use serde_json::json;
    let home = tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let session = store.current().unwrap().session;
    let tmp = tempdir().unwrap();
    for i in 0..123 {
        fs::write(tmp.path().join(format!("{i}.tmp")), b"temporary").unwrap();
        fs::write(tmp.path().join(format!("{i}.pdf")), b"original").unwrap();
    }
    fs::create_dir(tmp.path().join("缓存")).unwrap();
    fs::write(tmp.path().join("草稿"), b"draft").unwrap();
    let before = inventory(tmp.path());
    let (mut b, p) = Browser::open(tmp.path()).unwrap();
    let view = b.ignore_current(&mut store, &session, &p.cursor).unwrap();
    let edit = serde_json::from_value(json!({"version":1,"scope":"global","revision":view.revision,
        "rules":[{"kind":"extension","value":"tmp"},{"kind":"directory","value":"缓存"},{"kind":"name","value":"草稿"}],
        "followGit":true,"allowFile":false})).unwrap();
    let first = b
        .ignore_save(&mut store, &session, &p.cursor, edit)
        .unwrap();
    assert_eq!(first.entries.len(), 100);
    let next = b.navigate(&first.cursor, "next", None).unwrap();
    assert_eq!(next.entries.len(), 23);
    assert!(!next.has_next);
    assert!(first
        .entries
        .iter()
        .chain(&next.entries)
        .all(|e| e.name.ends_with(".pdf")));
    assert_eq!(inventory(tmp.path()), before);
    let other = tempdir().unwrap();
    fs::write(other.path().join("1.tmp"), b"").unwrap();
    let (mut b, _) = Browser::open(other.path()).unwrap();
    let h = b.load_rules(&mut store, &session).unwrap();
    assert!(h.entries.is_empty());
    assert_eq!(
        b.navigate(&h.cursor, "showIgnored", None)
            .unwrap()
            .entries
            .len(),
        1
    );
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn follows_existing_gitignore_layers_without_a_repository_only_when_enabled() {
    use crate::workspace::WorkspaceStore;
    use serde_json::json;
    let home = tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let session = store.current().unwrap().session;
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("nested");
    fs::create_dir(&dir).unwrap();
    fs::write(tmp.path().join(".gitignore"), "*.tmp\n").unwrap();
    fs::write(dir.join(".gitignore"), "!keep.tmp\n").unwrap();
    fs::write(dir.join("hide.tmp"), "a").unwrap();
    fs::write(dir.join("keep.tmp"), "a").unwrap();
    let before = inventory(tmp.path());
    let (mut b, p) = Browser::open(tmp.path()).unwrap();
    let entry = p.entries.iter().find(|e| e.name == "nested").unwrap();
    let nested = b.navigate(&p.cursor, "enter", Some(&entry.id)).unwrap();
    assert!(nested.git.is_none());
    assert_eq!(nested.entries.len(), 2);
    assert!(nested.entries.iter().any(|e| e.name == "keep.tmp"));
    let view = b
        .ignore_current(&mut store, &session, &nested.cursor)
        .unwrap();
    let edit = serde_json::from_value(
        json!({"version":1,"scope":"global","revision":view.revision,
        "rules":[],"followGit":false,"allowFile":false}),
    )
    .unwrap();
    let page = b
        .ignore_save(&mut store, &session, &nested.cursor, edit)
        .unwrap();
    assert_eq!(page.entries.len(), 3);
    assert_eq!(inventory(tmp.path()), before);
}

#[cfg(any(target_os = "macos", windows))]
mod rules {
    use super::*;
    use crate::workspace::{AccessMode, WorkspaceStore};
    use serde_json::{json, Value};
    use tempfile::TempDir;
    struct Case {
        _home: TempDir,
        root: TempDir,
        browser: Browser,
        store: WorkspaceStore,
        session: String,
    }
    impl Case {
        fn new() -> Self {
            let home = tempdir().unwrap();
            let root = tempdir().unwrap();
            fs::write(root.path().join("资料.tmp"), b"original").unwrap();
            let mut store = WorkspaceStore::open(home.path()).unwrap();
            let session = store.current().unwrap().session;
            let (browser, _) = Browser::open(root.path()).unwrap();
            Self {
                _home: home,
                root,
                browser,
                store,
                session,
            }
        }
        fn init(&mut self, private: bool) {
            self.store
                .project_scope(&self.session)
                .unwrap()
                .save(
                    &self.browser,
                    self.browser.cursor(),
                    "主题",
                    StorageHint::Project,
                    private,
                )
                .unwrap();
        }
        fn view(&mut self) -> Value {
            json!(self
                .browser
                .ignore_current(&mut self.store, &self.session, self.browser.cursor())
                .unwrap())
        }
        fn edit(&mut self) -> Value {
            let mut edit = fixture()["edit"].take();
            edit["revision"] = self.view()["revision"].take();
            edit
        }
        fn apply(&mut self, edit: Value) -> Result<FolderPage, IgnoreError> {
            let cursor = self.browser.cursor().to_owned();
            self.browser.ignore_save(
                &mut self.store,
                &self.session,
                &cursor,
                serde_json::from_value(edit).unwrap(),
            )
        }
        fn file(&self) -> PathBuf {
            self.root.path().join(".folderweaveignore")
        }
    }
    fn fixture() -> Value {
        serde_json::from_str(include_str!("../../../../tests/ignore-v1.json")).unwrap()
    }

    #[test]
    fn portable_file_requires_a_real_project_and_fresh_explicit_consent() {
        let mut c = Case::new();
        let before = inventory(c.root.path());
        let edit = c.edit();
        assert_eq!(c.apply(edit).unwrap_err(), IgnoreError::ReadOnly);
        assert_eq!(inventory(c.root.path()), before);
        c.init(false);
        let mut view = c.view();
        view["revision"] = json!("example");
        assert_eq!(view, fixture()["view"]);
        let before = inventory(c.root.path());
        let mut edit = c.edit();
        edit["allowFile"] = json!(false);
        assert_eq!(
            c.apply(edit.clone()).unwrap_err(),
            IgnoreError::AllowFileRequired
        );
        assert_eq!(inventory(c.root.path()), before);
        edit["allowFile"] = json!(true);
        let mut second = edit.clone();
        assert!(c.apply(edit).unwrap().entries.is_empty());
        let bytes = fs::read(c.file()).unwrap();
        second["rules"] = json!([]);
        assert_eq!(json!(c.apply(second).unwrap_err()), fixture()["conflict"]);
        assert_eq!(fs::read(c.file()).unwrap(), bytes);
        let mut remove = c.edit();
        remove["rules"] = json!([]);
        assert_eq!(c.apply(remove).unwrap().entries[0].name, "资料.tmp");
        assert_eq!(
            fs::read(c.root.path().join("资料.tmp")).unwrap(),
            b"original"
        );
    }

    #[test]
    fn stale_sessions_read_only_and_new_format_never_overwrite_content() {
        let mut c = Case::new();
        c.init(false);
        let edit = c.edit();
        let newer = b"{\"version\":42}\n";
        fs::write(c.file(), newer).unwrap();
        assert_eq!(c.apply(edit).unwrap_err(), IgnoreError::RulesChanged);
        assert_eq!(c.view()["projectState"], "blocked");
        let edit = c.edit();
        assert_eq!(c.apply(edit.clone()).unwrap_err(), IgnoreError::ReadOnly);
        let next = c.store.set_mode(&c.session, AccessMode::ReadOnly).unwrap();
        assert_eq!(c.apply(edit).unwrap_err(), IgnoreError::StaleSession);
        c.session = next.session;
        let mut global = c.edit();
        global["scope"] = json!("global");
        global["allowFile"] = json!(false);
        assert_eq!(c.apply(global).unwrap_err(), IgnoreError::ReadOnly);
        assert_eq!(fs::read(c.file()).unwrap(), newer);
    }

    #[cfg(unix)]
    #[test]
    fn hardlinks_symbolic_links_and_replaced_roots_reject_saves() {
        use std::os::unix::fs::symlink;
        let mut c = Case::new();
        c.init(false);
        let outside = tempdir().unwrap();
        let source = outside.path().join("original");
        fs::write(&source, b"external").unwrap();
        let edit = c.edit();
        symlink(&source, c.file()).unwrap();
        assert_eq!(c.apply(edit).unwrap_err(), IgnoreError::RulesChanged);
        assert_eq!(c.view()["projectState"], "blocked");
        fs::remove_file(c.file()).unwrap();
        fs::hard_link(&source, c.file()).unwrap();
        assert_eq!(c.view()["projectState"], "blocked");
        assert_eq!(fs::read(&source).unwrap(), b"external");
        let edit = c.edit();
        fs::rename(c.root.path(), outside.path().join("moved")).unwrap();
        fs::create_dir(c.root.path()).unwrap();
        assert_eq!(
            c.apply(edit).unwrap_err(),
            IgnoreError::Root(BrowseError::VolumeOffline)
        );
        assert!(!c.file().exists());
    }

    #[test]
    fn private_rules_stay_in_workspace_across_reopen_and_do_not_touch_git() {
        let mut c = Case::new();
        c.init(true);
        fs::create_dir(c.root.path().join(".git")).unwrap();
        fs::write(c.root.path().join(".gitignore"), "nothing\n").unwrap();
        let before = inventory(c.root.path());
        assert_eq!(c.view()["projectState"], "private");
        let mut edit = c.edit();
        edit["allowFile"] = json!(false);
        let first = c.apply(edit).unwrap();
        assert_eq!(first.entries.len(), 1);
        let (mut reopened, _) = Browser::open(c.root.path()).unwrap();
        let page = reopened.load_rules(&mut c.store, &c.session).unwrap();
        assert_eq!(page.entries.len(), 1);
        assert_eq!(page.entries[0].name, ".gitignore");
        assert_eq!(inventory(c.root.path()), before);
        let next = c.store.create(&c.session, "其他").unwrap();
        let page = reopened.load_rules(&mut c.store, &next.session).unwrap();
        assert!(page.entries.iter().any(|e| e.name == "资料.tmp"));
    }

    #[test]
    fn rejects_ambiguous_inputs_without_creating_a_file() {
        let mut c = Case::new();
        c.init(false);
        let mut edit = c.edit();
        edit["path"] = json!("../../other");
        assert!(serde_json::from_value::<IgnoreEdit>(edit).is_err());
        for value in ["../other", ".tmp", "name:stream", "a\n", "*.txt", ""] {
            let mut edit = c.edit();
            edit["rules"][0]["value"] = json!(value);
            assert_eq!(c.apply(edit).unwrap_err(), IgnoreError::InvalidRules);
            assert!(!c.file().exists());
        }
    }

    #[test]
    fn migration_keeps_rules_and_never_writes_the_old_portable_file_from_private_mode() {
        let mut c = Case::new();
        c.init(false);
        let edit = c.edit();
        c.apply(edit).unwrap();
        let portable = fs::read(c.file()).unwrap();
        let scope = c.store.project_scope(&c.session).unwrap();
        for destination in ["private", "project"] {
            let token = scope
                .migration_preview(&c.browser, c.browser.cursor())
                .unwrap()
                .token;
            scope
                .migration_apply(&c.browser, c.browser.cursor(), &token)
                .unwrap();
            let view = c.view();
            assert_eq!(view["projectState"], destination);
            assert_eq!(fs::read(c.file()).unwrap(), portable);
            let mut edit = c.edit();
            if destination == "private" {
                assert_eq!(view["project"], fixture()["edit"]["rules"]);
                edit["allowFile"] = json!(false);
                edit["rules"] = json!([]);
                assert_eq!(c.apply(edit).unwrap().entries.len(), 1);
            } else {
                assert_eq!(view["project"], json!([]));
                assert!(c.apply(edit).unwrap().entries.is_empty());
            }
        }
    }

    #[test]
    fn competing_browsers_and_an_active_writer_cannot_overwrite_an_old_revision() {
        let mut c = Case::new();
        c.init(false);
        let (mut other, page) = c.browser.fork().unwrap();
        let mut stale = c.edit();
        stale["revision"] = json!(
            other
                .ignore_current(&mut c.store, &c.session, &page.cursor)
                .unwrap()
                .revision
        );
        let edit = c.edit();
        c.apply(edit).unwrap();
        assert_eq!(
            other
                .ignore_save(
                    &mut c.store,
                    &c.session,
                    &page.cursor,
                    serde_json::from_value(stale).unwrap()
                )
                .unwrap_err(),
            IgnoreError::RulesChanged
        );
        let bytes = fs::read(c.file()).unwrap();
        let edit = c.edit();
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(c.file())
            .unwrap();
        lock.try_lock().unwrap();
        assert!(c.apply(edit).is_err());
        drop(lock);
        assert_eq!(fs::read(c.file()).unwrap(), bytes);
    }

    #[test]
    fn interrupted_append_keeps_last_complete_rules_but_blocks_additional_writes() {
        use std::io::Write;
        let mut c = Case::new();
        c.init(false);
        let edit = c.edit();
        c.apply(edit).unwrap();
        fs::OpenOptions::new()
            .append(true)
            .open(c.file())
            .unwrap()
            .write_all(b"{\"version\":1,")
            .unwrap();
        let interrupted = fs::read(c.file()).unwrap();
        let (mut reopened, _) = Browser::open(c.root.path()).unwrap();
        let page = reopened.load_rules(&mut c.store, &c.session).unwrap();
        assert!(page.entries.is_empty());
        assert_eq!(c.view()["projectState"], "blocked");
        let edit = c.edit();
        assert_eq!(c.apply(edit).unwrap_err(), IgnoreError::ReadOnly);
        assert_eq!(fs::read(c.file()).unwrap(), interrupted);
    }
}
