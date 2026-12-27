use super::*;
use crate::session::workbench_hub::tests::write_guard;
use serde_json::{from_value, json, Value};
use tempfile::tempdir;

fn make(h: &Desktop, s: &str) -> (HubState, String, [String; 3]) {
    let mut st = h
        .hub_project_create(
            s,
            from_value(json!({"name":"项目","progressMode":"byWeight"})).unwrap(),
        )
        .unwrap();
    let p = st.projects[0].id.clone();
    let ids = [("设计", "design"), ("加工", "process"), ("验收", "accept")].map(|(name, op)| {
        st = h
            .hub_todo_upsert(
                s,
                from_value(json!({"projectId":p,"title":name,"kind":"task","progress":60}))
                    .unwrap(),
                write_guard(&st, op),
            )
            .unwrap();
        st.todos
            .iter()
            .find(|t| t.title == name)
            .unwrap()
            .id
            .clone()
    });
    (st, p, ids)
}
fn preview(h: &Desktop, s: &str, st: &HubState, changes: Value) -> Result<Value> {
    h.hub_schedule_preview(
        s,
        from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision,"changes":changes}))
            .unwrap(),
    )
    .map(|p| json!(p))
}
fn apply(h: &Desktop, s: &str, st: &HubState, op: &str, prev: &Value) -> Result<HubState> {
    h.hub_schedule_apply(
        s,
        from_value(json!({"previewId":prev["previewId"],"changes":prev["changes"]})).unwrap(),
        write_guard(st, op),
    )
}
fn plan(p: &str, [a, b, c]: &[String; 3]) -> Value {
    json!([
        {"kind":"project","id":p,"startDate":"2028-02-26","dueDate":"2028-03-08"},
        {"kind":"todo","id":a,"startDate":"2028-02-26","dueDate":"2028-02-29","weight":0},
        {"kind":"todo","id":b,"startDate":"2028-02-29","dueDate":"2028-03-03","dependencies":[a]},
        {"kind":"todo","id":c,"startDate":"2028-03-03","dueDate":"2028-03-03","dependencies":[b],"milestone":true}
    ])
}
fn get<'a>(state: &'a HubState, id: &str) -> &'a HubTodo {
    state.todos.iter().find(|t| t.id == id).unwrap()
}
#[test]
fn preview_is_read_only_and_commit_matches_exact_batch_or_fails() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (st, p, ids) = make(&h, s);
    let [a, b, c] = &ids;
    let read = || fs::read(h.hub_state_path(&st.space_id)).unwrap();
    let before = read();
    let good = plan(&p, &ids);
    let mut bad = good.clone();
    bad[2]["startDate"] = json!("2028-02-27");
    let mut rejected = preview(&h, s, &st, bad).unwrap();
    assert_eq!(
        rejected["conflicts"],
        json!([{"predecessorId":a,"successorId":b,"predecessorDueDate":"2028-02-29","successorStartDate":"2028-02-27","delayDays":2}])
    );
    assert!(matches!(
        apply(&h, s, &st, "reject", &rejected),
        Err(Error::Query {
            code: "SCHEDULE_CONFLICT"
        })
    ));
    rejected["changes"] = good.clone();
    assert!(matches!(
        apply(&h, s, &st, "tamper", &rejected),
        Err(Error::Query {
            code: "INVALID_PREVIEW"
        })
    ));
    let ready = preview(&h, s, &st, good.clone()).unwrap();
    assert_eq!(ready["changes"], good);
    assert_eq!(ready["conflicts"], json!([]));
    assert_eq!(read(), before);
    let saved = apply(&h, s, &st, "publish", &ready).unwrap();
    assert_eq!(saved.revision, st.revision + 1);
    assert_eq!(saved, apply(&h, s, &st, "publish", &ready).unwrap());
    assert!(apply(&h, s, &st, "publish", &rejected).is_err());
    assert!(apply(&h, s, &st, "stale", &ready).is_err());
    assert_eq!(saved.projects[0].due_date.as_deref(), Some("2028-03-08"));
    assert_eq!(get(&saved, a).weight, 0);
    assert_eq!(json!(get(&saved, b))["dependencies"], json!([a]));
    assert_eq!(json!(get(&saved, c))["milestone"], true);
    for pred in [a, c] {
        assert!(matches!(
            preview(
                &h,
                s,
                &saved,
                json!([{"kind":"todo","id":a,"dependencies":[pred]}])
            ),
            Err(Error::Query {
                code: "PROJECT_CYCLE"
            })
        ));
    }
    let old = preview(
        &h,
        s,
        &saved,
        json!([{"kind":"todo","id":a,"dueDate":"2028-02-28"}]),
    )
    .unwrap();
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    assert_eq!(saved, h.hub_state_read(s).unwrap());
    assert!(apply(&h, s, &saved, "other-session", &old).is_err());
    assert_eq!(saved, apply(&h, s, &st, "publish", &ready).unwrap());
}
fn update(h: &Desktop, s: &str, st: &HubState, op: &str, v: Value) -> Result<HubState> {
    h.hub_todo_upsert(s, from_value(v).unwrap(), write_guard(st, op))
}
fn scheduled(h: &Desktop, s: &str) -> (HubState, String, [String; 3]) {
    let (st, p, ids) = make(h, s);
    let plan = preview(h, s, &st, plan(&p, &ids)).unwrap();
    (apply(h, s, &st, "plan", &plan).unwrap(), p, ids)
}
#[test]
fn direct_calendar_edits_relinks_and_deletions_cannot_invalidate_existing_edges() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (st, _, [a, b, c]) = scheduled(&h, s);
    let before = fs::read(h.hub_state_path(&st.space_id)).unwrap();
    for change in [
        json!({"id":a,"dueDate":"2028-03-01"}),
        json!({"id":b,"startDate":"2028-02-28"}),
    ] {
        assert!(matches!(
            update(&h, s, &st, "calendar", change),
            Err(Error::Query {
                code: "SCHEDULE_CONFLICT"
            })
        ));
    }
    for id in [&a, &b, &c] {
        assert!(matches!(
            update(&h, s, &st, "orphan", json!({"id":id,"projectId":null})),
            Err(Error::Query {
                code: "DEPENDENCY_IN_USE"
            })
        ));
    }
    assert!(update(&h, s, &st, "no-date", json!({"id":c,"dueDate":null})).is_err());
    assert!(matches!(
        h.hub_todo_delete(s, &b, write_guard(&st, "delete")),
        Err(Error::Query {
            code: "DEPENDENCY_IN_USE"
        })
    ));
    assert_eq!(before, fs::read(h.hub_state_path(&st.space_id)).unwrap());
    let st = update(
        &h,
        s,
        &st,
        "edit",
        json!({"id":a,"title":"修改","weight":0,"dueDate":"2028-02-28"}),
    )
    .unwrap();
    assert_eq!(get(&st, &a).weight, 0);
    let plan = preview(
        &h,
        s,
        &st,
        json!([{"kind":"todo","id":c,"dependencies":[],"milestone":false,"dueDate":null}]),
    )
    .unwrap();
    let st = apply(&h, s, &st, "clear", &plan).unwrap();
    let st = h
        .hub_todo_delete(s, &b, write_guard(&st, "delete"))
        .unwrap();
    assert!(get(&st, &c).dependencies.is_empty());
    assert!(get(&st, &c).due_date.is_none());
}
#[test]
fn zero_weight_requires_intent_and_round_trips_through_private_backup_and_exchange() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (st, _, ids) = make(&h, s);
    let changes = ids
        .iter()
        .map(|id| json!({"kind":"todo","id":id,"weight":0}))
        .collect::<Vec<_>>();
    let ready = preview(&h, s, &st, json!(changes)).unwrap();
    let st = apply(&h, s, &st, "zero", &ready).unwrap();
    assert_eq!(st.projects[0].progress, 0);
    assert!(json!(st.projects[0])["progressBasis"]
        .as_str()
        .unwrap()
        .contains("总权重为 0"));
    let snap = h.hub_backup_create(s, None).unwrap();
    let edited = update(&h, s, &st, "weight", json!({"id":ids[0],"weight":2})).unwrap();
    assert_eq!(edited.projects[0].progress, 60);
    assert!(json!(get(&edited, &ids[0]))["weightExcluded"].is_null());
    let restored = h.hub_backup_restore(s, &snap.id).unwrap();
    assert_eq!(get(&restored, &ids[0]).weight, 0);
    let out = tempdir().unwrap();
    h.hub_package_export_to(s, out.path(), &Default::default())
        .unwrap();
    let dir = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let cold = tempdir().unwrap();
    let other = Desktop::new(cold.path().into());
    let os = &other.current().unwrap().session;
    let imported = other.hub_package_import_from(os, &dir, None).unwrap().state;
    assert_eq!(get(&imported, &ids[0]).weight, 0);
}
#[test]
fn project_removal_parks_dependencies_without_stealing_reassigned_tasks() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (st, p, [a, b, c]) = scheduled(&h, s);
    let removed = h.project_remove(s, &p, write_guard(&st, "remove")).unwrap();
    assert!(removed
        .todos
        .iter()
        .all(|t| t.dependencies.is_empty() && !t.milestone));
    let st = h
        .hub_project_create(s, from_value(json!({"name":"乙"})).unwrap())
        .unwrap();
    let other = &st.projects[0].id;
    let st = update(&h, s, &st, "moved", json!({"id":a,"projectId":other})).unwrap();
    let st = h
        .hub_project_restore(s, &p, write_guard(&st, "restore"))
        .unwrap();
    assert_eq!(get(&st, &a).project_id.as_ref(), Some(other));
    assert!(get(&st, &b).dependencies.is_empty());
    assert_eq!(get(&st, &c).dependencies, [b]);
    assert!(get(&st, &c).milestone);
}
#[test]
fn invalid_or_cross_project_requests_do_not_issue_committable_previews() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (_, p, [a, b, _]) = make(&h, s);
    let st = h
        .hub_project_create(s, from_value(json!({"name":"乙"})).unwrap())
        .unwrap();
    let other_project = st.projects.iter().find(|proj| proj.id != p).unwrap();
    let st = update(
        &h,
        s,
        &st,
        "foreign",
        json!({"kind":"task","projectId":other_project.id,"title":"外部"}),
    )
    .unwrap();
    let other = &st.todos.iter().find(|t| t.title == "外部").unwrap().id;
    for changes in [
        json!([{"kind":"todo","id":a,"dependencies":[other]}]),
        json!([{"kind":"todo","id":a,"dependencies":[b,b]}]),
        json!([{"kind":"todo","id":a,"dependencies":["missing"]}]),
        json!([{"kind":"todo","id":a,"weight":10001}]),
        json!([{"kind":"project","id":p,"weight":1}]),
        json!([{"kind":"project","id":p,"startDate":"2027-02-29"}]),
        json!([{"kind":"todo","id":a,"milestone":true}]),
        json!([{"kind":"todo","id":a,"startDate":"2028-03-01","dueDate":"2028-02-29"}]),
        json!([{"kind":"todo","id":a,"weight":1},{"kind":"todo","id":a,"weight":2}]),
        json!([]),
    ] {
        assert!(preview(&h, s, &st, changes).is_err());
    }
    let tmp = tempdir().unwrap();
    let page = h
        .selected(s, h.begin(s).unwrap(), Some(tmp.path()))
        .unwrap()
        .unwrap();
    let peer = h.window(&h.detach(s, &page.cursor, None).unwrap()).unwrap();
    let changes = json!([{"kind":"todo","id":a,"dependencies":[b]}]);
    let ready = preview(&h, s, &st, changes.clone()).unwrap();
    assert!(matches!(
        apply(&peer, s, &st, "cross", &ready),
        Err(Error::Query {
            code: "INVALID_PREVIEW"
        })
    ));
    let ro = h
        .change(|store| store.set_mode(s, AccessMode::ReadOnly))
        .unwrap();
    let ready = preview(&h, &ro.session, &st, changes).unwrap();
    assert!(matches!(
        apply(&h, &ro.session, &st, "readonly", &ready),
        Err(Error::Workspace(WorkspaceError::ReadOnly))
    ));
}

#[test]
fn imports_preflight_the_document_and_the_combined_schedule_before_writing_backups() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (st, p, [a, b, _]) = make(&h, s);
    let edge = preview(
        &h,
        s,
        &st,
        json!([{"kind":"todo","id":b,"dependencies":[a]}]),
    )
    .unwrap();
    let st = apply(&h, s, &st, "one", &edge).unwrap();
    let before = fs::read(h.hub_state_path(&st.space_id)).unwrap();
    let out = tempdir().unwrap();
    h.hub_package_export_to(s, out.path(), &Default::default())
        .unwrap();
    let dir = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let manifest = dir.join("folderweave-package.json");
    let data = dir.join("data.json");
    let doc: Value = serde_json::from_slice(&fs::read(&data).unwrap()).unwrap();
    for dependency in [&b, "unknown"] {
        let mut incoming = doc.clone();
        for item in incoming["todos"].as_array_mut().unwrap() {
            if item["id"] == a {
                item["dependencies"] = json!([dependency]);
                item["updatedAt"] = json!(get(&st, &a).updated_at + 1000);
            } else {
                item["dependencies"] = json!([]);
                item["updatedAt"] = json!(0);
            }
        }
        let bytes = serde_json::to_vec(&incoming).unwrap();
        fs::write(&data, &bytes).unwrap();
        let mut head: HubPackageManifest =
            serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
        head.data_sha256 = weave_app::sha256_hex(&bytes);
        fs::write(&manifest, serde_json::to_vec(&head).unwrap()).unwrap();
        assert!(h.hub_package_import_from(s, &dir, None).is_err());
        assert_eq!(fs::read(h.hub_state_path(&st.space_id)).unwrap(), before);
        assert!(h.hub_state_read(s).unwrap().backups.is_empty());
    }
    assert_eq!(get(&st, &b).project_id.as_ref(), Some(&p));
}

mod recovery;
