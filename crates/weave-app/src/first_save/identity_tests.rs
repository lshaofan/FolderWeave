use super::*;
use std::{fs, path::Path};
use tempfile::{tempdir, TempDir};

struct Projects {
    home: TempDir,
    source: TempDir,
    copy: TempDir,
    project: Project,
}

fn open(home: &Path) -> (WorkspaceStore, ProjectScope) {
    let mut store = WorkspaceStore::open(home).unwrap();
    let session = store.current().unwrap().session;
    let scope = store.project_scope(&session).unwrap();
    (store, scope)
}

fn copy_project(source: &Path, copy: &Path) {
    fs::create_dir(copy.join(LOCAL)).unwrap();
    for file in ["project.db", "project.json"] {
        fs::copy(source.join(LOCAL).join(file), copy.join(LOCAL).join(file)).unwrap();
    }
}

impl Projects {
    fn new() -> Self {
        let home = tempdir().unwrap();
        let source = tempdir().unwrap();
        let copy = tempdir().unwrap();
        let (_store, scope) = open(home.path());
        let (browser, page) = Browser::open(source.path()).unwrap();
        let project = scope
            .save(&browser, &page.cursor, "设计", StorageHint::Project, false)
            .unwrap()
            .project
            .unwrap();
        copy_project(source.path(), copy.path());
        Self {
            home,
            source,
            copy,
            project,
        }
    }
}

#[test]
fn identity_restart_detects_a_lone_copy_without_stealing_the_original_binding() {
    let f = Projects::new();
    let (_store, scope) = open(f.home.path());
    let (copy, page) = Browser::open(f.copy.path()).unwrap();
    let tabs = [(&copy, page.cursor.as_str(), "副本")];
    let view = scope.organization_current(&page.cursor, &tabs).unwrap();
    assert_eq!(view.project_id.as_ref(), Some(&f.project.id));
    assert!(!view.can_save);
    assert_eq!(
        scope.create_canvas(&page.cursor, &tabs, &view.owner_revision, "副本画布"),
        Err(ProjectError::ReadOnly)
    );
    assert!(matches!(
        scope.migration_preview(&copy, &page.cursor),
        Err(ProjectError::ReadOnly)
    ));
    let (source, page) = Browser::open(f.source.path()).unwrap();
    let tabs = [(&source, page.cursor.as_str(), "原项目")];
    assert!(
        scope
            .organization_current(&page.cursor, &tabs)
            .unwrap()
            .can_save
    );
}

fn scan(browser: &Browser, store: &mut WorkspaceStore) -> String {
    use crate::browser::catalog::{Catalog, CatalogError};
    let session = store.current().unwrap().session;
    let mut catalog = Catalog::default();
    // 和宿主一样，只在发布前收到迟到的系统通知时重新核对候选。
    for attempt in 0..3 {
        let run = catalog
            .begin(browser, store, &session)
            .unwrap()
            .run()
            .unwrap();
        match catalog.commit(run, browser, store, &session) {
            Err(CatalogError::RescanRequired) if attempt < 2 => continue,
            result => return result.unwrap().records[0].id.clone(),
        }
    }
    unreachable!()
}

#[test]
fn identity_temporary_catalog_lives_only_for_the_authorization() {
    let f = Projects::new();
    fs::write(f.copy.path().join("副本文件"), "副本内容").unwrap();
    let (mut store, scope) = open(f.home.path());
    let (browser, page) = Browser::open(f.copy.path()).unwrap();
    let id = scan(&browser, &mut store);
    assert_eq!(id, scan(&browser, &mut store));
    assert!(scope.is_temporary(&browser).unwrap());
    drop((browser, page));
    let (browser, _) = Browser::open(f.copy.path()).unwrap();
    assert_ne!(id, scan(&browser, &mut store));
    let rule = browser
        .ignore_current(&mut store, &scope.session, browser.cursor())
        .unwrap();
    let data = serde_json::to_value(rule).unwrap();
    assert_eq!(data["projectState"], "readOnly");
    assert_eq!(data["globalWritable"], false);
}

#[cfg(target_os = "macos")]
#[test]
fn identity_fork_retains_history_and_redirects_internal_project_and_canvas_references() {
    use crate::graph::{Edit, NodeKind};
    let home = tempdir().unwrap();
    let source = tempdir().unwrap();
    let copy = tempdir().unwrap();
    let (mut store, scope) = open(home.path());
    let (browser, page) = Browser::open(source.path()).unwrap();
    let c = page.cursor.as_str();
    let tabs = [(&browser, c, "原目录")];
    let original = scope
        .save(&browser, c, "设计", StorageHint::Project, false)
        .unwrap()
        .project
        .unwrap();
    let org = scope.organization_current(c, &tabs).unwrap();
    scope
        .create_canvas(c, &tabs, &org.owner_revision, "草图")
        .unwrap();
    let canvas = store
        .overview(&scope.session, c, &tabs, None)
        .unwrap()
        .0
        .canvases[0]
        .id
        .clone();
    for (target_index, kind) in [(0, NodeKind::Project), (1, NodeKind::CanvasReference)] {
        let grant = graph::Grant {
            cursor: c,
            tab_id: "tab",
            files: None,
        };
        let graph = scope.graph_page(c, &tabs, &canvas).unwrap();
        let target = graph.targets(&grant).unwrap().targets[target_index]
            .id
            .clone();
        let revision = graph.render(&[]).0.revision;
        graph
            .save(
                &scope,
                &tabs,
                c,
                &revision,
                Edit::Add {
                    kind,
                    label: None,
                    target: Some(target),
                },
                Some(grant),
            )
            .unwrap();
    }
    copy_project(source.path(), copy.path());
    let original_bytes = fs::read(source.path().join(".folderweave/project.db")).unwrap();
    let (browser, page) = Browser::open(copy.path()).unwrap();
    let c = page.cursor.as_str();
    let tabs = [(&browser, c, "副本")];
    let mut temporary = scope.graph_page(c, &tabs, &canvas).unwrap();
    temporary.restrict(std::collections::HashSet::from([original.id.clone()]));
    let (readonly, targets) = temporary.render(&[graph::Grant {
        cursor: c,
        tab_id: "copy",
        files: None,
    }]);
    assert!(!readonly.can_save);
    assert_eq!(targets.len(), 2);
    assert!(targets.values().all(|location| location.tab_id == "copy"));
    let plan = scope.identity_preview(&browser, c).unwrap().unwrap();
    assert!(plan.can_fork && !plan.can_relocate && !plan.recovery);
    let fork = scope
        .identity_apply(&browser, c, &plan.token, IdentityAction::Fork)
        .unwrap()
        .project
        .unwrap();
    assert_ne!(fork.id, original.id);
    assert_eq!(fork.topic, original.topic);
    assert!(scope.identity_preview(&browser, c).unwrap().is_none());
    let graph = scope.graph_page(c, &tabs, &canvas).unwrap();
    let (view, locations) = graph.render(&[graph::Grant {
        cursor: c,
        tab_id: "new",
        files: None,
    }]);
    assert!(view.can_save);
    assert_eq!(locations.len(), 2);
    assert_eq!(view.nodes[0].label.as_deref(), Some("设计"));
    assert_eq!(view.nodes[1].label.as_deref(), Some("草图"));
    assert_eq!(
        fs::read(source.path().join(".folderweave/project.db")).unwrap(),
        original_bytes
    );
    let history = fs::read_dir(copy.path())
        .unwrap()
        .flatten()
        .find(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with(".folderweave-recovery-")
        })
        .unwrap();
    assert_eq!(
        fs::read(history.path().join("project.db")).unwrap(),
        original_bytes
    );
    assert!(scope
        .identity_apply(&browser, c, &plan.token, IdentityAction::Fork)
        .is_err());
}

#[test]
fn identity_relocate_requires_the_previous_location_to_be_absent_and_unchanged() {
    let f = Projects::new();
    let at = tempdir().unwrap();
    let moved = at.path().join("迁址");
    fs::rename(f.source.path(), &moved).unwrap();
    let (_store, scope) = open(f.home.path());
    let (browser, page) = Browser::open(&moved).unwrap();
    let preview = || {
        scope
            .identity_preview(&browser, &page.cursor)
            .unwrap()
            .unwrap()
    };
    let plan = preview();
    assert!(plan.can_relocate && !plan.can_fork);
    fs::create_dir(f.source.path()).unwrap();
    assert!(!preview().can_relocate);
    assert!(scope
        .identity_apply(
            &browser,
            &page.cursor,
            &plan.token,
            IdentityAction::Relocate
        )
        .is_err());
    fs::remove_dir(f.source.path()).unwrap();
    let saved = scope
        .identity_apply(
            &browser,
            &page.cursor,
            &preview().token,
            IdentityAction::Relocate,
        )
        .unwrap();
    assert_eq!(saved.project, Some(f.project));
    assert!(!scope.is_temporary(&browser).unwrap());
    drop((_store, scope));
    let (_store, scope) = open(f.home.path());
    assert!(scope
        .identity_preview(&browser, &page.cursor)
        .unwrap()
        .is_none());
    assert!(scope
        .is_temporary(&Browser::open(f.copy.path()).unwrap().0)
        .unwrap());
}

#[cfg(target_os = "macos")]
#[test]
fn identity_relocate_separate_root_does_not_automatically_adopt_the_old_location() {
    let f = Projects::new();
    let (_store, scope) = open(f.home.path());
    let (browser, page) = Browser::open(f.copy.path()).unwrap();
    let preview = || {
        scope
            .identity_preview(&browser, &page.cursor)
            .unwrap()
            .unwrap()
    };
    assert!(!preview().can_relocate);
    let original = f.source.path().to_path_buf();
    for name in ["project.json", "project.db"] {
        fs::remove_file(original.join(LOCAL).join(name)).unwrap();
    }
    fs::remove_dir(original.join(LOCAL)).unwrap();
    fs::remove_dir(&original).unwrap();
    let plan = preview();
    assert!(plan.can_relocate);
    let saved = scope
        .identity_apply(
            &browser,
            &page.cursor,
            &plan.token,
            IdentityAction::Relocate,
        )
        .unwrap();
    assert_eq!(saved.project, Some(f.project));
    fs::create_dir(&original).unwrap();
    copy_project(f.copy.path(), &original);
    assert!(scope
        .is_temporary(&Browser::open(&original).unwrap().0)
        .unwrap());
    assert!(!scope.is_temporary(&browser).unwrap());
}

#[cfg(target_os = "macos")]
fn interrupted_fork(after: bool) -> Projects {
    let f = Projects::new();
    let (browser, page) = Browser::open(f.copy.path()).unwrap();
    let (_store, scope) = open(f.home.path());
    let token = scope
        .identity_preview(&browser, &page.cursor)
        .unwrap()
        .unwrap()
        .token;
    let failure = scope.identity_apply_checked(
        &browser,
        &page.cursor,
        &token,
        IdentityAction::Fork,
        |published| {
            if after == published {
                Err(ProjectError::StorageError)
            } else {
                Ok(())
            }
        },
    );
    assert_eq!(failure.unwrap_err(), ProjectError::StorageError);
    f
}

#[cfg(target_os = "macos")]
#[test]
fn identity_interrupted_fork_reserves_its_destination_when_displaced() {
    for after in [false, true] {
        let f = interrupted_fork(after);
        let parent = tempdir().unwrap();
        let displaced = parent.path().join("暂时移开的副本");
        fs::rename(f.copy.path(), &displaced).unwrap();
        fs::rename(f.source.path(), f.copy.path()).unwrap();
        let (_store, scope) = open(f.home.path());
        let (source, page) = Browser::open(f.copy.path()).unwrap();
        let plan = scope
            .identity_preview(&source, &page.cursor)
            .unwrap()
            .unwrap();
        assert!(!plan.can_relocate && !plan.can_fork);
        assert!(scope
            .identity_apply(&source, &page.cursor, &plan.token, IdentityAction::Relocate)
            .is_err());
        fs::rename(f.copy.path(), f.source.path()).unwrap();
        fs::rename(&displaced, f.copy.path()).unwrap();
        assert!(!scope
            .is_temporary(&Browser::open(f.source.path()).unwrap().0)
            .unwrap());
        let (copy, page) = Browser::open(f.copy.path()).unwrap();
        let plan = scope
            .identity_preview(&copy, &page.cursor)
            .unwrap()
            .unwrap();
        assert!(plan.recovery && plan.can_fork);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn identity_interrupted_swap_requires_explicit_recovery_and_never_repeats_the_exchange() {
    enum Move {
        None,
        Rename,
        SeparateRoot,
    }
    for after in [false, true] {
        for action in [Move::None, Move::Rename, Move::SeparateRoot] {
            let f = interrupted_fork(after);
            let (store, scope) = open(f.home.path());
            let (source, src_page) = Browser::open(f.source.path()).unwrap();
            let sc = src_page.cursor.as_str();
            let tabs = [(&source, sc, "原目录")];
            let before = scope.organization_current(sc, &tabs).unwrap();
            scope
                .create_canvas(sc, &tabs, &before.owner_revision, "中断后新建")
                .unwrap();
            assert!(scope.organization_current(sc, &tabs).unwrap().can_save);
            let original = fs::read(f.source.path().join(".folderweave/project.db")).unwrap();
            drop((source, store, scope));
            let parent = tempdir().unwrap();
            let moved = match action {
                Move::None => f.source.path().to_path_buf(),
                Move::Rename => {
                    let moved = parent.path().join("已改名的原项目");
                    fs::rename(f.source.path(), &moved).unwrap();
                    moved
                }
                Move::SeparateRoot => {
                    let moved = parent.path().join("新位置");
                    fs::create_dir(&moved).unwrap();
                    copy_project(f.source.path(), &moved);
                    fs::rename(f.source.path(), parent.path().join("留存原目录")).unwrap();
                    moved
                }
            };
            let (source, src_page) = Browser::open(&moved).unwrap();
            if !matches!(action, Move::None) {
                let (_store, scope) = open(f.home.path());
                let plan = scope
                    .identity_preview(&source, &src_page.cursor)
                    .unwrap()
                    .unwrap();
                assert!(plan.can_relocate);
                assert_eq!(plan.can_fork, matches!(action, Move::SeparateRoot));
                let saved = scope
                    .identity_apply(
                        &source,
                        &src_page.cursor,
                        &plan.token,
                        IdentityAction::Relocate,
                    )
                    .unwrap();
                assert_eq!(saved.project.as_ref(), Some(&f.project));
                assert!(!scope.is_temporary(&source).unwrap());
            }
            let relocated = fs::read(moved.join(".folderweave/project.db")).unwrap();
            if !matches!(action, Move::SeparateRoot) {
                assert_eq!(relocated, original);
            }
            let (browser, page) = Browser::open(f.copy.path()).unwrap();
            let (_store, scope) = open(f.home.path());
            let plan = scope
                .identity_preview(&browser, &page.cursor)
                .unwrap()
                .unwrap();
            assert!(plan.recovery && plan.can_fork && !plan.can_relocate);
            assert!(scope.is_temporary(&browser).unwrap());
            let current = scope
                .identity_apply(&browser, &page.cursor, &plan.token, IdentityAction::Fork)
                .unwrap();
            assert_ne!(current.project.unwrap().id, f.project.id);
            assert!(!scope.is_temporary(&browser).unwrap());
            assert!(scope
                .identity_apply(&browser, &page.cursor, &plan.token, IdentityAction::Fork)
                .is_err());
            assert_eq!(fs::read_dir(f.copy.path()).unwrap().count(), 2);
            assert!(scope
                .identity_preview(&source, &src_page.cursor)
                .unwrap()
                .is_none());
            assert_eq!(
                fs::read(moved.join(".folderweave/project.db")).unwrap(),
                relocated
            );
            assert_ne!(
                fs::read(f.copy.path().join(".folderweave/project.db")).unwrap(),
                original
            );
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn identity_rekeys_project_properties_and_undo_without_mistaking_plain_text_for_a_reference() {
    use crate::metadata::{MetadataAccess, Scope};
    use serde_json::json;
    let f = Projects::new();
    let (mut store, scope) = open(f.home.path());
    let s = &scope.session;
    let (browser, page) = Browser::open(f.source.path()).unwrap();
    let c = &page.cursor;
    fs::write(f.source.path().join("真实文件"), "内容").unwrap();
    let record = scan(&browser, &mut store);
    let mut view = store
        .metadata_current(s, &browser, c, Scope::Project)
        .unwrap();
    for (name, kind) in [("关联项目", "project"), ("文字", "text")] {
        let edit = serde_json::from_value(json!({"version":1,"scope":"project","confirmed":true,"revision":view.revision,"action":{"op":"createField","name":name,"kind":kind,"options":[]}})).unwrap();
        view = store
            .metadata_apply(s, &browser, c, edit, MetadataAccess::default())
            .unwrap();
    }
    let p = view.fields[0].id.clone();
    let t = view.fields[1].id.clone();
    let edit = serde_json::from_value(json!({"version":1,"scope":"project","confirmed":true,"revision":view.revision,"action":{"op":"assign","recordIds":[record],"values":{&p:[f.project.id],&t:[f.project.id]}}})).unwrap();
    store
        .metadata_apply(
            s,
            &browser,
            c,
            edit,
            MetadataAccess {
                records: std::slice::from_ref(&record),
                ..Default::default()
            },
        )
        .unwrap();
    fs::copy(
        f.source.path().join(".folderweave/project.db"),
        f.copy.path().join(".folderweave/project.db"),
    )
    .unwrap();
    fs::write(f.copy.path().join("真实文件"), "不同内容").unwrap();
    let (browser, page) = Browser::open(f.copy.path()).unwrap();
    let c = &page.cursor;
    let plan = scope.identity_preview(&browser, c).unwrap().unwrap();
    let saved = scope
        .identity_apply(&browser, c, &plan.token, IdentityAction::Fork)
        .unwrap()
        .project
        .unwrap();
    let view = store
        .metadata_current(s, &browser, c, Scope::Project)
        .unwrap();
    assert_eq!(view.project_id, saved.id);
    assert_eq!(view.assignments[0].values[&p], [saved.id]);
    assert_eq!(view.assignments[0].values[&t], [f.project.id]);
    assert_ne!(record, scan(&browser, &mut store));
    let review = scope.disconnected_files(&browser, c).unwrap();
    assert_eq!(review.len(), 1);
    assert_eq!(review[0].id, record);
    assert_eq!(review[0].path, ["真实文件"]);
    assert_eq!(review[0].links, 1);
    assert_eq!(review[0].evidence.len(), 64);
    let edit = serde_json::from_value(json!({"version":1,"scope":"project","confirmed":true,"revision":view.revision,"action":{"op":"createField","name":"新属性","kind":"text","options":[]}})).unwrap();
    store
        .metadata_apply(s, &browser, c, edit, MetadataAccess::default())
        .unwrap();
    assert_eq!(scope.disconnected_files(&browser, c).unwrap(), review);
}

#[cfg(target_os = "macos")]
#[test]
fn identity_fork_keeps_portable_rules_and_rejects_a_changed_or_corrupt_journal() {
    use serde_json::json;
    let f = Projects::new();
    let (mut store, scope) = open(f.home.path());
    let rules = f.copy.path().join(".folderweaveignore");
    let journal = |n: u64| {
        format!(
            "{}\n",
            json!({"version":1,"owner":f.project.id,"serial":n,"rules":[{"kind":"name","value":"私密"}]})
        )
    };
    fs::write(&rules, journal(1)).unwrap();
    fs::write(f.copy.path().join("私密"), "未授权").unwrap();
    let (mut browser, page) = Browser::open(f.copy.path()).unwrap();
    let plan = scope
        .identity_preview(&browser, &page.cursor)
        .unwrap()
        .unwrap();
    fs::write(&rules, journal(2)).unwrap();
    assert!(scope
        .identity_apply(&browser, &page.cursor, &plan.token, IdentityAction::Fork)
        .is_err());
    fs::write(&rules, "未提交").unwrap();
    assert!(
        !scope
            .identity_preview(&browser, &page.cursor)
            .unwrap()
            .unwrap()
            .can_fork
    );
    fs::write(&rules, journal(3)).unwrap();
    let token = scope
        .identity_preview(&browser, &page.cursor)
        .unwrap()
        .unwrap()
        .token;
    scope
        .identity_apply(&browser, &page.cursor, &token, IdentityAction::Fork)
        .unwrap();
    assert_eq!(fs::read_to_string(&rules).unwrap(), journal(3));
    let page = browser.load_rules(&mut store, &scope.session).unwrap();
    assert!(page.entries.is_empty());
    let view = browser
        .ignore_current(&mut store, &scope.session, &page.cursor)
        .unwrap();
    let edit = serde_json::from_value(json!({"version":1,"scope":"project","revision":view.revision,"rules":[],"followGit":true,"allowFile":true})).unwrap();
    let page = browser
        .ignore_save(&mut store, &scope.session, &page.cursor, edit)
        .unwrap();
    assert_eq!(page.entries[0].name, "私密");
}

#[test]
fn identity_invalid_registration_blocks_index_creation_and_publication_without_blocking_browse() {
    use crate::browser::catalog::Catalog;
    let f = Projects::new();
    let other = Projects::new();
    let (mut store, scope) = open(f.home.path());
    let (mut browser, _) = Browser::open(f.source.path()).unwrap();
    let s = &scope.session;
    let mut catalog = Catalog::default();
    let run = catalog
        .begin(&browser, &mut store, s)
        .unwrap()
        .run()
        .unwrap();
    let original = f.source.path().join(LOCAL);
    let retained = f
        .source
        .path()
        .join(format!(".folderweave-recovery-{}", Uuid::new_v4()));
    fs::rename(&original, &retained).unwrap();
    copy_project(other.source.path(), f.source.path());
    assert!(catalog.commit(run, &browser, &mut store, s).is_err());
    let page = browser.load_rules(&mut store, s).unwrap();
    assert!(matches!(
        scope.current(&browser.project_root(&page.cursor).unwrap()),
        Err(ProjectError::IdentityChanged)
    ));
    assert!(catalog.begin(&browser, &mut store, s).is_err());
    fs::rename(
        &original,
        f.source
            .path()
            .join(format!(".folderweave-recovery-{}", Uuid::new_v4())),
    )
    .unwrap();
    assert!(catalog.begin(&browser, &mut store, s).is_err());
    assert!(scope
        .save(
            &browser,
            &page.cursor,
            "错误新建",
            StorageHint::Project,
            false
        )
        .is_err());
    assert!(!original.exists());
    fs::rename(&retained, &original).unwrap();
    fs::write(
        f.home.path().join(format!("bindings-{}.json", scope.space)),
        b"corrupt",
    )
    .unwrap();
    assert!(browser.load_rules(&mut store, s).is_ok());
    assert!(catalog.begin(&browser, &mut store, s).is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn identity_graph_files_without_tags_remain_available_for_review_only() {
    fork_graph_with_files(false);
}

#[cfg(target_os = "macos")]
#[test]
fn identity_older_copy_keeps_self_references_and_file_evidence_after_cross_root_relocation() {
    fork_graph_with_files(true);
}

#[cfg(target_os = "macos")]
fn fork_graph_with_files(relocate: bool) {
    use crate::graph::{Edit, NodeKind, TargetKind};
    let f = Projects::new();
    let (mut store, scope) = open(f.home.path());
    let (browser, page) = Browser::open(f.source.path()).unwrap();
    let c = page.cursor.as_str();
    let tabs = [(&browser, c, "原目录")];
    let org = scope.organization_current(c, &tabs).unwrap();
    scope
        .create_canvas(c, &tabs, &org.owner_revision, "草图")
        .unwrap();
    let canvas = store
        .overview(&scope.session, c, &tabs, None)
        .unwrap()
        .0
        .canvases[0]
        .id
        .clone();
    fs::write(f.source.path().join("合同"), "初版").unwrap();
    fs::create_dir(f.source.path().join("照片")).unwrap();
    scan(&browser, &mut store);
    let files = browser
        .graph_catalog(&mut store, &scope.session, "1")
        .unwrap()
        .resolve(None)
        .unwrap();
    for (target, kind) in [
        (TargetKind::File, NodeKind::FileReference),
        (TargetKind::Folder, NodeKind::FolderReference),
        (TargetKind::Project, NodeKind::Project),
        (TargetKind::Canvas, NodeKind::CanvasReference),
    ] {
        let grant = graph::Grant {
            cursor: c,
            tab_id: "原目录",
            files: Some(&files),
        };
        let graph = scope.graph_page(c, &tabs, &canvas).unwrap();
        let token = graph
            .targets(&grant)
            .unwrap()
            .targets
            .into_iter()
            .find(|t| t.kind == target)
            .unwrap()
            .id;
        let rev = graph.render(&[]).0.revision;
        graph
            .save(
                &scope,
                &tabs,
                c,
                &rev,
                Edit::Add {
                    kind,
                    label: None,
                    target: Some(token),
                },
                Some(grant),
            )
            .unwrap();
    }
    assert!(scope.disconnected_files(&browser, c).unwrap().is_empty());
    fs::copy(
        f.source.path().join(".folderweave/project.db"),
        f.copy.path().join(".folderweave/project.db"),
    )
    .unwrap();
    fs::write(f.copy.path().join("合同"), "同名不同件").unwrap();
    fs::create_dir(f.copy.path().join("照片")).unwrap();
    let moved = tempdir().unwrap();
    let retained = tempdir().unwrap();
    if relocate {
        copy_project(f.source.path(), moved.path());
        fs::rename(f.source.path(), retained.path().join("留存原目录")).unwrap();
        let (new_root, page) = Browser::open(moved.path()).unwrap();
        let plan = scope
            .identity_preview(&new_root, &page.cursor)
            .unwrap()
            .unwrap();
        assert!(plan.can_relocate);
        let saved = scope
            .identity_apply(
                &new_root,
                &page.cursor,
                &plan.token,
                IdentityAction::Relocate,
            )
            .unwrap();
        assert_eq!(saved.project.as_ref(), Some(&f.project));
    }
    drop((store, scope));
    let (mut store, scope) = open(f.home.path());
    let (copy, page) = Browser::open(f.copy.path()).unwrap();
    let c = page.cursor.as_str();
    let preview = scope.identity_preview(&copy, c).unwrap().unwrap();
    assert!(scope.disconnected_files(&copy, c).is_err());
    let graph = scope
        .graph_page(c, &[(&copy, c, "临时副本")], &canvas)
        .unwrap();
    let (readonly, locations) = graph.render(&[graph::Grant {
        cursor: c,
        tab_id: "临时副本",
        files: None,
    }]);
    assert!(!readonly.can_save);
    assert_eq!(locations.len(), 2);
    assert_eq!(readonly.nodes[2].label.as_deref(), Some("设计"));
    assert_eq!(readonly.nodes[3].label.as_deref(), Some("草图"));
    scope
        .identity_apply(&copy, c, &preview.token, IdentityAction::Fork)
        .unwrap();
    scan(&copy, &mut store);
    let files = copy
        .graph_catalog(&mut store, &scope.session, "1")
        .unwrap()
        .resolve(None)
        .unwrap();
    let graph = scope.graph_page(c, &[(&copy, c, "副本")], &canvas).unwrap();
    let (view, locations) = graph.render(&[graph::Grant {
        cursor: c,
        tab_id: "副本",
        files: Some(&files),
    }]);
    assert_eq!(locations.len(), 2);
    assert!(view.nodes[..2].iter().all(|n| n.label.is_none()));
    assert_eq!(view.nodes[2].label.as_deref(), Some("设计"));
    assert_eq!(view.nodes[3].label.as_deref(), Some("草图"));
    let review = scope.disconnected_files(&copy, c).unwrap();
    assert_eq!(review.len(), 2);
    assert!(review
        .iter()
        .all(|r| r.path.is_empty() && r.evidence.len() == 64));
    assert!(review.iter().any(|r| r.kind == TargetKind::Folder));
    assert!(review.iter().any(|r| r.kind == TargetKind::File));
}

#[cfg(target_os = "macos")]
#[test]
fn identity_rejects_revoked_mode_before_publishing_a_previously_approved_fork() {
    let f = Projects::new();
    let (mut store, scope) = open(f.home.path());
    let (browser, page) = Browser::open(f.copy.path()).unwrap();
    let plan = scope
        .identity_preview(&browser, &page.cursor)
        .unwrap()
        .unwrap();
    assert!(plan.can_fork);
    let changed = store
        .set_mode(&scope.session, AccessMode::ReadOnly)
        .unwrap();
    assert!(scope
        .identity_apply(&browser, &page.cursor, &plan.token, IdentityAction::Fork)
        .is_err());
    let readonly = store.project_scope(&changed.session).unwrap();
    let plan = readonly
        .identity_preview(&browser, &page.cursor)
        .unwrap()
        .unwrap();
    assert!(!plan.can_fork && !plan.can_relocate);
    assert_eq!(
        readonly
            .identity_apply(
                &browser,
                &page.cursor,
                &plan.token,
                IdentityAction::ReadOnly
            )
            .unwrap()
            .project,
        Some(f.project)
    );
    assert_eq!(fs::read_dir(f.copy.path()).unwrap().count(), 1);
}

#[test]
fn identity_temporary_copy_cannot_read_the_roots_earlier_persistent_catalog() {
    for graph in [false, true] {
        let f = Projects::new();
        let at = tempdir().unwrap();
        let (mut store, scope) = open(f.home.path());
        fs::write(at.path().join("以前的文件.txt"), "内容").unwrap();
        let (browser, _) = Browser::open(at.path()).unwrap();
        let record = scan(&browser, &mut store);
        copy_project(f.source.path(), at.path());
        assert!(scope.is_temporary(&browser).unwrap());
        if graph {
            assert!(browser
                .graph_catalog(&mut store, &scope.session, "1")
                .is_err());
        } else {
            assert!(browser
                .search_reader(&mut store, &scope.session, "1")
                .is_err());
        }
        assert_ne!(record, scan(&browser, &mut store));
    }
}

#[test]
fn identity_missing_registered_storage_allows_only_explicit_recovery_of_the_same_project() {
    let f = Projects::new();
    let other = Projects::new();
    let (mut store, scope) = open(f.home.path());
    let (browser, page) = Browser::open(f.source.path()).unwrap();
    let path = f.source.path().join(LOCAL);
    let staged = f
        .source
        .path()
        .join(format!(".folderweave-init-{}", Uuid::new_v4()));
    fs::rename(&path, &staged).unwrap();
    assert_eq!(scope.is_temporary(&browser), Ok(false));
    assert!(crate::browser::catalog::Catalog::default()
        .begin(&browser, &mut store, &scope.session)
        .is_err());
    assert!(scope
        .save(&browser, &page.cursor, "重复", StorageHint::Project, false)
        .is_err());
    let original = f.source.path().join("保留");
    fs::rename(&staged, &original).unwrap();
    fs::rename(other.source.path().join(LOCAL), &staged).unwrap();
    assert!(scope.migration_preview(&browser, &page.cursor).is_err());
    fs::rename(&staged, other.source.path().join(LOCAL)).unwrap();
    fs::rename(&original, &staged).unwrap();
    let plan = scope.migration_preview(&browser, &page.cursor).unwrap();
    assert!(plan.recovery);
    assert_eq!(
        scope
            .migration_apply(&browser, &page.cursor, &plan.token)
            .unwrap()
            .project,
        Some(f.project)
    );
}

#[test]
fn identity_blocked_project_rules_never_let_an_index_fall_back_to_unfiltered_entries() {
    use crate::browser::{
        catalog::{Catalog, CatalogError},
        IgnoreError,
    };
    use serde_json::json;
    for temporary in [true, false] {
        for problem in ["broken", "owner", "collision", "interrupted"] {
            let f = Projects::new();
            let (mut store, scope) = open(f.home.path());
            let s = &scope.session;
            let root = if temporary {
                f.copy.path()
            } else {
                f.source.path()
            };
            let (mut browser, page) = Browser::open(root).unwrap();
            let rules = root.join(".folderweaveignore");
            let line = |owner: &str| {
                format!(
                    "{}\n",
                    json!({"version":1,"owner":owner,"serial":1,"rules":[{"kind":"name","value":"私密"}]})
                )
            };
            fs::write(root.join("私密"), "受规则保护").unwrap();
            fs::write(&rules, line(&f.project.id)).unwrap();
            let mut catalog = Catalog::default();
            let run = catalog
                .begin(&browser, &mut store, s)
                .unwrap()
                .run()
                .unwrap();
            match problem {
                "broken" => fs::write(&rules, b"broken\n").unwrap(),
                "owner" => fs::write(&rules, line(&Uuid::new_v4().to_string())).unwrap(),
                "collision" => {
                    let filename = format!(
                        "ignore-{}-{}-{}.jsonl",
                        scope.space,
                        browser.root_key().unwrap(),
                        f.project.id
                    );
                    fs::write(f.home.path().join(filename), line(&f.project.id)).unwrap();
                }
                "interrupted" => {
                    fs::write(&rules, format!("{}partial", line(&f.project.id))).unwrap()
                }
                _ => unreachable!(),
            }
            if temporary {
                let token = scope
                    .identity_preview(&browser, &page.cursor)
                    .unwrap()
                    .unwrap()
                    .token;
                scope
                    .identity_apply(&browser, &page.cursor, &token, IdentityAction::ReadOnly)
                    .unwrap();
            }
            assert!(matches!(
                catalog.commit(run, &browser, &mut store, s),
                Err(CatalogError::Rules(IgnoreError::RulesChanged))
            ));
            let page = browser.load_rules(&mut store, s).unwrap();
            let view = browser.ignore_current(&mut store, s, &page.cursor).unwrap();
            assert_eq!(json!(view)["projectState"], "blocked");
            assert!(
                matches!(
                    catalog.begin(&browser, &mut store, s),
                    Err(CatalogError::Rules(IgnoreError::RulesChanged))
                ),
                "{problem}, temporary={temporary}"
            );
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn identity_fork_and_relocate_preserve_snapshots_and_clear_fork_operations() {
    let copy_with_snapshots = |src: &Path, dst: &Path| {
        copy_project(src, dst);
        let src_snaps = src.join(LOCAL).join(project::SNAPSHOTS_DIR);
        let dst_snaps = dst.join(LOCAL).join(project::SNAPSHOTS_DIR);
        fs::create_dir(&dst_snaps).unwrap();
        for entry in fs::read_dir(&src_snaps).unwrap() {
            let entry = entry.unwrap();
            fs::copy(entry.path(), dst_snaps.join(entry.file_name())).unwrap();
        }
    };

    // 1. Fork：保留快照历史与可核验正文、清空操作号作用域、原项目字节不变
    let home = tempdir().unwrap();
    let source = tempdir().unwrap();
    let copy = tempdir().unwrap();
    let payload = b"snapshot fork & relocate content";
    fs::write(source.path().join("设计.txt"), payload).unwrap();
    fs::write(copy.path().join("设计.txt"), payload).unwrap();
    let (mut store, scope) = open(home.path());
    let (browser, page) = Browser::open(source.path()).unwrap();
    let original = scope
        .save(
            &browser,
            &page.cursor,
            "快照副本",
            StorageHint::Project,
            false,
        )
        .unwrap()
        .project
        .unwrap();
    scan(&browser, &mut store);
    let view = store
        .snapshots_read(&scope.session, &browser, &page.cursor)
        .unwrap();
    let op_id = Uuid::new_v4().to_string();
    let cap = store
        .capture_snapshot(
            &scope.session,
            &browser,
            &page.cursor,
            snapshots::CaptureRequest {
                version: 1,
                operation_id: op_id.clone(),
                revision: view.revision,
                record_id: view.files[0].id.clone(),
                note: Some("原项目快照".into()),
            },
        )
        .unwrap();

    copy_with_snapshots(source.path(), copy.path());
    let src_db_before = fs::read(source.path().join(LOCAL).join("project.db")).unwrap();
    let src_blob_before = fs::read(
        source
            .path()
            .join(LOCAL)
            .join(project::SNAPSHOTS_DIR)
            .join(&cap.snapshot.sha256),
    )
    .unwrap();

    let (copy_browser, copy_page) = Browser::open(copy.path()).unwrap();
    let plan = scope
        .identity_preview(&copy_browser, &copy_page.cursor)
        .unwrap()
        .unwrap();
    assert!(plan.can_fork && !plan.can_relocate);
    let forked = scope
        .identity_apply(
            &copy_browser,
            &copy_page.cursor,
            &plan.token,
            IdentityAction::Fork,
        )
        .unwrap()
        .project
        .unwrap();
    assert_ne!(forked.id, original.id);

    // 原项目字节完全不变
    assert_eq!(
        fs::read(source.path().join(LOCAL).join("project.db")).unwrap(),
        src_db_before
    );
    assert_eq!(
        fs::read(
            source
                .path()
                .join(LOCAL)
                .join(project::SNAPSHOTS_DIR)
                .join(&cap.snapshot.sha256)
        )
        .unwrap(),
        src_blob_before
    );

    // 独立副本保留快照历史与可核验正文
    scan(&copy_browser, &mut store);
    let forked_view = store
        .snapshots_read(&scope.session, &copy_browser, &copy_page.cursor)
        .unwrap();
    assert_eq!(forked_view.snapshots.len(), 1);
    assert_eq!(forked_view.snapshots[0].id, cap.snapshot.id);
    assert!(
        store
            .verify_snapshot(
                &scope.session,
                &copy_browser,
                &copy_page.cursor,
                &cap.snapshot.id
            )
            .unwrap()
            .verified
    );
    // Fork 已清空原操作号：可用原 op_id 在独立副本上发起全新捕获而不会触发 OpConflict 或假重放
    let new_file_id = forked_view
        .files
        .iter()
        .find(|f| f.available && f.path.join("/") == "设计.txt")
        .unwrap()
        .id
        .clone();
    let forked_cap = store
        .capture_snapshot(
            &scope.session,
            &copy_browser,
            &copy_page.cursor,
            snapshots::CaptureRequest {
                version: 1,
                operation_id: op_id,
                revision: forked_view.revision,
                record_id: new_file_id,
                note: Some("副本新捕获".into()),
            },
        )
        .unwrap();
    assert!(!forked_cap.replayed);
    assert!(forked_cap.reused_blob);
    assert_eq!(forked_cap.summary.total_snapshots, 2);
    assert_eq!(forked_cap.summary.unique_blobs, 1);

    // 2. Relocate：跨根迁址保留原项目 ID、快照历史、可核验正文及操作号记录
    let moved = tempdir().unwrap();
    fs::write(moved.path().join("设计.txt"), payload).unwrap();
    copy_with_snapshots(source.path(), moved.path());
    drop((browser, page));
    drop(source); // 原目录已离场，允许迁址

    let (moved_browser, moved_page) = Browser::open(moved.path()).unwrap();
    let relocate_plan = scope
        .identity_preview(&moved_browser, &moved_page.cursor)
        .unwrap()
        .unwrap();
    assert!(relocate_plan.can_relocate);
    let relocated = scope
        .identity_apply(
            &moved_browser,
            &moved_page.cursor,
            &relocate_plan.token,
            IdentityAction::Relocate,
        )
        .unwrap()
        .project
        .unwrap();
    assert_eq!(relocated.id, original.id);
    scan(&moved_browser, &mut store);
    let moved_view = store
        .snapshots_read(&scope.session, &moved_browser, &moved_page.cursor)
        .unwrap();
    assert_eq!(moved_view.snapshots.len(), 1);
    assert_eq!(moved_view.snapshots[0].id, cap.snapshot.id);
    assert!(
        store
            .verify_snapshot(
                &scope.session,
                &moved_browser,
                &moved_page.cursor,
                &cap.snapshot.id
            )
            .unwrap()
            .verified
    );
}
