use crate::{
    browser::{Browser, StorageHint},
    project::ProjectError,
    workspace::WorkspaceStore,
};
use serde_json::json;
use std::fs;
use tempfile::tempdir;

#[test]
fn overview_budget_refusal_does_not_discard_existing_canvases_or_advance_revision() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let s = store.current().unwrap().session;
    let (b, page) = Browser::open(root.path()).unwrap();
    let c = page.cursor.as_str();
    let tabs = [(&b, c, "资料")];
    let scope = store.project_scope(&s).unwrap();
    scope
        .save(&b, c, "资料", StorageHint::Project, false)
        .unwrap();
    let path = root.path().join(".folderweave/project.db");
    let name = "🌱".repeat(80);
    let initial = scope.organization_current(c, &tabs).unwrap();
    scope
        .create_canvas(c, &tabs, &initial.owner_revision, &name)
        .unwrap();
    // 合成接近 v1 上限的合法项目，最后一页剩余空间由 SQLite 的行编码决定。
    let mut db = rusqlite::Connection::open(&path).unwrap();
    let page_size = db
        .pragma_query_value(None, "page_size", |r| r.get::<_, usize>(0))
        .unwrap();
    let tx = db.transaction().unwrap();
    for _ in 0..180 {
        tx.execute(
            "INSERT INTO canvases_v1 VALUES (?1,?2)",
            [uuid::Uuid::new_v4().to_string(), name.clone()],
        )
        .unwrap();
        if tx
            .pragma_query_value(None, "page_count", |r| r.get::<_, usize>(0))
            .unwrap()
            * page_size
            == 64 * 1024
        {
            break;
        }
    }
    tx.commit().unwrap();
    drop(db);
    for _ in 0..16 {
        let (before, owner) = store.overview(&s, c, &tabs, None).unwrap();
        let content = fs::read(&path).unwrap();
        if let Err(err) = scope.create_canvas(c, &tabs, &owner.owner_revision, &name) {
            assert_eq!(json!(err), json!({"code":"CANVAS_LIMIT"}));
            assert_eq!(fs::read(&path).unwrap(), content);
            let (after, _) = store.overview(&s, c, &tabs, None).unwrap();
            assert_eq!(after.revision, before.revision);
            assert_eq!(after.canvases, before.canvases);
            return;
        }
    }
    panic!("未拒绝超出 v1 管理库容量的创建");
}

#[test]
fn overview_corrupt_canvas_identity_blocks_all_edits_and_keeps_the_database() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let s = store.current().unwrap().session;
    let (b, page) = Browser::open(root.path()).unwrap();
    let c = page.cursor.as_str();
    let tabs = [(&b, c, "资料")];
    let scope = store.project_scope(&s).unwrap();
    scope
        .save(&b, c, "资料", StorageHint::Project, false)
        .unwrap();
    let initial = scope.organization_current(c, &tabs).unwrap();
    scope
        .create_canvas(c, &tabs, &initial.owner_revision, "初稿")
        .unwrap();
    let (saved, owner) = store.overview(&s, c, &tabs, None).unwrap();
    for _ in 0..2 {
        let plan = scope.migration_preview(&b, c).unwrap();
        scope.migration_apply(&b, c, &plan.token).unwrap();
        assert_eq!(
            store.overview(&s, c, &tabs, None).unwrap().0.canvases,
            saved.canvases
        );
    }
    let path = root.path().join(".folderweave/project.db");
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute("INSERT INTO canvases_v1 SELECT * FROM canvases_v1", [])
        .unwrap();
    let content = fs::read(&path).unwrap();
    assert!(matches!(
        store.overview(&s, c, &tabs, None),
        Err(ProjectError::InvalidProject)
    ));
    assert_eq!(
        scope.create_canvas(c, &tabs, &owner.owner_revision, "新图"),
        Err(ProjectError::InvalidProject)
    );
    assert_eq!(fs::read(&path).unwrap(), content);
}
