use super::*;
use std::fs;
use tempfile::tempdir;

fn open(host: &Desktop, s: &str, root: &Path) -> Page {
    host.selected(s, host.begin(s).unwrap(), Some(root))
        .unwrap()
        .unwrap()
}
fn detach(host: &Desktop, s: &str, p: &Page) -> (Desktop, Page) {
    let label = host.detach(s, &p.cursor, None).unwrap();
    let child = host.window(&label).unwrap();
    let page = child.initial(s).unwrap().unwrap().page;
    assert_ne!(page.cursor, p.cursor);
    assert_ne!(page.tab_id, p.tab_id);
    assert_eq!(page.layout_key, p.layout_key);
    (child, page)
}

#[test]
fn detached_drafts_block_space_changes_until_saved_or_discarded() {
    let app = tempdir().unwrap();
    let root = tempdir().unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let p = open(&host, &s, root.path());
    let (child, q) = detach(&host, &s, &p);
    assert!(host.window("view-forged").is_err());
    assert!(child.project_current(&s, &p.cursor).is_err());
    assert!(host.project_current(&s, &q.cursor).is_err());
    child.set_dirty(&s, true).unwrap();
    assert!(host.is_dirty(&child.label));
    assert!(matches!(
        host.change(|store| store.create(&s, "学习")),
        Err(Error::Workspace(WorkspaceError::DraftPending))
    ));
    assert_eq!(host.current().unwrap().session, s);
    child.set_dirty(&s, false).unwrap();
    let next = host.change(|store| store.create(&s, "学习")).unwrap();
    assert!(child.project_current(&next.session, &q.cursor).is_err());
    assert!(child.set_dirty(&s, true).is_err());
    host.destroy_window(&child.label);
    assert!(child.current().is_err());
}

#[test]
fn stale_windows_cannot_overwrite_a_layout_or_confirm_an_obsolete_migration() {
    let app = tempdir().unwrap();
    let root = tempdir().unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let p = open(&host, &s, root.path());
    let project = host
        .project_save(&s, &p.cursor, "年度报告", StorageHint::Project, false)
        .unwrap()
        .project
        .unwrap();
    let (child, q) = detach(&host, &s, &p);
    let layout: Layout =
        serde_json::from_str(include_str!("../../../../tests/layout-v1.json")).unwrap();
    assert_eq!(
        host.layout_save(&s, &p.cursor, 0, &layout)
            .unwrap()
            .revision,
        1
    );
    assert!(matches!(
        child.layout_save(&s, &q.cursor, 0, &layout),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    assert_eq!(
        child.layout_current(&s, &q.cursor).unwrap().layout,
        Some(layout)
    );
    let preview = child.migration_preview(&s, &q.cursor).unwrap();
    let token = host.migration_preview(&s, &p.cursor).unwrap().token;
    let moved = host.migration_apply(&s, &p.cursor, &token).unwrap();
    assert_eq!(moved.storage, StorageHint::Private);
    assert!(matches!(
        child.migration_apply(&s, &q.cursor, &preview.token),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    let fresh = child.navigate(&s, &q.cursor, "refresh", None).unwrap();
    let back = child.migration_preview(&s, &fresh.cursor).unwrap();
    let saved = child
        .migration_apply(&s, &fresh.cursor, &back.token)
        .unwrap();
    assert_eq!(saved.storage, StorageHint::Project);
    assert_eq!(saved.project.unwrap().id, project.id);
}

#[test]
fn restored_files_are_resolved_from_live_entries_and_rules_reload_per_window() {
    let app = tempdir().unwrap();
    let root = tempdir().unwrap();
    let dir = root.path().join("资料");
    fs::create_dir(&dir).unwrap();
    let source = dir.join("草稿.tmp");
    fs::write(&source, b"abc").unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let p = open(&host, &s, root.path());
    let (child, q) = detach(&host, &s, &p);
    let location = vec!["资料".into()];
    assert!(host.restore(&s, &p.cursor, &["..".into()], None).is_err());
    assert!(host.resolve(&s, &p.cursor, &[], "资料/草稿.tmp").is_err());
    let file = host
        .resolve(&s, &p.cursor, &location, "草稿.tmp")
        .unwrap()
        .unwrap();
    let label = host
        .detach(
            &s,
            &p.cursor,
            Some(FileTab {
                size: Some(99),
                ..file
            }),
        )
        .unwrap();
    let info = host.window(&label).unwrap().initial(&s).unwrap().unwrap();
    assert_eq!(info.tab.unwrap().size, Some(3));
    let mut edit =
        serde_json::from_str::<serde_json::Value>(include_str!("../../../../tests/ignore-v1.json"))
            .unwrap()["edit"]
            .take();
    edit["revision"] = host.ignore_current(&s, &p.cursor).unwrap().revision.into();
    edit["scope"] = "global".into();
    edit["allowFile"] = false.into();
    host.ignore_save(&s, &p.cursor, serde_json::from_value(edit).unwrap())
        .unwrap();
    assert!(child.resolve(&s, &q.cursor, &location, "草稿.tmp").is_err());
    let fresh = child.navigate(&s, &q.cursor, "refresh", None).unwrap();
    assert!(child
        .resolve(&s, &fresh.cursor, &location, "草稿.tmp")
        .unwrap()
        .is_none());
    assert_eq!(fs::read(source).unwrap(), b"abc");
    assert_eq!(root.path().read_dir().unwrap().count(), 1);
}

#[test]
fn rule_editor_can_retry_after_reading_another_windows_revision() {
    let app = tempdir().unwrap();
    let root = tempdir().unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let p = open(&host, &s, root.path());
    let (child, q) = detach(&host, &s, &p);
    let edit = |revision: String, value: &str| {
        serde_json::from_value(serde_json::json!({
            "version":1,"scope":"global","revision":revision,
            "rules":[{"kind":"extension","value":value}],"followGit":true,"allowFile":false
        }))
        .unwrap()
    };
    let old = child.ignore_current(&s, &q.cursor).unwrap().revision;
    let first = host.ignore_current(&s, &p.cursor).unwrap().revision;
    host.ignore_save(&s, &p.cursor, edit(first, "tmp")).unwrap();
    assert!(matches!(
        child.ignore_save(&s, &q.cursor, edit(old, "bak")),
        Err(Error::Ignore(IgnoreError::RulesChanged))
    ));
    let reread = child.ignore_current(&s, &q.cursor).unwrap();
    let fresh = child
        .ignore_save(&s, &q.cursor, edit(reread.revision, "bak"))
        .unwrap();
    let view = child.ignore_current(&s, &fresh.cursor).unwrap();
    assert_eq!(
        serde_json::to_value(view).unwrap()["global"][0]["value"],
        "bak"
    );
}

#[test]
fn stale_project_also_blocks_layout_edits_until_refreshed() {
    let app = tempdir().unwrap();
    let root = tempdir().unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let p = open(&host, &s, root.path());
    let (child, q) = detach(&host, &s, &p);
    let layout: Layout =
        serde_json::from_str(include_str!("../../../../tests/layout-v1.json")).unwrap();
    host.project_save(&s, &p.cursor, "记录", StorageHint::Project, false)
        .unwrap();
    assert!(matches!(
        child.layout_save(&s, &q.cursor, 0, &layout),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    let next = child.navigate(&s, &q.cursor, "refresh", None).unwrap();
    assert_eq!(
        child
            .layout_save(&s, &next.cursor, 0, &layout)
            .unwrap()
            .revision,
        1
    );
}

#[test]
#[cfg(target_os = "macos")]
fn previous_identity_never_writes_layout_after_a_new_authorization() {
    let app = tempdir().unwrap();
    let root = tempdir().unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let p = open(&host, &s, root.path());
    let (child, q) = detach(&host, &s, &p);
    let layout: Layout =
        serde_json::from_str(include_str!("../../../../tests/layout-v1.json")).unwrap();
    let created = root.path().metadata().unwrap().created().unwrap();
    fs::File::open(root.path())
        .unwrap()
        .set_modified(created - std::time::Duration::from_secs(86400))
        .unwrap();
    let fresh = open(&host, &s, root.path());
    assert_ne!(fresh.layout_key, q.layout_key);
    assert!(child.layout_save(&s, &q.cursor, 0, &layout).is_err());
    assert!(host
        .project_save(&s, &p.cursor, "旧目录", StorageHint::Project, false)
        .is_err());
    assert!(host
        .layout_current(&s, &fresh.cursor)
        .unwrap()
        .layout
        .is_none());
    assert!(root.path().read_dir().unwrap().next().is_none());
}

#[test]
fn layout_revisions_cross_the_bridge_without_rounding() {
    let revision = 9_007_199_254_740_993;
    let expected = "9007199254740993";
    assert_eq!(
        serde_json::to_value(Revision { revision }).unwrap()["revision"],
        expected
    );
    assert_eq!(
        serde_json::to_value(LayoutView {
            revision,
            layout: None
        })
        .unwrap()["revision"],
        expected
    );
}

#[test]
fn detached_reload_does_not_recreate_a_removed_file_tab() {
    let app = tempdir().unwrap();
    let root = tempdir().unwrap();
    let source = root.path().join("提纲");
    fs::write(&source, b"v1").unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let p = open(&host, &s, root.path());
    let file = host.resolve(&s, &p.cursor, &[], "提纲").unwrap().unwrap();
    let label = host.detach(&s, &p.cursor, Some(file)).unwrap();
    let child = host.window(&label).unwrap();
    let cursor = child.initial(&s).unwrap().unwrap().page.cursor.clone();
    fs::write(&source, b"new").unwrap();
    assert_eq!(
        child.initial(&s).unwrap().unwrap().tab.unwrap().size,
        Some(3)
    );
    fs::remove_file(source).unwrap();
    child.navigate(&s, &cursor, "refresh", None).unwrap();
    assert!(child.initial(&s).unwrap().unwrap().tab.is_none());
}

#[test]
fn opening_stale_detached_views_refreshes_the_directory_before_resolving_files() {
    let app = tempdir().unwrap();
    let root = tempdir().unwrap();
    fs::write(root.path().join("草稿.tmp"), b"data").unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let p = open(&host, &s, root.path());
    let file = host
        .resolve(&s, &p.cursor, &[], "草稿.tmp")
        .unwrap()
        .unwrap();
    let child = host
        .window(&host.detach(&s, &p.cursor, Some(file)).unwrap())
        .unwrap();
    let directory = host
        .window(&host.detach(&s, &p.cursor, None).unwrap())
        .unwrap();
    host.project_save(&s, &p.cursor, "主题", StorageHint::Project, false)
        .unwrap();
    let first = child.initial(&s).unwrap().unwrap();
    assert_eq!(first.tab.unwrap().size, Some(4));
    assert_eq!(
        child.initial(&s).unwrap().unwrap().page.cursor,
        first.page.cursor
    );
    let revision = host.ignore_current(&s, &p.cursor).unwrap().revision;
    let edit = serde_json::from_value(serde_json::json!({
        "version":1,"scope":"global","revision":revision,
        "rules":[{"kind":"extension","value":"tmp"}],"followGit":true,"allowFile":false
    }))
    .unwrap();
    host.ignore_save(&s, &p.cursor, edit).unwrap();
    for view in [child, directory] {
        let next = view.initial(&s).unwrap().unwrap();
        assert!(next.page.entries.is_empty());
        assert!(next.tab.is_none());
        assert!(view.migration_preview(&s, &next.page.cursor).is_ok());
    }
}

#[test]
fn git_migration_revokes_old_rule_edits_even_when_private_rules_have_not_changed() {
    let app = tempdir().unwrap();
    let root = tempdir().unwrap();
    fs::create_dir_all(root.path().join(".git/refs/heads")).unwrap();
    fs::create_dir_all(root.path().join(".git/objects")).unwrap();
    fs::write(root.path().join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let p = open(&host, &s, root.path());
    host.project_save(&s, &p.cursor, "主题", StorageHint::Private, false)
        .unwrap();
    let (child, q) = detach(&host, &s, &p);
    let edit = |revision: String| {
        serde_json::from_value(serde_json::json!({
            "version":1,"scope":"project","revision":revision,
            "rules":[{"kind":"extension","value":"tmp"}],"followGit":true,"allowFile":false
        }))
        .unwrap()
    };
    let old = child.ignore_current(&s, &q.cursor).unwrap().revision;
    for _ in 0..2 {
        let token = host.migration_preview(&s, &p.cursor).unwrap().token;
        host.migration_apply(&s, &p.cursor, &token).unwrap();
        assert!(matches!(
            child.ignore_save(&s, &q.cursor, edit(old.clone())),
            Err(Error::Ignore(IgnoreError::RulesChanged))
        ));
    }
    let next = child.ignore_current(&s, &q.cursor).unwrap().revision;
    assert_ne!(old, next);
    child.ignore_save(&s, &q.cursor, edit(next)).unwrap();
    assert!(!root.path().join(".folderweaveignore").exists());
}
