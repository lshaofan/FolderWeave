use crate::{
    browser::{
        catalog::{Catalog, CatalogError, CatalogView},
        Browser,
    },
    workspace::WorkspaceStore,
};
use std::fs;

fn scan(catalog: &mut Catalog, browser: &Browser, store: &mut WorkspaceStore) -> CatalogView {
    let session = store.current().unwrap().session;
    // 事件可能在扫描结束到交付之间到达，和宿主一样丢弃过期候选并重新核对。
    for attempt in 0..3 {
        let result = catalog
            .begin(browser, store, &session)
            .unwrap()
            .run()
            .unwrap();
        match catalog.commit(result, browser, store, &session) {
            Err(CatalogError::RescanRequired) if attempt < 2 => continue,
            result => return result.unwrap(),
        }
    }
    unreachable!()
}

#[test]
fn root_scan_returns_only_visible_relative_names_and_metadata() {
    let home = tempfile::tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("方案")).unwrap();
    fs::write(root.path().join("方案/合同.pdf"), b"hello").unwrap();
    fs::create_dir(root.path().join(".folderweave")).unwrap();
    fs::write(root.path().join(".folderweave/private"), b"private").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(home.path(), root.path().join("外部目录")).unwrap();
    let browser = Browser::open(root.path()).unwrap().0;
    let mut catalog = Catalog::default();
    let mut view = scan(&mut catalog, &browser, &mut store);
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../../../../../tests/catalog-v1.json")).unwrap();
    for (record, expected) in view
        .records
        .iter_mut()
        .zip(fixture["records"].as_array().unwrap())
    {
        uuid::Uuid::try_parse(&record.id).unwrap();
        assert!(serde_json::to_value(&record).unwrap()["modifiedMs"]
            .as_i64()
            .is_some_and(|ms| ms > 0));
        record.modified_ms = None;
        record.id = expected["id"].as_str().unwrap().into();
    }
    assert_eq!(serde_json::to_value(view).unwrap(), fixture);
}

#[test]
fn changes_survive_restart_with_an_independent_namespace_in_each_workspace() {
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("初版"), "a").unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let mut catalog = Catalog::default();
    let browser = Browser::open(root.path()).unwrap().0;
    let original = scan(&mut catalog, &browser, &mut store);
    assert_eq!(original, scan(&mut catalog, &browser, &mut store));
    drop((catalog, store, browser));
    fs::rename(root.path().join("初版"), root.path().join("中间")).unwrap();
    fs::rename(root.path().join("中间"), root.path().join("终版")).unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let mut catalog = Catalog::default();
    let browser = Browser::open(root.path()).unwrap().0;
    let moved = scan(&mut catalog, &browser, &mut store);
    assert_eq!(moved.revision, "2");
    assert_eq!(moved.records.len(), 1);
    assert_eq!(moved.records[0].id, original.records[0].id);
    assert_eq!(moved.records[0].path, ["终版"]);
    let session = store.current().unwrap().session;
    let key = browser.root_key().unwrap();
    assert!(store
        .validate_catalog_revision(&session, &key, &original.revision)
        .is_err());
    store
        .validate_catalog_revision(&session, &key, &moved.revision)
        .unwrap();
    let first = store.current().unwrap();
    let second = store.create(&first.session, "独立空间").unwrap();
    let separate = scan(&mut Catalog::default(), &browser, &mut store);
    assert_ne!(separate.records[0].id, moved.records[0].id);
    store.switch(&second.session, &first.active_id).unwrap();
    assert_eq!(scan(&mut Catalog::default(), &browser, &mut store), moved);
}

#[test]
fn native_subscription_rescans_coalesced_renames_and_cancelled_work_cannot_publish() {
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let session = store.current().unwrap().session;
    let mut catalog = Catalog::default();
    for n in 0..100 {
        fs::write(root.path().join(format!("a{n:03}")), "").unwrap();
    }
    let browser = Browser::open(root.path()).unwrap().0;
    assert!(catalog.dirty());
    let (signal, wake) = std::sync::mpsc::channel();
    let mut first = catalog.begin(&browser, &mut store, &session).unwrap();
    first.on_change(move || {
        let _ = signal.send(());
    });
    let initial = match catalog.commit(first.run().unwrap(), &browser, &mut store, &session) {
        Err(CatalogError::RescanRequired) => scan(&mut catalog, &browser, &mut store),
        result => result.unwrap(),
    };
    // 文件准备阶段的通知可能在首次提交时才送达。先验证重扫不产生新修订，
    // 排空准备阶段通知，避免误将它当成下面 100 次改名的唤醒。
    if catalog.dirty() {
        assert_eq!(scan(&mut catalog, &browser, &mut store), initial);
    }
    assert_eq!(initial.revision, "1");
    assert_eq!(initial.records.len(), 100);
    assert!(!catalog.dirty());
    wake.try_iter().for_each(drop);
    for n in 0..100 {
        fs::rename(
            root.path().join(format!("a{n:03}")),
            root.path().join(format!("b{n:03}")),
        )
        .unwrap();
    }
    wake.recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    assert!(wake.try_recv().is_err());
    assert!(catalog.wait_for_change(std::time::Duration::from_secs(5)));
    assert!(catalog.dirty());
    let cancelled = catalog.begin(&browser, &mut store, &session).unwrap();
    catalog.cancel();
    assert!(cancelled.run().is_err());
    let old = catalog
        .begin(&browser, &mut store, &session)
        .unwrap()
        .run()
        .unwrap();
    catalog.cancel();
    assert!(catalog.commit(old, &browser, &mut store, &session).is_err());
    let moved = scan(&mut catalog, &browser, &mut store);
    assert_eq!(moved.revision, "2");
    assert_eq!(moved.records.len(), 100);
    for (n, item) in moved.records.iter().enumerate() {
        assert_eq!(item.id, initial.records[n].id);
        assert_eq!(item.path, [format!("b{n:03}")]);
    }
}

#[test]
fn missing_then_replaced_path_keeps_both_pieces_of_evidence_for_review() {
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let mut catalog = Catalog::default();
    let file = root.path().join("同名");
    fs::write(&file, "old").unwrap();
    let browser = Browser::open(root.path()).unwrap().0;
    let first = scan(&mut catalog, &browser, &mut store);
    fs::rename(&file, home.path().join("移出")).unwrap();
    let missing = scan(&mut catalog, &browser, &mut store);
    assert_eq!(missing.records.len(), 1);
    assert_eq!(missing.records[0].id, first.records[0].id);
    assert_eq!(missing.records[0].state, "missing");
    fs::write(&file, "new").unwrap();
    let conflict = scan(&mut catalog, &browser, &mut store);
    assert_eq!(conflict.records.len(), 2);
    assert!(conflict.records.iter().all(|entry| entry.state == "review"));
    assert!(conflict
        .records
        .iter()
        .any(|entry| entry.id == first.records[0].id));
    assert_ne!(conflict.records[0].id, conflict.records[1].id);
    assert_eq!(scan(&mut catalog, &browser, &mut store), conflict);
}

#[test]
fn hardlinks_keep_independent_records_and_a_rename_does_not_guess_which_one_moved() {
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let mut catalog = Catalog::default();
    fs::write(root.path().join("a"), "same").unwrap();
    fs::hard_link(root.path().join("a"), root.path().join("b")).unwrap();
    let browser = Browser::open(root.path()).unwrap().0;
    let initial = scan(&mut catalog, &browser, &mut store);
    assert_eq!(initial.records.len(), 2);
    assert_ne!(initial.records[0].id, initial.records[1].id);
    assert_eq!(initial, scan(&mut catalog, &browser, &mut store));
    fs::rename(root.path().join("a"), root.path().join("c")).unwrap();
    let conflict = scan(&mut catalog, &browser, &mut store);
    assert_eq!(conflict.records.len(), 3);
    assert_eq!(conflict.records[1], initial.records[1]);
    assert_eq!(conflict.records[0].state, "review");
    assert_eq!(conflict.records[2].state, "review");
    assert_ne!(conflict.records[0].id, conflict.records[2].id);
    assert_eq!(conflict, scan(&mut catalog, &browser, &mut store));
}

#[test]
fn ignored_subtrees_stay_hidden_even_during_show_ignored_and_recover_their_ids() {
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let mut catalog = Catalog::default();
    fs::create_dir(root.path().join("隐藏")).unwrap();
    fs::write(root.path().join("隐藏/秘密"), "same").unwrap();
    let (mut browser, page) = Browser::open(root.path()).unwrap();
    let initial = scan(&mut catalog, &browser, &mut store);
    fs::write(root.path().join(".gitignore"), "隐藏/\n").unwrap();
    browser.navigate(&page.cursor, "showIgnored", None).unwrap();
    let filtered = scan(&mut catalog, &browser, &mut store);
    assert_eq!(filtered.records.len(), 1);
    assert_eq!(filtered.records[0].path, [".gitignore"]);
    fs::rename(root.path().join("隐藏"), home.path().join("隐藏")).unwrap();
    assert_eq!(filtered, scan(&mut catalog, &browser, &mut store));
    fs::rename(home.path().join("隐藏"), root.path().join("隐藏")).unwrap();
    fs::write(root.path().join(".gitignore"), "").unwrap();
    let restored = scan(&mut catalog, &browser, &mut store);
    assert_eq!(restored.records[1..], initial.records);
}

#[test]
fn changes_between_enumeration_and_publish_invalidate_the_candidate() {
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let session = store.current().unwrap().session;
    let mut catalog = Catalog::default();
    fs::write(root.path().join("old"), "old").unwrap();
    let browser = Browser::open(root.path()).unwrap().0;
    let (signal, wake) = std::sync::mpsc::channel();
    let mut job = catalog.begin(&browser, &mut store, &session).unwrap();
    job.on_change(move || {
        let _ = signal.send(());
    });
    let late = job.run().unwrap();
    fs::rename(root.path().join("old"), root.path().join("new")).unwrap();
    wake.recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    assert_eq!(
        catalog
            .commit(late, &browser, &mut store, &session)
            .unwrap_err(),
        CatalogError::RescanRequired
    );
    assert!(catalog.dirty());
    let current = scan(&mut catalog, &browser, &mut store);
    assert_eq!(current.revision, "1");
    assert_eq!(current.records[0].path, ["new"]);
}

#[test]
fn stale_workspace_or_other_window_and_an_offline_root_never_advance_revision() {
    let home = tempfile::tempdir().unwrap();
    let container = tempfile::tempdir().unwrap();
    let root = container.path().join("资料");
    let offline = container.path().join("离线");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("保留"), "ok").unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let first = store.current().unwrap();
    let session = &first.session;
    let browser = Browser::open(&root).unwrap().0;
    let mut catalog = Catalog::default();
    let late = catalog
        .begin(&browser, &mut store, session)
        .unwrap()
        .run()
        .unwrap();
    let stable = scan(&mut Catalog::default(), &browser, &mut store);
    assert!(catalog.commit(late, &browser, &mut store, session).is_err());
    let pending = catalog
        .begin(&browser, &mut store, session)
        .unwrap()
        .run()
        .unwrap();
    fs::rename(&root, &offline).unwrap();
    fs::create_dir(&root).unwrap();
    assert!(catalog
        .commit(pending, &browser, &mut store, session)
        .is_err());
    fs::remove_dir(&root).unwrap();
    assert!(catalog.begin(&browser, &mut store, session).is_err());
    fs::rename(&offline, &root).unwrap();
    let stale = catalog
        .begin(&browser, &mut store, session)
        .unwrap()
        .run()
        .unwrap();
    let next = store.create(session, "其他").unwrap();
    assert!(catalog
        .commit(stale, &browser, &mut store, &next.session)
        .is_err());
    store.switch(&next.session, &first.active_id).unwrap();
    assert_eq!(scan(&mut catalog, &browser, &mut store), stable);
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn changed_global_rules_in_another_window_block_a_late_scan_and_hide_prior_records() {
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let session = store.current().unwrap().session;
    fs::write(root.path().join("附件.tmp"), "old").unwrap();
    let browser = Browser::open(root.path()).unwrap().0;
    let (mut other, page) = Browser::open(root.path()).unwrap();
    let mut catalog = Catalog::default();
    let initial = scan(&mut catalog, &browser, &mut store);
    assert_eq!(initial.records.len(), 1);
    let old = catalog
        .begin(&browser, &mut store, &session)
        .unwrap()
        .run()
        .unwrap();
    let rules = other
        .ignore_current(&mut store, &session, &page.cursor)
        .unwrap();
    let edit = serde_json::from_value(
        serde_json::json!({"version":1,"scope":"global","revision":rules.revision,
        "rules":[{"kind":"extension","value":"tmp"}],"followGit":true,"allowFile":false}),
    )
    .unwrap();
    other
        .ignore_save(&mut store, &session, &page.cursor, edit)
        .unwrap();
    let error = catalog
        .commit(old, &browser, &mut store, &session)
        .unwrap_err();
    assert_eq!(
        serde_json::to_value(error).unwrap(),
        serde_json::json!({"code":"RULES_CHANGED"})
    );
    assert!(scan(&mut catalog, &browser, &mut store).records.is_empty());
}

#[test]
fn nested_git_administration_is_not_a_catalog_root_or_a_visible_subtree() {
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let bare = root.path().join("镜像");
    fs::create_dir_all(bare.join("objects/pack")).unwrap();
    fs::create_dir(bare.join("refs")).unwrap();
    fs::write(bare.join("HEAD"), "ref: refs/heads/main").unwrap();
    fs::write(bare.join("objects/pack/data"), "管理数据").unwrap();
    fs::create_dir_all(root.path().join("普通/.git/objects")).unwrap();
    fs::write(root.path().join("普通/原件"), "保留").unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let session = store.current().unwrap().session;
    let mut catalog = Catalog::default();
    let public = Browser::open(root.path()).unwrap().0;
    let view = scan(&mut catalog, &public, &mut store);
    assert_eq!(view.records.len(), 2);
    assert_eq!(view.records[1].path, ["普通", "原件"]);
    let nested = Browser::open(&bare.join("objects/pack")).unwrap().0;
    assert!(catalog
        .begin(&nested, &mut store, &session)
        .and_then(|job| job.run())
        .is_err());
}

#[test]
fn renaming_a_visible_file_to_an_ignored_name_does_not_report_a_disappearance() {
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let mut catalog = Catalog::default();
    fs::write(root.path().join(".gitignore"), "*.tmp\n").unwrap();
    fs::write(root.path().join("文件"), "资料").unwrap();
    let browser = Browser::open(root.path()).unwrap().0;
    let first = scan(&mut catalog, &browser, &mut store);
    fs::rename(root.path().join("文件"), root.path().join("隐藏.tmp")).unwrap();
    let hidden = scan(&mut catalog, &browser, &mut store);
    assert_eq!(hidden.records.len(), 1);
    assert_eq!(hidden.records[0].path, [".gitignore"]);
    fs::rename(root.path().join("隐藏.tmp"), root.path().join("改名")).unwrap();
    let restored = scan(&mut catalog, &browser, &mut store);
    assert_eq!(restored.records[1].id, first.records[1].id);
    assert_eq!(restored.records[1].path, ["改名"]);
}

#[cfg(unix)]
#[test]
fn metadata_only_scan_accepts_unreadable_originals_and_case_only_renames() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("REPORT.pdf");
    fs::write(&file, b"not-for-indexing").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
    let before = fs::metadata(&file).unwrap().modified().unwrap();
    let browser = Browser::open(root.path()).unwrap().0;
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let mut catalog = Catalog::default();
    let initial = scan(&mut catalog, &browser, &mut store);
    let renamed = root.path().join("report.pdf");
    fs::rename(file, &renamed).unwrap();
    let latest = scan(&mut catalog, &browser, &mut store);
    assert_eq!(latest.records.len(), 1);
    assert_eq!(latest.records[0].path, ["report.pdf"]);
    assert_eq!(latest.records[0].id, initial.records[0].id);
    let meta = fs::metadata(&renamed).unwrap();
    assert_eq!(meta.permissions().mode() & 0o777, 0);
    assert_eq!(meta.modified().unwrap(), before);
    fs::set_permissions(&renamed, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(fs::read(renamed).unwrap(), b"not-for-indexing");
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn project_tags_follow_a_renamed_original_into_another_workspace_and_fresh_app_data() {
    use crate::{
        browser::StorageHint,
        metadata::{MetadataAccess, Scope},
    };
    use serde_json::json;
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let session = store.current().unwrap().session;
    fs::write(root.path().join("原稿"), "内容").unwrap();
    let browser = Browser::open(root.path()).unwrap().0;
    let c = browser.cursor();
    let mut catalog = Catalog::default();
    let first = scan(&mut catalog, &browser, &mut store);
    let id = &first.records[0].id;
    assert!(!root.path().join(".folderweave").exists());
    store
        .project_scope(&session)
        .unwrap()
        .save(&browser, c, "项目", StorageHint::Project, false)
        .unwrap();
    let before = fs::read(root.path().join(".folderweave/project.db")).unwrap();
    assert_eq!(first, scan(&mut catalog, &browser, &mut store));
    assert_eq!(
        before,
        fs::read(root.path().join(".folderweave/project.db")).unwrap()
    );
    let view = store
        .metadata_current(&session, &browser, c, Scope::Project)
        .unwrap();
    let edit = |revision: &str, action: serde_json::Value| {
        serde_json::from_value(json!({"version":1,"scope":"project","revision":revision,"confirmed":false,"action":action})).unwrap()
    };
    let records = [id.clone()];
    let allowed = || MetadataAccess {
        records: &records,
        files: &records,
        projects: &[],
    };
    let tag=store.metadata_apply(&session,&browser,c,edit(&view.revision,json!({"op":"createTag","name":"签署","icon":"flag","color":"#445566","parentId":null})),allowed()).unwrap();
    store
        .metadata_apply(
            &session,
            &browser,
            c,
            edit(
                &tag.revision,
                json!({"op":"tag","recordIds":[id],"tagIds":[tag.tags[0].id],"remove":false}),
            ),
            allowed(),
        )
        .unwrap();
    fs::rename(root.path().join("原稿"), root.path().join("终稿")).unwrap();
    store.create(&session, "另一空间").unwrap();
    assert_eq!(
        scan(&mut Catalog::default(), &browser, &mut store).records[0].id,
        *id
    );
    let fresh = tempfile::tempdir().unwrap();
    let mut store = WorkspaceStore::open(fresh.path()).unwrap();
    let browser = Browser::open(root.path()).unwrap().0;
    let renewed = scan(&mut Catalog::default(), &browser, &mut store);
    assert_eq!(renewed.records[0].id, *id);
    let session = store.current().unwrap().session;
    let tags = store
        .metadata_current(&session, &browser, browser.cursor(), Scope::Project)
        .unwrap();
    assert_eq!(tags.assignments[0].record_id, *id);
    fs::rename(root.path().join("终稿"), home.path().join("移出")).unwrap();
    fs::write(root.path().join("原稿"), "内容").unwrap();
    let fresh = tempfile::tempdir().unwrap();
    let mut store = WorkspaceStore::open(fresh.path()).unwrap();
    let conflict = scan(&mut Catalog::default(), &browser, &mut store);
    assert!(conflict.records.iter().all(|item| item.state == "review"));
    assert!(conflict.records.iter().any(|item| item.id == *id));
}

#[test]
fn exceeding_the_catalog_depth_budget_never_publishes_an_incomplete_tree() {
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let session = store.current().unwrap().session;
    let mut catalog = Catalog::default();
    let browser = Browser::open(root.path()).unwrap().0;
    let initial = scan(&mut catalog, &browser, &mut store);
    let deep = (0..129).fold(root.path().to_path_buf(), |parent, _| parent.join("d"));
    fs::create_dir_all(&deep).unwrap();
    let error = catalog
        .begin(&browser, &mut store, &session)
        .unwrap()
        .run()
        .err()
        .expect("超过目录深度上限应明确失败");
    assert_eq!(
        serde_json::to_value(error).unwrap(),
        serde_json::json!({"code":"CATALOG_LIMIT"})
    );
    fs::rename(root.path().join("d"), home.path().join("移出")).unwrap();
    assert_eq!(initial, scan(&mut catalog, &browser, &mut store));
}

#[test]
fn subscribing_after_a_quiet_scan_survives_later_metadata_rescans() {
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let session = store.current().unwrap().session;
    let mut catalog = Catalog::default();
    let browser = Browser::open(root.path()).unwrap().0;
    scan(&mut catalog, &browser, &mut store);
    let mut subscribe = catalog.begin(&browser, &mut store, &session).unwrap();
    let (signal, wake) = std::sync::mpsc::channel();
    subscribe.on_change(move || {
        let _ = signal.send(());
    });
    catalog
        .commit(subscribe.run().unwrap(), &browser, &mut store, &session)
        .unwrap();
    for name in ["first", "second"] {
        fs::write(root.path().join(name), b"").unwrap();
        wake.recv_timeout(std::time::Duration::from_secs(3))
            .expect("目录变化应唤醒订阅者");
        let view = scan(&mut catalog, &browser, &mut store);
        assert!(view.records.iter().any(|entry| entry.path == [name]));
    }
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn space_tags_file_references_and_undo_survive_adopting_another_spaces_project_ids() {
    use crate::{
        browser::StorageHint,
        metadata::{MetadataAccess, MetadataView, Scope},
    };
    use serde_json::json;
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let first = store.current().unwrap();
    for name in ["x", "y"] {
        fs::write(root.path().join(name), name).unwrap();
    }
    let browser = Browser::open(root.path()).unwrap().0;
    let c = browser.cursor();
    let read = |store: &mut WorkspaceStore| {
        scan(&mut Catalog::default(), &browser, store)
            .records
            .into_iter()
            .map(|e| e.id)
            .collect::<Vec<_>>()
    };
    let before = read(&mut store);
    store
        .project_scope(&first.session)
        .unwrap()
        .save(&browser, c, "项目", StorageHint::Project, false)
        .unwrap();
    let apply = |store: &mut WorkspaceStore,
                 s: &str,
                 scope: Scope,
                 records: &[String],
                 action: serde_json::Value|
     -> MetadataView {
        let current = store.metadata_current(s, &browser, c, scope).unwrap();
        let edit=serde_json::from_value(json!({"version":1,"scope":scope,"revision":current.revision,"confirmed":true,"action":action})).unwrap();
        store
            .metadata_apply(
                s,
                &browser,
                c,
                edit,
                MetadataAccess {
                    records,
                    files: records,
                    projects: &[],
                },
            )
            .unwrap()
    };
    let create = |name: &str| json!({"op":"createTag","name":name,"icon":"flag","color":"#445566","parentId":null});
    let tag = |ids: &[String], id: &str, remove: bool| json!({"op":"tag","recordIds":ids,"tagIds":[id],"remove":remove});
    let a = &first.session;
    let local = apply(&mut store, a, Scope::Space, &before, create("仅空间 A"));
    let local_id = &local.tags[0].id;
    apply(
        &mut store,
        a,
        Scope::Space,
        &before,
        tag(&before, local_id, false),
    );
    let field = apply(
        &mut store,
        a,
        Scope::Space,
        &before,
        json!({"op":"createField","name":"引用","kind":"file","options":[]}),
    );
    let key = &field.fields[0].id;
    let text = apply(
        &mut store,
        a,
        Scope::Space,
        &before,
        json!({"op":"createField","name":"字面值","kind":"text","options":[]}),
    );
    let text_key = &text.fields[1].id;
    apply(
        &mut store,
        a,
        Scope::Space,
        &before,
        json!({"op":"assign","recordIds":before,"values":{text_key:[before[0]]}}),
    );
    let assign =
        |ids: &[String], value: &str| json!({"op":"assign","recordIds":ids,"values":{key:[value]}});
    apply(
        &mut store,
        a,
        Scope::Space,
        &before,
        assign(&before, &before[1]),
    );
    apply(
        &mut store,
        a,
        Scope::Space,
        &before,
        assign(&before, &before[0]),
    );
    let b = store.create(a, "空间 B").unwrap().session;
    let shared = read(&mut store);
    assert!(store
        .metadata_current(&b, &browser, c, Scope::Space)
        .unwrap()
        .tags
        .is_empty());
    let project = apply(&mut store, &b, Scope::Project, &shared, create("项目标签"));
    apply(
        &mut store,
        &b,
        Scope::Project,
        &shared,
        tag(&shared, &project.tags[0].id, false),
    );
    let a = store.switch(&b, &first.active_id).unwrap().session;
    let view = store
        .metadata_current(&a, &browser, c, Scope::Space)
        .unwrap();
    assert_eq!(read(&mut store), shared);
    assert_eq!(view.assignments[0].record_id, shared[0]);
    assert_eq!(view.assignments[0].tag_ids, std::slice::from_ref(local_id));
    assert_eq!(view.assignments[0].values[key], [shared[0].clone()]);
    assert_eq!(view.assignments[0].values[text_key], [before[0].clone()]);
    assert_eq!(view.undo_batch_preview.unwrap().record_ids, shared);
    let stale=serde_json::from_value(json!({"version":1,"scope":"space","revision":view.revision,"confirmed":true,"action":tag(&before,local_id,true)})).unwrap();
    assert!(store
        .metadata_apply(
            &a,
            &browser,
            c,
            stale,
            MetadataAccess {
                records: &shared,
                files: &shared,
                projects: &[]
            }
        )
        .is_err());
    let restored = apply(
        &mut store,
        &a,
        Scope::Space,
        &shared,
        json!({"op":"undoBatch"}),
    );
    assert_eq!(restored.assignments[1].values[key], [shared[1].clone()]);
    let next = apply(
        &mut store,
        &a,
        Scope::Space,
        &shared,
        assign(&shared, &shared[0]),
    );
    assert_eq!(next.assignments.len(), 2);
    assert_eq!(next.assignments[0].values[key], [shared[0].clone()]);
    drop(store);
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let a = store.current().unwrap().session;
    assert_eq!(read(&mut store), shared);
    let removed = apply(
        &mut store,
        &a,
        Scope::Space,
        &shared,
        tag(&shared, local_id, true),
    );
    assert_eq!(removed.tags[0].count, 0);
    assert_eq!(removed.assignments.len(), 2);
    let restored = apply(
        &mut store,
        &a,
        Scope::Space,
        &shared,
        json!({"op":"undoBatch"}),
    );
    assert_eq!(restored.tags[0].count, 2);
    assert_eq!(restored.assignments[1].record_id, shared[1]);
    let extra = apply(&mut store, &a, Scope::Space, &shared, create("合并目标"));
    let merged = apply(
        &mut store,
        &a,
        Scope::Space,
        &shared,
        json!({"op":"mergeTag","id":local_id,"into":extra.tags[1].id}),
    );
    assert!(merged.can_undo_merge);
    let unmerged = apply(
        &mut store,
        &a,
        Scope::Space,
        &shared,
        json!({"op":"undoMerge"}),
    );
    assert_eq!(
        unmerged.assignments[0].tag_ids,
        std::slice::from_ref(local_id)
    );
    assert_eq!(unmerged.assignments[0].record_id, shared[0]);
}

#[test]
fn controlled_root_scan_reports_work_and_cancellation_publishes_nothing() {
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    for name in ["a", "b", "c"] {
        fs::write(root.path().join(name), name).unwrap();
    }
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let session = store.current().unwrap().session;
    let browser = Browser::open(root.path()).unwrap().0;
    let mut catalog = Catalog::default();
    let result = catalog
        .begin(&browser, &mut store, &session)
        .unwrap()
        .run_with(|progress| progress.scanned < 2);
    assert!(matches!(result, Err(CatalogError::Cancelled)));
    let mut updates = Vec::new();
    let output = catalog
        .begin(&browser, &mut store, &session)
        .unwrap()
        .run_with(|progress| {
            updates.push(progress);
            true
        })
        .unwrap();
    let view = catalog
        .commit(output, &browser, &mut store, &session)
        .unwrap();
    assert_eq!(view.revision, "1");
    assert_eq!(view.records.len(), 3);
    assert_eq!(updates.last().unwrap().scanned, 3);
    assert_eq!(updates.last().unwrap().remaining, Some(0));
}

#[test]
fn review_ipc_budget_counts_the_serialized_payload_including_json_escaping() {
    use super::{budget::IPC_LIMIT, review_fits};
    let mut name = "x".repeat(IPC_LIMIT - 2);
    assert!(review_fits(&name));
    name.replace_range(..1, "\n");
    assert!(!review_fits(&name));
}

#[test]
fn source_aliases_must_be_unique_across_the_complete_root_even_for_hidden_records() {
    let home = tempfile::tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let folder = tempfile::tempdir().unwrap();
    for name in ["甲", "乙"] {
        fs::write(folder.path().join(name), "测试").unwrap();
    }
    let browser = Browser::open(folder.path()).unwrap().0;
    scan(&mut Catalog::default(), &browser, &mut store);
    let session = store.current().unwrap().session;
    let (_, bytes) = store
        .catalog_base(&session, &browser.root_key().unwrap())
        .unwrap();
    let mut rows: Vec<super::Record> = serde_json::from_slice(&bytes).unwrap();
    let alias = uuid::Uuid::new_v4().to_string();
    let other = rows[1].entry.id.clone();
    rows[0].set_space_ids(vec![alias.clone()]);
    rows[1].hidden = true;
    assert_eq!(
        super::checked_source_aliases(&rows).unwrap()[&rows[0].entry.id],
        vec![alias.clone()]
    );
    rows[1].set_space_ids(vec![alias]);
    assert!(super::checked_source_aliases(&rows).is_err());
    rows[1].set_space_ids(vec![]);
    rows[0].set_space_ids(vec![other]);
    assert!(super::checked_source_aliases(&rows).is_err());
}
