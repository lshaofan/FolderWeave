use crate::{browser::Browser, workspace::WorkspaceStore};
use serde_json::{json, Value};
use std::fs;
use tempfile::tempdir;

fn draft(revision: &str) -> Value {
    let mut request: Value =
        serde_json::from_str(include_str!("../../../../tests/organization-v1.json")).unwrap();
    request["revision"] = json!(revision);
    request
}

#[test]
fn create_reopen_and_migrate_organization_with_initial_topic() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let session = store.current().unwrap().session;
    let scope = store.project_scope(&session).unwrap();
    let (browser, page) = Browser::open(root.path()).unwrap();
    let cursor = page.cursor.as_str();
    let tabs = [(&browser, cursor, "项目")];
    let initial = scope.organization_current(cursor, &tabs).unwrap();
    assert!(initial.project_id.is_none());
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
    let request = draft(&initial.revision);
    let saved = scope
        .organization_save(
            cursor,
            &tabs,
            serde_json::from_value(request.clone()).unwrap(),
        )
        .unwrap();
    assert!(saved.project_id.is_some());
    assert_eq!(json!(saved.details), request["details"]);
    let (reopened, page) = Browser::open(root.path()).unwrap();
    for _ in 0..2 {
        let plan = scope.migration_preview(&reopened, &page.cursor).unwrap();
        let view = scope
            .migration_apply(&reopened, &page.cursor, &plan.token)
            .unwrap();
        assert_eq!(view.project.unwrap().topic, "江湾设计");
        let current = scope
            .organization_current(&page.cursor, &[(&reopened, &page.cursor, "项目")])
            .unwrap();
        assert_eq!(saved.project_id, current.project_id);
        assert_eq!(json!(current.details), request["details"]);
    }
}

#[test]
fn six_states_leave_business_phase_independent_and_reject_stale_drafts() {
    use crate::{browser::StorageHint, project::ProjectError};
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let session = store.current().unwrap().session;
    let scope = store.project_scope(&session).unwrap();
    let (browser, page) = Browser::open(root.path()).unwrap();
    let cursor = page.cursor.as_str();
    let tabs = [(&browser, cursor, "项目")];
    let topic = scope
        .save(&browser, cursor, "旧主题", StorageHint::Project, false)
        .unwrap()
        .project
        .unwrap();
    let mut current = scope.organization_current(cursor, &tabs).unwrap();
    for status in [
        "notStarted",
        "inProgress",
        "paused",
        "completed",
        "cancelled",
        "archived",
    ] {
        let mut request = draft(&current.revision);
        request["details"]["status"] = json!(status);
        current = scope
            .organization_save(
                cursor,
                &tabs,
                serde_json::from_value(request.clone()).unwrap(),
            )
            .unwrap();
        assert_eq!(json!(current.details), request["details"]);
        assert_eq!(
            scope
                .organization_save(cursor, &tabs, serde_json::from_value(request).unwrap())
                .unwrap_err(),
            ProjectError::StorageChanged
        );
        assert_eq!(
            scope
                .current(&browser.project_root(cursor).unwrap())
                .unwrap()
                .project
                .as_ref(),
            Some(&topic)
        );
    }
}

#[test]
fn remap_keeps_link_identity_and_never_initializes_secondary_roots() {
    use crate::project::ProjectError;
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let one = tempdir().unwrap();
    let two = tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let session = store.current().unwrap().session;
    let scope = store.project_scope(&session).unwrap();
    let (a, _) = Browser::open(root.path()).unwrap();
    let (b, _) = Browser::open(one.path()).unwrap();
    let (c, _) = Browser::open(two.path()).unwrap();
    let tabs = [
        (&a, a.cursor(), "主"),
        (&b, b.cursor(), "资料"),
        (&c, c.cursor(), "新位置"),
    ];
    let mut req = draft(
        &scope
            .organization_current(a.cursor(), &tabs)
            .unwrap()
            .revision,
    );
    req["roots"] = json!([{"id":null,"cursor":b.cursor()},{"id":null,"cursor":b.cursor()}]);
    let save =
        |v: Value| scope.organization_save(a.cursor(), &tabs, serde_json::from_value(v).unwrap());
    assert_eq!(save(req.clone()).unwrap_err(), ProjectError::DuplicateRoot);
    assert!(!root.path().join(".folderweave").exists());
    req["roots"] = json!([{"id":null,"cursor":b.cursor()}]);
    let saved = save(req).unwrap();
    let id = saved.roots[0].id.clone();
    let offline = scope.organization_current(a.cursor(), &tabs[..1]).unwrap();
    assert_eq!(offline.roots[0].cursor, None);
    let mut req = draft(&saved.revision);
    req["roots"] = json!([{"id":id,"cursor":c.cursor()}]);
    let remapped = save(req).unwrap();
    assert_eq!(remapped.roots[0].id, id);
    assert_eq!(remapped.roots[0].label, "新位置");
    for dir in [one, two] {
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}

#[test]
fn rejects_ancestor_cycle_and_detaches_without_reidentifying_or_moving() {
    use crate::project::ProjectError;
    let home = tempdir().unwrap();
    let roots = [tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap()];
    for dir in &roots {
        fs::write(dir.path().join("原件"), b"original").unwrap();
    }
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let session = store.current().unwrap().session;
    let scope = store.project_scope(&session).unwrap();
    let browsers = roots
        .each_ref()
        .map(|dir| Browser::open(dir.path()).unwrap().0);
    let tabs = browsers
        .each_ref()
        .map(|browser| (browser, browser.cursor(), "目录"));
    let save = |index: usize, parent: Option<&String>| {
        let cursor = tabs[index].1;
        let mut req = draft(&scope.organization_current(cursor, &tabs)?.revision);
        req["parentId"] = json!(parent);
        scope.organization_save(cursor, &tabs, serde_json::from_value(req).unwrap())
    };
    let grand = save(0, None).unwrap().project_id.unwrap();
    let parent = save(1, Some(&grand)).unwrap().project_id.unwrap();
    let child = save(2, Some(&parent)).unwrap().project_id.unwrap();
    assert_eq!(
        save(0, Some(&child)).unwrap_err(),
        ProjectError::ProjectCycle
    );
    let detached = save(1, None).unwrap();
    assert_eq!(detached.parent_id, None);
    assert_eq!(detached.project_id.as_ref(), Some(&parent));
    assert_eq!(
        scope
            .organization_current(tabs[2].1, &tabs)
            .unwrap()
            .parent_id,
        Some(parent)
    );
    for dir in &roots {
        assert_eq!(fs::read(dir.path().join("原件")).unwrap(), b"original");
    }
}

#[test]
fn duplicate_project_identity_is_not_writable() {
    let home = tempdir().unwrap();
    let source = tempdir().unwrap();
    let copy = tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let session = store.current().unwrap().session;
    let scope = store.project_scope(&session).unwrap();
    let (a, _) = Browser::open(source.path()).unwrap();
    let single = [(&a, a.cursor(), "主")];
    let view = scope.organization_current(a.cursor(), &single).unwrap();
    scope
        .organization_save(
            a.cursor(),
            &single,
            serde_json::from_value(draft(&view.revision)).unwrap(),
        )
        .unwrap();
    fs::create_dir(copy.path().join(".folderweave")).unwrap();
    for name in [".folderweave/project.json", ".folderweave/project.db"] {
        fs::copy(source.path().join(name), copy.path().join(name)).unwrap();
    }
    let (b, _) = Browser::open(copy.path()).unwrap();
    let tabs = [(&a, a.cursor(), "主"), (&b, b.cursor(), "副本")];
    let view = scope.organization_current(a.cursor(), &tabs).unwrap();
    assert!(!view.can_save);
    assert!(scope
        .organization_save(
            a.cursor(),
            &tabs,
            serde_json::from_value(draft(&view.revision)).unwrap()
        )
        .is_err());
}

#[test]
fn private_git_project_rejects_invalid_changes_and_read_only_writes() {
    use crate::{browser::StorageHint, project::ProjectError, workspace::AccessMode};
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let git = root.path().join(".git");
    fs::create_dir(&git).unwrap();
    fs::write(git.join("config"), b"[core]\n").unwrap();
    let before = fs::metadata(git.join("config"))
        .unwrap()
        .modified()
        .unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let session = store.current().unwrap().session;
    let scope = store.project_scope(&session).unwrap();
    let (browser, _) = Browser::open(root.path()).unwrap();
    let cursor = browser.cursor();
    let tabs = [(&browser, cursor, "代码")];
    let initial = scope.organization_current(cursor, &tabs).unwrap();
    assert_eq!(initial.storage, StorageHint::Private);
    let save = |request: Value| {
        scope.organization_save(cursor, &tabs, serde_json::from_value(request).unwrap())
    };
    let saved = save(draft(&initial.revision)).unwrap();
    let mut valid = draft(&saved.revision);
    valid["details"]["name"] = json!("仅更新项目名称");
    let edited = save(valid).unwrap();
    for (path, value, expected) in [
        (
            "/details/stages/1/name",
            json!("设计"),
            ProjectError::InvalidOrganization,
        ),
        (
            "/details/stage",
            json!("未定义阶段"),
            ProjectError::InvalidOrganization,
        ),
        (
            "/details/stages/0/color",
            json!("red"),
            ProjectError::InvalidOrganization,
        ),
        ("/version", json!(2), ProjectError::NewerFormat),
        (
            "/parentId",
            json!("40a79ad2-a715-4707-ac47-dd2af94a0d53"),
            ProjectError::MissingAncestor,
        ),
    ] {
        let mut invalid = draft(&edited.revision);
        *invalid.pointer_mut(path).unwrap() = value;
        assert_eq!(save(invalid).unwrap_err(), expected);
    }
    let session = store
        .set_mode(&session, AccessMode::ReadOnly)
        .unwrap()
        .session;
    let scope = store.project_scope(&session).unwrap();
    let current = scope.organization_current(cursor, &tabs).unwrap();
    assert!(!current.can_save);
    assert_eq!(current.details.name, "仅更新项目名称");
    assert_eq!(
        scope
            .organization_save(
                cursor,
                &tabs,
                serde_json::from_value(draft(&current.revision)).unwrap()
            )
            .unwrap_err(),
        ProjectError::ReadOnly
    );
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    assert_eq!(fs::read_dir(&git).unwrap().count(), 1);
    assert_eq!(fs::read(git.join("config")).unwrap(), b"[core]\n");
    assert_eq!(
        fs::metadata(git.join("config"))
            .unwrap()
            .modified()
            .unwrap(),
        before
    );
}

#[test]
fn identical_database_replacement_expires_the_organization_editor() {
    use crate::project::ProjectError;
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let session = store.current().unwrap().session;
    let scope = store.project_scope(&session).unwrap();
    let (a, _) = Browser::open(root.path()).unwrap();
    let tabs = [(&a, a.cursor(), "主")];
    let view = scope.organization_current(a.cursor(), &tabs).unwrap();
    let save = |rev: &str| {
        scope.organization_save(
            a.cursor(),
            &tabs,
            serde_json::from_value(draft(rev)).unwrap(),
        )
    };
    let saved = save(&view.revision).unwrap();
    let db = root.path().join(".folderweave/project.db");
    let bytes = fs::read(&db).unwrap();
    fs::rename(&db, root.path().join("旧库")).unwrap();
    fs::write(&db, &bytes).unwrap();
    assert_eq!(
        save(&saved.revision).unwrap_err(),
        ProjectError::StorageChanged
    );
    assert_eq!(fs::read(&db).unwrap(), bytes);
}
