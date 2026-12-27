use super::super::super::tests::write_guard;
use super::*;
use serde_json::{from_value, json, Value};
use tempfile::tempdir;

fn query(state: &HubState, id: &str) -> Query {
    from_value(json!({"spaceId":state.space_id,"expectedRevision":state.revision,"projectId":id,"jobId":Uuid::new_v4()}))
        .unwrap()
}
fn select(f: &File) -> Value {
    json!({"stableId":f.stable_id,"folderId":f.folder_id,"catalogRevision":f.catalog_revision})
}
fn edit(
    host: &Desktop,
    s: &str,
    state: &HubState,
    p: &str,
    action: Value,
    selections: Vec<Value>,
    op: &str,
) -> Result<HubState> {
    host.hub_versions_edit(
        s,
        from_value(json!({"projectId":p,"action":action,"selections":selections})).unwrap(),
        write_guard(state, op),
    )
}
fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut entries = BTreeMap::new();
    for entry in fs::read_dir(root).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            entries.extend(snapshot(&path));
        } else if !path.to_string_lossy().ends_with("-shm") {
            entries.insert(path.clone(), fs::read(&path).unwrap());
        }
    }
    entries
}

#[test]
fn suggestions_are_read_only_and_cross_root_confirmation_tracks_exactly_one_final() {
    let home = tempdir().unwrap();
    let left = tempdir().unwrap();
    let right = tempdir().unwrap();
    let other = tempdir().unwrap();
    fs::write(left.path().join("方案 V1.pdf"), b"first").unwrap();
    fs::write(left.path().join("方案修改稿.dwg"), b"revision").unwrap();
    fs::write(right.path().join("方案最终稿.docx"), b"final").unwrap();
    fs::write(right.path().join("补充.txt"), b"manual").unwrap();
    fs::write(other.path().join("方案 V3.pdf"), b"foreign").unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = super::super::tests::link(&host, s, left.path());
    let p = &q.project_id;
    host.hub_project_link_folder_path(s, p, right.path(), None)
        .unwrap();
    super::super::tests::link(&host, s, other.path());
    let initial = host.hub_state_read(s).unwrap();
    let before = snapshot(home.path());
    let originals = (snapshot(left.path()), snapshot(right.path()));
    let preview = host.hub_versions_read(s, query(&initial, p)).unwrap();
    assert_eq!(preview.files.len(), 4);
    assert_eq!(preview.suggestions.len(), 1);
    assert_eq!(preview.suggestions[0].members.len(), 3);
    assert!(preview.groups.is_empty());
    assert_eq!(snapshot(home.path()), before);
    let find = |name: &str| {
        preview
            .files
            .iter()
            .find(|f| f.rel_path[0] == name)
            .unwrap()
    };
    let a = find("方案 V1.pdf");
    let b = find("方案最终稿.docx");
    let c = find("补充.txt");
    let create =
        json!({"op":"create","name":"方案","members":[a.stable_id,b.stable_id,c.stable_id]});
    let selections = vec![select(a), select(b), select(c)];
    let made = edit(
        &host,
        s,
        &initial,
        p,
        create.clone(),
        selections.clone(),
        "create",
    )
    .unwrap();
    assert_eq!(
        edit(&host, s, &initial, p, create, selections, "create")
            .unwrap()
            .revision,
        made.revision
    );
    let view = host.hub_versions_read(s, query(&made, p)).unwrap();
    assert_eq!(view.groups.len(), 1);
    let group = &view.groups[0];
    assert_eq!(group.group.members.len(), 3);
    assert!(group.group.final_id.is_none() && group.delivery_id.is_none());
    let id = &group.group.id;
    let set = |record: Option<&str>| json!({"op":"setFinal","groupId":id,"recordId":record});
    let first = edit(
        &host,
        s,
        &made,
        p,
        set(Some(&a.stable_id)),
        vec![select(a)],
        "first",
    )
    .unwrap();
    assert!(edit(
        &host,
        s,
        &made,
        p,
        set(Some(&b.stable_id)),
        vec![select(b)],
        "stale"
    )
    .is_err());
    let second = edit(
        &host,
        s,
        &first,
        p,
        set(Some(&b.stable_id)),
        vec![select(b)],
        "second",
    )
    .unwrap();
    assert!(edit(
        &host,
        s,
        &second,
        p,
        json!({"op":"remove","groupId":id,"recordId":b.stable_id}),
        vec![],
        "reject"
    )
    .is_err());
    assert_eq!((snapshot(left.path()), snapshot(right.path())), originals);
    drop(host);
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let view = host.hub_versions_read(s, query(&second, p)).unwrap();
    assert_eq!(view.groups[0].delivery_id.as_ref(), Some(&b.stable_id));
    assert_eq!(view.groups[0].group.history.len(), 2);
    let feed=json!(host.hub_activity_read(s,from_value(json!({"spaceId":q.space_id,"projectId":p,"expectedRevision":second.revision,"kinds":["version"]})).unwrap()).unwrap());
    let rows = feed["events"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[2]["action"], "versions.created");
    assert_eq!(rows[1]["versionId"], a.stable_id);
    assert_eq!(rows[0]["versionId"], b.stable_id);
    let final_path = right.path().join("方案最终稿.docx");
    super::super::super::tests::events::rename(&final_path, other.path().join("移出.docx"));
    let absent = host.hub_versions_read(s, query(&second, p)).unwrap();
    assert_eq!(
        json!(absent.groups)[0]["memberStatus"][&b.stable_id],
        "missing"
    );
    assert!(!json!(absent.groups).to_string().contains("方案最终稿.docx"));
    super::super::super::tests::events::new_file(&final_path, b"final");
    let view = host.hub_versions_read(s, query(&second, p)).unwrap();
    let status = json!(view.groups)[0]["memberStatus"].clone();
    assert_eq!(status[&b.stable_id], "review");
    assert_eq!(status.as_object().unwrap().len(), 1);
    assert!(!view.groups[0].final_available && view.groups[0].delivery_id.is_none());
    assert_eq!(view.groups[0].group.final_id.as_ref(), Some(&b.stable_id));
    let cleared = edit(&host, s, &second, p, set(None), vec![], "cancel").unwrap();
    let view = host.hub_versions_read(s, query(&cleared, p)).unwrap();
    assert_eq!(view.groups[0].group.history.len(), 3);
    assert!(view.groups[0].group.final_id.is_none());
}

#[test]
fn published_directory_groups_are_read_only_and_late_native_conflicts_block_delivery() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let extra = tempdir().unwrap();
    for n in 1..=3 {
        fs::write(root.path().join(format!("方案-V{n}.txt")), format!("{n}")).unwrap();
    }
    fs::write(extra.path().join("方案-V4.pdf"), b"4").unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let page = host
        .selected(s, host.begin(s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let cursor = &page.cursor;
    host.project_save(s, cursor, "独立工程", StorageHint::Project, false)
        .unwrap();
    let q = super::super::tests::link(&host, s, root.path());
    let p = &q.project_id;
    let initial = host
        .hub_project_link_folder_path(s, p, extra.path(), None)
        .unwrap();
    let native = host.versions_read(s, cursor).unwrap();
    let save_native = |revision: &str, action: Value| {
        host.versions_edit(s,cursor,from_value(json!({"version":1,"operationId":Uuid::new_v4(),"revision":revision,"action":action})).unwrap()).unwrap()
    };
    let ids: Vec<_> = native.files.iter().map(|f| f.id.clone()).collect();
    save_native(
        &native.revision,
        json!({"op":"create","name":"独立版本","members":[ids[0],ids[1]]}),
    );
    let native = host.versions_read(s, cursor).unwrap();
    let native_id = &native.groups[0].id;
    save_native(
        &native.revision,
        json!({"op":"setFinal","groupId":native_id,"recordId":ids[0]}),
    );
    let before = (snapshot(home.path()), snapshot(root.path()));
    let view = host.hub_versions_read(s, query(&initial, p)).unwrap();
    assert_eq!(before, (snapshot(home.path()), snapshot(root.path())));
    assert_eq!(view.groups.len(), 1);
    assert_eq!(view.groups[0].source, "project");
    assert!(view.groups[0].delivery_id.is_some());
    assert_eq!(view.suggestions[0].members.len(), 2);
    let occupied = &view.groups[0].group.members;
    let remaining: Vec<_> = view
        .files
        .iter()
        .filter(|f| !occupied.contains(&f.stable_id))
        .collect();
    let original = remaining
        .iter()
        .find(|f| f.folder_id == q.folder_id)
        .unwrap();
    let used = view
        .files
        .iter()
        .find(|f| occupied.contains(&f.stable_id))
        .unwrap();
    assert!(edit(
        &host,
        s,
        &initial,
        p,
        json!({"op":"create","name":"重复","members":[used.stable_id,original.stable_id]}),
        vec![select(used), select(original)],
        "conflict"
    )
    .is_err());
    let made = edit(
        &host,
        s,
        &initial,
        p,
        json!({"op":"create","name":"跨目录","members":view.suggestions[0].members}),
        remaining.iter().map(|f| select(f)).collect(),
        "create",
    )
    .unwrap();
    let group_id = &made.version_index[p].groups[0].id;
    let saved = edit(
        &host,
        s,
        &made,
        p,
        json!({"op":"setFinal","groupId":group_id,"recordId":original.stable_id}),
        vec![select(original)],
        "final",
    )
    .unwrap();
    let previous = host.hub_versions_read(s, query(&saved, p)).unwrap();
    assert!(previous
        .groups
        .iter()
        .all(|g| !g.conflict && g.delivery_id.is_some()));
    let native = host.versions_read(s, cursor).unwrap();
    save_native(
        &native.revision,
        json!({"op":"add","groupId":native_id,"members":[ids[2]]}),
    );
    let now = host.hub_versions_read(s, query(&saved, p)).unwrap();
    assert!(now
        .groups
        .iter()
        .all(|g| g.conflict && g.delivery_id.is_none()));
    assert_eq!(
        now.groups[0].group.final_id.as_ref(),
        Some(&original.stable_id)
    );
    assert_eq!(
        now.groups[1].group.final_id,
        previous.groups[1].group.final_id
    );
    assert_eq!(
        host.versions_read(s, cursor).unwrap().groups[0]
            .final_id
            .as_ref(),
        Some(&ids[0])
    );
}

#[test]
fn other_window_stale_revision_replay_readonly_revocation_and_cancelled_membership() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    for n in 1..=3 {
        fs::write(root.path().join(format!("方案 V{n}.txt")), format!("{n}")).unwrap();
    }
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let page = host
        .selected(s, host.begin(s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let peer = host
        .window(&host.detach(s, &page.cursor, None).unwrap())
        .unwrap();
    let q = super::super::tests::link(&host, s, root.path());
    let p = &q.project_id;
    let initial = host.hub_state_read(s).unwrap();
    let view = host.hub_versions_read(s, query(&initial, p)).unwrap();
    let stale = peer.hub_versions_read(s, query(&initial, p)).unwrap();
    let create = |window: &Desktop, v: &View, op: &str| {
        edit(
            window,
            s,
            &initial,
            p,
            json!({"op":"create","name":"手组选项","members":[v.files[0].stable_id,v.files[1].stable_id]}),
            vec![select(&v.files[0]), select(&v.files[1])],
            op,
        )
    };
    let made = create(&host, &view, "create").unwrap();
    assert!(matches!(
        create(&peer, &stale, "stale"),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    let id = &made.version_index[p].groups[0].id;
    let third = &view.files[2];
    let add = json!({"op":"add","groupId":id,"members":[third.stable_id]});
    assert!(matches!(
        edit(
            &host,
            s,
            &made,
            p,
            add.clone(),
            vec![select(third)],
            "create"
        ),
        Err(Error::Query {
            code: "OPERATION_CONFLICT"
        })
    ));
    let extended = edit(&host, s, &made, p, add, vec![select(third)], "add").unwrap();
    let removed = edit(
        &host,
        s,
        &extended,
        p,
        json!({"op":"remove","groupId":id,"recordId":third.stable_id}),
        vec![],
        "remove",
    )
    .unwrap();
    assert_eq!(removed.version_index[p].groups[0].members.len(), 2);
    let revoked = host.hub_project_unlink_folder(s, p, &q.folder_id).unwrap();
    let view = host.hub_versions_read(s, query(&revoked, p)).unwrap();
    assert!(view.files.is_empty() && view.groups[0].delivery_id.is_none());
    assert_eq!(json!(view.groups)[0]["memberStatus"], json!({}));
    let first = &view.groups[0].group.members[0];
    assert!(edit(&host,s,&revoked,p,json!({"op":"setFinal","groupId":id,"recordId":first}),vec![json!({"stableId":first,"folderId":q.folder_id,"catalogRevision":third.catalog_revision})],"revoked").is_err());
    let ro = host
        .change(|store| store.set_mode(s, AccessMode::ReadOnly))
        .unwrap();
    assert!(matches!(
        edit(
            &host,
            &ro.session,
            &revoked,
            p,
            json!({"op":"remove","groupId":id,"recordId":first}),
            vec![],
            "ro"
        ),
        Err(Error::Workspace(WorkspaceError::ReadOnly))
    ));
}

#[test]
fn corrupt_index_is_rejected_on_read_write_and_restore_without_losing_unlinked_history() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    for n in 1..=3 {
        fs::write(root.path().join(format!("稿件{n}.txt")), b"ok").unwrap();
    }
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = super::super::tests::link(&host, s, root.path());
    let p = &q.project_id;
    let initial = host.hub_state_read(s).unwrap();
    let view = host.hub_versions_read(s, query(&initial, p)).unwrap();
    let [a, b, c] = view.files.as_slice() else {
        panic!()
    };
    let made = edit(
        &host,
        s,
        &initial,
        p,
        json!({"op":"create","name":"组","members":[a.stable_id,b.stable_id]}),
        vec![select(a), select(b)],
        "make",
    )
    .unwrap();
    let id = &made.version_index[p].groups[0].id;
    let saved = edit(
        &host,
        s,
        &made,
        p,
        json!({"op":"setFinal","groupId":id,"recordId":a.stable_id}),
        vec![select(a)],
        "final",
    )
    .unwrap();
    let backup = host.hub_backup_create(s, None).unwrap();
    let path = host.hub_state_path(&saved.space_id);
    let backup_path = host.hub_backups_dir(&saved.space_id).join(backup.filename);
    let raw = fs::read(&path).unwrap();
    let backup_raw = fs::read(&backup_path).unwrap();
    for field in [
        "final",
        "history",
        "duplicate",
        "orphan",
        "space",
        "project",
        "kind",
        "stable",
        "folder",
        "title",
    ] {
        let mut invalid = saved.clone();
        let index = invalid.version_index.get_mut(p).unwrap();
        let g = &mut index.groups[0];
        let t = index.targets.get_mut(&a.stable_id).unwrap();
        match field {
            "final" => {
                g.final_id = Some(c.stable_id.clone());
                g.history[0].to = g.final_id.clone();
            }
            "history" => g.history[0].from = Some(b.stable_id.clone()),
            "duplicate" => {
                let mut other = g.clone();
                other.id = Uuid::new_v4().to_string();
                index.groups.push(other);
            }
            "orphan" => {
                index.targets.remove(&a.stable_id);
            }
            "space" => t.space_id = "wrong".into(),
            "project" => t.project_id = "wrong".into(),
            "kind" => t.kind = TargetKind::Folder,
            "stable" => t.stable_id = c.stable_id.clone(),
            "folder" => t.folder_id.clear(),
            "title" => g.name.clear(),
            _ => unreachable!(),
        }
        assert!(host.persist_hub_state(&mut invalid).is_err(), "{field}");
        assert_eq!(fs::read(&path).unwrap(), raw);
        let mut doc: Value = serde_json::from_slice(&backup_raw).unwrap();
        doc["state"]["versionIndex"] = json!(invalid.version_index);
        atomic_write_json(&backup_path, &doc).unwrap();
        assert!(host.hub_backup_restore(s, &backup.id).is_err(), "{field}");
        assert_eq!(fs::read(&path).unwrap(), raw);
        let mut disk: Value = serde_json::from_slice(&raw).unwrap();
        disk["versionIndex"] = json!(invalid.version_index);
        atomic_write_json(&path, &disk).unwrap();
        assert!(host.hub_state_read(s).is_err(), "{field}");
        fs::write(&path, &raw).unwrap();
    }
    fs::write(&backup_path, backup_raw).unwrap();
    let unlinked = host.hub_project_unlink_folder(s, p, &q.folder_id).unwrap();
    let view = host.hub_versions_read(s, query(&unlinked, p)).unwrap();
    assert_eq!(view.groups[0].group.final_id, Some(a.stable_id.clone()));
    assert!(view.groups[0].delivery_id.is_none());
    host.hub_backup_restore(s, &backup.id).unwrap();
}

#[test]
fn peer_revocation_drops_all_retained_previews_and_late_results() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    fs::write(root.path().join("合同.txt"), b"ok").unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let page = host
        .selected(s, host.begin(s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let peer = host
        .window(&host.detach(s, &page.cursor, None).unwrap())
        .unwrap();
    let q = super::super::tests::link(&host, s, root.path());
    let state = host.hub_state_read(s).unwrap();
    let args = (s.clone(), q.project_id.clone(), q.folder_id.clone());
    let count = || {
        host.active(s)
            .unwrap()
            .windows
            .values()
            .map(|w| w.version_previews.len())
            .sum::<usize>()
    };
    host.hub_versions_read(s, query(&state, &q.project_id))
        .unwrap();
    peer.hub_versions_read(s, query(&state, &q.project_id))
        .unwrap();
    assert_eq!(count(), 2);
    super::super::super::tests::reads::intervene(move || {
        peer.hub_project_unlink_folder(&args.0, &args.1, &args.2)
            .unwrap();
    });
    assert!(host
        .hub_versions_read(s, query(&state, &q.project_id))
        .is_err());
    assert_eq!(count(), 0);
}

#[test]
fn paged_scan_is_cancellable_and_old_generations_cannot_resume_or_reinstall() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    for n in 0..221 {
        fs::write(root.path().join(format!("资料{n:03}.txt")), b"ok").unwrap();
    }
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = super::super::tests::link(&host, s, root.path());
    let state = host.hub_state_read(s).unwrap();
    let job = Uuid::new_v4().to_string();
    let request = |offset: usize, generation: Option<&str>| {
        from_value(json!({"spaceId":state.space_id,"projectId":q.project_id,"expectedRevision":state.revision,"jobId":job,"generation":generation,"offset":offset})).unwrap()
    };
    let mut events = vec![];
    let a = host
        .hub_versions_read_with(s, request(0, None), |progress| events.push(progress))
        .unwrap();
    assert_eq!(a.offset, 0);
    assert_eq!(a.next_offset, Some(200));
    assert_eq!(a.files.len(), 200);
    assert_eq!(a.job_id, job);
    assert!(events
        .windows(2)
        .all(|pair| pair[0].sequence < pair[1].sequence));
    assert_eq!(events.last().unwrap().state, "completed");
    assert_eq!(
        host.hub_versions_progress(s, &job)
            .unwrap()
            .unwrap()
            .scanned,
        221
    );
    assert!(host.hub_versions_read(s, request(200, None)).is_err());
    let b = host
        .hub_versions_read(s, request(200, Some(&a.generation)))
        .unwrap();
    assert_eq!(b.files.len(), 21);
    assert_eq!(b.next_offset, None);
    assert_eq!(
        a.files
            .iter()
            .chain(&b.files)
            .map(|f| &f.stable_id)
            .collect::<HashSet<_>>()
            .len(),
        221
    );
    let fresh = host
        .hub_versions_read(s, query(&state, &q.project_id))
        .unwrap();
    assert!(host
        .hub_versions_read(s, request(200, Some(&a.generation)))
        .is_err());
    assert!(!host.hub_versions_cancel(s, &job).unwrap());
    assert!(host
        .hub_versions_progress(s, &fresh.job_id)
        .unwrap()
        .is_some());
    let cancel = query(&state, &q.project_id);
    let id = cancel.job_id.clone();
    let stop = host.hub_versions_read_with(s, cancel, |progress| {
        if progress.state == "running" {
            assert!(host.hub_versions_cancel(s, &id).unwrap());
        }
    });
    assert!(matches!(
        stop,
        Err(Error::Catalog(
            weave_app::browser::catalog::CatalogError::Cancelled
        ))
    ));
    assert!(host.hub_versions_progress(s, &id).unwrap().is_none());
    assert!(host
        .active(s)
        .unwrap()
        .window(&host.label)
        .unwrap()
        .version_previews
        .is_empty());
}

#[test]
fn cancellation_before_worker_start_and_before_reply_cannot_install_late_results() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    fs::write(root.path().join("v.txt"), b"ok").unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = super::super::tests::link(&host, s, root.path());
    let state = host.hub_state_read(s).unwrap();
    let old = query(&state, &q.project_id);
    assert!(!host.hub_versions_cancel(s, &old.job_id).unwrap());
    let current = host
        .hub_versions_read(s, query(&state, &q.project_id))
        .unwrap();
    assert!(matches!(
        host.hub_versions_read(s, old),
        Err(Error::Catalog(CatalogError::Cancelled))
    ));
    assert!(host
        .hub_versions_progress(s, &current.job_id)
        .unwrap()
        .is_some());
    let late = query(&state, &q.project_id);
    let job = late.job_id.clone();
    let during = host.clone();
    let session = s.clone();
    super::super::super::tests::reads::intervene(move || {
        assert!(during.hub_versions_cancel(&session, &job).unwrap());
    });
    assert!(matches!(
        host.hub_versions_read(s, late),
        Err(Error::Catalog(CatalogError::Cancelled))
    ));
    let again = host
        .hub_versions_read(s, query(&state, &q.project_id))
        .unwrap();
    host.hub_project_delete(s, &q.project_id).unwrap();
    assert!(host
        .hub_versions_progress(s, &again.job_id)
        .unwrap()
        .is_none());
    assert!(host
        .active(s)
        .unwrap()
        .window(&host.label)
        .unwrap()
        .version_previews
        .is_empty());
}

#[test]
fn changing_spaces_and_file_display_invalidates_retained_versions() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    fs::write(root.path().join("v.txt"), b"ok").unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = super::super::tests::link(&host, s, root.path());
    let state = host.hub_state_read(s).unwrap();
    let first = host
        .hub_versions_read(s, query(&state, &q.project_id))
        .unwrap();
    let mut prefs = state.prefs;
    prefs.file_display.hide_logs_cache = !prefs.file_display.hide_logs_cache;
    let state = host.hub_prefs_save(s, prefs).unwrap();
    assert!(host
        .hub_versions_progress(s, &first.job_id)
        .unwrap()
        .is_none());
    let next = host
        .hub_versions_read(s, query(&state, &q.project_id))
        .unwrap();
    let switched = host.change(|store| store.create(s, "另一个空间")).unwrap();
    assert!(host
        .hub_versions_progress(&switched.session, &next.job_id)
        .unwrap()
        .is_none());
    assert!(host
        .active(&switched.session)
        .unwrap()
        .window(&host.label)
        .unwrap()
        .version_previews
        .is_empty());
}

#[test]
fn private_project_final_changed_in_another_window_invalidates_next_page() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    fs::create_dir_all(root.path().join(".git/refs")).unwrap();
    fs::create_dir_all(root.path().join(".git/objects")).unwrap();
    fs::write(root.path().join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    for n in 0..205 {
        fs::write(root.path().join(format!("资料{n:03}.txt")), b"data").unwrap();
    }
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let page = host
        .selected(s, host.begin(s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let c = &page.cursor;
    host.project_save(s, c, "私有项目", StorageHint::Private, false)
        .unwrap();
    let peer = host.window(&host.detach(s, c, None).unwrap()).unwrap();
    let q = super::super::tests::link(&host, s, root.path());
    let state = host.hub_state_read(s).unwrap();
    let native = host.versions_read(s, c).unwrap();
    let save = |revision: &str, action: Value| {
        host.versions_edit(s,c,from_value(json!({"version":1,"operationId":Uuid::new_v4(),"revision":revision,"action":action})).unwrap()).unwrap()
    };
    save(
        &native.revision,
        json!({"op":"create","name":"私有组","members":[native.files[0].id,native.files[1].id]}),
    );
    let native = host.versions_read(s, c).unwrap();
    let first = peer
        .hub_versions_read(s, query(&state, &q.project_id))
        .unwrap();
    assert_eq!(first.next_offset, Some(200));
    save(
        &native.revision,
        json!({"op":"setFinal","groupId":native.groups[0].id,"recordId":native.files[1].id}),
    );
    let mut next = query(&state, &q.project_id);
    next.job_id = first.job_id.clone();
    next.generation = Some(first.generation);
    next.offset = 200;
    assert!(matches!(
        peer.hub_versions_read(s, next),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    assert!(peer
        .hub_versions_progress(s, &first.job_id)
        .unwrap()
        .is_none());
}

mod public;

#[test]
fn activity_identifies_the_member_changed_not_the_current_final() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    for name in ["A", "B", "C", "D", "E"] {
        fs::write(root.path().join(format!("{name}.txt")), name).unwrap();
    }
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = super::super::tests::link(&host, s, root.path());
    let p = &q.project_id;
    let st = host.hub_state_read(s).unwrap();
    let files = host.hub_versions_read(s, query(&st, p)).unwrap().files;
    let ids = files
        .iter()
        .map(|f| f.stable_id.as_str())
        .collect::<Vec<_>>();
    let st = edit(
        &host,
        s,
        &st,
        p,
        json!({"op":"create","name":"资料","members":&ids[..2]}),
        files[..2].iter().map(select).collect(),
        "make",
    )
    .unwrap();
    let id = &st.version_index[p].groups[0].id;
    let final_set = edit(
        &host,
        s,
        &st,
        p,
        json!({"op":"setFinal","recordId":ids[0],"groupId":id}),
        vec![select(&files[0])],
        "final",
    )
    .unwrap();
    let third = edit(
        &host,
        s,
        &final_set,
        p,
        json!({"op":"add","members":[ids[2]],"groupId":id}),
        vec![select(&files[2])],
        "third",
    )
    .unwrap();
    let more = edit(
        &host,
        s,
        &third,
        p,
        json!({"op":"add","members":&ids[3..],"groupId":id}),
        files[3..].iter().map(select).collect(),
        "multi",
    )
    .unwrap();
    let removed = edit(
        &host,
        s,
        &more,
        p,
        json!({"op":"remove","recordId":ids[2],"groupId":id}),
        vec![],
        "remove",
    )
    .unwrap();
    let feed=json!(host.hub_activity_read(s,from_value(json!({"spaceId":q.space_id,"projectId":p,"expectedRevision":removed.revision,"kinds":["version"]})).unwrap()).unwrap());
    let rows = feed["events"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0]["versionId"], ids[2]);
    assert_eq!(rows[0]["available"], false);
    assert!(rows[1]["versionId"].is_null());
    assert_eq!(rows[2]["versionId"], ids[2]);
    assert_eq!(rows[2]["available"], false);
    assert_eq!(rows[3]["versionId"], ids[0]);
    let hidden = host
        .hub_project_canvas_meta_save(
            s,
            p,
            HubProjectCanvasMeta {
                hidden_exts: vec!["txt".into()],
                ..Default::default()
            },
            write_guard(&removed, "hide-all"),
        )
        .unwrap();
    let feed=json!(host.hub_activity_read(s,from_value(json!({"spaceId":q.space_id,"projectId":p,"expectedRevision":hidden.revision,"kinds":["version"]})).unwrap()).unwrap());
    let rows = feed["events"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    assert!(rows.iter().all(|row| row["versionId"].is_null()
        && row["available"] == false
        && row["objectId"] == ""));
    assert!(rows.iter().all(|row| row["title"] != "资料"));
}
