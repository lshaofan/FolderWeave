use super::*;
use std::fs;
use tempfile::tempdir;

fn open(h: &Desktop, s: &str, path: &Path) -> Page {
    h.selected(s, h.begin(s).unwrap(), Some(path))
        .unwrap()
        .unwrap()
}

fn copy_project(source: &Path, dest: &Path) {
    fs::create_dir(dest.join(".folderweave")).unwrap();
    for file in ["project.json", "project.db"] {
        let name = Path::new(".folderweave").join(file);
        fs::copy(source.join(&name), dest.join(&name)).unwrap();
    }
}

#[test]
fn copy_detected_after_restart_before_first_index_or_write() {
    let app = tempdir().unwrap();
    let original = tempdir().unwrap();
    let copy = tempdir().unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let a = open(&host, &s, original.path());
    host.project_save(&s, &a.cursor, "项目", StorageHint::Project, false)
        .unwrap();
    drop(host);
    copy_project(original.path(), copy.path());
    fs::write(copy.path().join("副本特有.txt"), "样例").unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let b = open(&host, &s, copy.path());
    assert_eq!(serde_json::to_value(&b).unwrap()["identity"], "pending");
    assert_eq!(
        host.search_read(&s, "no-copy", "副本特有").unwrap().total,
        0
    );
    assert!(!host.overview_current(&s, &b.cursor).unwrap().can_create);
}

#[test]
fn read_only_copy_is_bound_to_one_tab_without_reusable_grants() {
    use weave_app::first_save::IdentityAction;
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../../../../tests/identity-v1.json")).unwrap();
    assert_eq!(
        serde_json::json!([
            IdentityAction::Fork,
            IdentityAction::Relocate,
            IdentityAction::ReadOnly
        ]),
        fixture["choices"]
    );
    let app = tempdir().unwrap();
    let original = tempdir().unwrap();
    let copy = tempdir().unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let a = open(&host, &s, original.path());
    host.project_save(&s, &a.cursor, "项目", StorageHint::Project, false)
        .unwrap();
    copy_project(original.path(), copy.path());
    fs::write(copy.path().join("临时.txt"), "私有").unwrap();
    let b = open(&host, &s, copy.path());
    let preview = host.identity_preview(&s, &b.cursor).unwrap();
    assert!(!preview.can_relocate);
    assert!(host
        .identity_apply(&s, &a.cursor, &preview.token, IdentityAction::ReadOnly)
        .is_err());
    assert!(host
        .identity_apply(&s, &b.cursor, "old", IdentityAction::ReadOnly)
        .is_err());
    let read = host
        .identity_apply(&s, &b.cursor, &preview.token, IdentityAction::ReadOnly)
        .unwrap();
    assert_ne!(read.cursor, b.cursor);
    assert_eq!(serde_json::to_value(&read).unwrap()["identity"], "readOnly");
    assert!(host
        .identity_apply(&s, &b.cursor, &preview.token, IdentityAction::ReadOnly)
        .is_err());
    assert!(host
        .inbox_sources(&s, &read.tab_id, "临时.txt", "file")
        .is_err());
    assert!(host.detach(&s, &read.cursor, None).is_err());
    assert!(host.sharing_acquire(&s, &read.cursor, "test").is_err());
    assert!(host.catalog(&s, &read.cursor, None).unwrap().is_some());
    let view = host.overview_current(&s, &read.cursor).unwrap();
    assert!(!view.can_create);
    let edit = serde_json::from_value(
        serde_json::json!({"version":1,"revision":view.revision,"kind":"select","view":"tree"}),
    )
    .unwrap();
    host.overview_update(&s, &read.cursor, edit).unwrap();
    host.close_tab(&s, Some(&read.cursor)).unwrap();
    let reopened = open(&host, &s, copy.path());
    assert!(host
        .overview_current(&s, &reopened.cursor)
        .unwrap()
        .remembered
        .is_none());
    assert_eq!(
        serde_json::to_value(&reopened).unwrap()["identity"],
        "pending"
    );
}

#[test]
fn explicit_read_only_does_not_lock_the_original_in_same_or_other_window() {
    use weave_app::first_save::IdentityAction;
    for detached in [false, true] {
        let app = tempdir().unwrap();
        let original = tempdir().unwrap();
        let copied = tempdir().unwrap();
        let host = Desktop::new(app.path().into());
        let s = host.current().unwrap().session;
        let source = open(&host, &s, original.path());
        host.project_save(&s, &source.cursor, "原项目", StorageHint::Project, false)
            .unwrap();
        copy_project(original.path(), copied.path());
        let window = if detached {
            host.window(&host.detach(&s, &source.cursor, None).unwrap())
                .unwrap()
        } else {
            host.clone()
        };
        let duplicate = open(&window, &s, copied.path());
        assert!(
            !host
                .overview_current(&s, &source.cursor)
                .unwrap()
                .can_create
        );
        let plan = window.identity_preview(&s, &duplicate.cursor).unwrap();
        let readonly = window
            .identity_apply(&s, &duplicate.cursor, &plan.token, IdentityAction::ReadOnly)
            .unwrap();
        let original_view = host.overview_current(&s, &source.cursor).unwrap();
        assert!(original_view.can_create, "detached={detached}");
        host.overview_create(
            &s,
            &source.cursor,
            &original_view.revision,
            "只在原项目",
            None,
        )
        .unwrap();
        let copy_view = window.overview_current(&s, &readonly.cursor).unwrap();
        assert!(copy_view.canvases.is_empty() && !copy_view.can_create);
    }
}

#[test]
fn losing_copy_storage_never_turns_the_read_only_tab_into_a_new_project() {
    let app = tempdir().unwrap();
    let original = tempdir().unwrap();
    let copied = tempdir().unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let source = open(&host, &s, original.path());
    host.project_save(&s, &source.cursor, "原项目", StorageHint::Project, false)
        .unwrap();
    copy_project(original.path(), copied.path());
    let duplicate = open(&host, &s, copied.path());
    let plan = host.identity_preview(&s, &duplicate.cursor).unwrap();
    let read = host
        .identity_apply(
            &s,
            &duplicate.cursor,
            &plan.token,
            weave_app::first_save::IdentityAction::ReadOnly,
        )
        .unwrap();
    let meta = copied.path().join(".folderweave");
    fs::rename(&meta, copied.path().join("parked")).unwrap();
    assert!(matches!(
        host.project_save(&s, &read.cursor, "禁止", StorageHint::Project, false),
        Err(Error::Project(ProjectError::ReadOnly))
    ));
    assert!(host.catalog(&s, &read.cursor, None).is_err());
    assert!(host.navigate(&s, &read.cursor, "refresh", None).is_err());
    assert!(!meta.exists());
}

#[test]
fn restoring_a_layout_retires_the_previous_cursor_scan() {
    let app = tempdir().unwrap();
    let folder = tempdir().unwrap();
    fs::create_dir(folder.path().join("资料")).unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let p = open(&host, &s, folder.path());
    host.catalog(&s, &p.cursor, None).unwrap().unwrap();
    let tasks = |page: &Page| {
        serde_json::to_value(host.tasks_list(&s, Some(&page.cursor)).unwrap()).unwrap()["tasks"]
            .clone()
    };
    assert_ne!(tasks(&p), serde_json::json!([]));
    let restored = host.restore(&s, &p.cursor, &["资料".into()], None).unwrap();
    assert_ne!(p.cursor, restored.cursor);
    assert_eq!(tasks(&restored), serde_json::json!([]));
}

#[test]
fn dual_storage_can_open_for_explicit_migration_diagnosis() {
    let app = tempdir().unwrap();
    let folder = tempdir().unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let p = open(&host, &s, folder.path());
    host.project_save(&s, &p.cursor, "原项目", StorageHint::Project, false)
        .unwrap();
    let snapshot = tempdir().unwrap();
    copy_project(folder.path(), snapshot.path());
    let token = host.migration_preview(&s, &p.cursor).unwrap().token;
    host.migration_apply(&s, &p.cursor, &token).unwrap();
    host.close_tab(&s, Some(&p.cursor)).unwrap();
    copy_project(snapshot.path(), folder.path());
    let p = open(&host, &s, folder.path());
    assert!(matches!(
        host.migration_preview(&s, &p.cursor),
        Err(Error::Project(ProjectError::StorageChanged))
    ));
}

#[test]
fn quit_requires_the_prompted_window_and_all_drafts_to_be_safe() {
    let app = tempdir().unwrap();
    let folder = tempdir().unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let p = open(&host, &s, folder.path());
    let child = host
        .window(&host.detach(&s, &p.cursor, None).unwrap())
        .unwrap();
    let token = host.prompt_quit(&host.label).unwrap();
    assert!(child.confirm_quit(&s, token).is_err());
    child.set_dirty(&s, true).unwrap();
    assert!(matches!(
        host.confirm_quit(&s, token),
        Err(Error::Workspace(WorkspaceError::DraftPending))
    ));
    child.set_dirty(&s, false).unwrap();
    let fresh = host.prompt_quit(&host.label).unwrap();
    assert!(host.confirm_quit(&s, token).is_err());
    host.confirm_quit(&s, fresh).unwrap();
    assert!(host.confirm_quit(&s, fresh).is_err());
}

#[test]
fn a_folder_that_becomes_a_copy_cannot_reuse_prior_authority_or_escape_by_reselecting() {
    let app = tempdir().unwrap();
    let original = tempdir().unwrap();
    let copied = tempdir().unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let source = open(&host, &s, original.path());
    host.project_save(&s, &source.cursor, "原项目", StorageHint::Project, false)
        .unwrap();
    fs::write(copied.path().join("副本特有.txt"), "合成暗号").unwrap();
    let previous = open(&host, &s, copied.path());
    let before = host.search_read(&s, "before", "合成暗号").unwrap();
    assert_eq!(before.total, 0);
    let grant = |revision: &str| {
        host.search_control(&s,serde_json::from_value(serde_json::json!({
        "revision":revision,"action":"text","cursor":previous.cursor,"scope":"current","types":["txt"]
    })).unwrap())
    };
    grant(&before.revision).unwrap();
    let allowed = host.search_read(&s, "allowed", "合成暗号").unwrap();
    assert_eq!(allowed.total, 1);
    let inflight = host.begin_search(&s, "started-before-copy").unwrap();
    copy_project(original.path(), copied.path());
    assert!(inflight.run("合成暗号", None).is_err());
    assert!(host.search_read(&s, "after", "副本特有").is_err());
    assert!(grant(&allowed.revision).is_err());
    assert!(host.detach(&s, &previous.cursor, None).is_err());
    assert!(host.catalog(&s, &previous.cursor, None).is_err());
    let pending = host
        .navigate(&s, &previous.cursor, "refresh", None)
        .unwrap();
    let plan = host.identity_preview(&s, &pending.cursor).unwrap();
    assert_eq!(
        host.search_read(&s, "pending", "合成暗号").unwrap().total,
        0
    );
    let read = host
        .identity_apply(
            &s,
            &pending.cursor,
            &plan.token,
            weave_app::first_save::IdentityAction::ReadOnly,
        )
        .unwrap();
    fs::rename(
        copied.path().join(".folderweave"),
        copied.path().join("parked"),
    )
    .unwrap();
    assert!(host
        .selected(&s, host.begin(&s).unwrap(), Some(copied.path()))
        .is_err());
    assert!(host
        .project_save(&s, &read.cursor, "禁止", StorageHint::Project, false)
        .is_err());
}

#[test]
fn refreshing_a_new_copy_from_a_subfolder_returns_to_the_authorized_root() {
    let app = tempdir().unwrap();
    let original = tempdir().unwrap();
    let copied = tempdir().unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let source = open(&host, &s, original.path());
    host.project_save(&s, &source.cursor, "原项目", StorageHint::Project, false)
        .unwrap();
    fs::create_dir(copied.path().join("资料")).unwrap();
    let page = open(&host, &s, copied.path());
    let sub = host
        .restore(&s, &page.cursor, &["资料".into()], None)
        .unwrap();
    copy_project(original.path(), copied.path());
    let pending = host.navigate(&s, &sub.cursor, "refresh", None).unwrap();
    assert_eq!(pending.breadcrumbs.len(), 1);
    assert!(host.identity_preview(&s, &pending.cursor).is_ok());
}
