use super::*;
use crate::browser::catalog::{Catalog, CatalogError};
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
        let root = tempdir().unwrap();
        let home = tempdir().unwrap();
        fs::create_dir(root.path().join("旧")).unwrap();
        for name in ["旧/方案-V1.pdf", "方案_v2.docx", "合同.txt"] {
            fs::write(root.path().join(name), name).unwrap();
        }
        let (browser, page) = Browser::open(root.path()).unwrap();
        let mut store = WorkspaceStore::open(home.path()).unwrap();
        let session = store.current().unwrap().session;
        store
            .project_scope(&session)
            .unwrap()
            .save(&browser, &page.cursor, "项目", StorageHint::Project, false)
            .unwrap();
        let mut s = Self {
            root,
            home,
            browser,
            session,
            cursor: page.cursor,
            store,
        };
        s.scan();
        s
    }
    fn scan(&mut self) {
        let mut catalog = Catalog::default();
        for attempt in 0..3 {
            let run = catalog
                .begin(&self.browser, &mut self.store, &self.session)
                .unwrap()
                .run()
                .unwrap();
            match catalog.commit(run, &self.browser, &mut self.store, &self.session) {
                Err(CatalogError::RescanRequired) if attempt < 2 => continue,
                result => {
                    result.unwrap();
                    return;
                }
            }
        }
    }
    fn view(&mut self) -> View {
        self.store
            .versions(&self.session, &self.browser, &self.cursor)
            .unwrap()
    }
}

fn id(v: &View, path: &str) -> String {
    v.files
        .iter()
        .find(|f| f.available && f.path.join("/") == path)
        .unwrap()
        .id
        .clone()
}

#[test]
fn cross_directory_suggestion_only_previews_the_files() {
    let mut s = Sample::new();
    let db = s.root.path().join(LOCAL).join("project.db");
    let before = fs::read(&db).unwrap();
    let v = s.view();
    assert!(v.can_edit && v.groups.is_empty());
    assert_eq!(v.files.len(), 3);
    assert_eq!(v.suggestions.len(), 1);
    assert_eq!(v.suggestions[0].name, "方案");
    let mut ids = v.suggestions[0].members.clone();
    ids.sort();
    let mut expected = [id(&v, "旧/方案-V1.pdf"), id(&v, "方案_v2.docx")];
    expected.sort();
    assert_eq!(ids, expected);
    assert_eq!(v.revision, s.view().revision);
    assert_eq!(fs::read(&db).unwrap(), before);
}

impl Sample {
    fn edit(&mut self, v: &View, action: Action) -> Result<()> {
        self.submit(&Uuid::new_v4().to_string(), v, action)
    }

    fn submit(&mut self, op: &str, v: &View, action: Action) -> Result<()> {
        self.store
            .edit_versions(
                &self.session,
                &self.browser,
                &self.cursor,
                Edit {
                    operation_id: op.to_string(),
                    version: 1,
                    revision: v.revision.clone(),
                    action,
                },
            )
            .map(|_| ())
    }

    fn confirm(&mut self) -> View {
        let v = self.view();
        let suggestion = &v.suggestions[0];
        self.edit(
            &v,
            Action::Create {
                name: suggestion.name.clone(),
                members: suggestion.members.clone(),
            },
        )
        .unwrap();
        self.view()
    }

    fn reopen(mut self) -> Self {
        drop(self.store);
        self.store = WorkspaceStore::open(self.home.path()).unwrap();
        self.session = self.store.current().unwrap().session;
        (self.browser, self.cursor) = Browser::open(self.root.path())
            .map(|(b, p)| (b, p.cursor))
            .unwrap();
        self.scan();
        self
    }
}

#[test]
fn confirmation_survives_reopen_and_stale_window_cannot_override_it() {
    let mut s = Sample::new();
    let (other, page) = Browser::open(s.root.path()).unwrap();
    let old = s.store.versions(&s.session, &other, &page.cursor).unwrap();
    let v = s.confirm();
    assert!(v.suggestions.is_empty());
    assert_eq!(v.groups.len(), 1);
    let group = &v.groups[0];
    assert_eq!(group.name, "方案");
    assert_eq!(group.members, old.suggestions[0].members);
    assert!(group.history.is_empty() && group.final_id.is_none());
    let stale = Edit {
        operation_id: Uuid::new_v4().to_string(),
        version: 1,
        revision: old.revision,
        action: Action::Create {
            name: "旧窗口".into(),
            members: group.members.clone(),
        },
    };
    assert_eq!(
        s.store
            .edit_versions(&s.session, &other, &page.cursor, stale),
        Err(StorageChanged)
    );
    let mut s = s.reopen();
    let now = s.view();
    assert_eq!(now.groups.len(), 1);
    assert_eq!(now.groups[0].id, group.id);
    assert_eq!(now.groups[0].members, group.members);
}
fn select(v: &View, record: Option<&str>) -> Action {
    Action::SetFinal {
        group_id: v.groups[0].id.clone(),
        record_id: record.map(String::from),
    }
}

#[test]
fn one_final_with_explicit_handoff_and_cancellation_history() {
    let mut s = Sample::new();
    let mut v = s.confirm();
    let a = id(&v, "旧/方案-V1.pdf");
    let b = id(&v, "方案_v2.docx");
    let outsider = id(&v, "合同.txt");
    assert_eq!(
        s.edit(&v, select(&v, Some(&outsider))),
        Err(InvalidMetadata)
    );
    for (n, target) in [Some(a.as_str()), Some(b.as_str()), None]
        .into_iter()
        .enumerate()
    {
        let prior = v.groups[0].final_id.clone();
        s.edit(&v, select(&v, target)).unwrap();
        v = s.view();
        let g = &v.groups[0];
        assert_eq!(g.final_id.as_deref(), target);
        assert_eq!(g.history.len(), n + 1);
        assert_eq!(g.history[n].from, prior);
        assert_eq!(g.history[n].to, g.final_id);
        assert!(g.history[n].at_ms > 0);
        assert!(s.edit(&v, select(&v, target)).is_err());
    }
    assert_eq!(s.reopen().view().groups[0].history.len(), 3);
}

#[test]
fn versions_contract_requires_explicit_null_for_cancellation() {
    let sample: serde_json::Value =
        serde_json::from_str(include_str!("../../../../../tests/versions-v1.json")).unwrap();
    let edit: Edit = serde_json::from_value(sample["edit"].clone()).unwrap();
    assert_eq!(serde_json::to_value(edit).unwrap(), sample["edit"]);
    let mut missing_op = sample["edit"].clone();
    missing_op.as_object_mut().unwrap().remove("operationId");
    assert!(serde_json::from_value::<Edit>(missing_op).is_err());
    let mut missing = sample["edit"].clone();
    missing["action"]
        .as_object_mut()
        .unwrap()
        .remove("recordId");
    assert!(serde_json::from_value::<Edit>(missing).is_err());
    let group: Group = serde_json::from_value(sample["view"]["groups"][0].clone()).unwrap();
    let view = View {
        version: 1,
        revision: "project-and-files".into(),
        can_edit: true,
        groups: vec![group],
        files: vec![
            File {
                id: "drawing".into(),
                path: vec!["设计".into(), "方案-v1.dwg".into()],
                available: true,
            },
            File {
                id: "record".into(),
                path: vec!["送审".into(), "方案-v2.pdf".into()],
                available: true,
            },
        ],
        suggestions: Vec::new(),
    };
    assert_eq!(serde_json::to_value(view).unwrap(), sample["view"]);
}

#[test]
fn manual_group_accepts_a_new_version_without_displacing_the_final() {
    let mut s = Sample::new();
    let v = s.view();
    let a = id(&v, "旧/方案-V1.pdf");
    let b = id(&v, "合同.txt");
    let c = id(&v, "方案_v2.docx");
    s.edit(
        &v,
        Action::Create {
            name: "  项目成果  ".into(),
            members: vec![a.clone(), b.clone()],
        },
    )
    .unwrap();
    let v = s.view();
    assert_eq!(v.groups[0].name, "项目成果");
    s.edit(&v, select(&v, Some(&a))).unwrap();
    let v = s.view();
    let group_id = v.groups[0].id.clone();
    let add = |members| Action::Add {
        group_id: group_id.clone(),
        members,
    };
    let remove = |record_id: &String| Action::Remove {
        group_id: group_id.clone(),
        record_id: record_id.clone(),
    };
    assert_eq!(
        s.edit(&v, add(vec![c.clone(), b.clone()])),
        Err(InvalidMetadata)
    );
    assert_eq!(s.edit(&v, remove(&a)), Err(InvalidMetadata));
    s.edit(&v, add(vec![c.clone()])).unwrap();
    let v = s.view();
    assert_eq!(v.groups[0].final_id.as_ref(), Some(&a));
    assert_eq!(v.groups[0].history.len(), 1);
    assert_eq!(v.groups[0].members.len(), 3);
    s.edit(&v, select(&v, Some(&c))).unwrap();
    let v = s.view();
    s.edit(&v, remove(&a)).unwrap();
    let v = s.view();
    s.edit(&v, remove(&b)).unwrap();
    let v = s.view();
    s.edit(&v, select(&v, None)).unwrap();
    let v = s.view();
    assert_eq!(s.edit(&v, remove(&c)), Err(InvalidMetadata));
    let g = &s.reopen().view().groups[0];
    assert_eq!(g.members, [c]);
    assert_eq!(g.history[0].to.as_ref(), Some(&a));
    assert_eq!(g.history[1].from.as_ref(), Some(&a));
}

#[test]
fn an_added_hard_link_disables_selection_but_does_not_block_cancelling_the_final() {
    let mut s = Sample::new();
    let v = s.confirm();
    let final_id = id(&v, "方案_v2.docx");
    s.edit(&v, select(&v, Some(&final_id))).unwrap();
    fs::hard_link(
        s.root.path().join("方案_v2.docx"),
        s.root.path().join("链接"),
    )
    .unwrap();
    s.scan();
    let v = s.view();
    assert_eq!(v.groups[0].final_id.as_ref(), Some(&final_id));
    assert!(!v.files.iter().find(|f| f.id == final_id).unwrap().available);
    s.edit(&v, select(&v, None)).unwrap();
    let v = s.view();
    assert!(s.edit(&v, select(&v, Some(&final_id))).is_err());
    assert!(s.reopen().view().groups[0].final_id.is_none());
}

impl Sample {
    fn reconnect(&mut self, source: &str, target: &str) {
        let review = self
            .store
            .file_review(&self.session, &self.browser, &self.cursor)
            .unwrap();
        self.store
            .file_reconnect(
                &self.session,
                &self.browser,
                &self.cursor,
                &review.revision,
                source,
                target,
            )
            .unwrap();
        self.scan();
    }
}

#[test]
fn replacement_does_not_inherit_final_and_reconnect_keeps_cross_space_ids() {
    let mut s = Sample::new();
    let alpha = s.store.current().unwrap().active_id;
    let local = id(&s.view(), "方案_v2.docx");
    s.session = s.store.create(&s.session, "乙").unwrap().session;
    s.scan();
    let v = s.confirm();
    let shared = id(&v, "方案_v2.docx");
    assert_ne!(local, shared);
    s.edit(&v, select(&v, Some(&shared))).unwrap();
    s.session = s.store.switch(&s.session, &alpha).unwrap().session;
    s.scan();
    assert_eq!(id(&s.view(), "方案_v2.docx"), shared);
    let path = s.root.path().join("方案_v2.docx");
    fs::rename(&path, s.home.path().join("原件")).unwrap();
    fs::write(&path, "替换").unwrap();
    s.scan();
    let v = s.view();
    let g = &v.groups[0];
    assert_eq!(g.final_id.as_ref(), Some(&shared));
    assert_eq!(g.history.len(), 1);
    let at_path: Vec<_> = v
        .files
        .iter()
        .filter(|f| f.path == ["方案_v2.docx"])
        .collect();
    assert_eq!(at_path.len(), 2);
    assert!(at_path.iter().all(|f| !f.available));
    let target = &at_path.iter().find(|f| f.id != shared).unwrap().id;
    s.reconnect(&shared, target);
    let now = s.reopen().view();
    assert_eq!(id(&now, "方案_v2.docx"), shared);
    assert_eq!(now.groups[0].final_id.as_ref(), Some(&shared));
    assert_eq!(now.groups[0].history.len(), 1);
}

#[cfg(target_os = "macos")]
#[test]
fn fork_keeps_disconnected_final_until_manual_confirmation_then_migrates() {
    let mut s = Sample::new();
    let v = s.confirm();
    let final_id = id(&v, "方案_v2.docx");
    let op = Uuid::new_v4().to_string();
    s.submit(&op, &v, select(&v, Some(&final_id))).unwrap();
    let original = s.root.path().join(LOCAL);
    let prior = fs::read(original.join("project.db")).unwrap();
    let copy = tempdir().unwrap();
    fs::create_dir(copy.path().join(LOCAL)).unwrap();
    for name in ["project.db", "project.json"] {
        fs::copy(original.join(name), copy.path().join(LOCAL).join(name)).unwrap();
    }
    fs::write(copy.path().join("方案_v2.docx"), "副本").unwrap();
    let (browser, page) = Browser::open(copy.path()).unwrap();
    let scope = s.store.project_scope(&s.session).unwrap();
    let plan = scope
        .identity_preview(&browser, &page.cursor)
        .unwrap()
        .unwrap();
    assert!(matches!(
        s.store.versions(&s.session, &browser, &page.cursor),
        Err(ReadOnly)
    ));
    scope
        .identity_apply(&browser, &page.cursor, &plan.token, IdentityAction::Fork)
        .unwrap();
    s.browser = browser;
    s.cursor = page.cursor;
    s.scan();
    let detached = s.view();
    assert_eq!(
        s.submit(&op, &v, select(&v, Some(&final_id))),
        Err(StorageChanged)
    );
    assert_eq!(detached.groups[0].final_id.as_ref(), Some(&final_id));
    assert!(
        !detached
            .files
            .iter()
            .find(|f| f.id == final_id)
            .unwrap()
            .available
    );
    let target = id(&detached, "方案_v2.docx");
    assert_ne!(target, final_id);
    s.reconnect(&final_id, &target);
    let proposal = scope.migration_preview(&s.browser, &s.cursor).unwrap();
    scope
        .migration_apply(&s.browser, &s.cursor, &proposal.token)
        .unwrap();
    s.scan();
    let v = s.view();
    assert_eq!(id(&v, "方案_v2.docx"), final_id);
    assert_eq!(v.groups[0].final_id.as_ref(), Some(&final_id));
    s.submit(&op, &v, select(&v, None)).unwrap();
    s.submit(&op, &v, select(&v, None)).unwrap();
    assert_eq!(s.view().groups[0].history.len(), 2);
    assert_eq!(fs::read(original.join("project.db")).unwrap(), prior);
    assert_eq!(
        fs::read_to_string(copy.path().join("方案_v2.docx")).unwrap(),
        "副本"
    );
}

#[test]
fn invalid_or_changed_selections_leave_database_and_originals_intact() {
    let mut s = Sample::new();
    let v = s.view();
    let path = s.root.path().join("方案_v2.docx");
    let db = s.root.path().join(LOCAL).join("project.db");
    let before = fs::read(&db).unwrap();
    let a = id(&v, "方案_v2.docx");
    let b = id(&v, "合同.txt");
    let create = |members| Action::Create {
        name: "组".into(),
        members,
    };
    for ids in [
        vec![a.clone()],
        vec![a.clone(), a.clone()],
        vec![a.clone(), "伪造".into()],
        vec![a.clone(), "X".repeat(70000)],
    ] {
        assert_eq!(s.edit(&v, create(ids)), Err(InvalidMetadata));
    }
    let review = s
        .store
        .file_review(&s.session, &s.browser, &s.cursor)
        .unwrap();
    let folder = review
        .items
        .iter()
        .find(|f| f.kind == "folder")
        .unwrap()
        .id
        .clone();
    assert_eq!(
        s.edit(&v, create(vec![folder, a.clone()])),
        Err(InvalidMetadata)
    );
    fs::rename(&path, s.home.path().join("旧文档")).unwrap();
    fs::write(&path, "替换").unwrap();
    assert_eq!(s.edit(&v, create(vec![a, b])), Err(StorageChanged));
    assert_eq!(fs::read(&db).unwrap(), before);
    assert_eq!(fs::read_to_string(&path).unwrap(), "替换");
}

#[test]
fn read_only_and_uninitialized_roots_do_not_accept_version_edits() {
    let mut s = Sample::new();
    let blank = tempdir().unwrap();
    let (browser, page) = Browser::open(blank.path()).unwrap();
    assert!(matches!(
        s.store.versions(&s.session, &browser, &page.cursor),
        Err(InvalidProject)
    ));
    assert!(!blank.path().join(LOCAL).exists());
    s.session = s
        .store
        .set_mode(&s.session, AccessMode::ReadOnly)
        .unwrap()
        .session;
    s.scan();
    let v = s.view();
    assert!(!v.can_edit);
    assert_eq!(
        s.edit(
            &v,
            Action::Create {
                name: "只读".into(),
                members: v.suggestions[0].members.clone()
            }
        ),
        Err(ReadOnly)
    );
}

#[test]
fn project_page_limit_never_publishes_a_partial_group() {
    let mut s = Sample::new();
    for i in 0..220 {
        fs::write(
            s.root.path().join(format!("{i}-{}", "x".repeat(152))),
            "合成",
        )
        .unwrap();
    }
    s.scan();
    let v = s.view();
    let db = s.root.path().join(LOCAL).join("project.db");
    let before = fs::read(&db).unwrap();
    let members = v.files.iter().map(|f| f.id.clone()).collect();
    assert_eq!(
        s.edit(
            &v,
            Action::Create {
                name: "批量".into(),
                members
            }
        ),
        Err(CatalogLimit)
    );
    assert_eq!(fs::read(&db).unwrap(), before);
    assert!(s.reopen().view().groups.is_empty());
}

#[test]
fn an_unrelated_tag_edit_preserves_the_final_and_inconsistent_history_is_rejected() {
    use crate::metadata::{MetadataAccess, Scope};
    use serde_json::json;
    let mut s = Sample::new();
    let v = s.confirm();
    let final_id = id(&v, "方案_v2.docx");
    s.edit(&v, select(&v, Some(&final_id))).unwrap();
    let tags = s
        .store
        .metadata_current(&s.session, &s.browser, &s.cursor, Scope::Project)
        .unwrap();
    let edit=serde_json::from_value(json!({"version":1,"scope":"project","confirmed":true,
        "revision":tags.revision,"action":{"op":"createTag","name":"送审","color":"#008080","icon":"tag"}})).unwrap();
    s.store
        .metadata_apply(
            &s.session,
            &s.browser,
            &s.cursor,
            edit,
            MetadataAccess::default(),
        )
        .unwrap();
    let v = s.view();
    assert_eq!(v.groups[0].final_id.as_ref(), Some(&final_id));
    assert_eq!(v.groups[0].history.len(), 1);
    // 只在合成项目制造当前定稿与历史不一致的旧库，读取不能擅自推断或修复。
    let path = s.root.path().join(LOCAL).join("project.db");
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute(
        "UPDATE metadata SET data=json_set(data,'$.versionGroups[0].finalId',NULL)",
        [],
    )
    .unwrap();
    drop(db);
    let corrupt = fs::read(&path).unwrap();
    assert!(matches!(
        s.store.versions(&s.session, &s.browser, &s.cursor),
        Err(InvalidMetadata)
    ));
    assert_eq!(fs::read(&path).unwrap(), corrupt);
}

#[test]
fn retry_after_restart_replays_only_matching_authorized_operations() {
    let mut s = Sample::new();
    let initial = s.view();
    let create_key = Uuid::new_v4().to_string();
    let create = |name: &str| Action::Create {
        name: name.to_owned(),
        members: initial.suggestions[0].members.clone(),
    };
    assert_eq!(
        s.submit(
            "00000000-0000-1000-8000-000000000001",
            &initial,
            create("方案")
        ),
        Err(InvalidMetadata)
    );
    assert_eq!(
        s.submit(&create_key, &initial, create("  ")),
        Err(InvalidName)
    );
    s.submit(&create_key, &initial, create("  方案  ")).unwrap();
    let group = s.view();
    let final_key = Uuid::new_v4().to_string();
    let a = id(&group, "旧/方案-V1.pdf");
    let b = id(&group, "方案_v2.docx");
    s.submit(&final_key, &group, select(&group, Some(&a)))
        .unwrap();
    let mut s = s.reopen();
    let now = s.view();
    let db = s.root.path().join(LOCAL).join("project.db");
    let bytes = fs::read(&db).unwrap();
    s.submit(&create_key, &initial, create("方案")).unwrap();
    s.submit(&final_key, &group, select(&group, Some(&a)))
        .unwrap();
    assert_eq!(
        s.submit(&create_key, &initial, create("另一组")),
        Err(OpConflict)
    );
    assert_eq!(
        s.submit(&create_key, &initial, select(&group, Some(&a))),
        Err(OpConflict)
    );
    assert_eq!(
        s.submit(&final_key, &group, select(&group, Some(&b))),
        Err(OpConflict)
    );
    assert_eq!(
        s.submit(&final_key, &now, select(&group, Some(&a))),
        Err(OpConflict)
    );
    let current = s.view();
    assert_eq!(current.groups.len(), 1);
    assert_eq!(current.groups[0].history.len(), 1);
    assert_eq!(current.revision, now.revision);
    assert_eq!(fs::read(&db).unwrap(), bytes);
    s.session = s
        .store
        .set_mode(&s.session, AccessMode::ReadOnly)
        .unwrap()
        .session;
    assert_eq!(
        s.submit(&create_key, &initial, create("方案")),
        Err(ReadOnly)
    );
    assert_eq!(
        s.submit(&create_key, &initial, create("另一个参数")),
        Err(ReadOnly)
    );
}

#[test]
fn local_proposals_explain_matching_names_versions_drafts_and_real_dates_without_picking_finals() {
    let names = [
        "方案 V1.pdf",
        "方案-v2.DWG",
        "方案 初稿.docx",
        "方案修改稿.docx",
        "方案_2024-02-29.PDF",
        "方案最终稿.pdf",
        "方案_20260213.pdf",
        "方案 2025-02-29.pdf",
        "其他V1.txt",
    ];
    let files: Vec<_> = names
        .into_iter()
        .enumerate()
        .map(|(i, name)| File {
            id: i.to_string(),
            path: vec![name.into()],
            available: true,
        })
        .collect();
    let groups = suggest(&files, &[]);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].name, "方案");
    assert_eq!(groups[0].members, ["0", "1", "2", "3", "4", "5", "6"]);
}
