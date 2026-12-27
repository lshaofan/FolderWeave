use super::super::tests::write_guard;
use super::super::*;
use serde_json::{from_value, json, Value};
use tempfile::tempdir;

fn project(h: &Desktop, s: &str) -> HubState {
    h.hub_project_create(
        s,
        from_value(json!({"name":"项目","members":[{"id":"legacy","name":"旧成员"}]})).unwrap(),
    )
    .unwrap()
}
fn change(h: &Desktop, s: &str, st: &HubState, op: &str, body: Value) -> Result<HubState> {
    let guard = write_guard(st, op);
    h.project_update(s, &st.projects[0].id, from_value(body).unwrap(), guard)
}

#[test]
fn updates_require_current_revision_and_replay_does_not_clobber() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = project(&h, s);
    let patch = json!({"manualProgress":true,"progress":41,"pinned":true,"startDate":"2028-02-29","dueDate":"2028-03-02"});
    let saved = change(&h, s, &st, "set", patch.clone()).unwrap();
    assert_eq!(
        saved.revision,
        change(&h, s, &st, "set", patch.clone()).unwrap().revision
    );
    assert!(matches!(
        change(&h, s, &st, "set", json!({"progress":19})),
        Err(Error::Query {
            code: "OPERATION_CONFLICT"
        })
    ));
    assert!(matches!(
        change(&h, s, &st, "stale", json!({"progress":19})),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    let moved = change(&h, s, &saved, "stage", json!({"stageId":"stage-summary"})).unwrap();
    assert_eq!(moved.projects[0].progress, 41);
    assert!(moved.projects[0].pinned);
    assert_eq!(moved, change(&h, s, &st, "set", patch).unwrap());
}

#[test]
fn invalid_patch_never_overwrites_or_advances_revision() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = project(&h, s);
    let path = h.hub_state_path(&st.space_id);
    let prior = fs::read(&path).unwrap();
    for input in [
        json!({"startDate":"2028-02-29","dueDate":"2028-02-28"}),
        json!({"dueDate":"2027-02-29"}),
        json!({"progress":101}),
        json!({"progressMode":"arbitrary"}),
        json!({"lifecycleStatus":"archiv"}),
        json!({"color":"javascript:alert"}),
        json!({"stageId":"unknown"}),
        json!({"ownerContactId":"missing"}),
    ] {
        assert!(change(&h, s, &st, "bad", input.clone()).is_err(), "{input}");
        assert_eq!(fs::read(&path).unwrap(), prior);
    }
}

#[test]
fn weighted_progress_reopens_with_independent_owner_and_manual_value() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = project(&h, s);
    let st = h
        .hub_contact_upsert(
            s,
            from_value(json!({"name":"联系人"})).unwrap(),
            write_guard(&st, "contact"),
        )
        .unwrap();
    let owner = st.contacts[0].id.clone();
    let mut st=change(&h,s,&st,"set",json!({"progressMode":"manual","progress":37,"ownerContactId":owner,"lifecycleStatus":"inProgress","color":"#123456"})).unwrap();
    for (idx, item) in [
        json!({"title":"大","kind":"task","progress":20,"weight":3}),
        json!({"title":"小","kind":"task","progress":100,"weight":1}),
        json!({"title":"普通"}),
    ]
    .into_iter()
    .enumerate()
    {
        let mut item = item;
        item["projectId"] = json!(st.projects[0].id);
        st = h
            .hub_todo_upsert(
                s,
                from_value(item).unwrap(),
                write_guard(&st, &format!("task-{idx}")),
            )
            .unwrap();
    }
    let count = change(&h, s, &st, "count", json!({"progressMode":"byTaskCount"})).unwrap();
    assert_eq!(count.projects[0].progress, 50);
    let weight = change(&h, s, &count, "weight", json!({"progressMode":"byWeight"})).unwrap();
    assert_eq!(weight.projects[0].progress, 40);
    let big = weight.todos.iter().find(|t| t.title == "大").unwrap();
    h.hub_todo_upsert(
        s,
        from_value(json!({"id":big.id,"progress":60})).unwrap(),
        write_guard(&weight, "advance"),
    )
    .unwrap();
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let p = json!(&st.projects[0]);
    assert_eq!(p["progress"], 70);
    assert_eq!(p["manualPercent"], 37);
    assert_eq!(p["lifecycleStatus"], "inProgress");
    assert_eq!(p["previousLifecycleStatus"], "notStarted");
    assert_eq!(p["color"], "#123456");
    assert_eq!(p["ownerContactId"], owner);
    assert_eq!(p["members"][0]["name"], "旧成员");
    assert!(p["progressBasis"].as_str().unwrap().contains('4'));
    assert!(h
        .hub_contact_delete(s, &owner, write_guard(&st, "del"))
        .is_err());
    let manual = change(
        &h,
        s,
        &st,
        "manual",
        json!({"progressMode":"manual","ownerContactId":null,"color":null}),
    )
    .unwrap();
    assert_eq!(manual.projects[0].progress, 37);
    assert!(json!(&manual.projects[0])["ownerContactId"].is_null());
    h.hub_contact_delete(s, &owner, write_guard(&manual, "del"))
        .unwrap();
}

#[test]
fn only_missing_lifecycle_maps_old_done_rules() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = project(&h, s);
    let path = h.hub_state_path(&st.space_id);
    let mut doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for (stage, progress) in [
        ("stage-plan", 100),
        ("stage-done", 25),
        ("stage-summary", 55),
    ] {
        doc["prefs"]["stages"][2]["isDone"] = json!(true);
        let p = &mut doc["projects"][0];
        for k in ["lifecycleStatus", "progressMode", "manualPercent"] {
            p.as_object_mut().unwrap().remove(k);
        }
        p["stageId"] = json!(stage);
        p["manualProgress"] = json!(stage != "stage-plan");
        p["progress"] = json!(progress);
        atomic_write_json(&path, &doc).unwrap();
        let loaded = h.hub_state_read(s).unwrap();
        assert_eq!(json!(&loaded.projects[0])["lifecycleStatus"], "completed");
        assert_eq!(loaded.projects[0].progress, progress);
        let updated = change(
            &h,
            s,
            &loaded,
            "explicit",
            json!({"lifecycleStatus":"paused","progress":100}),
        )
        .unwrap();
        assert_eq!(
            json!(&updated.projects[0])["previousLifecycleStatus"],
            "completed"
        );
        assert_eq!(
            json!(&h.hub_state_read(s).unwrap().projects[0])["lifecycleStatus"],
            "paused"
        );
    }
}

fn remove(h: &Desktop, s: &str, state: &HubState, project: &str) -> Result<HubState> {
    h.project_remove(s, project, write_guard(state, "remove"))
}

#[test]
fn removal_keeps_only_a_summary_and_restores_bound_project_after_restart() {
    for replace in [false, true] {
        let home = tempdir().unwrap();
        let area = tempdir().unwrap();
        let root = area.path().join("A");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("资料.txt"), "original").unwrap();
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let st = project(&h, s);
        let p = st.projects[0].id.clone();
        let st = h.hub_project_link_folder_path(s, &p, &root, None).unwrap();
        let f = st.projects[0].folders[0].id.clone();
        let mut q = targets::HubTargetQuery {
            space_id: st.space_id.clone(),
            project_id: p.clone(),
            folder_id: f.clone(),
            expected_revision: st.revision,
            kind: targets::TargetKind::File,
            selector: targets::Selector::Entry {
                rel_path: vec!["资料.txt".into()],
            },
        };
        let target = h.hub_target_resolve(s, q.clone()).unwrap();
        let proof = json!({"projectId":p,"spaceId":st.space_id,"folderId":f,"kind":"file","stableId":target.stable_id,"catalogRevision":target.catalog_revision});
        let st=h.hub_todo_upsert(s,from_value(json!({"title":"保留原号码","projectId":p,"target":proof,"attachments":[proof]})).unwrap(),write_guard(&st,"todo")).unwrap();
        let removed = remove(&h, s, &st, &p).unwrap();
        assert!(removed.projects.is_empty());
        assert_eq!(json!(&removed)["removedProjects"][0]["id"], p);
        assert!(json!(&removed)["removedProjects"][0]
            .get("folders")
            .is_none());
        assert!(!h.load_private_paths(&st.space_id).unwrap().contains_key(&f));
        assert_eq!(removed.revision, remove(&h, s, &st, &p).unwrap().revision);
        q.expected_revision = removed.revision;
        assert!(h.hub_target_resolve(s, q.clone()).is_err());
        assert!(removed.todos[0].project_id.is_none());
        drop(h);
        if replace {
            fs::rename(&root, area.path().join("old")).unwrap();
            fs::create_dir(&root).unwrap();
            fs::write(root.join("资料.txt"), "replacement").unwrap();
        }
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let restored = restore(&h, s, &removed, &p).unwrap();
        assert_eq!(
            restored.revision,
            restore(&h, s, &removed, &p).unwrap().revision
        );
        assert_eq!(restored.todos, st.todos);
        drop(h);
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let state = h.hub_state_read(s).unwrap();
        let folder = &state.projects[0].folders[0];
        q.expected_revision = state.revision;
        q.selector = targets::Selector::Record {
            stable_id: target.stable_id,
        };
        if replace {
            assert_eq!(folder.status, "offline");
            assert_eq!(folder.display_path, "");
            assert!(h.hub_target_resolve(s, q.clone()).is_err());
            let separate = h.hub_project_link_folder_path(s, &p, &root, None).unwrap();
            assert_eq!(separate.projects[0].folders.len(), 2);
            q.expected_revision = separate.revision;
            assert!(h.hub_target_resolve(s, q.clone()).is_err());
            let reconnected = h
                .hub_project_link_folder_path(s, &p, &area.path().join("old"), None)
                .unwrap();
            assert_eq!(reconnected.projects[0].folders.len(), 2);
            let check = |st: &HubState| {
                let root = st.projects[0].folders.iter().find(|x| x.id == f).unwrap();
                assert_eq!(root.name, "old");
                assert_eq!(
                    root.display_path,
                    format_display_path(&area.path().join("old"))
                );
            };
            check(&reconnected);
            q.expected_revision = reconnected.revision;
            assert_eq!(h.hub_target_resolve(s, q).unwrap().rel_path, ["资料.txt"]);
            drop(h);
            let reopened = Desktop::new(home.path().into());
            check(
                &reopened
                    .hub_state_read(&reopened.current().unwrap().session)
                    .unwrap(),
            );
            assert_eq!(fs::read(root.join("资料.txt")).unwrap(), b"replacement");
        } else {
            assert_eq!(folder.status, "available");
            assert_eq!(h.hub_target_resolve(s, q).unwrap().rel_path, ["资料.txt"]);
        }
    }
}
fn restore(h: &Desktop, s: &str, state: &HubState, project: &str) -> Result<HubState> {
    h.hub_project_restore(s, project, write_guard(state, "restore"))
}

#[test]
fn restored_roles_do_not_reclaim_edited_todos_or_lose_the_owner() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let before_owner = h.hub_backup_create(s, None).unwrap();
    let st = project(&h, s);
    let p = &st.projects[0].id;
    let st = project(&h, s);
    let other = st.projects.iter().find(|v| &v.id != p).unwrap().id.clone();
    let st = h
        .hub_contact_upsert(
            s,
            from_value(json!({"name":"负责人"})).unwrap(),
            write_guard(&st, "contact"),
        )
        .unwrap();
    let owner = &st.contacts[0].id;
    let st = h
        .hub_contact_assign(
            s,
            from_value(json!({"projectId":p,"contactId":owner,"role":"审稿","kind":"project"}))
                .unwrap(),
            write_guard(&st, "role"),
        )
        .unwrap();
    let assignments = st.contact_assignments.clone();
    let st = h
        .project_update(
            s,
            p,
            from_value(json!({"ownerContactId":owner,"progress":47,"pinned":true})).unwrap(),
            write_guard(&st, "owner"),
        )
        .unwrap();
    let st = h
        .hub_todo_upsert(
            s,
            from_value(json!({"title":"原名","projectId":p})).unwrap(),
            write_guard(&st, "todo"),
        )
        .unwrap();
    let removed = remove(&h, s, &st, p).unwrap();
    assert!(removed.contact_assignments.is_empty());
    assert!(h
        .hub_contact_delete(s, owner, write_guard(&removed, "del"))
        .is_err());
    assert!(h.hub_backup_restore(s, &before_owner.id).is_err());
    let edited = h
        .hub_todo_upsert(
            s,
            from_value(json!({"id":removed.todos[0].id,"title":"新名","projectId":other})).unwrap(),
            write_guard(&removed, "edit"),
        )
        .unwrap();
    assert!(matches!(
        restore(&h, s, &removed, p),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    let restored = restore(&h, s, &edited, p).unwrap();
    assert_eq!(restored.todos, edited.todos);
    assert_eq!(restored.contact_assignments, assignments);
    let back = restored.projects.iter().find(|v| v.id == *p).unwrap();
    assert_eq!(back.progress, 47);
    assert!(back.pinned);
    assert_eq!(
        back.details
            .owner_contact_id
            .as_ref()
            .and_then(Option::as_ref),
        Some(owner)
    );
}

#[test]
fn import_and_backup_cannot_revive_removals_or_bypass_field_checks() {
    for backup in [false, true] {
        let (home, out) = (tempdir().unwrap(), tempdir().unwrap());
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let st = project(&h, s);
        let st = h
            .hub_contact_upsert(
                s,
                from_value(json!({"name":"本地联系人"})).unwrap(),
                write_guard(&st, "person"),
            )
            .unwrap();
        let owner = &st.contacts[0].id;
        let st = change(
            &h,
            s,
            &st,
            "set",
            json!({"ownerContactId":owner,"color":"#aBc123","progress":37}),
        )
        .unwrap();
        let p = &st.projects[0].id;
        let snap = h.hub_backup_create(s, None).unwrap();
        let backups = h.hub_backups_dir(&st.space_id);
        let saved = fs::read_dir(&backups)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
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
        assert!(!fs::read_to_string(&data).unwrap().contains(owner));
        let path = if backup { saved } else { data };
        let source: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let load = |patch: Value| {
            let mut next = source.clone();
            let doc = if backup {
                &mut next["state"]
            } else {
                &mut next
            };
            let project = &mut doc["projects"][0];
            project["updatedAt"] = json!(st.projects[0].updated_at + 1);
            for (k, v) in patch.as_object().unwrap() {
                project[k] = v.clone();
            }
            let bytes = serde_json::to_vec(&next).unwrap();
            fs::write(&path, &bytes).unwrap();
            if backup {
                h.hub_backup_restore(s, &snap.id)
            } else {
                let mut meta: HubPackageManifest =
                    serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
                meta.data_sha256 = weave_app::sha256_hex(&bytes);
                fs::write(&manifest, serde_json::to_vec(&meta).unwrap()).unwrap();
                h.hub_package_import_from(s, &dir, None).map(|r| r.state)
            }
        };
        let original = h.hub_state_path(&st.space_id);
        let bytes = fs::read(&original).unwrap();
        for bad in [
            json!({"id":"bad/id"}),
            json!({"location":"位置\n错误"}),
            json!({"progressMode":"unknown"}),
            json!({"progress":101}),
            json!({"manualPercent":102}),
            json!({"lifecycleStatus":"invented"}),
            json!({"startDate":"2027-02-29"}),
            json!({"startDate":"2028-02-28","dueDate":"2028-01-01"}),
            json!({"color":"#FFFF"}),
        ] {
            assert!(load(bad.clone()).is_err(), "{bad}");
            assert_eq!(bytes, fs::read(&original).unwrap());
            assert_eq!(fs::read_dir(&backups).unwrap().count(), 1);
        }
        let forged = load(json!({"ownerContactId":"fake"}));
        let cur = if backup {
            assert!(forged.is_err());
            load(json!({})).unwrap()
        } else {
            forged.unwrap()
        };
        assert_eq!(
            cur.projects[0]
                .details
                .owner_contact_id
                .as_ref()
                .and_then(Option::as_ref),
            Some(owner)
        );
        let removed = remove(&h, s, &cur, p).unwrap();
        let bytes = fs::read(&original).unwrap();
        assert!(load(json!({})).is_err());
        assert_eq!(bytes, fs::read(&original).unwrap());
        let restored = restore(&h, s, &removed, p).unwrap();
        assert_eq!(
            restored.projects[0]
                .details
                .owner_contact_id
                .as_ref()
                .and_then(Option::as_ref),
            Some(owner)
        );
    }
}

#[test]
fn no_sample_id_reuse_while_removed() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let samples = h.hub_seed_samples(s).unwrap();
    let id = "sample-proj-design";
    remove(&h, s, &samples, id).unwrap();
    let next = h.hub_seed_samples(s).unwrap();
    assert!(!next.projects.iter().any(|p| p.id == id));
    assert_eq!(
        restore(&h, s, &next, id)
            .unwrap()
            .projects
            .iter()
            .filter(|p| p.id == id)
            .count(),
        1
    );
}

#[test]
fn reopening_a_project_requires_new_preview_and_scan_grants() {
    let (home, root) = (tempdir().unwrap(), tempdir().unwrap());
    fs::write(
        root.path().join("合同.pdf"),
        crate::session::workbench_hub::pdf_fixture("private").as_bytes(),
    )
    .unwrap();
    fs::write(
        root.path().join("错偏移.pdf"),
        b"%PDF-1.4\nprivate\nstartxref\n10\n%%EOF",
    )
    .unwrap();
    fs::write(root.path().join("坏索引.pdf"), b"%PDF-1.4\nprivate\n%%EOF").unwrap();
    fs::write(root.path().join("截断.pdf"), b"%PDF-1.4\nprivate").unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let page = h
        .selected(s, h.begin(s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let peer = h.window(&h.detach(s, &page.cursor, None).unwrap()).unwrap();
    let st = project(&h, s);
    let p = &st.projects[0].id;
    let st = h
        .hub_project_link_folder_path(s, p, root.path(), None)
        .unwrap();
    let f = &st.projects[0].folders[0].id;
    let before = h.begin_folder_read(s, p, f).unwrap();
    let broken = h
        .hub_project_file_preview(s, p, f, vec!["截断.pdf".into()])
        .unwrap();
    assert_eq!(
        h.hub_project_file_preview(s, p, f, vec!["坏索引.pdf".into()])
            .unwrap()
            .kind,
        "unsupported"
    );
    assert_eq!(
        h.hub_project_file_preview(s, p, f, vec!["错偏移.pdf".into()])
            .unwrap()
            .kind,
        "unsupported"
    );
    assert_eq!(broken.kind, "unsupported");
    assert!(broken.stream_url.is_none());
    let preview = || {
        h.hub_project_file_preview(s, p, f, vec!["合同.pdf".into()])
            .unwrap()
            .stream_url
            .unwrap()
    };
    let url = preview();
    let ticket = url.rsplit('/').next().unwrap();
    assert!(h.resolve_preview_token(ticket).is_some());
    let removed = remove(&peer, s, &st, p).unwrap();
    assert!(h.resolve_preview_token(ticket).is_none());
    restore(&peer, s, &removed, p).unwrap();
    assert!(h.resolve_preview_token(ticket).is_none());
    assert!(before.finish(&h).is_err());
    assert_ne!(url, preview());
}
#[test]
fn lifecycle_activity_keeps_each_transition_private_and_independent() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let mut st = project(&h, s);
    for (id, status) in [
        ("first", "paused"),
        ("second", "archived"),
        ("third", "inProgress"),
    ] {
        st = change(&h, s, &st, id, json!({"lifecycleStatus":status})).unwrap();
    }
    assert_eq!(st.activities.len(), 3);
    assert_eq!(
        json!(&st.activities["second"])["lifecycleChange"],
        json!({"from":"paused","to":"archived"})
    );
    assert_eq!(json!(st.projects[0])["previousLifecycleStatus"], "archived");
    assert!(json!(st).get("activities").is_none());
}

#[test]
fn reselect_old_root_never_grants_if_the_workspace_cannot_publish() {
    let (home, area) = (tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = project(&h, s);
    let p = &st.projects[0].id;
    let root = area.path().join("a");
    let original = area.path().join("original");
    fs::create_dir(&root).unwrap();
    let st = h.hub_project_link_folder_path(s, p, &root, None).unwrap();
    let f = &st.projects[0].folders[0].id;
    let removed = remove(&h, s, &st, p).unwrap();
    fs::rename(&root, &original).unwrap();
    restore(&h, s, &removed, p).unwrap();
    let path = h.hub_state_path(&st.space_id);
    let mut doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    doc["revision"] = json!((1_u64 << 53) - 1);
    atomic_write_json(&path, &doc).unwrap();
    assert!(h
        .hub_project_link_folder_path(s, p, &original, None)
        .is_err());
    assert!(!h.load_private_paths(&st.space_id).unwrap().contains_key(f));
    assert!(h
        .hub_project_folder_entries(s, p, f, vec![], false, None)
        .is_err());
}

#[test]
fn same_path_occupant_does_not_inherit_reselected_original() {
    let (home, area) = (tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = project(&h, s);
    let p = &st.projects[0].id;
    let a = area.path().join("甲");
    let b = area.path().join("乙");
    let parked = area.path().join("另存");
    fs::create_dir(&a).unwrap();
    fs::create_dir(&b).unwrap();
    fs::write(b.join("文件.txt"), b"original").unwrap();
    let first = h.hub_project_link_folder_path(s, p, &a, None).unwrap();
    let occupant = &first.projects[0].folders[0].id;
    let second = h.hub_project_link_folder_path(s, p, &b, None).unwrap();
    let wanted = &second.projects[0].folders[1].id;
    let removed = remove(&h, s, &second, p).unwrap();
    fs::rename(&b, &parked).unwrap();
    restore(&h, s, &removed, p).unwrap();
    fs::rename(&a, &b).unwrap();
    fs::rename(&parked, &a).unwrap();
    for _ in 0..2 {
        let back = h.hub_project_link_folder_path(s, p, &a, None).unwrap();
        assert_eq!(back.projects[0].folders.len(), 2);
        assert_eq!(back.projects[0].folders[0].status, "offline");
        assert_eq!(back.projects[0].folders[1].status, "available");
        assert_eq!(back.root_bindings, second.root_bindings);
        assert!(h
            .hub_project_folder_entries(s, p, occupant, vec![], false, None)
            .is_err());
        assert!(h
            .hub_project_folder_entries(s, p, wanted, vec![], false, None)
            .is_ok());
    }
}

mod recover;

mod hierarchy;
