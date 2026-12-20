use super::*;
use crate::browser::catalog::{Catalog, CatalogError, CatalogView};
use std::fs;
use tempfile::{tempdir, TempDir};

struct Sample {
    root: TempDir,
    home: TempDir,
    browser: Browser,
    session: String,
    cursor: String,
    store: WorkspaceStore,
}

impl Sample {
    fn new() -> Self {
        let home = tempdir().unwrap();
        let root = tempdir().unwrap();
        let (browser, page) = Browser::open(root.path()).unwrap();
        let mut store = WorkspaceStore::open(home.path()).unwrap();
        let session = store.current().unwrap().session;
        store
            .project_scope(&session)
            .unwrap()
            .save(&browser, &page.cursor, "项目", StorageHint::Project, false)
            .unwrap();
        Self {
            root,
            home,
            browser,
            session,
            cursor: page.cursor,
            store,
        }
    }

    fn scan(&mut self) -> CatalogView {
        let mut catalog = Catalog::default();
        for attempt in 0..3 {
            let run = catalog
                .begin(&self.browser, &mut self.store, &self.session)
                .unwrap()
                .run()
                .unwrap();
            match catalog.commit(run, &self.browser, &mut self.store, &self.session) {
                Err(CatalogError::RescanRequired) if attempt < 2 => continue,
                result => return result.unwrap(),
            }
        }
        unreachable!()
    }

    fn review(&mut self) -> View {
        self.store
            .file_review(&self.session, &self.browser, &self.cursor)
            .unwrap()
    }
}

fn item<'a>(view: &'a View, path: &str, state: &str) -> &'a Item {
    view.items
        .iter()
        .find(|i| i.path.join("/") == path && i.state == state)
        .unwrap_or_else(|| panic!("未找到 {path} / {state}，实际为 {view:?}"))
}

#[test]
fn review_distinguishes_on_disk_replacement_rename_missing_and_hard_links() {
    let mut s = Sample::new();
    let at = |name: &str| s.root.path().join(name);
    for name in ["草稿.txt", "合同.txt", "已移除", "链接.txt"] {
        fs::write(at(name), "内容").unwrap();
    }
    let before = s.scan();
    let old_id = |name: &str| &before.records.iter().find(|r| r.path == [name]).unwrap().id;
    let root = s.root.path();
    fs::create_dir(root.join("资料")).unwrap();
    fs::rename(root.join("草稿.txt"), root.join("资料/草稿.txt")).unwrap();
    fs::rename(root.join("合同.txt"), s.home.path().join("原件")).unwrap();
    fs::write(root.join("合同.txt"), "内容").unwrap();
    fs::remove_file(root.join("已移除")).unwrap();
    fs::hard_link(root.join("链接.txt"), root.join("链接二.txt")).unwrap();
    s.scan();
    let view = s.review();
    assert!(view.can_reconnect);
    let old = item(&view, "合同.txt", "replaced");
    let new = item(&view, "合同.txt", "replacement");
    assert_eq!(&old.id, old_id("合同.txt"));
    assert!(!old.available && !old.can_target);
    assert!(new.available && new.can_target);
    assert_ne!(old.id, new.id);
    assert_eq!(
        &item(&view, "资料/草稿.txt", "present").id,
        old_id("草稿.txt")
    );
    assert!(!item(&view, "已移除", "missing").available);
    for name in ["链接.txt", "链接二.txt"] {
        let link = item(&view, name, "hardLink");
        assert!(link.available && !link.can_target);
    }
    assert_eq!(view.history.len(), 1);
    assert_eq!(view.history[0].from, ["草稿.txt"]);
    assert_eq!(view.history[0].to, ["资料", "草稿.txt"]);
    assert_eq!(view.history[0].kind, "renamed");
    s.scan();
    assert_eq!(s.review().revision, view.revision);
}

#[test]
fn explicit_comparison_never_merges_duplicates_or_reads_a_stale_selection() {
    let mut s = Sample::new();
    for name in ["A", "B"] {
        fs::write(s.root.path().join(name), "字节相同").unwrap();
    }
    s.scan();
    let view = s.review();
    let a = &item(&view, "A", "present").id;
    let b = &item(&view, "B", "present").id;
    let compare = |s: &mut Sample, a: &str, b: &str| {
        s.store
            .file_compare(&s.session, &s.browser, &s.cursor, &view.revision, a, b)
    };
    assert_ne!(a, b);
    assert!(compare(&mut s, a, b).unwrap().same_content);
    assert!(compare(&mut s, a, a).is_err());
    assert_eq!(s.review().revision, view.revision);
    fs::write(s.root.path().join("A"), "改变").unwrap();
    assert!(compare(&mut s, a, b).is_err());
    s.scan();
    assert!(matches!(compare(&mut s, a, b), Err(StorageChanged)));
    let updated = s.review();
    assert!(
        !s.store
            .file_compare(&s.session, &s.browser, &s.cursor, &updated.revision, a, b)
            .unwrap()
            .same_content
    );
}

fn reconnect(s: &mut Sample, view: &View, source: &str, target: &str) -> Result<()> {
    s.store.file_reconnect(
        &s.session,
        &s.browser,
        &s.cursor,
        &view.revision,
        source,
        target,
    )
}

#[test]
fn reconnect_keeps_the_original_record_and_rejects_old_revisions_after_reopen() {
    let mut s = Sample::new();
    let path = s.root.path().join("合同");
    fs::write(&path, "原件").unwrap();
    let old = s.scan().records[0].id.clone();
    fs::rename(&path, s.home.path().join("旧件")).unwrap();
    fs::write(&path, "替换件").unwrap();
    s.scan();
    let view = s.review();
    let target = &item(&view, "合同", "replacement").id;
    reconnect(&mut s, &view, &old, target).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "替换件");
    assert_eq!(reconnect(&mut s, &view, &old, target), Err(StorageChanged));
    drop(s.store);
    s.store = WorkspaceStore::open(s.home.path()).unwrap();
    s.session = s.store.current().unwrap().session;
    let now = s.scan();
    assert_eq!(now.records.len(), 1);
    assert_eq!(now.records[0].id, old);
    assert_eq!(now.records[0].state, "present");
    let saved = s.review();
    assert_eq!(item(&saved, "合同", "present").id, old);
    assert_eq!(saved.history.len(), 1);
    assert_eq!(saved.history[0].kind, "reconnected");
    assert_eq!(saved.history[0].from, ["合同"]);
    assert_eq!(saved.history[0].to, ["合同"]);
    fs::rename(
        s.home.path().join("旧件"),
        s.root.path().join("旧件重新出现"),
    )
    .unwrap();
    s.scan();
    assert_ne!(item(&s.review(), "旧件重新出现", "present").id, old);
}

#[test]
fn reconnect_resolves_authorized_cross_project_and_local_canvases_without_writing_other_projects() {
    use crate::graph::{Edit, NodeKind, TargetKind};
    let mut s = Sample::new();
    let external = tempdir().unwrap();
    let (external_browser, page) = Browser::open(external.path()).unwrap();
    let scope = s.store.project_scope(&s.session).unwrap();
    scope
        .save(
            &external_browser,
            &page.cursor,
            "其他项目",
            StorageHint::Project,
            false,
        )
        .unwrap();
    fs::write(s.root.path().join("原件"), "文件").unwrap();
    fs::write(s.root.path().join("已核对"), "其他内容").unwrap();
    let old = s
        .scan()
        .records
        .into_iter()
        .find(|r| r.path == ["原件"])
        .unwrap()
        .id;
    let mut canvases = Vec::new();
    for (root, title) in [
        (&s.browser, "甲"),
        (&s.browser, "乙"),
        (&external_browser, "丙"),
        (&external_browser, "丁"),
    ] {
        let c = root.cursor();
        let tabs = [
            (root, c, "本项目"),
            (&s.browser, s.cursor.as_str(), "供图源"),
        ];
        let org = scope.organization_current(c, &tabs).unwrap();
        scope
            .create_canvas(c, &tabs, &org.owner_revision, title)
            .unwrap();
        let canvas = s
            .store
            .overview(&s.session, c, &tabs, None)
            .unwrap()
            .0
            .canvases
            .into_iter()
            .find(|x| x.name == title)
            .unwrap()
            .id;
        let files = s
            .browser
            .graph_catalog(&mut s.store, &s.session, "1")
            .unwrap()
            .resolve(None)
            .unwrap();
        let grant = graph::Grant {
            cursor: &s.cursor,
            tab_id: "目录",
            files: Some(&files),
        };
        let graph = scope.graph_page(c, &tabs, &canvas).unwrap();
        let token = graph
            .targets(&grant)
            .unwrap()
            .targets
            .into_iter()
            .find(|t| {
                t.kind == TargetKind::File
                    && t.path
                        == [if title == "丁" {
                            "已核对"
                        } else {
                            "原件"
                        }]
            })
            .unwrap()
            .id;
        let revision = graph.render(&[]).0.revision;
        graph
            .save(
                &scope,
                &tabs,
                c,
                &revision,
                Edit::Add {
                    kind: NodeKind::FileReference,
                    label: None,
                    target: Some(token),
                },
                Some(grant),
            )
            .unwrap();
        canvases.push(canvas);
    }
    let untouched = fs::read(external.path().join(".folderweave/project.db")).unwrap();
    fs::rename(s.root.path().join("原件"), s.home.path().join("保留")).unwrap();
    s.scan();
    let view = s.review();
    let target = &item(&view, "已核对", "present").id;
    reconnect(&mut s, &view, &old, target).unwrap();
    for destination in ["已核对", "再次重连"] {
        if destination == "再次重连" {
            fs::remove_file(s.root.path().join("已核对")).unwrap();
            fs::write(s.root.path().join(destination), "再次核对").unwrap();
            s.scan();
            let view = s.review();
            let target = &item(&view, destination, "present").id;
            reconnect(&mut s, &view, &old, target).unwrap();
        }
        let now = s.scan();
        for (index, canvas) in canvases.iter().enumerate() {
            let root = if index >= 2 {
                &external_browser
            } else {
                &s.browser
            };
            let c = root.cursor();
            let tabs = [
                (root, c, "本项目"),
                (&s.browser, s.cursor.as_str(), "供图源"),
            ];
            let graph = scope.graph_page(c, &tabs, canvas).unwrap();
            let files = s
                .browser
                .graph_catalog(&mut s.store, &s.session, &now.revision)
                .unwrap()
                .resolve(Some(&graph.references(&s.cursor)))
                .unwrap();
            let (view, links) = graph.render(&[graph::Grant {
                cursor: &s.cursor,
                tab_id: "目录",
                files: Some(&files),
            }]);
            assert_eq!(links.len(), 1, "画布序号 {index}, {destination}");
            assert_eq!(view.nodes[0].label.as_deref(), Some(destination));
            assert_eq!(links.values().next().unwrap().path, [destination]);
            assert!(graph.render(&[]).1.is_empty());
        }
    }
    assert_eq!(
        fs::read(external.path().join(".folderweave/project.db")).unwrap(),
        untouched
    );
}

#[test]
fn reconnect_rechecks_each_name_before_publication_even_for_case_only_changes() {
    let mut s = Sample::new();
    fs::write(s.root.path().join("original"), "原件").unwrap();
    let old = s.scan().records[0].id.clone();
    fs::remove_file(s.root.path().join("original")).unwrap();
    fs::create_dir(s.root.path().join("Candidate")).unwrap();
    fs::write(s.root.path().join("Candidate/New.txt"), "目标").unwrap();
    s.scan();
    let view = s.review();
    let target = &item(&view, "Candidate/New.txt", "present").id;
    let bytes = fs::read(s.root.path().join(".folderweave/project.db")).unwrap();
    fs::rename(
        s.root.path().join("Candidate"),
        s.root.path().join("CANDIDATE"),
    )
    .unwrap();
    assert_eq!(reconnect(&mut s, &view, &old, target), Err(StorageChanged));
    fs::rename(
        s.root.path().join("CANDIDATE"),
        s.root.path().join("Candidate"),
    )
    .unwrap();
    fs::rename(
        s.root.path().join("Candidate/New.txt"),
        s.root.path().join("Candidate/NEW.txt"),
    )
    .unwrap();
    assert_eq!(reconnect(&mut s, &view, &old, target), Err(StorageChanged));
    assert_eq!(
        fs::read(s.root.path().join(".folderweave/project.db")).unwrap(),
        bytes
    );
}

fn tag(s: &mut Sample, record: &str, scope: crate::metadata::Scope, name: &str) {
    use crate::metadata::MetadataAccess;
    use serde_json::json;
    let current = s
        .store
        .metadata_current(&s.session, &s.browser, &s.cursor, scope)
        .unwrap();
    let create=serde_json::from_value(json!({"version":1,"scope":scope,"confirmed":true,"revision":current.revision,"action":{"op":"createTag","name":name,"color":"#1188aa","icon":"star"}})).unwrap();
    let tags = s
        .store
        .metadata_apply(
            &s.session,
            &s.browser,
            &s.cursor,
            create,
            MetadataAccess::default(),
        )
        .unwrap();
    let add=serde_json::from_value(json!({"version":1,"scope":scope,"confirmed":true,"revision":tags.revision,"action":{"op":"tag","recordIds":[record],"tagIds":[tags.tags.iter().find(|tag|tag.name==name).unwrap().id],"remove":false}})).unwrap();
    s.store
        .metadata_apply(
            &s.session,
            &s.browser,
            &s.cursor,
            add,
            MetadataAccess {
                records: &[record.into()],
                ..Default::default()
            },
        )
        .unwrap();
}

#[cfg(target_os = "macos")]
#[test]
fn disconnected_folder_in_a_fork_reconnects_only_after_confirmation_and_keeps_project_tags() {
    use crate::metadata::Scope;
    let mut s = Sample::new();
    fs::create_dir(s.root.path().join("素材")).unwrap();
    let id = s.scan().records[0].id.clone();
    tag(&mut s, &id, Scope::Project, "已核对");
    let copy = tempdir().unwrap();
    fs::create_dir(copy.path().join(LOCAL)).unwrap();
    for name in ["project.db", "project.json"] {
        fs::copy(
            s.root.path().join(LOCAL).join(name),
            copy.path().join(LOCAL).join(name),
        )
        .unwrap();
    }
    fs::create_dir(copy.path().join("素材")).unwrap();
    let (browser, page) = Browser::open(copy.path()).unwrap();
    let owner = s.store.project_scope(&s.session).unwrap();
    let plan = owner
        .identity_preview(&browser, &page.cursor)
        .unwrap()
        .unwrap();
    owner
        .identity_apply(&browser, &page.cursor, &plan.token, IdentityAction::Fork)
        .unwrap();
    s.browser = browser;
    s.cursor = page.cursor;
    let other = s.scan().records[0].id.clone();
    assert_ne!(other, id);
    for hide in [true, false] {
        let current = s
            .browser
            .ignore_current(&mut s.store, &s.session, &s.cursor)
            .unwrap();
        let rules = if hide {
            serde_json::json!([{"kind":"directory","value":"素材"}])
        } else {
            serde_json::json!([])
        };
        let edit=serde_json::from_value(serde_json::json!({"version":1,"scope":"project","revision":current.revision,"rules":rules,"followGit":true,"allowFile":true})).unwrap();
        s.cursor = s
            .browser
            .ignore_save(&mut s.store, &s.session, &s.cursor, edit)
            .unwrap()
            .cursor;
        s.scan();
        if hide {
            let masked = serde_json::to_string(&s.review()).unwrap();
            assert!(!masked.contains("素材") && !masked.contains(&id));
        }
    }
    let view = s.review();
    assert_eq!(item(&view, "素材", "disconnected").id, id);
    assert_eq!(item(&view, "素材", "present").id, other);
    reconnect(&mut s, &view, &id, &other).unwrap();
    let current = s.scan();
    assert_eq!(current.records.len(), 1);
    assert_eq!(current.records[0].id, id);
    assert!(owner
        .disconnected_files(&s.browser, &s.cursor)
        .unwrap()
        .is_empty());
    let metadata = s
        .store
        .metadata_current(&s.session, &s.browser, &s.cursor, Scope::Project)
        .unwrap();
    assert_eq!(metadata.assignments[0].record_id, id);
    assert_eq!(
        metadata.assignments[0].tag_ids,
        [metadata.tags[0].id.clone()]
    );
}

#[test]
fn missing_files_preserve_space_and_project_tags_while_occupied_or_changed_targets_are_rejected() {
    use crate::metadata::Scope;
    let mut s = Sample::new();
    for name in ["原件", "有标签", "新目标"] {
        fs::write(s.root.path().join(name), "内容").unwrap();
    }
    s.scan();
    let first = s.review();
    let old = &item(&first, "原件", "present").id;
    let occupied = &item(&first, "有标签", "present").id;
    let target = &item(&first, "新目标", "present").id;
    tag(&mut s, old, Scope::Project, "已确认");
    tag(&mut s, old, Scope::Space, "空间确认");
    tag(&mut s, occupied, Scope::Project, "目标独立标签");
    fs::remove_file(s.root.path().join("原件")).unwrap();
    s.scan();
    let view = s.review();
    assert!(!item(&view, "有标签", "present").can_target);
    assert_eq!(reconnect(&mut s, &view, old, occupied), Err(StorageChanged));
    let before = fs::read(s.root.path().join(".folderweave/project.db")).unwrap();
    fs::write(s.root.path().join("新目标"), "变化后内容").unwrap();
    assert_eq!(reconnect(&mut s, &view, old, target), Err(StorageChanged));
    assert_eq!(
        fs::read(s.root.path().join(".folderweave/project.db")).unwrap(),
        before
    );
    s.scan();
    let fresh = s.review();
    reconnect(&mut s, &fresh, old, target).unwrap();
    s.scan();
    assert_eq!(item(&s.review(), "新目标", "present").id, *old);
    for level in [Scope::Project, Scope::Space] {
        let metadata = s
            .store
            .metadata_current(&s.session, &s.browser, &s.cursor, level)
            .unwrap();
        assert!(metadata
            .assignments
            .iter()
            .any(|row| row.record_id == *old && !row.tag_ids.is_empty()));
    }
}

#[test]
fn confirmed_replacement_stays_resolved_when_multiple_old_files_shared_the_path() {
    let mut s = Sample::new();
    let path = s.root.path().join("资料");
    fs::write(&path, "最初").unwrap();
    let old = s.scan().records[0].id.clone();
    for alternate in ["中间", "最终"] {
        fs::rename(&path, s.home.path().join(alternate)).unwrap();
        fs::write(&path, alternate).unwrap();
        s.scan();
    }
    let view = s.review();
    let target = &item(&view, "资料", "replacement").id;
    reconnect(&mut s, &view, &old, target).unwrap();
    let now = s.scan();
    assert_eq!(now.records.len(), 2);
    let row = now.records.iter().find(|r| r.id == old).unwrap();
    assert_eq!(row.state, "present");
    let view = s.review();
    assert_eq!(item(&view, "资料", "present").id, old);
    assert!(!item(&view, "资料", "present").can_target);
    assert_ne!(item(&view, "资料", "replaced").id, old);
}

#[test]
fn file_review_v1_matches_the_shared_wire_example() {
    use serde_json::{json, Value};
    let sample: Value =
        serde_json::from_str(include_str!("../../../../../tests/file-review-v1.json")).unwrap();
    let make =
        |id: &str, path: &[&str], kind: &str, state: &str, available: bool, can_target: bool| {
            Item {
                id: id.into(),
                path: path.iter().map(|s| s.to_string()).collect(),
                kind: kind.into(),
                state: state.into(),
                available,
                can_target,
            }
        };
    let view = View {
        version: 1,
        revision: "checked-snapshot".into(),
        can_reconnect: true,
        history_limited: false,
        items: vec![
            make("old", &["合同.txt"], "file", "replaced", false, false),
            make("new", &["合同.txt"], "file", "replacement", true, true),
            make(
                "other",
                &["资料", "草稿.txt"],
                "file",
                "present",
                true,
                true,
            ),
            make("prior", &[], "folder", "disconnected", false, false),
            make("alias", &["链接.txt"], "file", "hardLink", true, false),
        ],
        history: vec![History {
            from: vec!["草稿.txt".into()],
            to: vec!["资料".into(), "草稿.txt".into()],
            kind: "renamed".into(),
        }],
    };
    assert_eq!(json!(view), sample["view"]);
    assert_eq!(
        json!(Comparison {
            version: 1,
            same_content: true
        }),
        sample["comparison"]
    );
    assert_eq!(json!(StorageChanged), sample["conflict"]);
}

#[test]
fn earlier_spaces_accept_the_full_confirmed_chain_and_keep_their_own_alias() {
    use crate::metadata::Scope;
    let mut s = Sample::new();
    let alpha = s.store.current().unwrap().active_id;
    fs::write(s.root.path().join("原件"), "A").unwrap();
    let local = s.scan().records[0].id.clone();
    tag(&mut s, &local, Scope::Space, "我的记录");
    let beta = s.store.create(&s.session, "乙").unwrap();
    s.session = beta.session;
    let shared = s.scan().records[0].id.clone();
    assert_ne!(local, shared);
    tag(&mut s, &shared, Scope::Project, "共享项目记录");
    s.session = s.store.switch(&s.session, &alpha).unwrap().session;
    assert_eq!(s.scan().records[0].id, shared);
    s.session = s.store.switch(&s.session, &beta.active_id).unwrap().session;
    for (old_name, next) in [("原件", "第一次"), ("第一次", "第二次")] {
        fs::rename(s.root.path().join(old_name), s.home.path().join(old_name)).unwrap();
        fs::write(s.root.path().join(next), next).unwrap();
        s.scan();
        let view = s.review();
        reconnect(&mut s, &view, &shared, &item(&view, next, "present").id).unwrap();
        assert_eq!(s.scan().records[0].id, shared);
    }
    s.session = s.store.switch(&s.session, &alpha).unwrap().session;
    let metadata = s
        .store
        .metadata_current(&s.session, &s.browser, &s.cursor, Scope::Space)
        .unwrap();
    assert_eq!(metadata.assignments[0].record_id, shared);
    assert_eq!(s.scan().records[0].id, shared);
    fs::rename(s.root.path().join("第二次"), s.home.path().join("第二次")).unwrap();
    fs::write(s.root.path().join("第三次"), "C").unwrap();
    s.scan();
    let view = s.review();
    reconnect(&mut s, &view, &shared, &item(&view, "第三次", "present").id).unwrap();
    assert_eq!(s.scan().records[0].id, shared);
    let metadata = s
        .store
        .metadata_current(&s.session, &s.browser, &s.cursor, Scope::Space)
        .unwrap();
    assert_eq!(metadata.assignments[0].record_id, shared);
    assert_eq!(metadata.tags[0].count, 1);
    s.session = s.store.switch(&s.session, &beta.active_id).unwrap().session;
    assert_eq!(s.scan().records[0].id, shared);
}

#[test]
fn original_returning_at_a_unique_new_name_recovers_its_id_but_the_candidate_does_not() {
    let mut s = Sample::new();
    let file = s.root.path().join("原名");
    fs::write(&file, "A").unwrap();
    let old = s.scan().records[0].id.clone();
    tag(&mut s, &old, crate::metadata::Scope::Project, "确认");
    let parked = s.home.path().join("移出");
    fs::rename(&file, &parked).unwrap();
    fs::write(&file, "B").unwrap();
    s.scan();
    let candidate = item(&s.review(), "原名", "replacement").id.clone();
    s.scan();
    assert_eq!(item(&s.review(), "原名", "replacement").id, candidate);
    fs::rename(&parked, s.root.path().join("新位置")).unwrap();
    s.scan();
    let view = s.review();
    assert_eq!(item(&view, "新位置", "present").id, old);
    assert_eq!(item(&view, "原名", "replacement").id, candidate);
}

#[test]
fn current_rules_also_redact_a_renamed_files_old_location() {
    let mut s = Sample::new();
    fs::write(s.root.path().join("secret.txt"), "内容").unwrap();
    s.scan();
    fs::rename(
        s.root.path().join("secret.txt"),
        s.root.path().join("public.txt"),
    )
    .unwrap();
    s.scan();
    assert_eq!(s.review().history.len(), 1);
    fs::write(s.root.path().join(".gitignore"), "secret.txt\n").unwrap();
    s.scan();
    let masked = s.review();
    assert!(!serde_json::to_string(&masked)
        .unwrap()
        .contains("secret.txt"));
    assert!(masked.history.is_empty());
    fs::write(s.root.path().join(".gitignore"), "").unwrap();
    s.scan();
    assert_eq!(s.review().history[0].from, ["secret.txt"]);
}

#[test]
fn history_budget_preserves_current_records_and_reports_omitted_old_positions() {
    let mut s = Sample::new();
    let contents = s.root.path().join("目录");
    fs::create_dir(&contents).unwrap();
    for number in 0..600 {
        fs::write(contents.join(number.to_string()), "").unwrap();
    }
    s.scan();
    fs::rename(contents, s.root.path().join("改名")).unwrap();
    s.scan();
    let view = s.review();
    assert_eq!(view.items.len(), 601);
    assert!(view.history.len() <= 512);
    assert_eq!(serde_json::to_value(&view).unwrap()["historyLimited"], true);
    s.scan();
    assert_eq!(s.review().revision, view.revision);
}

#[test]
fn repeated_renames_retain_the_latest_positions_and_preserve_the_original_record() {
    let mut s = Sample::new();
    fs::write(s.root.path().join("0"), "").unwrap();
    let id = s.scan().records[0].id.clone();
    for i in 1..=10 {
        fs::rename(
            s.root.path().join((i - 1).to_string()),
            s.root.path().join(i.to_string()),
        )
        .unwrap();
        s.scan();
    }
    let view = s.review();
    assert_eq!(item(&view, "10", "present").id, id);
    assert_eq!(view.history.len(), 8);
    assert_eq!(view.history.first().unwrap().from, ["2"]);
    assert_eq!(view.history.last().unwrap().to, ["10"]);
    assert_eq!(serde_json::to_value(&view).unwrap()["historyLimited"], true);
}

#[test]
fn returning_to_the_original_path_restores_only_the_proven_single_link_record() {
    use crate::metadata::Scope;
    let mut s = Sample::new();
    let path = s.root.path().join("合同");
    fs::write(&path, "同内容").unwrap();
    let id = s.scan().records[0].id.clone();
    tag(&mut s, &id, Scope::Project, "原件");
    let parked = s.home.path().join("移出的原件");
    fs::rename(&path, &parked).unwrap();
    let mut replacements = Vec::new();
    for number in 0..2 {
        fs::write(&path, "同内容").unwrap();
        s.scan();
        let other = item(&s.review(), "合同", "replacement").id.clone();
        assert_ne!(id, other);
        assert!(!replacements.contains(&other));
        replacements.push(other);
        fs::rename(&path, s.home.path().join(format!("另存{number}"))).unwrap();
    }
    fs::rename(parked, &path).unwrap();
    for _ in 0..2 {
        let catalog = s.scan();
        let view = s.review();
        let active = item(&view, "合同", "present");
        assert!(active.available && !active.can_target);
        assert_eq!(active.id, id);
        for other in &replacements {
            assert!(view
                .items
                .iter()
                .any(|it| &it.id == other && !it.available && it.state == "replaced"));
        }
        let files = s
            .browser
            .graph_catalog(&mut s.store, &s.session, &catalog.revision)
            .unwrap()
            .resolve_record(&id)
            .unwrap();
        assert!(files.verifies_record(&id));
        let meta = s
            .store
            .metadata_current(&s.session, &s.browser, &s.cursor, Scope::Project)
            .unwrap();
        assert_eq!(meta.assignments[0].record_id, id);
    }
    fs::hard_link(&path, s.root.path().join("别名")).unwrap();
    let linked = s.scan();
    let files = s
        .browser
        .graph_catalog(&mut s.store, &s.session, &linked.revision)
        .unwrap()
        .resolve_record(&id)
        .unwrap();
    assert!(!files.verifies_record(&id));
    let view = s.review();
    assert!(!item(&view, "合同", "hardLink").can_target);
    assert_ne!(item(&view, "别名", "hardLink").id, id);
}

#[test]
fn another_spaces_target_and_source_keep_their_tags_and_authorized_graph_records() {
    use crate::{
        graph::{Edit, NodeKind, TargetKind},
        metadata::Scope,
    };
    for (both, shared, skip) in [
        (false, true, false),
        (true, true, false),
        (true, false, false),
        (true, false, true),
    ] {
        let mut s = Sample::new();
        let alpha = s.store.current().unwrap().active_id;
        for name in ["原件", "新目标"] {
            fs::write(s.root.path().join(name), name).unwrap();
        }
        s.scan();
        let first = s.review();
        let source = &item(&first, "原件", "present").id;
        let target = &item(&first, "新目标", "present").id;
        if !both {
            tag(&mut s, source, Scope::Project, "共享标签");
        }
        let beta = s.store.create(&s.session, "乙").unwrap();
        s.session = beta.session;
        let catalog = s.scan();
        let second = s.review();
        let old_local = &item(&second, "原件", "present").id;
        let local = &item(&second, "新目标", "present").id;
        assert_ne!(local, target);
        assert_eq!(source == old_local, !both);
        tag(&mut s, local, Scope::Space, "乙的目标标签");
        if both {
            tag(&mut s, old_local, Scope::Space, "乙的原件标签");
        }
        let canvas = {
            let scope = s.store.project_scope(&s.session).unwrap();
            let c = &s.cursor;
            let tabs = [(&s.browser, c.as_str(), "本项目")];
            let org = scope.organization_current(c, &tabs).unwrap();
            scope
                .create_canvas(c, &tabs, &org.owner_revision, "乙图")
                .unwrap();
            let canvas = s
                .store
                .overview(&s.session, c, &tabs, None)
                .unwrap()
                .0
                .canvases[0]
                .id
                .clone();
            let files = s
                .browser
                .graph_catalog(&mut s.store, &s.session, &catalog.revision)
                .unwrap()
                .resolve(None)
                .unwrap();
            for name in ["原件", "新目标"] {
                let grant = graph::Grant {
                    cursor: c,
                    tab_id: "目录",
                    files: Some(&files),
                };
                let graph = scope.graph_page(c, &tabs, &canvas).unwrap();
                let token = graph
                    .targets(&grant)
                    .unwrap()
                    .targets
                    .into_iter()
                    .find(|t| t.kind == TargetKind::File && t.path == [name])
                    .unwrap()
                    .id;
                let revision = graph.render(&[]).0.revision;
                graph
                    .save(
                        &scope,
                        &tabs,
                        c,
                        &revision,
                        Edit::Add {
                            kind: NodeKind::FileReference,
                            label: None,
                            target: Some(token),
                        },
                        Some(grant),
                    )
                    .unwrap();
            }
            canvas
        };
        s.session = s.store.switch(&s.session, &alpha).unwrap().session;
        if both && shared {
            tag(&mut s, source, Scope::Project, "共享标签");
            s.session = s.store.switch(&s.session, &beta.active_id).unwrap().session;
            s.scan();
            assert_eq!(item(&s.review(), "原件", "present").id, *source);
            s.session = s.store.switch(&s.session, &alpha).unwrap().session;
        }
        fs::rename(s.root.path().join("原件"), s.home.path().join("移出的原件")).unwrap();
        s.scan();
        let selected = s.review();
        reconnect(&mut s, &selected, source, target).unwrap();
        s.scan();
        let active = if skip {
            fs::rename(s.root.path().join("新目标"), s.home.path().join("中间目标")).unwrap();
            fs::write(s.root.path().join("末次目标"), "下一次").unwrap();
            s.scan();
            let view = s.review();
            reconnect(
                &mut s,
                &view,
                source,
                &item(&view, "末次目标", "present").id,
            )
            .unwrap();
            s.scan();
            "末次目标"
        } else {
            "新目标"
        };
        s.session = s.store.switch(&s.session, &beta.active_id).unwrap().session;
        for pass in 0..3 {
            let label = if pass == 2 { "后续目标" } else { active };
            if pass == 2 {
                fs::rename(s.root.path().join(active), s.home.path().join("保留目标")).unwrap();
                fs::write(s.root.path().join(label), "后续").unwrap();
                s.scan();
                let selection = s.review();
                reconnect(
                    &mut s,
                    &selection,
                    source,
                    &item(&selection, label, "present").id,
                )
                .unwrap();
            }
            let result = s.scan();
            assert_eq!(result.records.len(), 1);
            assert_eq!(result.records[0].id, *source);
            let metadata = s
                .store
                .metadata_current(&s.session, &s.browser, &s.cursor, Scope::Space)
                .unwrap();
            assert_eq!(metadata.assignments.len(), 1);
            assert_eq!(metadata.assignments[0].record_id, *source);
            assert_eq!(
                metadata.assignments[0].tag_ids.len(),
                if both { 2 } else { 1 }
            );
            if both {
                let edit=serde_json::from_value(serde_json::json!({"version":1,"scope":"space","revision":metadata.revision,"confirmed":true,"action":{"op":"tag","recordIds":[source],"tagIds":[metadata.tags[0].id],"remove":true}})).unwrap();
                let error = s
                    .store
                    .metadata_apply(
                        &s.session,
                        &s.browser,
                        &s.cursor,
                        edit,
                        crate::metadata::MetadataAccess {
                            records: std::slice::from_ref(source),
                            ..Default::default()
                        },
                    )
                    .unwrap_err();
                assert_eq!(error, ReconnectConflict);
            }
            let scope = s.store.project_scope(&s.session).unwrap();
            let graph = scope
                .graph_page(&s.cursor, &[(&s.browser, &s.cursor, "本项目")], &canvas)
                .unwrap();
            let files = s
                .browser
                .graph_catalog(&mut s.store, &s.session, &result.revision)
                .unwrap()
                .resolve(Some(&graph.references(&s.cursor)))
                .unwrap();
            let (view, links) = graph.render(&[graph::Grant {
                cursor: &s.cursor,
                tab_id: "乙目录",
                files: Some(&files),
            }]);
            assert_eq!(links.len(), 2);
            assert!(view
                .nodes
                .iter()
                .all(|node| node.label.as_deref() == Some(label)));
            assert!(graph.render(&[]).1.is_empty());
        }
    }
}

#[test]
fn conflicting_space_values_are_reported_only_for_the_affected_project_and_scope() {
    use crate::metadata::{MetadataAccess, Scope};
    use serde_json::json;
    let mut s = Sample::new();
    let alpha = s.store.current().unwrap().active_id;
    for name in ["原件", "目标"] {
        fs::write(s.root.path().join(name), name).unwrap();
    }
    s.scan();
    let catalog = s.review();
    let source = &item(&catalog, "原件", "present").id;
    let target = &item(&catalog, "目标", "present").id;
    tag(&mut s, source, Scope::Project, "项目标注");
    let beta = s.store.create(&s.session, "其他空间").unwrap();
    s.session = beta.session;
    s.scan();
    let local = s.review();
    let local_target = &item(&local, "目标", "present").id;
    let current = s
        .store
        .metadata_current(&s.session, &s.browser, &s.cursor, Scope::Space)
        .unwrap();
    let create=serde_json::from_value(json!({"version":1,"scope":"space","confirmed":true,"revision":current.revision,"action":{"op":"createField","name":"备注","kind":"text","options":[]}})).unwrap();
    let mut metadata = s
        .store
        .metadata_apply(
            &s.session,
            &s.browser,
            &s.cursor,
            create,
            MetadataAccess::default(),
        )
        .unwrap();
    let field = metadata.fields[0].id.clone();
    for (id, value) in [(source, "保留甲"), (local_target, "保留乙")] {
        let edit=serde_json::from_value(json!({"version":1,"scope":"space","confirmed":true,"revision":metadata.revision,"action":{"op":"assign","recordIds":[id],"values":{&field:[value]}}})).unwrap();
        metadata = s
            .store
            .metadata_apply(
                &s.session,
                &s.browser,
                &s.cursor,
                edit,
                MetadataAccess {
                    records: std::slice::from_ref(id),
                    ..Default::default()
                },
            )
            .unwrap();
    }
    assert_eq!(metadata.assignments.len(), 2);
    s.session = s.store.switch(&s.session, &alpha).unwrap().session;
    fs::rename(s.root.path().join("原件"), s.home.path().join("移出")).unwrap();
    s.scan();
    let view = s.review();
    reconnect(&mut s, &view, source, target).unwrap();
    s.session = s.store.switch(&s.session, &beta.active_id).unwrap().session;
    s.scan();
    let before = fs::read(s.root.path().join(".folderweave/project.db")).unwrap();
    for _ in 0..2 {
        assert_eq!(
            s.store
                .metadata_current(&s.session, &s.browser, &s.cursor, Scope::Space)
                .unwrap_err(),
            ReconnectConflict
        );
        assert_eq!(
            s.store
                .metadata_current(&s.session, &s.browser, &s.cursor, Scope::Project)
                .unwrap()
                .assignments[0]
                .record_id,
            *source
        );
    }
    assert_eq!(
        before,
        fs::read(s.root.path().join(".folderweave/project.db")).unwrap()
    );
    let unrelated = tempdir().unwrap();
    let (other, page) = Browser::open(unrelated.path()).unwrap();
    s.store
        .project_scope(&s.session)
        .unwrap()
        .save(
            &other,
            &page.cursor,
            "其他项目",
            StorageHint::Project,
            false,
        )
        .unwrap();
    assert!(s
        .store
        .metadata_current(&s.session, &other, &page.cursor, Scope::Space)
        .unwrap()
        .assignments
        .is_empty());
}

#[test]
fn conflicting_undo_never_commits_or_consumes_the_original_batch_in_another_space() {
    use crate::metadata::{MetadataAccess, Scope};
    use serde_json::json;
    let mut s = Sample::new();
    let alpha = s.store.current().unwrap().active_id;
    for name in ["原件", "目标", "第三项"] {
        fs::write(s.root.path().join(name), name).unwrap();
    }
    s.scan();
    let v = s.review();
    let source = &item(&v, "原件", "present").id;
    let target = &item(&v, "目标", "present").id;
    tag(&mut s, source, Scope::Project, "项目记录");
    let beta = s.store.create(&s.session, "乙空间").unwrap();
    s.session = beta.session;
    s.scan();
    let local = s.review();
    let other = &item(&local, "目标", "present").id;
    let third = &item(&local, "第三项", "present").id;
    let mut apply = |action: serde_json::Value, records: &[String]| {
        let current = s
            .store
            .metadata_current(&s.session, &s.browser, &s.cursor, Scope::Space)
            .unwrap();
        let edit=serde_json::from_value(json!({"version":1,"scope":"space","confirmed":true,"revision":current.revision,"action":action})).unwrap();
        s.store
            .metadata_apply(
                &s.session,
                &s.browser,
                &s.cursor,
                edit,
                MetadataAccess {
                    records,
                    ..Default::default()
                },
            )
            .unwrap()
    };
    let view = apply(
        json!({"op":"createField","name":"备注","kind":"text","options":[]}),
        &[],
    );
    let field = &view.fields[0].id;
    for (records, value) in [
        (vec![other.clone()], "同值"),
        (vec![source.clone()], "旧值"),
        (vec![third.clone()], "第三项旧值"),
        (vec![source.clone(), third.clone()], "同值"),
    ] {
        apply(
            json!({"op":"assign","recordIds":records,"values":{field:[value]}}),
            &records,
        );
    }
    s.session = s.store.switch(&s.session, &alpha).unwrap().session;
    fs::rename(s.root.path().join("原件"), s.home.path().join("移出")).unwrap();
    s.scan();
    let v = s.review();
    reconnect(&mut s, &v, source, target).unwrap();
    s.session = s.store.switch(&s.session, &beta.active_id).unwrap().session;
    s.scan();
    let before = s
        .store
        .metadata_current(&s.session, &s.browser, &s.cursor, Scope::Space)
        .unwrap();
    assert!(before.can_undo_batch);
    assert_eq!(
        before.undo_batch_preview.as_ref().unwrap().record_ids.len(),
        2
    );
    let path = s.home.path().join("workspaces.db");
    let bytes = fs::read(&path).unwrap();
    let edit=serde_json::from_value(json!({"version":1,"scope":"space","confirmed":true,"revision":before.revision,"action":{"op":"undoBatch"}})).unwrap();
    let error = s
        .store
        .metadata_apply(
            &s.session,
            &s.browser,
            &s.cursor,
            edit,
            MetadataAccess {
                records: &[source.clone(), third.clone()],
                ..Default::default()
            },
        )
        .unwrap_err();
    assert_eq!(error, ReconnectConflict);
    assert!(
        fs::read(&path).unwrap() == bytes,
        "失败的撤销不应改写工作空间库"
    );
    let after = s
        .store
        .metadata_current(&s.session, &s.browser, &s.cursor, Scope::Space)
        .unwrap();
    assert_eq!(json!(after), json!(before));
}

#[test]
fn shared_predecessor_follows_its_confirmation_when_the_original_returns_under_another_id() {
    use crate::metadata::Scope;
    for steps in [1, 3] {
        let mut s = Sample::new();
        let alpha = s.store.current().unwrap().active_id;
        fs::write(s.root.path().join("原件"), "原件").unwrap();
        let source = s.scan().records[0].id.clone();
        tag(&mut s, &source, Scope::Project, "共享记录");
        let beta = s.store.create(&s.session, "乙").unwrap();
        s.session = beta.session;
        assert_eq!(s.scan().records[0].id, source);
        tag(&mut s, &source, Scope::Space, "乙的记录");
        s.session = s.store.switch(&s.session, &alpha).unwrap().session;
        fs::write(s.home.path().join("目标"), "目标").unwrap();
        for &(from, to) in &[("原件", "目标"), ("目标", "原件"), ("原件", "目标")][..steps]
        {
            fs::rename(s.root.path().join(from), s.home.path().join(from)).unwrap();
            fs::rename(s.home.path().join(to), s.root.path().join(to)).unwrap();
            s.scan();
            let view = s.review();
            reconnect(&mut s, &view, &source, &item(&view, to, "present").id).unwrap();
            assert_eq!(s.scan().records[0].id, source);
        }
        fs::rename(s.home.path().join("原件"), s.root.path().join("已归还")).unwrap();
        s.scan();
        let returned = item(&s.review(), "已归还", "present").id.clone();
        assert_ne!(returned, source);
        tag(&mut s, &returned, Scope::Project, "返回的原件");
        s.session = s.store.switch(&s.session, &beta.active_id).unwrap().session;
        for _ in 0..2 {
            assert_eq!(s.scan().records.len(), 2);
            let current = s.review();
            assert_eq!(item(&current, "目标", "present").id, source);
            assert_eq!(item(&current, "已归还", "present").id, returned);
            let space = s
                .store
                .metadata_current(&s.session, &s.browser, &s.cursor, Scope::Space)
                .unwrap();
            assert_eq!(space.assignments.len(), 1);
            assert_eq!(space.assignments[0].record_id, source);
        }
    }
}

#[test]
fn another_spaces_ambiguous_hard_links_do_not_become_aliases_of_a_reconnected_file() {
    use crate::metadata::Scope;
    for shared in [false, true] {
        let mut s = Sample::new();
        let alpha = s.store.current().unwrap().active_id;
        let original = s.root.path().join("原件");
        fs::write(&original, "原件").unwrap();
        fs::write(s.root.path().join("目标"), "目标").unwrap();
        s.scan();
        let first = s.review();
        let source = &item(&first, "原件", "present").id;
        let target = &item(&first, "目标", "present").id;
        if shared {
            tag(&mut s, source, Scope::Project, "甲已登记的原件");
        }
        let beta = s.store.create(&s.session, "乙").unwrap();
        s.session = beta.session;
        s.scan();
        let old = item(&s.review(), "原件", "present").id.clone();
        assert_eq!(&old == source, shared);
        tag(&mut s, &old, Scope::Space, "乙空间原件标签");
        let link = s.root.path().join("别名");
        fs::hard_link(&original, &link).unwrap();
        s.scan();
        let linked = s.review();
        assert_eq!(item(&linked, "原件", "hardLink").id, old);
        let sibling = &item(&linked, "别名", "hardLink").id;
        assert_ne!(sibling, &old);
        s.session = s.store.switch(&s.session, &alpha).unwrap().session;
        fs::remove_file(link).unwrap();
        fs::rename(&original, s.home.path().join("移出")).unwrap();
        s.scan();
        let selected = s.review();
        reconnect(&mut s, &selected, source, target).unwrap();
        s.session = s.store.switch(&s.session, &beta.active_id).unwrap().session;
        for _ in 0..2 {
            let result = s.scan();
            let current = s.review();
            assert_eq!(item(&current, "目标", "present").id, *source);
            assert_eq!(result.records.len(), if shared { 2 } else { 3 });
            let link = item(&current, "别名", "hardLink");
            assert_eq!(link.id, *sibling);
            assert_ne!(&link.id, source);
            assert!(!link.available && !link.can_target);
            let view = s
                .store
                .metadata_current(&s.session, &s.browser, &s.cursor, Scope::Space)
                .unwrap();
            assert_eq!(view.assignments[0].record_id, old);
            assert_eq!(&view.assignments[0].record_id == source, shared);
        }
    }
}
