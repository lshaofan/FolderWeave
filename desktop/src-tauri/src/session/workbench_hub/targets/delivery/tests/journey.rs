//! UX15 在同一宿主连续使用工作台接口。只读模式复用已授权的项目，重启后核对实际文件和历史。
use super::*;

#[test]
fn ux15_organize() {
    journey(AccessMode::Organize);
}

#[test]
fn ux15_manage() {
    journey(AccessMode::Manage);
}

#[test]
fn ux15_read_only() {
    journey(AccessMode::ReadOnly);
}

fn original(dir: &Path) -> (String, SystemTime) {
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    let file = dir.join("合同.txt");
    (
        sha256_hex(&fs::read(&file).unwrap()),
        fs::metadata(file).unwrap().modified().unwrap(),
    )
}

fn journey(mode: AccessMode) {
    // 独立列出各模式的预期权限，避免被测权限函数决定测试分支。
    let (expect_organize, expect_manage) = match mode {
        AccessMode::Organize => (true, false),
        AccessMode::Manage => (true, true),
        AccessMode::ReadOnly => (false, false),
    };
    assert_eq!(mode.can_organize(), expect_organize);
    let (home, first, second, out) = (
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
    );
    events::new_file(first.path().join("合同.txt"), b"draft-only");
    events::new_file(second.path().join("合同.txt"), b"approved-copy");
    let originals = (original(first.path()), original(second.path()));
    let h = Desktop::new(home.path().into());
    let initial = h.current().unwrap();
    let (_, mut q, mut wire) = setup(&h, &initial.session, first.path(), out.path());
    let linked = h
        .hub_project_link_folder_path(&initial.session, &q.project_id, second.path(), None)
        .unwrap();
    let dest = wire["destination"]["folderId"].as_str().unwrap().to_owned();
    let folder = &linked.projects[0]
        .folders
        .iter()
        .find(|f| f.id != q.folder_id && f.id != dest)
        .unwrap()
        .id;
    let s = &h
        .change(|store| store.set_mode(&initial.session, mode))
        .unwrap()
        .session;
    assert!(matches!(
        h.hub_state_read(&initial.session),
        Err(Error::Workspace(WorkspaceError::StaleSession))
    ));
    let mut state = h.hub_state_read(s).unwrap();
    assert!(!state.prefs.auto_backup_enabled);
    let page = h.hub_project_open_folder(s, &q.project_id, folder).unwrap();
    assert_eq!(page.entries[0].name, "合同.txt");
    q.expected_revision = state.revision;
    let a = endpoint(&h, s, &q, &q.folder_id, TargetKind::File, &["合同.txt"]);
    let b = endpoint(&h, s, &q, folder, TargetKind::File, &["合同.txt"]);
    assert_ne!(a["stableId"], b["stableId"]);
    let incoming = h.hub_inbox_edit(
        s,
        from_value(json!({"op":"source","selections":[b]})).unwrap(),
        write_guard(&state, "collect"),
    );
    state = accepted(expect_organize, &state, incoming);
    let search = json!(h.hub_search(s,from_value(json!({
        "spaceId":state.space_id,"expectedRevision":state.revision,"jobId":Uuid::new_v4(),"kind":"file","expression":"合同"
    })).unwrap(), Arc::new(|| {})).unwrap());
    assert_eq!(search["total"], 2);
    let hit = search["hits"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["folderId"] == *folder)
        .unwrap();
    let route = json!(h
        .hub_search_resolve(
            s,
            search["jobId"].as_str().unwrap(),
            search["generation"].as_str().unwrap(),
            hit["hitId"].as_str().unwrap()
        )
        .unwrap());
    assert_eq!(route["id"], b["stableId"]);
    assert_eq!(route["folderId"], *folder);
    let proof = json!({"spaceId":state.space_id,"expectedRevision":state.revision,"stableId":route["id"],"catalogRevision":route["catalogRevision"]});
    let preview = |f: &str| {
        h.hub_project_file_preview_checked(
            s,
            &q.project_id,
            f,
            from_value(route["relPath"].clone()).unwrap(),
            Some(from_value(proof.clone()).unwrap()),
        )
    };
    assert!(preview(&q.folder_id).is_err());
    assert_eq!(
        preview(folder).unwrap().text.as_deref(),
        Some("approved-copy")
    );
    let todo = h.hub_todo_upsert(
        s,
        from_value(
            json!({"kind":"task","title":"核对定稿","projectId":q.project_id,"attachments":[b]}),
        )
        .unwrap(),
        write_guard(&state, "todo"),
    );
    state = accepted(expect_organize, &state, todo);
    assert_eq!(state.todos.len(), usize::from(expect_organize));
    let version = |st: &HubState, action: Value, selections: Value, op: &str| {
        h.hub_versions_edit(
            s,
            from_value(json!({"projectId":q.project_id,"action":action,"selections":selections}))
                .unwrap(),
            write_guard(st, op),
        )
    };
    let choice = |f: &Value| json!({"stableId":f["stableId"],"folderId":f["folderId"],"catalogRevision":f["catalogRevision"]});
    let group = version(
        &state,
        json!({"op":"create","name":"合同","members":[a["stableId"],b["stableId"]]}),
        json!([choice(&a), choice(&b)]),
        "group",
    );
    state = accepted(expect_organize, &state, group);
    if expect_organize {
        let group = &state.version_index[&q.project_id].groups[0].id;
        let set = version(
            &state,
            json!({"op":"setFinal","groupId":group,"recordId":b["stableId"]}),
            json!([choice(&b)]),
            "final",
        );
        state = accepted(expect_organize, &state, set);
    }
    // 完整管理可从定稿继续改版，保留已有定稿。其余模式禁止写原件。
    let mut copy = json!({
        "spaceId":state.space_id,"expectedRevision":state.revision,"action":"copy",
        "sources":[{"projectId":q.project_id,"folderId":folder,"relPath":["合同.txt"],"catalogRevision":b["catalogRevision"]}],
        "destination":{"projectId":q.project_id,"folderId":dest,"relPath":[],"catalogRevision":wire["destination"]["catalogRevision"]},
        "newName":"会签 V3.txt"
    });
    if expect_organize {
        copy["continuation"] = json!({"groupId":state.version_index[&q.project_id].groups[0].id,"baseId":b["stableId"],"reason":"核对会签页","feedbackSource":"现场会议"});
    }
    let transfer = h.hub_transfer_preview(s, from_value(copy).unwrap());
    let next = out.path().join("会签 V3.txt");
    if expect_manage {
        let plan = json!(transfer.unwrap());
        assert_eq!(plan["continuation"], true);
        state = h
            .hub_transfer_apply(
                s,
                write_guard(&state, "continue"),
                plan["previewId"].as_str().unwrap(),
                true,
            )
            .unwrap();
        assert_eq!(fs::read(&next).unwrap(), b"approved-copy");
        events::new_file(out.path().join("复核记录.txt"), b"ready");
    } else {
        assert!(matches!(
            transfer,
            Err(Error::Workspace(WorkspaceError::ReadOnly))
        ));
        assert!(!next.exists());
    }
    q.expected_revision = state.revision;
    wire["destination"] = endpoint(&h, s, &q, &dest, TargetKind::Folder, &[]);
    wire["expectedRevision"] = json!(state.revision);
    wire["folderId"] = json!(folder);
    wire["selection"] = json!([b]);
    wire["mode"] = json!("folder");
    let package = h
        .hub_delivery_preview(s, from_value(wire).unwrap())
        .unwrap();
    assert!(package.can_apply);
    assert_eq!(package.items.len(), 1);
    assert_eq!(package.items[0].sha256.as_ref(), Some(&originals.1 .0));
    let send = h.hub_delivery_apply(
        s,
        &package.preview_id,
        true,
        true,
        write_guard(&state, "ship"),
    );
    state = accepted(expect_organize, &state, send);
    drop(h);

    let h = Desktop::new(home.path().into());
    let current = h.current().unwrap();
    assert_eq!(current.mode, mode);
    let s = &current.session;
    let restored = h.hub_state_read(s).unwrap();
    assert_eq!(restored.revision, state.revision);
    assert!(!restored.prefs.auto_backup_enabled);
    assert!(!h.platform_prefs_read(s).unwrap().global_shortcuts_enabled);
    assert!(
        !h.work_calendar_settings_read(s)
            .unwrap()
            .background_reminders
    );
    let query = json!({"spaceId":state.space_id,"projectId":q.project_id,"expectedRevision":state.revision});
    let history = h
        .hub_delivery_history(s, from_value(query.clone()).unwrap())
        .unwrap();
    let inbox = json!(h
        .hub_inbox_read(
            s,
            from_value(json!({"spaceId":state.space_id,"expectedRevision":state.revision}))
                .unwrap()
        )
        .unwrap());
    let mut read = query.clone();
    read["jobId"] = json!(Uuid::new_v4());
    let versions = json!(h.hub_versions_read(s, from_value(read).unwrap()).unwrap());
    let count = usize::from(expect_organize);
    assert_eq!(history.len(), count);
    assert_eq!(inbox["total"], count);
    assert_eq!(restored.todos.len(), count);
    assert_eq!(versions["groups"].as_array().unwrap().len(), count);
    let output = out.path().join("交接资料");
    if expect_organize {
        assert_eq!(inbox["items"][0]["sourceFolderId"], *folder);
        assert_eq!(restored.todos[0].attachments[0].stable_id, b["stableId"]);
        let group = &versions["groups"][0];
        assert_eq!(group["finalId"], b["stableId"]);
        assert_eq!(
            group["continuations"].as_array().unwrap().len(),
            usize::from(expect_manage)
        );
        assert_eq!(history[0].delivery_id, package.preview_id);
        let check = h
            .hub_delivery_check(s, check_wire(&state, &q, &package.preview_id))
            .unwrap();
        assert_eq!(check.package_status, "verified");
        assert_eq!(check.items[0].status, "unchanged");
        assert_eq!(fs::read(output.join("合同.txt")).unwrap(), b"approved-copy");
        let manifest = fs::read_to_string(output.join("delivery-manifest.json")).unwrap();
        assert!(manifest.contains(&originals.1 .0));
        for secret in [
            "现场验收组",
            "交接核对",
            folder,
            second.path().to_str().unwrap(),
            &originals.0 .0,
        ] {
            assert!(!manifest.contains(secret));
        }
    } else {
        assert_eq!(fs::read_dir(out.path()).unwrap().count(), 0);
        assert_eq!(state.revision, linked.revision);
    }
    // 只断开第二根，同名的第一根不能作为替代。
    let offline = tempdir().unwrap();
    let moved = offline.path().join("断开");
    events::rename(second.path(), &moved);
    assert!(matches!(
        h.hub_project_open_folder(s, &q.project_id, folder),
        Err(Error::Folder(BrowseError::VolumeOffline))
    ));
    assert!(h
        .hub_project_file_preview(s, &q.project_id, folder, vec!["合同.txt".into()])
        .is_err());
    events::rename(&moved, second.path());
    assert_eq!(
        h.hub_project_file_preview(s, &q.project_id, folder, vec!["合同.txt".into()])
            .unwrap()
            .text
            .as_deref(),
        Some("approved-copy")
    );
    assert_eq!(originals, (original(first.path()), original(second.path())));
}

fn accepted(expect_organize: bool, current: &HubState, reply: Result<HubState>) -> HubState {
    if expect_organize {
        let next = reply.unwrap();
        assert!(next.revision > current.revision);
        next
    } else {
        assert!(matches!(
            reply,
            Err(Error::Workspace(WorkspaceError::ReadOnly))
        ));
        current.clone()
    }
}
