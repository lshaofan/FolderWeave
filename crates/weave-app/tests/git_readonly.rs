mod support;

use serde_json::{json, to_value, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};
use support::{RepositoryFixture, LINKED_ADDED, LINKED_BRANCH, MAIN_BRANCH};
use weave_app::browser::{BrowseError, Browser};

fn open(path: &Path) -> (Browser, Value) {
    let (browser, page) = Browser::open(path).unwrap();
    (browser, to_value(page).unwrap())
}

fn cursor(page: &Value) -> &str {
    page["cursor"].as_str().unwrap()
}

fn navigate(browser: &mut Browser, page: &Value, action: &str, entry: Option<&str>) -> Value {
    to_value(browser.navigate(cursor(page), action, entry).unwrap()).unwrap()
}

fn entry<'a>(page: &'a Value, name: &str) -> Option<&'a Value> {
    entries(page).iter().find(|entry| entry["name"] == name)
}

fn entries(page: &Value) -> &[Value] {
    page["entries"].as_array().unwrap()
}

fn assert_status(page: &Value, name: &str, status: &str) {
    assert_eq!(entry(page, name).unwrap()["gitStatus"], status, "{name}");
}

fn assert_hidden(page: &Value, names: &[&str]) {
    for name in names {
        assert!(entry(page, name).is_none(), "{name}");
    }
}

fn assert_git(page: &Value, kind: &str, branch: Option<&str>, show_ignored: bool) {
    assert_eq!(
        page["git"],
        json!({"kind": kind, "branch": branch, "showIgnored": show_ignored, "canAuthorize": false})
    );
    assert_eq!(page["storageHint"], "private");
    assert_hidden(page, &[".git", ".folderweave"]);
}

fn assert_tracked_states(page: &Value) {
    assert_status(page, "clean.txt", "clean");
    assert_status(page, "modified.txt", "modified");
    assert_status(page, "added.txt", "added");
    assert_status(page, "untracked.txt", "untracked");
}

#[derive(Debug, PartialEq, Eq)]
enum Content {
    Directory,
    File(Vec<u8>),
    Symlink(PathBuf),
}

#[derive(Debug, PartialEq, Eq)]
struct FileState {
    modified: SystemTime,
    content: Content,
}

type Snapshot = BTreeMap<PathBuf, FileState>;

fn snapshot(root: &Path) -> Snapshot {
    fn visit(root: &Path, path: &Path, states: &mut Snapshot) {
        let metadata = fs::symlink_metadata(path).unwrap();
        let content = if metadata.is_symlink() {
            Content::Symlink(fs::read_link(path).unwrap())
        } else if metadata.is_dir() {
            for item in fs::read_dir(path).unwrap() {
                visit(root, &item.unwrap().path(), states);
            }
            Content::Directory
        } else {
            assert!(metadata.is_file());
            Content::File(fs::read(path).unwrap())
        };
        states.insert(
            path.strip_prefix(root).unwrap().to_owned(),
            FileState {
                modified: metadata.modified().unwrap(),
                content,
            },
        );
    }

    let mut states = Snapshot::new();
    visit(root, root, &mut states);
    states
}

fn assert_unchanged(root: &Path, before: &Snapshot) {
    let after = snapshot(root);
    assert_eq!(
        before.keys().collect::<Vec<_>>(),
        after.keys().collect::<Vec<_>>()
    );
    for (path, state) in before {
        assert_eq!(state, &after[path], "{}", path.display());
    }
}

#[test]
fn shows_read_only_repository_details_and_file_statuses() {
    // 使用 FOLDERWEAVE_KEEP_GIT_FIXTURE=1 单独运行本用例，可在桌面验收时复用同一样例。
    let keep = std::env::var("FOLDERWEAVE_KEEP_GIT_FIXTURE").as_deref() == Ok("1");
    let directory = if keep {
        let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let local = workspace.join(".local");
        fs::create_dir_all(&local).unwrap();
        tempfile::Builder::new()
            .prefix("a07-git-ui-")
            .tempdir_in(local)
            .unwrap()
    } else {
        tempfile::tempdir().unwrap()
    };
    let fixture = RepositoryFixture::create(directory.path()).unwrap();
    let before = snapshot(directory.path());
    let (mut browser, page) = open(&fixture.main);

    assert_git(&page, "repository", Some(MAIN_BRANCH), false);
    assert_tracked_states(&page);
    assert_status(&page, "keep.tmp", "untracked");
    assert_hidden(&page, &["omit.tmp", "excluded.log"]);

    let shown = navigate(&mut browser, &page, "showIgnored", None);
    assert_git(&shown, "repository", Some(MAIN_BRANCH), true);
    assert_status(&shown, "omit.tmp", "ignored");
    assert_status(&shown, "excluded.log", "ignored");
    assert_status(&shown, "keep.tmp", "untracked");

    let notes = entry(&shown, "notes").unwrap()["id"].as_str().unwrap();
    let nested = navigate(&mut browser, &shown, "enter", Some(notes));
    assert_git(&nested, "repository", Some(MAIN_BRANCH), true);
    assert_status(&nested, "deep.tmp", "ignored");
    assert_status(&nested, "omit.cache", "ignored");
    assert_status(&nested, "keep.cache", "untracked");
    assert_status(&nested, "fixed.txt", "clean");

    let hidden = navigate(&mut browser, &nested, "hideIgnored", None);
    assert_git(&hidden, "repository", Some(MAIN_BRANCH), false);
    assert_hidden(&hidden, &["deep.tmp", "omit.cache"]);
    assert_status(&hidden, "keep.cache", "untracked");
    let root = navigate(&mut browser, &hidden, "up", None);
    assert_hidden(&root, &["omit.tmp", "excluded.log"]);
    drop(browser);
    assert_unchanged(directory.path(), &before);
    if keep {
        println!(
            "合成样例目录 {}",
            directory.keep().canonicalize().unwrap().display()
        );
        println!("普通仓库及工作树二次授权目录 {}", fixture.main.display());
        println!("链接工作树 {}", fixture.linked.display());
    }
}

fn all_pages(browser: &mut Browser, mut page: Value) -> (Value, BTreeMap<String, Value>) {
    let mut listed = BTreeMap::new();
    let mut page_number = 1;
    loop {
        assert_eq!(page["page"], page_number);
        assert!(entries(&page).len() <= 100);
        for item in entries(&page) {
            let name = item["name"].as_str().unwrap();
            assert!(
                listed
                    .insert(name.to_owned(), item["gitStatus"].clone())
                    .is_none(),
                "{name}"
            );
        }
        if page["hasNext"] == false {
            return (page, listed);
        }
        assert_eq!(entries(&page).len(), 100);
        page = navigate(browser, &page, "next", None);
        page_number += 1;
    }
}

#[test]
fn filters_before_paginating_and_resets_the_cursor_on_visibility_changes() {
    let directory = tempfile::tempdir().unwrap();
    let fixture = RepositoryFixture::create(directory.path()).unwrap();
    for n in 0..104 {
        fs::write(fixture.main.join(format!("hidden-{n:03}.tmp")), b"omit").unwrap();
        fs::write(fixture.main.join(format!("visible-{n:03}.txt")), b"show").unwrap();
    }
    let before = snapshot(directory.path());
    let (mut browser, page) = open(&fixture.main);
    let (last_hidden, hidden) = all_pages(&mut browser, page);
    assert_eq!(last_hidden["page"], 2);
    assert_eq!(hidden.len(), 111);
    assert!(hidden.values().all(|status| status != "ignored"));

    let first_shown = navigate(&mut browser, &last_hidden, "showIgnored", None);
    assert_git(&first_shown, "repository", Some(MAIN_BRANCH), true);
    assert_eq!(first_shown["page"], 1);
    assert_eq!(
        browser
            .navigate(cursor(&last_hidden), "refresh", None)
            .unwrap_err(),
        BrowseError::StalePage
    );
    let (last_shown, shown) = all_pages(&mut browser, first_shown);
    assert_eq!(last_shown["page"], 3);
    assert_eq!(shown.len(), 217);
    let expected_ignored: BTreeSet<_> = (0..104)
        .map(|n| format!("hidden-{n:03}.tmp"))
        .chain(["excluded.log".to_owned(), "omit.tmp".to_owned()])
        .collect();
    let actual_ignored: BTreeSet<_> = shown
        .iter()
        .filter(|(_, status)| *status == "ignored")
        .map(|(name, _)| name.clone())
        .collect();
    assert_eq!(actual_ignored, expected_ignored);
    for (name, status) in &hidden {
        assert_eq!(&shown[name], status, "{name}");
    }

    let previous = navigate(&mut browser, &last_shown, "previous", None);
    assert_eq!(previous["page"], 2);
    assert_git(&previous, "repository", Some(MAIN_BRANCH), true);
    let first_hidden = navigate(&mut browser, &previous, "hideIgnored", None);
    assert_eq!(first_hidden["page"], 1);
    assert_git(&first_hidden, "repository", Some(MAIN_BRANCH), false);
    let (_, hidden_again) = all_pages(&mut browser, first_hidden);
    assert_eq!(hidden_again, hidden);
    drop(browser);
    assert_unchanged(directory.path(), &before);
}

#[test]
fn plain_directory_serializes_null_git_fields_and_project_hint() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("普通文件夹");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("notes.txt"), b"notes").unwrap();
    let before = snapshot(directory.path());
    let (browser, page) = open(&root);
    assert_eq!(page.get("git"), Some(&Value::Null));
    assert_eq!(page["storageHint"], "project");
    assert_eq!(
        entry(&page, "notes.txt").unwrap().get("gitStatus"),
        Some(&Value::Null)
    );
    drop(browser);
    assert_unchanged(directory.path(), &before);
}

#[test]
fn linked_worktree_requires_matching_explicit_authorization_for_shared_state() {
    let directory = tempfile::tempdir().unwrap();
    let fixture = RepositoryFixture::create(directory.path()).unwrap();
    let unrelated = directory.path().join("无关目录");
    fs::create_dir(&unrelated).unwrap();
    let before = snapshot(directory.path());
    let (mut browser, unapproved) = open(&fixture.linked);
    assert_eq!(
        unapproved["git"],
        json!({"kind": "unavailable", "branch": null, "showIgnored": false, "canAuthorize": true})
    );
    assert_eq!(unapproved["storageHint"], "private");
    assert_hidden(&unapproved, &[".git", ".folderweave"]);
    assert_ne!(
        entry(&unapproved, LINKED_ADDED).unwrap()["gitStatus"],
        "added"
    );
    assert_eq!(
        browser
            .authorize_worktree(cursor(&unapproved), &unrelated)
            .unwrap_err(),
        BrowseError::RepositoryMismatch
    );
    assert_unchanged(directory.path(), &before);

    let approved = to_value(
        browser
            .authorize_worktree(cursor(&unapproved), &fixture.main)
            .unwrap(),
    )
    .unwrap();
    assert_git(&approved, "worktree", Some(LINKED_BRANCH), false);
    assert_tracked_states(&approved);
    assert_status(&approved, LINKED_ADDED, "added");
    assert_hidden(&approved, &["omit.tmp", "excluded.log"]);
    let shown = navigate(&mut browser, &approved, "showIgnored", None);
    assert_git(&shown, "worktree", Some(LINKED_BRANCH), true);
    assert_status(&shown, "omit.tmp", "ignored");
    assert_status(&shown, "excluded.log", "ignored");

    let (_, reopened) = open(&fixture.linked);
    assert_eq!(reopened["git"], unapproved["git"]);
    drop(browser);
    assert_unchanged(directory.path(), &before);
}

#[test]
fn refuses_worktree_pointer_that_has_no_matching_back_reference() {
    let directory = tempfile::tempdir().unwrap();
    let fixture = RepositoryFixture::create(directory.path()).unwrap();
    let impostor = directory.path().join("伪造工作树");
    fs::create_dir(&impostor).unwrap();
    fs::write(
        impostor.join(".git"),
        format!("gitdir: {}\n", fixture.linked_admin.display()),
    )
    .unwrap();
    fs::write(impostor.join("clean.txt"), b"clean contents\n").unwrap();
    let before = snapshot(directory.path());
    let (mut browser, initial) = open(&impostor);
    assert_eq!(initial["git"]["kind"], "unavailable");
    assert_eq!(initial["git"]["branch"], Value::Null);
    assert_eq!(initial["storageHint"], "private");
    assert_eq!(
        browser
            .authorize_worktree(cursor(&initial), &fixture.main)
            .unwrap_err(),
        BrowseError::RepositoryMismatch
    );
    let after = navigate(&mut browser, &initial, "refresh", None);
    assert_eq!(after["git"], initial["git"]);
    assert_ne!(entry(&after, "clean.txt").unwrap()["gitStatus"], "clean");
    drop(browser);
    assert_unchanged(directory.path(), &before);
}

#[cfg(unix)]
#[test]
fn degrades_without_following_symlinked_repository_metadata() {
    use std::os::unix::fs::symlink;

    let directory = tempfile::tempdir().unwrap();
    let fixture = RepositoryFixture::create(directory.path()).unwrap();
    let alias = directory.path().join("元数据链接");
    fs::create_dir(&alias).unwrap();
    symlink(fixture.main.join(".git"), alias.join(".git")).unwrap();
    let before = snapshot(directory.path());
    let (_, alias_page) = open(&alias);
    assert_git(&alias_page, "unavailable", None, false);
    assert_unchanged(directory.path(), &before);

    let head = fixture.main.join(".git/HEAD");
    fs::remove_file(&head).unwrap();
    symlink(fixture.linked_admin.join("HEAD"), &head).unwrap();
    let before = snapshot(directory.path());
    let (_, head_page) = open(&fixture.main);
    assert_git(&head_page, "unavailable", None, false);
    assert_unchanged(directory.path(), &before);
}

#[cfg(unix)]
#[test]
fn does_not_apply_ignore_rules_from_an_external_symlink() {
    use std::os::unix::fs::symlink;

    let directory = tempfile::tempdir().unwrap();
    let fixture = RepositoryFixture::create(directory.path()).unwrap();
    let outside = directory.path().join("outside.rules");
    fs::write(&outside, "untracked.txt\n").unwrap();
    let rules = fixture.main.join(".gitignore");
    fs::remove_file(&rules).unwrap();
    symlink(outside, rules).unwrap();
    let before = snapshot(directory.path());

    let (_, page) = open(&fixture.main);
    assert_git(&page, "unavailable", None, false);
    assert!(entry(&page, "untracked.txt").is_some());
    assert_unchanged(directory.path(), &before);
}

#[test]
fn resumes_after_the_open_repository_is_temporarily_unavailable() {
    let directory = tempfile::tempdir().unwrap();
    let fixture = RepositoryFixture::create(directory.path()).unwrap();
    let (mut browser, page) = open(&fixture.main);
    let moved = directory.path().join("暂时移走");
    fs::rename(&fixture.main, &moved).unwrap();
    let interrupted = snapshot(directory.path());
    assert_eq!(
        browser
            .navigate(cursor(&page), "refresh", None)
            .unwrap_err(),
        BrowseError::VolumeOffline
    );
    assert_unchanged(directory.path(), &interrupted);

    fs::rename(moved, &fixture.main).unwrap();
    let restored = snapshot(directory.path());
    let resumed = navigate(&mut browser, &page, "refresh", None);
    assert_git(&resumed, "repository", Some(MAIN_BRANCH), false);
    assert_tracked_states(&resumed);
    drop(browser);
    assert_unchanged(directory.path(), &restored);
}

#[test]
fn bom_on_first_ignore_line_and_replaced_admin_do_not_leak_entries_or_branch() {
    let directory = tempfile::tempdir().unwrap();
    let fixture = RepositoryFixture::create(directory.path()).unwrap();
    fs::write(fixture.main.join(".gitignore"), "\u{feff}omit.tmp\n").unwrap();
    let (_, page) = open(&fixture.main);
    assert_hidden(&page, &["omit.tmp"]);
    let (mut browser, page) = open(&fixture.linked);
    let page = browser
        .authorize_worktree(cursor(&page), &fixture.main)
        .unwrap();
    let admin = fixture.main.join(".git/worktrees/a07");
    let moved = fixture.main.join(".git/worktrees/replaced");
    fs::rename(&admin, &moved).unwrap();
    fs::create_dir(&admin).unwrap();
    for name in ["HEAD", "gitdir", "commondir", "index"] {
        fs::copy(moved.join(name), admin.join(name)).unwrap();
    }
    let refreshed = browser.navigate(&page.cursor, "refresh", None).unwrap();
    let response = to_value(refreshed).unwrap();
    assert_eq!(response["git"]["kind"], "unavailable");
    assert_eq!(response["git"]["branch"], Value::Null);
}

#[test]
fn git_treats_braces_as_literals_instead_of_expanding_expressions() {
    let directory = tempfile::tempdir().unwrap();
    let fixture = RepositoryFixture::create(directory.path()).unwrap();
    fs::write(fixture.main.join(".gitignore"), "*.{tmp,exe}\n").unwrap();
    fs::write(fixture.main.join("literal.{tmp,exe}"), b"literal").unwrap();
    let (_, page) = open(&fixture.main);
    assert_status(&page, "omit.tmp", "untracked");
    assert_hidden(&page, &["literal.{tmp,exe}"]);
}

#[test]
fn only_the_authorized_local_core_ignorecase_controls_rule_case() {
    let temp = tempfile::tempdir().unwrap();
    let fixture = RepositoryFixture::create(temp.path()).unwrap();
    let config = fixture.main.join(".git/config");
    fs::write(temp.path().join("external"), "[core]\nignoreCase=false\n").unwrap();
    fs::write(&config, "[CoRe]\nIgnoreCase = true # test\n[include]\npath = ../../external\n[other]\nignorecase=false\n").unwrap();
    for root in [&fixture.main, &fixture.linked] {
        fs::write(root.join(".gitignore"), "*.zip\n").unwrap();
        fs::write(root.join("case.ZIP"), b"case").unwrap();
        let (mut browser, mut page) = open(root);
        if root == &fixture.linked {
            page = to_value(
                browser
                    .authorize_worktree(cursor(&page), &fixture.main)
                    .unwrap(),
            )
            .unwrap();
        }
        assert_hidden(&page, &["case.ZIP"]);
        let shown = navigate(&mut browser, &page, "showIgnored", None);
        assert_status(&shown, "case.ZIP", "ignored");
    }
    fs::write(&config, "[core]\nignorecase = no\n").unwrap();
    let (_, page) = open(&fixture.main);
    assert_status(&page, "case.ZIP", "untracked");
    #[cfg(unix)]
    {
        fs::write(temp.path().join("external"), "[core]\nignorecase=true\n").unwrap();
        fs::remove_file(&config).unwrap();
        std::os::unix::fs::symlink(temp.path().join("external"), &config).unwrap();
        let (_, page) = open(&fixture.main);
        assert_status(&page, "case.ZIP", "untracked");
    }
}
