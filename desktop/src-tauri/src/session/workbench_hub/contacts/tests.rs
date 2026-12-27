//! 使用实际工作台存储、会话和 JSON 传输格式，全部为合成数据。
use super::super::tests::write_guard;
use super::*;
use serde_json::{from_value, json, Value};
use tempfile::tempdir;

fn project(host: &Desktop, s: &str, name: &str) -> HubState {
    host.hub_project_create(
        s,
        HubProjectCreateInput {
            name: name.into(),
            members: vec![HubMember {
                id: "legacy".into(),
                name: "张工".into(),
                role: "participant".into(),
                note: "原有成员".into(),
            }],
            ..Default::default()
        },
    )
    .unwrap()
}
pub(super) fn person(org: &str) -> Value {
    json!({"name":"张工","org":org,"title":"工程师","group":"绘图","tags":["规划"],"phone":"13800001234","email":"private@example.invalid","wechat":"secret-id","customFields":{"证号":"secret-value"}})
}
pub(super) fn upsert(
    host: &Desktop,
    s: &str,
    state: &HubState,
    body: &Value,
    op: &str,
) -> Result<HubState> {
    host.hub_contact_upsert(s, from_value(body.clone()).unwrap(), write_guard(state, op))
}
fn read(host: &Desktop, s: &str, state: &HubState, id: &str) -> Result<ContactDetail> {
    host.hub_contact_read(
        s,
        from_value(
            json!({"spaceId":state.space_id,"expectedRevision":state.revision,"contactId":id}),
        )
        .unwrap(),
    )
}
fn assign(host: &Desktop, s: &str, state: &HubState, body: Value, op: &str) -> Result<HubState> {
    host.hub_contact_assign(s, from_value(body).unwrap(), write_guard(state, op))
}

#[test]
fn one_private_identity_has_independent_project_roles_and_survives_restart() {
    let home = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let a = project(&host, s, "项目甲").projects[0].id.clone();
    let initial = project(&host, s, "项目乙");
    let b = initial
        .projects
        .iter()
        .find(|p| p.id != a)
        .unwrap()
        .id
        .clone();
    let first = upsert(&host, s, &initial, &person("甲单位"), "add").unwrap();
    let id = first.contacts[0].id.clone();
    assert_eq!(
        upsert(&host, s, &initial, &person("甲单位"), "add")
            .unwrap()
            .revision,
        first.revision
    );
    assert!(upsert(&host, s, &initial, &person("乙单位"), "add").is_err());
    assert!(upsert(&host, s, &initial, &person("乙单位"), "stale").is_err());
    let mut other = person("乙单位");
    other["phone"] = Value::Null;
    other["wechat"] = Value::Null;
    other["email"] = Value::Null;
    let second = upsert(&host, s, &first, &other, "other").unwrap();
    assert_eq!(second.contacts.len(), 2);
    let input = json!({"contactId":id,"projectId":a,"kind":"project","role":"评审"});
    let assigned = assign(&host, s, &second, input.clone(), "assign").unwrap();
    assert!(assign(&host, s, &assigned, input, "duplicate").is_err());
    let both = assign(
        &host,
        s,
        &assigned,
        json!({"contactId":id,"projectId":b,"role":"委托人","kind":"project"}),
        "assign-b",
    )
    .unwrap();
    let reviewed = assign(
        &host,
        s,
        &both,
        json!({"contactId":id,"projectId":a,"role":"主审","kind":"review","reviewTitle":"二审"}),
        "review",
    )
    .unwrap();
    let mut edited = person("甲单位");
    edited["id"] = json!(id);
    edited["phone"] = json!("13900002222");
    let saved = upsert(&host, s, &reviewed, &edited, "edit").unwrap();
    let private = read(&host, s, &saved, &id).unwrap();
    assert_eq!(private.contact.phone.as_deref(), Some("13900002222"));
    assert!(private.reviews.is_empty());
    assert!(read(&host, s, &both, &id).is_err());
    let json = serde_json::to_string(&saved).unwrap();
    for secret in [
        "13900002222",
        "private@example.invalid",
        "secret-id",
        "secret-value",
    ] {
        assert!(!json.contains(secret));
    }
    assert_eq!(saved.contact_assignments.len(), 3);
    assert_eq!(saved.contact_assignments[0].role, "评审");
    assert_eq!(saved.contact_assignments[1].role, "委托人");
    assert!(saved.contact_assignments.iter().all(|x| x.contact_id == id));
    assert!(saved
        .projects
        .iter()
        .all(|p| p.members.len() == 1 && p.members[0].id == "legacy"));
    assert!(host
        .hub_contact_delete(s, &id, write_guard(&saved, "still-used"))
        .is_err());
    let unlinked = host
        .hub_contact_unassign(
            s,
            &saved.contact_assignments[0].id,
            write_guard(&saved, "unlink"),
        )
        .unwrap();
    drop(host);
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let loaded = host.hub_state_read(s).unwrap();
    assert_eq!(loaded.revision, unlinked.revision);
    assert_eq!(loaded.contacts.len(), 2);
    assert_eq!(loaded.contact_assignments.len(), 2);
    assert_eq!(
        read(&host, s, &loaded, &id).unwrap().contact,
        private.contact
    );
    let removed = host.hub_project_delete(s, &a).unwrap();
    assert_eq!(removed.contact_assignments.len(), 1);
    assert_eq!(removed.contact_assignments[0].project_id, b);
    assert_eq!(removed.contacts.len(), 2);
}

#[test]
fn authorized_file_assignment_tracks_rename_but_does_not_migrate_to_a_replacement_or_another_project(
) {
    use super::super::tests::events;
    use targets::{HubTargetQuery, Selector, TargetKind};
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    events::new_file(files.path().join("敏感方案.txt"), b"original");
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let a = project(&host, s, "项目甲").projects[0].id.clone();
    let b = project(&host, s, "项目乙")
        .projects
        .into_iter()
        .find(|p| p.id != a)
        .unwrap()
        .id;
    let linked = host
        .hub_project_link_folder_path(s, &a, files.path(), None)
        .unwrap();
    let folder = &linked.projects.iter().find(|p| p.id == a).unwrap().folders[0].id;
    let state = upsert(&host, s, &linked, &person("甲单位"), "person").unwrap();
    let id = &state.contacts[0].id;
    let mut q = HubTargetQuery {
        space_id: state.space_id.clone(),
        project_id: a.clone(),
        folder_id: folder.clone(),
        expected_revision: state.revision,
        kind: TargetKind::File,
        selector: Selector::Entry {
            rel_path: vec!["敏感方案.txt".into()],
        },
    };
    let selected = host.hub_target_resolve(s, q.clone()).unwrap();
    let mut target = json!({"spaceId":state.space_id,"projectId":a,"folderId":folder,"kind":"file","stableId":selected.stable_id,"catalogRevision":selected.catalog_revision});
    let bind = |target: &Value, project_id: &str| {
        assign(
            &host,
            s,
            &state,
            json!({"contactId":id,"projectId":project_id,"role":"核实","kind":"file","target":target}),
            "file",
        )
    };
    assert!(bind(&target, &b).is_err());
    for key in [
        "spaceId",
        "projectId",
        "folderId",
        "stableId",
        "catalogRevision",
    ] {
        let mut bad = target.clone();
        bad[key] = json!("wrong");
        assert!(bind(&bad, &a).is_err());
    }
    let edit = || {
        fs::write(files.path().join("其他.txt"), b"other").unwrap();
        assert!(bind(&target, &a).is_err());
    };
    #[cfg(target_os = "macos")]
    weave_app::browser::catalog::test_fs_events::after_create_write(
        &files.path().join("其他.txt"),
        edit,
    );
    #[cfg(not(target_os = "macos"))]
    edit();
    target["catalogRevision"] = json!(
        host.hub_target_resolve(s, q.clone())
            .unwrap()
            .catalog_revision
    );
    let bound = bind(&target, &a).unwrap();
    assert!(!serde_json::to_string(&bound.contact_assignments)
        .unwrap()
        .contains("敏感方案"));
    events::rename(
        files.path().join("敏感方案.txt"),
        files.path().join("改名.txt"),
    );
    events::new_file(files.path().join("敏感方案.txt"), b"copy");
    q.expected_revision = bound.revision;
    q.selector = Selector::Record {
        stable_id: bound.contact_assignments[0]
            .target
            .as_ref()
            .unwrap()
            .stable_id
            .clone(),
    };
    assert_eq!(
        host.hub_target_resolve(s, q.clone()).unwrap().rel_path,
        ["改名.txt"]
    );
    let revoked = host.hub_project_unlink_folder(s, &a, folder).unwrap();
    q.expected_revision = revoked.revision;
    assert!(host.hub_target_resolve(s, q).is_err());
    let released = host
        .hub_contact_unassign(
            s,
            &bound.contact_assignments[0].id,
            write_guard(&revoked, "remove"),
        )
        .unwrap();
    let removed = host
        .hub_contact_delete(s, id, write_guard(&released, "delete"))
        .unwrap();
    assert!(removed.contacts.is_empty());
    assert_eq!(
        fs::read(files.path().join("改名.txt")).unwrap(),
        b"original"
    );
}

#[test]
fn genuine_project_review_is_not_confused_with_local_assignment_and_blocks_dangling_deletion() {
    use weave_app::work::{
        calendar::CalendarSettings,
        review::{ReviewParticipant, ReviewSession},
    };
    let home = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let state = project(&host, s, "甲");
    let before = host.hub_backup_create(s, None).unwrap();
    let state = upsert(&host, s, &state, &person("甲单位"), "create").unwrap();
    let id = &state.contacts[0].id;
    let mut review = ReviewSession::new("实测图审", "审查", "snapshot").unwrap();
    review.project_id = Some(state.projects[0].id.clone());
    review.participants.push(ReviewParticipant {
        contact_id: id.clone(),
        name: "不应使用姓名猜测".into(),
        role: "复审".into(),
    });
    let mut foreign = review.clone();
    foreign.project_id = Some("unknown".into());
    let mut same = review.clone();
    same.participants[0].contact_id = "other".into();
    same.participants[0].name = "张工".into();
    let doc = json!({"version":1,"workItems":[],"manualProgressPercent":0,"lifecycleStatus":"inProgress","calendarSettings":CalendarSettings::default(),"reviewSessions":[review,foreign,same]});
    let path = home
        .path()
        .join("suite-state")
        .join(format!("{}-work-suite.json", state.space_id));
    atomic_write_json(&path, &doc).unwrap();
    let found = read(&host, s, &state, id).unwrap();
    assert_eq!(found.reviews.len(), 1);
    assert_eq!(found.reviews[0].title, "实测图审");
    assert_eq!(found.reviews[0].role, "复审");
    assert!(state.contact_assignments.is_empty());
    assert!(matches!(
        host.hub_contact_delete(s, id, write_guard(&state, "delete")),
        Err(Error::Query {
            code: "CONTACT_IN_USE"
        })
    ));
    assert!(host.hub_backup_restore(s, &before.id).is_err());
    assert_eq!(host.hub_state_read(s).unwrap().revision, state.revision);
}

#[test]
fn contact_backups_are_local_and_cross_space_or_readonly_access_fails_closed() {
    let home = tempdir().unwrap();
    let export = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let initial = project(&host, s, "甲");
    let state = upsert(&host, s, &initial, &person("甲单位"), "create").unwrap();
    let id = &state.contacts[0].id;
    let saved = assign(
        &host,
        s,
        &state,
        json!({"contactId":id,"projectId":state.projects[0].id,"kind":"mention","role":"项目提及"}),
        "mention",
    )
    .unwrap();
    let backup = host.hub_backup_create(s, None).unwrap();
    let mut edited = person("乙单位");
    edited["id"] = json!(id);
    edited["phone"] = json!("999");
    let changed = upsert(&host, s, &saved, &edited, "edit").unwrap();
    assert_eq!(
        read(&host, s, &changed, id)
            .unwrap()
            .contact
            .phone
            .as_deref(),
        Some("999")
    );
    let restored = host.hub_backup_restore(s, &backup.id).unwrap();
    assert_eq!(restored.contacts, saved.contacts);
    assert_eq!(restored.contact_assignments, saved.contact_assignments);
    assert_eq!(
        read(&host, s, &restored, id)
            .unwrap()
            .contact
            .phone
            .as_deref(),
        Some("13800001234")
    );
    host.hub_package_export_to(s, export.path(), &HubPackageExportOptions::default())
        .unwrap();
    let dir = fs::read_dir(export.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let raw = fs::read_to_string(dir.join("data.json")).unwrap();
    for secret in [
        id.as_str(),
        "13900002222",
        "13800001234",
        "secret-value",
        "项目提及",
        "甲单位",
    ] {
        assert!(!raw.contains(secret));
    }
    let mut package: Value = serde_json::from_str(&raw).unwrap();
    package["contactBook"] = serde_json::to_value(&restored.contact_book).unwrap();
    package["contactAssignments"] = serde_json::to_value(&restored.contact_assignments).unwrap();
    let bytes = serde_json::to_vec(&package).unwrap();
    let manifest = dir.join("folderweave-package.json");
    let mut header: HubPackageManifest =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    header.data_sha256 = weave_app::sha256_hex(&bytes);
    fs::write(dir.join("data.json"), bytes).unwrap();
    fs::write(manifest, serde_json::to_vec(&header).unwrap()).unwrap();
    let other = host.change(|store| store.create(s, "空间二")).unwrap();
    let next = &other.session;
    let imported = host
        .hub_package_import_from(next, &dir, None)
        .unwrap()
        .state;
    assert!(imported.contact_assignments.is_empty() && imported.contacts.is_empty());
    assert!(read(&host, s, &restored, id).is_err());
    assert!(read(&host, next, &imported, id).is_err());
    assert!(read(&host, next, &restored, id).is_err());
    assert!(upsert(&host, next, &imported, &edited, "foreign").is_err());
    assert!(upsert(&host, next, &restored, &edited, "stale").is_err());
    let ro = host
        .change(|store| store.set_mode(next, AccessMode::ReadOnly))
        .unwrap();
    assert!(matches!(
        upsert(&host, &ro.session, &imported, &person("乙"), "readonly"),
        Err(Error::Workspace(WorkspaceError::ReadOnly))
    ));
}

#[test]
fn review_link_uses_current_saved_project_and_remains_separate_from_local_title() {
    use weave_app::work::{calendar::CalendarSettings, review::ReviewSession};
    let home = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let a = project(&host, s, "甲").projects[0].id.clone();
    let state = project(&host, s, "乙");
    let b = &state.projects.iter().find(|p| p.id != a).unwrap().id;
    let state = upsert(&host, s, &state, &person("单位"), "created").unwrap();
    let id = &state.contacts[0].id;
    let mut review = ReviewSession::new("既有评审", "审查", "snapshot").unwrap();
    review.project_id = Some(a.clone());
    let path = home
        .path()
        .join("suite-state")
        .join(format!("{}-work-suite.json", state.space_id));
    let save = |rows: Vec<ReviewSession>| {
        atomic_write_json(&path,&json!({"version":1,"workItems":[],"manualProgressPercent":0,"lifecycleStatus":"inProgress","calendarSettings":CalendarSettings::default(),"reviewSessions":rows})).unwrap()
    };
    let query = |p: &str| {
        host.hub_contact_reviews(
            s,
            from_value(
                json!({"spaceId":state.space_id,"expectedRevision":state.revision,"projectId":p}),
            )
            .unwrap(),
        )
        .unwrap()
    };
    assert!(query(&a).is_empty());
    assert!(!path.exists());
    save(vec![review.clone()]);
    assert_eq!(query(&a)[0].id, review.id);
    assert!(query(b).is_empty());
    let input = |p: &str| json!({"kind":"review","reviewId":review.id,"contactId":id,"projectId":p,"role":"复核"});
    assert!(assign(&host, s, &state, input(b), "foreign").is_err());
    let mut spoof = input(&a);
    spoof["reviewTitle"] = json!("伪造");
    assert!(assign(&host, s, &state, spoof, "both").is_err());
    let bytes = fs::read(&path).unwrap();
    let saved = assign(&host, s, &state, input(&a), "link").unwrap();
    assert_eq!(bytes, fs::read(&path).unwrap());
    let found = read(&host, s, &saved, id).unwrap();
    assert_eq!(found.reviews[0].title, "既有评审");
    assert_eq!(found.reviews[0].role, "复核");
    assert_eq!(json!(found.reviews)[0]["idUnique"], true);
    let mut repeated = review.clone();
    repeated.title = "同号另一场".into();
    repeated.project_id = Some(b.clone());
    save(vec![review.clone(), repeated.clone()]);
    assert_eq!(read(&host, s, &saved, id).unwrap().reviews.len(), 1);
    repeated.project_id = Some(a.clone());
    save(vec![review.clone(), repeated.clone()]);
    assert!(read(&host, s, &saved, id).unwrap().reviews.is_empty());
    assert_eq!(
        host.hub_state_read(s).unwrap().contact_assignments,
        saved.contact_assignments
    );
    repeated
        .participants
        .push(weave_app::work::review::ReviewParticipant {
            contact_id: id.clone(),
            name: "张工".into(),
            role: "实审".into(),
        });
    save(vec![review.clone(), repeated.clone()]);
    let rows = read(&host, s, &saved, id).unwrap().reviews;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].role, "实审");
    assert_eq!(json!(rows)[0]["idUnique"], false);
    let mut assigned = review.clone();
    assigned
        .add_comment("意见", "图纸", None, Some(id.clone()), None)
        .unwrap();
    save(vec![assigned, repeated]);
    let rows = read(&host, s, &saved, id).unwrap().reviews;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].role, "意见负责人");
    assert_eq!(rows[1].role, "实审");
    assert!(rows.iter().all(|row| json!(row)["idUnique"] == false));
    save(vec![]);
    assert!(read(&host, s, &saved, id).unwrap().reviews.is_empty());
    assert!(assign(&host, s, &saved, input(&a), "missing").is_err());
    assert_eq!(host.hub_state_read(s).unwrap().revision, saved.revision);
}
