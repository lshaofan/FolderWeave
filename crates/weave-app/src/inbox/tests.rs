use super::*;

#[test]
fn inbox_abandoned_transaction_does_not_consume_pending_items_or_revision() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = WorkspaceStore::open(dir.path()).unwrap();
    let s = store.current().unwrap().session;
    let mut first = store.inbox(&s).unwrap();
    first
        .capture(CaptureFormat::Text, "合成资料".into())
        .unwrap();
    first.save(&mut store, &s).unwrap();
    let mut next = store.inbox(&s).unwrap();
    let id = first.view(vec![]).items.remove(0).id;
    next.transition(std::slice::from_ref(&id), State::Classified, None)
        .unwrap();
    drop(next.prepare(&mut store, &s).unwrap());
    drop(store);
    let mut store = WorkspaceStore::open(dir.path()).unwrap();
    let s = store.current().unwrap().session;
    let stale = store.inbox(&s).unwrap();
    let mut saved = store.inbox(&s).unwrap();
    saved.check("1").unwrap();
    saved
        .transition(std::slice::from_ref(&id), State::Ignored, None)
        .unwrap();
    saved.save(&mut store, &s).unwrap();
    assert!(matches!(
        stale.save(&mut store, &s),
        Err(Error::StaleRevision)
    ));
    let result = store.inbox(&s).unwrap().view(vec![]);
    assert_eq!(result.revision, "2");
    assert_eq!(result.items[0].state, State::Ignored);
}

#[test]
fn inbox_unknown_schema_or_corrupt_capture_never_overwrites_saved_items() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = WorkspaceStore::open(dir.path()).unwrap();
    let s = store.current().unwrap().session;
    let mut inbox = store.inbox(&s).unwrap();
    inbox.capture(CaptureFormat::Code, "x=1".into()).unwrap();
    inbox.save(&mut store, &s).unwrap();
    let saved = store.inbox(&s).unwrap();
    store
        .db
        .execute("ALTER TABLE inbox_v1 ADD COLUMN future TEXT", [])
        .unwrap();
    assert!(matches!(store.inbox(&s), Err(Error::NewerFormat)));
    assert!(matches!(
        saved.save(&mut store, &s),
        Err(Error::NewerFormat)
    ));
    store
        .db
        .execute("ALTER TABLE inbox_v1 DROP COLUMN future", [])
        .unwrap();
    let v = store.inbox(&s).unwrap().view(vec![]);
    assert_eq!(v.revision, "1");
    let damaged=serde_json::to_vec(&serde_json::json!([{"id":v.items[0].id,"format":"file","state":"pending","content":"../outside"}])).unwrap();
    store
        .db
        .execute("UPDATE inbox_v1 SET payload=?1", [damaged])
        .unwrap();
    assert!(matches!(store.inbox(&s), Err(Error::StorageError)));
}

#[test]
fn inbox_cannot_publish_a_draft_from_an_expired_session_after_switching_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = WorkspaceStore::open(dir.path()).unwrap();
    let initial = store.current().unwrap();
    let mut draft = store.inbox(&initial.session).unwrap();
    draft
        .capture(CaptureFormat::Text, "未确认的旧内容".into())
        .unwrap();
    let other = store.create(&initial.session, "另一个空间").unwrap();
    let back = store.switch(&other.session, &initial.active_id).unwrap();
    assert!(matches!(
        draft.save(&mut store, &back.session),
        Err(Error::StaleSession)
    ));
    assert!(store
        .inbox(&back.session)
        .unwrap()
        .view(vec![])
        .items
        .is_empty());
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn inbox_commit_failure_after_project_publish_reopens_pending_and_replays_without_duplicates() {
    use crate::browser::{Browser, StorageHint};
    use crate::project::ProjectError;
    let home = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let database = project.path().join(".folderweave").join("project.db");
    let (ids, canvas, parent, old_revision, published) = {
        let mut store = WorkspaceStore::open(home.path()).unwrap();
        let s = store.current().unwrap().session;
        let scope = store.project_scope(&s).unwrap();
        let (browser, page) = Browser::open(project.path()).unwrap();
        let cursor = page.cursor.as_str();
        let tabs = [(&browser, cursor, "合成项目")];
        scope
            .save(&browser, cursor, "合成项目", StorageHint::Project, false)
            .unwrap();
        let owner = scope.organization_current(cursor, &tabs).unwrap();
        scope
            .create_canvas(cursor, &tabs, &owner.owner_revision, "收集图")
            .unwrap();
        let canvas = store
            .overview(&s, cursor, &tabs, None)
            .unwrap()
            .0
            .canvases
            .remove(0)
            .id;
        let page = scope.graph_page(cursor, &tabs, &canvas).unwrap();
        page.save(
            &scope,
            &tabs,
            cursor,
            &page.render(&[]).0.revision,
            GraphEdit::Branch {
                label: "合成主题".into(),
                parent: None,
            },
            None,
        )
        .unwrap();
        let page = scope.graph_page(cursor, &tabs, &canvas).unwrap();
        let graph = page.render(&[]).0;
        let parent = graph.nodes[0].id.clone();
        let mut inbox = store.inbox(&s).unwrap();
        inbox
            .capture(CaptureFormat::Text, "合成文字".into())
            .unwrap();
        inbox
            .capture(CaptureFormat::Code, "let n = 1;".into())
            .unwrap();
        inbox.save(&mut store, &s).unwrap();
        let ids = inbox
            .view(vec![])
            .items
            .into_iter()
            .map(|i| i.id)
            .collect::<Vec<_>>();

        // 仅本连接的故障装置，UPDATE 能执行，SQLite 真正提交时才遇到延迟约束。
        store.db.execute_batch("PRAGMA foreign_keys=ON;
            CREATE TEMP TABLE expected(id INTEGER PRIMARY KEY);
            CREATE TEMP TABLE deferred_failure(id INTEGER REFERENCES expected(id) DEFERRABLE INITIALLY DEFERRED);
            CREATE TEMP TRIGGER fail_commit AFTER UPDATE ON main.inbox_v1
            BEGIN INSERT INTO deferred_failure VALUES(1); END;").unwrap();
        let old = store.inbox(&s).unwrap();
        let batch = old.batch(&ids).unwrap();
        let mut next = store.inbox(&s).unwrap();
        next.transition(&ids, State::Classified, None).unwrap();
        let pending = next.prepare(&mut store, &s).unwrap();
        page.save_inbox(
            &scope,
            &tabs,
            cursor,
            &graph.revision,
            Some(parent.clone()),
            &batch,
            &[],
        )
        .unwrap();
        let published = std::fs::read(&database).unwrap();
        assert_eq!(pending.commit(), Err(Error::StorageError));
        assert_eq!(
            scope
                .graph_page(cursor, &tabs, &canvas)
                .unwrap()
                .render(&[])
                .0
                .nodes
                .len(),
            3
        );
        (ids, canvas, parent, graph.revision, published)
    };
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let s = store.current().unwrap().session;
    let scope = store.project_scope(&s).unwrap();
    let (browser, page) = Browser::open(project.path()).unwrap();
    let cursor = page.cursor.as_str();
    let tabs = [(&browser, cursor, "合成项目")];
    let pending = store.inbox(&s).unwrap().view(vec![]);
    assert_eq!(pending.revision, "1");
    assert!(pending.items.iter().all(|e| e.state == State::Pending));
    let page = scope.graph_page(cursor, &tabs, &canvas).unwrap();
    let graph = page.render(&[]).0;
    let old = store.inbox(&s).unwrap();
    let batch = old.batch(&ids).unwrap();
    for (revision, topic) in [
        (&old_revision, Some(parent.clone())),
        (&graph.revision, None),
    ] {
        assert_eq!(
            page.save_inbox(&scope, &tabs, cursor, revision, topic, &batch, &[]),
            Err(ProjectError::StorageChanged)
        );
        assert_eq!(std::fs::read(&database).unwrap(), published);
    }
    let mut next = store.inbox(&s).unwrap();
    next.transition(&ids, State::Classified, None).unwrap();
    let pending = next.prepare(&mut store, &s).unwrap();
    page.save_inbox(
        &scope,
        &tabs,
        cursor,
        &graph.revision,
        Some(parent),
        &batch,
        &[],
    )
    .unwrap();
    pending.commit().unwrap();
    assert_eq!(std::fs::read(&database).unwrap(), published);
    let view = store.inbox(&s).unwrap().view(vec![]);
    assert_eq!(view.revision, "2");
    assert!(view.items.iter().all(|e| e.state == State::Classified));
    assert_eq!(graph.nodes.len(), 3);
    assert_eq!(graph.edges.len(), 2);
}

#[test]
fn inbox_alias_retains_the_verified_target_label_and_prevents_duplicate_collection() {
    use crate::browser::{
        catalog::{records::Record, Catalog},
        Browser,
    };
    let home = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("目标资料.txt"), "合成").unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let s = store.current().unwrap().session;
    use crate::{browser::StorageHint, first_save::graph::Grant, project::ProjectError};
    let (b, page) = Browser::open(folder.path()).unwrap();
    let cursor = page.cursor.as_str();
    let tabs = [(&b, cursor, "合成资料")];
    let scope = store.project_scope(&s).unwrap();
    scope
        .save(&b, cursor, "合成资料", StorageHint::Project, false)
        .unwrap();
    let owner = scope.organization_current(cursor, &tabs).unwrap();
    scope
        .create_canvas(cursor, &tabs, &owner.owner_revision, "资料图")
        .unwrap();
    let canvas = store
        .overview(&s, cursor, &tabs, None)
        .unwrap()
        .0
        .canvases
        .remove(0)
        .id;
    let root = b.root_key().unwrap();
    let mut catalog = Catalog::default();
    let scanned = catalog.begin(&b, &mut store, &s).unwrap().run().unwrap();
    let revision = catalog
        .commit(scanned, &b, &mut store, &s)
        .unwrap()
        .revision;
    let files = b
        .graph_catalog(&mut store, &s, &revision)
        .unwrap()
        .resolve(None)
        .unwrap();
    let mut inbox = store.inbox(&s).unwrap();
    let original = files.entries[0].entry.id.clone();
    let seen = files.inbox_baseline();
    inbox.add_source(&files, &original).unwrap();
    let (revision, payload) = store.catalog_base(&s, &root).unwrap();
    let mut rows: Vec<Record> = serde_json::from_slice(&payload).unwrap();
    // 项目 ID、来源旧 ID、目标旧 ID。文件的实际身份与路径均未改变。
    let current = Uuid::new_v4().to_string();
    rows[0].entry.id = current.clone();
    rows[0].set_space_ids(vec![Uuid::new_v4().to_string(), original]);
    store
        .publish_catalog(
            &s,
            &root,
            revision,
            Some(&serde_json::to_vec(&rows).unwrap()),
        )
        .unwrap();
    let files = b
        .graph_catalog(&mut store, &s, &(revision + 1).to_string())
        .unwrap()
        .resolve(None)
        .unwrap();
    inbox.project_labels(&mut store, &s, &b);
    assert_eq!(inbox.entries[0].label, "目标资料.txt");
    assert_eq!(
        inbox.add_source(&files, &current),
        Err(Error::DuplicateName)
    );
    assert!(!inbox.accumulate(&files, &HashSet::new()).unwrap());
    assert!(!store.inbox(&s).unwrap().accumulate(&files, &seen).unwrap());
    let ids = [inbox.entries[0].id.clone()];
    let grants = [Grant {
        cursor,
        tab_id: "tab",
        files: Some(&files),
    }];
    let publish = |inbox: &Inbox| {
        let graph = scope.graph_page(cursor, &tabs, &canvas).unwrap();
        graph.save_inbox(
            &scope,
            &tabs,
            cursor,
            &graph.render(&grants).0.revision,
            None,
            &inbox.batch(&ids).unwrap(),
            &grants,
        )
    };
    publish(&inbox).unwrap();
    publish(&inbox).unwrap();
    assert_eq!(
        scope
            .graph_page(cursor, &tabs, &canvas)
            .unwrap()
            .render(&grants)
            .0
            .nodes
            .len(),
        1
    );
    inbox.entries[0].label.clear();
    inbox.entries[0].origin.as_mut().unwrap().evidence = "a".repeat(64);
    inbox.project_labels(&mut store, &s, &b);
    assert!(inbox.entries[0].label.is_empty());
    assert_eq!(publish(&inbox), Err(ProjectError::IdentityChanged));
}
