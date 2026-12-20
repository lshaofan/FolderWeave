use super::*;
use crate::{
    browser::{Browser, StorageHint},
    workspace::WorkspaceStore,
};
use serde_json::{json, Value};
use tempfile::tempdir;

fn edit(view: &MetadataView, action: Value, confirmed: bool) -> MetadataEdit {
    serde_json::from_value(json!({
        "version":1,"revision":view.revision,"scope":view.scope,"action":action,"confirmed":confirmed
    })).unwrap()
}

fn create_tag(name: &str, parent: Option<&str>) -> Value {
    json!({"op":"createTag","name":name,"color":"#1188aa","icon":"star","parentId":parent})
}

#[test]
fn metadata_on_a_topic_only_project_survives_organization_edits_and_migration() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let s = store.current().unwrap().session;
    let (b, page) = Browser::open(root.path()).unwrap();
    let c = &page.cursor;
    let scope = store.project_scope(&s).unwrap();
    let project = scope
        .save(&b, c, "原主题", StorageHint::Project, false)
        .unwrap()
        .project
        .unwrap();
    let old = store.metadata_current(&s, &b, c, Scope::Project).unwrap();
    let saved = store
        .metadata_apply(
            &s,
            &b,
            c,
            edit(&old, create_tag("待确认", None), false),
            MetadataAccess::default(),
        )
        .unwrap();
    assert_eq!(saved.project_id, project.id);
    assert_eq!(saved.tags[0].name, "待确认");
    let tabs = [(&b, c.as_str(), "目录")];
    let org = scope.organization_current(c, &tabs).unwrap();
    let mut request: Value =
        serde_json::from_str(include_str!("../../../../tests/organization-v1.json")).unwrap();
    request["revision"] = json!(org.revision);
    scope
        .organization_save(c, &tabs, serde_json::from_value(request.clone()).unwrap())
        .unwrap();
    let plan = scope.migration_preview(&b, c).unwrap();
    scope.migration_apply(&b, c, &plan.token).unwrap();
    drop(store);
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let s = store.current().unwrap().session;
    let reopened = store.metadata_current(&s, &b, c, Scope::Project).unwrap();
    assert_eq!(json!(saved.tags), json!(reopened.tags));
    let next = store
        .metadata_apply(
            &s,
            &b,
            c,
            edit(
                &reopened,
                create_tag("下周", Some(&saved.tags[0].id)),
                false,
            ),
            MetadataAccess::default(),
        )
        .unwrap();
    assert_eq!(next.tags[1].parent_id.as_ref(), Some(&saved.tags[0].id));
    let org = store
        .project_scope(&s)
        .unwrap()
        .organization_current(c, &tabs)
        .unwrap();
    assert_eq!(json!(org.details), request["details"]);
}

const A: &str = "f1905033-bc23-4ef9-a0ee-ef045b35664a";
const B: &str = "15626941-388e-4274-b96e-7b566d06383d";
const OTHER: &str = "378d0f9a-6bdc-4a10-84c4-750f15cc7b8d";

fn apply(
    store: &mut WorkspaceStore,
    s: &str,
    b: &Browser,
    view: &MetadataView,
    action: Value,
    confirmed: bool,
) -> Result<MetadataView> {
    store.metadata_apply(
        s,
        b,
        b.cursor(),
        edit(view, action, confirmed),
        MetadataAccess {
            records: &[A.into(), B.into()],
            files: &[B.into()],
            projects: &[OTHER.into()],
        },
    )
}

fn open_project(store: &mut WorkspaceStore, s: &str, root: &tempfile::TempDir) -> Browser {
    let (b, page) = Browser::open(root.path()).unwrap();
    store
        .project_scope(s)
        .unwrap()
        .save(&b, &page.cursor, "资料", page.storage_hint, false)
        .unwrap();
    b
}

#[test]
fn merge_is_atomic_and_reparents_descendants_without_duplicate_memberships() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let s = store.current().unwrap().session;
    let b = open_project(&mut store, &s, &root);
    let mut v = store
        .metadata_current(&s, &b, b.cursor(), Scope::Project)
        .unwrap();
    let mut run =
        |v: &MetadataView, action: Value, ok: bool| apply(&mut store, &s, &b, v, action, ok);
    v = run(&v, create_tag("工程", None), false).unwrap();
    let source = v.tags[0].id.clone();
    assert_eq!(
        run(&v, create_tag("工程", None), false).unwrap_err(),
        ConfirmMetadata
    );
    v = run(&v, create_tag("工程", None), true).unwrap();
    let into = v.tags[1].id.clone();
    v = run(&v, json!({"op":"renameTag","id":into,"name":"项目"}), false).unwrap();
    v = run(&v, create_tag("合同", Some(&source)), false).unwrap();
    let child = v.tags[2].id.clone();
    let tag = |ids: Vec<&str>, tags: Vec<&str>, remove| json!({"op":"tag","recordIds":ids,"tagIds":tags,"remove":remove});
    assert_eq!(
        run(&v, tag(vec![A, OTHER], vec![&source], false), true).unwrap_err(),
        InvalidMetadata
    );
    let stale = v;
    v = run(&stale, tag(vec![A, B], vec![&source, &into], false), true).unwrap();
    assert_eq!(
        run(&stale, create_tag("过期", None), true).unwrap_err(),
        StorageChanged
    );
    assert_eq!(
        run(&v, json!({"op":"mergeTag","id":source,"into":child}), true).unwrap_err(),
        InvalidMetadata
    );
    assert_eq!(
        run(&v, json!({"op":"mergeTag","id":source,"into":into}), false).unwrap_err(),
        ConfirmMetadata
    );
    v = run(&v, json!({"op":"mergeTag","id":source,"into":into}), true).unwrap();
    assert_eq!(v.tags.len(), 2);
    assert_eq!(v.tags[0].name, "项目");
    assert_eq!(v.tags[0].count, 2);
    assert_eq!(v.tags[1].parent_id.as_ref(), Some(&into));
    let v = run(&v, tag(vec![B], vec![&into], true), false).unwrap();
    assert_eq!(v.tags[0].count, 1);
    assert_eq!(
        json!(v)["assignments"],
        json!([{"recordId":A,"tagIds":[into],"values":{}}])
    );
}

#[test]
fn space_definitions_are_shared_but_assignments_are_bound_to_a_single_project() {
    use crate::workspace::AccessMode;
    let home = tempdir().unwrap();
    let (one, two) = (tempdir().unwrap(), tempdir().unwrap());
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let initial = store.current().unwrap();
    let s = &initial.session;
    let b = open_project(&mut store, s, &one);
    let other = open_project(&mut store, s, &two);
    let empty = store
        .metadata_current(s, &b, b.cursor(), Scope::Space)
        .unwrap();
    let v = apply(
        &mut store,
        s,
        &b,
        &empty,
        create_tag("空间标签", None),
        false,
    )
    .unwrap();
    let second = store
        .metadata_current(s, &other, other.cursor(), Scope::Space)
        .unwrap();
    assert_eq!(v.tags[0].id, second.tags[0].id);
    let assign = json!({"op":"tag","recordIds":[A],"tagIds":[v.tags[0].id],"remove":false});
    assert_eq!(
        apply(&mut store, s, &b, &v, assign.clone(), false).unwrap_err(),
        ConfirmMetadata
    );
    let saved = apply(&mut store, s, &b, &v, assign, true).unwrap();
    assert_eq!(saved.tags[0].count, 1);
    assert_eq!(
        apply(
            &mut store,
            s,
            &other,
            &second,
            create_tag("冲突", None),
            true
        )
        .unwrap_err(),
        StorageChanged
    );
    let current = store
        .metadata_current(s, &other, other.cursor(), Scope::Space)
        .unwrap();
    assert_eq!(current.tags[0].count, 0);
    assert!(current.assignments.is_empty());
    assert!(store
        .metadata_current(s, &b, b.cursor(), Scope::Project)
        .unwrap()
        .tags
        .is_empty());
    let next = store.create(s, "空间乙").unwrap();
    assert!(store
        .metadata_current(s, &b, b.cursor(), Scope::Space)
        .is_err());
    assert!(store
        .metadata_current(&next.session, &b, b.cursor(), Scope::Space)
        .unwrap()
        .tags
        .is_empty());
    let restored = store.switch(&next.session, &initial.active_id).unwrap();
    let locked = store
        .set_mode(&restored.session, AccessMode::ReadOnly)
        .unwrap();
    for scope in [Scope::Space, Scope::Project] {
        let v = store
            .metadata_current(&locked.session, &b, b.cursor(), scope)
            .unwrap();
        assert!(!v.can_save);
        assert_eq!(
            apply(
                &mut store,
                &locked.session,
                &b,
                &v,
                create_tag("禁止", None),
                true
            )
            .unwrap_err(),
            ReadOnly
        );
    }
    drop(store);
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let s = store.current().unwrap().session;
    let v = store
        .metadata_current(&s, &b, b.cursor(), Scope::Space)
        .unwrap();
    assert_eq!(v.assignments[0].record_id, A);
}

#[test]
fn typed_template_assigns_two_originals_without_writing_either_or_git() {
    use std::fs;
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let git = root.path().join(".git");
    fs::create_dir(&git).unwrap();
    let paths = [
        git.join("config"),
        root.path().join("甲"),
        root.path().join("乙"),
    ];
    let before = paths.each_ref().map(|path| {
        fs::write(path, b"original").unwrap();
        fs::metadata(path).unwrap().modified().unwrap()
    });
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let s = store.current().unwrap().session;
    let b = open_project(&mut store, &s, &root);
    let mut view = store
        .metadata_current(&s, &b, b.cursor(), Scope::Project)
        .unwrap();
    let mut run =
        |v: &MetadataView, action: Value, ok: bool| apply(&mut store, &s, &b, v, action, ok);
    let mut values = json!({});
    let mut fields = vec![];
    for (kind, input, invalid) in [
        ("text", json!(["项目甲"]), json!(["首行\n结尾"])),
        ("multiline", json!(["一\n二"]), json!(["\u{0}"])),
        ("number", json!(["-0.004"]), json!(["NaN"])),
        ("money", json!(["1234567891234567.89"]), json!(["5.123"])),
        ("percent", json!(["99.98"]), json!(["100.01"])),
        ("date", json!(["2024-02-29"]), json!(["2023-02-29"])),
        (
            "dateRange",
            json!(["2024-01-01", "2024-02-29"]),
            json!(["2024-02-29", "2024-02-01"]),
        ),
        ("singleSelect", json!(["红"]), json!(["黄"])),
        ("multiSelect", json!(["红", "蓝"]), json!(["红", "红"])),
        ("boolean", json!(["false"]), json!(["yes"])),
        (
            "url",
            json!(["https://example.org/资料"]),
            json!(["javascript:alert()"]),
        ),
        ("file", json!([B]), json!([OTHER])),
        ("project", json!([OTHER]), json!([A])),
        ("knowledge", json!([]), json!([OTHER])),
    ] {
        let options = if kind.ends_with("Select") {
            json!(["红", "蓝"])
        } else {
            json!([])
        };
        view = run(
            &view,
            json!({"op":"createField","name":kind,"kind":kind,"options":options}),
            false,
        )
        .unwrap();
        let id = json!(view)["fields"][fields.len()]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let invalid = json!({"op":"assign","recordIds":[A,B],"values":{&id:invalid}});
        assert_eq!(
            run(&view, invalid, true).unwrap_err(),
            if kind == "knowledge" {
                KnowledgePending
            } else {
                InvalidMetadata
            },
            "{kind}"
        );
        if kind != "knowledge" {
            values[&id] = input;
        }
        fields.push(id);
    }
    view = run(
        &view,
        json!({"op":"createTemplate","name":"设计交付","fieldIds":fields}),
        false,
    )
    .unwrap();
    assert_eq!(json!(view)["templates"][0]["fieldIds"], json!(fields));
    let assign = json!({"op":"assign","recordIds":[A,B],"values":values});
    assert_eq!(
        run(&view, assign.clone(), false).unwrap_err(),
        ConfirmMetadata
    );
    view = run(&view, assign, true).unwrap();
    assert_eq!(view.assignments.len(), 2);
    for row in &view.assignments {
        assert_eq!(json!(row.values), values)
    }
    view = run(
        &view,
        json!({"op":"assign","recordIds":[A],"values":{&fields[0]:[]}}),
        false,
    )
    .unwrap();
    assert!(!view.assignments[0].values.contains_key(&fields[0]));
    assert!(view.assignments[1].values.contains_key(&fields[0]));
    for (path, time) in paths.iter().zip(before) {
        assert_eq!(fs::read(path).unwrap(), b"original");
        assert_eq!(fs::metadata(path).unwrap().modified().unwrap(), time);
    }
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 3);
    assert_eq!(fs::read_dir(git).unwrap().count(), 1);
}

#[test]
fn shares_the_v1_edit_view_and_recoverable_errors_with_the_desktop() {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../../tests/metadata-v1.json")).unwrap();
    let edit: MetadataEdit = serde_json::from_value(fixture["edit"].clone()).unwrap();
    let field = "3f0766e8-8aeb-40f1-a940-d1dad5d89a64";
    let tag = "92de8b68-9f9f-4c21-8446-d2c122a5c1be";
    let view = MetadataView {
        version: 1,
        revision: "after".into(),
        scope: Scope::Project,
        can_save: true,
        can_undo_merge: false,
        can_undo_batch: false,
        undo_batch_preview: None,
        undo_merge_preview: None,
        project_id: OTHER.into(),
        tags: vec![Tag {
            id: tag.into(),
            name: "合同".into(),
            icon: "flag".into(),
            color: "#1188aa".into(),
            parent_id: None,
            count: 1,
            affected_projects: Some(1),
            affected_records: Some(1),
        }],
        fields: vec![Field {
            id: field.into(),
            name: "签约金额".into(),
            kind: Kind::Money,
            options: vec![],
        }],
        templates: vec![Template {
            id: "ef486179-6732-4da6-9acc-4226f9e8a16e".into(),
            name: "合同摘要".into(),
            field_ids: vec![field.into()],
        }],
        assignments: vec![Assignment {
            record_id: A.into(),
            tag_ids: vec![tag.into()],
            values: BTreeMap::from([(field.into(), vec!["1234567891234567.89".into()])]),
        }],
    };
    assert_eq!(
        fixture,
        json!({"edit":edit,"view":view,"invalid":InvalidMetadata,"confirm":ConfirmMetadata,"pending":KnowledgePending})
    );
}

#[test]
fn unknown_metadata_and_unknown_space_schema_never_get_rewritten() {
    use rusqlite::Connection;
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let s = store.current().unwrap().session;
    let b = open_project(&mut store, &s, &root);
    let current = store
        .metadata_current(&s, &b, b.cursor(), Scope::Project)
        .unwrap();
    let saved = apply(
        &mut store,
        &s,
        &b,
        &current,
        create_tag("已存在", None),
        false,
    )
    .unwrap();
    let db = root.path().join(".folderweave/project.db");
    let future = r#"{"version":2,"newTags":[]}"#;
    Connection::open(&db)
        .unwrap()
        .execute("UPDATE metadata SET data=?1", [future])
        .unwrap();
    let before = std::fs::read(&db).unwrap();
    assert_eq!(
        apply(&mut store, &s, &b, &saved, create_tag("新标签", None), true).unwrap_err(),
        NewerFormat
    );
    assert_eq!(std::fs::read(&db).unwrap(), before);
    let other = tempdir().unwrap();
    let next = open_project(&mut store, &s, &other);
    drop(store);
    Connection::open(home.path().join("workspaces.db"))
        .unwrap()
        .execute_batch(
            "CREATE TABLE METADATA_V1 (space_id TEXT PRIMARY KEY, data TEXT, extra TEXT)",
        )
        .unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let s = store.current().unwrap().session;
    assert_eq!(
        store
            .metadata_current(&s, &next, next.cursor(), Scope::Space)
            .unwrap_err(),
        NewerFormat
    );
}

#[test]
fn over_budget_assignment_keeps_the_existing_library_and_editor_revision() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let s = store.current().unwrap().session;
    let b = open_project(&mut store, &s, &root);
    let current = store
        .metadata_current(&s, &b, b.cursor(), Scope::Project)
        .unwrap();
    let saved = apply(
        &mut store,
        &s,
        &b,
        &current,
        json!({"op":"createField","name":"备注","kind":"multiline","options":[]}),
        false,
    )
    .unwrap();
    let ids = (0..32)
        .map(|_| Uuid::new_v4().to_string())
        .collect::<Vec<_>>();
    let assign = edit(
        &saved,
        json!({"op":"assign","recordIds":ids,"values":{&saved.fields[0].id:["甲".repeat(4096)]}}),
        false,
    );
    assert_eq!(
        store
            .metadata_apply(
                &s,
                &b,
                b.cursor(),
                assign,
                MetadataAccess {
                    records: &ids,
                    ..Default::default()
                }
            )
            .unwrap_err(),
        InvalidMetadata
    );
    let reopened = store
        .metadata_current(&s, &b, b.cursor(), Scope::Project)
        .unwrap();
    assert_eq!(reopened.revision, saved.revision);
    assert!(reopened.assignments.is_empty());
}

#[test]
fn a_folder_can_receive_a_field_but_is_never_a_file_reference() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let s = store.current().unwrap().session;
    let b = open_project(&mut store, &s, &root);
    let current = store
        .metadata_current(&s, &b, b.cursor(), Scope::Project)
        .unwrap();
    let saved = apply(
        &mut store,
        &s,
        &b,
        &current,
        json!({"op":"createField","name":"附件","kind":"file","options":[]}),
        false,
    )
    .unwrap();
    let assign =
        |id: &str| json!({"op":"assign","recordIds":[A],"values":{&saved.fields[0].id:[id]}});
    assert_eq!(
        apply(&mut store, &s, &b, &saved, assign(A), true).unwrap_err(),
        InvalidMetadata
    );
    assert!(apply(&mut store, &s, &b, &saved, assign(B), false).is_ok());
}

#[test]
fn space_preview_and_undo_cover_all_projects_and_restore_overlap_after_restart() {
    let home = tempdir().unwrap();
    let (root, other) = (tempdir().unwrap(), tempdir().unwrap());
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let s = store.current().unwrap().session;
    let first = open_project(&mut store, &s, &root);
    let second = open_project(&mut store, &s, &other);
    let mut v = store
        .metadata_current(&s, &first, first.cursor(), Scope::Space)
        .unwrap();
    for name in ["原标签", "目标标签"] {
        v = apply(&mut store, &s, &first, &v, create_tag(name, None), false).unwrap();
    }
    let src = v.tags[0].id.clone();
    let dst = v.tags[1].id.clone();
    v = apply(
        &mut store,
        &s,
        &first,
        &v,
        create_tag("子标签", Some(&src)),
        false,
    )
    .unwrap();
    let before_first = apply(
        &mut store,
        &s,
        &first,
        &v,
        json!({"op":"tag","recordIds":[A,B],"tagIds":[src,dst],"remove":false}),
        true,
    )
    .unwrap();
    let v = store
        .metadata_current(&s, &second, second.cursor(), Scope::Space)
        .unwrap();
    let before_second = apply(
        &mut store,
        &s,
        &second,
        &v,
        json!({"op":"tag","recordIds":[A],"tagIds":[src],"remove":false}),
        true,
    )
    .unwrap();
    assert_eq!(before_second.tags[0].count, 1);
    assert_eq!(json!(before_second.tags[0])["affectedProjects"], 2);
    assert_eq!(json!(before_second.tags[0])["affectedRecords"], 3);
    let merged = apply(
        &mut store,
        &s,
        &second,
        &before_second,
        json!({"op":"mergeTag","id":src,"into":dst}),
        true,
    )
    .unwrap();
    assert_eq!(json!(merged)["canUndoMerge"], true);
    assert_eq!(json!(merged)["undoMergePreview"]["affectedRecords"], 3);
    assert_eq!(json!(merged)["undoMergePreview"]["affectedProjects"], 2);
    drop(store);
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let s = store.current().unwrap().session;
    let v = store
        .metadata_current(&s, &first, first.cursor(), Scope::Space)
        .unwrap();
    assert_eq!(
        apply(&mut store, &s, &first, &v, json!({"op":"undoMerge"}), false).unwrap_err(),
        ConfirmMetadata
    );
    let restored = apply(&mut store, &s, &first, &v, json!({"op":"undoMerge"}), true).unwrap();
    assert_eq!(json!(restored)["canUndoMerge"], false);
    assert_eq!(json!(restored.assignments), json!(before_first.assignments));
    let restored = store
        .metadata_current(&s, &second, second.cursor(), Scope::Space)
        .unwrap();
    assert_eq!(json!(restored.tags), json!(before_second.tags));
    assert_eq!(
        json!(restored.assignments),
        json!(before_second.assignments)
    );
}

#[test]
fn undo_preserves_assignments_added_to_other_records_after_merge() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let s = store.current().unwrap().session;
    let b = open_project(&mut store, &s, &root);
    let mut v = store
        .metadata_current(&s, &b, b.cursor(), Scope::Project)
        .unwrap();
    let mut run =
        |v: &MetadataView, action: Value| apply(&mut store, &s, &b, v, action, true).unwrap();
    v = run(&v, create_tag("原名", None));
    v = run(&v, create_tag("目标", None));
    let src = v.tags[0].id.clone();
    let dst = v.tags[1].id.clone();
    v = run(
        &v,
        json!({"op":"tag","recordIds":[A],"tagIds":[src],"remove":false}),
    );
    v = run(&v, json!({"op":"mergeTag","id":src,"into":dst}));
    v = run(
        &v,
        json!({"op":"tag","recordIds":[B],"tagIds":[dst],"remove":false}),
    );
    assert!(v.can_undo_merge);
    v = run(&v, json!({"op":"undoMerge"}));
    assert_eq!(&v.assignments[0].tag_ids, std::slice::from_ref(&src));
    assert_eq!(&v.assignments[1].tag_ids, std::slice::from_ref(&dst));
    v = run(&v, json!({"op":"mergeTag","id":src,"into":dst}));
    v = run(
        &v,
        json!({"op":"tag","recordIds":[A],"tagIds":[dst],"remove":true}),
    );
    assert!(!v.can_undo_merge);
}

#[test]
fn batch_undo_recovers_tag_removal_and_overwritten_values_in_the_original_project_only() {
    let home = tempdir().unwrap();
    let (root, other) = (tempdir().unwrap(), tempdir().unwrap());
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let s = store.current().unwrap().session;
    let b = open_project(&mut store, &s, &root);
    let b2 = open_project(&mut store, &s, &other);
    for scope in [Scope::Project, Scope::Space] {
        let s = store.current().unwrap().session;
        let mut v = store.metadata_current(&s, &b, b.cursor(), scope).unwrap();
        v = apply(&mut store, &s, &b, &v, create_tag("一审", None), true).unwrap();
        let tag = v.tags[0].id.clone();
        let tag_op =
            |remove: bool| json!({"op":"tag","recordIds":[A,B],"tagIds":[tag],"remove":remove});
        assert_eq!(
            apply(&mut store, &s, &b, &v, tag_op(false), false).unwrap_err(),
            ConfirmMetadata
        );
        v = apply(&mut store, &s, &b, &v, tag_op(false), true).unwrap();
        let before = json!(v.assignments);
        let after = apply(&mut store, &s, &b, &v, tag_op(true), true).unwrap();
        assert!(after.assignments.is_empty());
        assert_eq!(json!(after)["canUndoBatch"], true);
        assert_eq!(json!(after)["undoBatchPreview"]["recordIds"], json!([A, B]));
        assert_eq!(json!(after)["undoBatchPreview"]["tagIds"], json!([tag]));
        drop(store);
        store = WorkspaceStore::open(home.path()).unwrap();
        let s = store.current().unwrap().session;
        let foreign = store.metadata_current(&s, &b2, b2.cursor(), scope).unwrap();
        assert_eq!(json!(foreign)["canUndoBatch"], false);
        let undo = json!({"op":"undoBatch"});
        assert!(apply(&mut store, &s, &b2, &foreign, undo.clone(), true).is_err());
        let v = store.metadata_current(&s, &b, b.cursor(), scope).unwrap();
        assert_eq!(
            apply(&mut store, &s, &b, &v, undo.clone(), false).unwrap_err(),
            ConfirmMetadata
        );
        let mut v = apply(&mut store, &s, &b, &v, undo.clone(), true).unwrap();
        assert_eq!(json!(v.assignments), before);
        assert_eq!(json!(v)["canUndoBatch"], false);
        v = apply(
            &mut store,
            &s,
            &b,
            &v,
            json!({"op":"createField","name":"摘要","kind":"text","options":[]}),
            true,
        )
        .unwrap();
        let id = v.fields[0].id.clone();
        v = apply(
            &mut store,
            &s,
            &b,
            &v,
            json!({"op":"assign","recordIds":[A],"values":{&id:["初稿"]}}),
            true,
        )
        .unwrap();
        let old = json!(v.assignments);
        let set = json!({"op":"assign","recordIds":[A,B],"values":{&id:["修订"]}});
        assert_eq!(
            apply(&mut store, &s, &b, &v, set.clone(), false).unwrap_err(),
            ConfirmMetadata
        );
        v = apply(&mut store, &s, &b, &v, set, true).unwrap();
        assert_eq!(json!(v)["undoBatchPreview"]["fieldIds"], json!([id]));
        let restored = apply(&mut store, &s, &b, &v, undo, true).unwrap();
        assert_eq!(json!(restored.assignments), old);
    }
}

#[test]
fn undo_batch_requires_current_targets_and_current_reference_choices() {
    for (kind, reference) in [("file", B), ("project", OTHER)] {
        let home = tempdir().unwrap();
        let root = tempdir().unwrap();
        let mut store = WorkspaceStore::open(home.path()).unwrap();
        let s = store.current().unwrap().session;
        let browser = open_project(&mut store, &s, &root);
        let mut view = store
            .metadata_current(&s, &browser, browser.cursor(), Scope::Project)
            .unwrap();
        view = apply(
            &mut store,
            &s,
            &browser,
            &view,
            json!({"op":"createField","name":"佐证","kind":kind,"options":[]}),
            true,
        )
        .unwrap();
        let id = view.fields[0].id.clone();
        for value in [json!([reference]), json!([])] {
            view = apply(
                &mut store,
                &s,
                &browser,
                &view,
                json!({"op":"assign","recordIds":[A,B],"values":{&id:value}}),
                true,
            )
            .unwrap();
        }
        for records in [vec![B.into()], vec![A.into(), B.into()]] {
            let args = MetadataAccess {
                records: &records,
                files: &[],
                projects: &[],
            };
            assert_eq!(
                store
                    .metadata_apply(
                        &s,
                        &browser,
                        browser.cursor(),
                        edit(&view, json!({"op":"undoBatch"}), true),
                        args
                    )
                    .unwrap_err(),
                InvalidMetadata
            );
        }
        let restored = apply(
            &mut store,
            &s,
            &browser,
            &view,
            json!({"op":"undoBatch"}),
            true,
        )
        .unwrap();
        assert_eq!(restored.assignments.len(), 2);
    }
}
