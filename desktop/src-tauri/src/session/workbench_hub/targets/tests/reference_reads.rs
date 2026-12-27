use super::references::{draft, save, wire};
use super::*;
use crate::session::workbench_hub::tests::events;
use crate::session::workbench_hub::tests::write_guard;
use serde_json::{json, Value};

fn query(q: &HubTargetQuery, state: &HubState) -> Value {
    json!({"spaceId":q.space_id,"projectId":q.project_id,"cardId":"a","expectedRevision":state.revision})
}

#[test]
fn manual_reconnect_confirms_only_one_instance_and_never_changes_the_old_record() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let root = files.path();
    events::new_file(root.join("合同.txt"), b"source");
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = link(&host, s, root);
    let source = host.hub_target_resolve(s, q.clone()).unwrap();
    let initial = host.hub_state_read(s).unwrap();
    let state = save(&host, s, &initial, &draft(&source), "create").unwrap();
    events::rename(root.join("合同.txt"), outside.path().join("移出.txt"));
    events::new_file(root.join("合同.txt"), b"source");
    events::new_file(root.join("其他.txt"), b"other");
    let rows = host.hub_canvas_targets(s, batch(&q, &state)).unwrap();
    assert!(rows.entries.is_empty());
    assert_eq!(rows.unresolved[0].code, "AMBIGUOUS");
    let mut find = query(&q, &state);
    find["folderId"] = json!(q.folder_id);
    find["name"] = json!("合同");
    let candidates = || {
        host.hub_reference_candidates(s, serde_json::from_value(find.clone()).unwrap())
            .unwrap()
    };
    let found = candidates();
    assert_eq!(found.items.len(), 1);
    assert_eq!(found.items[0].rel_path, ["合同.txt"]);
    assert!(found.items[0].review);
    assert_ne!(found.items[0].stable_id, source.stable_id);
    let reviewed = |state: &HubState| {
        host.hub_target_resolve(
            s,
            HubTargetQuery {
                selector: Selector::Record {
                    stable_id: found.items[0].stable_id.clone(),
                },
                expected_revision: state.revision,
                ..q.clone()
            },
        )
    };
    assert!(reviewed(&state).is_err());
    assert!(!serde_json::to_string(&found)
        .unwrap()
        .contains(root.to_str().unwrap()));
    let mut meta = wire(&state);
    let old = meta["freeCards"][1]["reference"].clone();
    meta["freeCards"][1]["reconnectFrom"] = old;
    meta["freeCards"][1]["reference"]["stableId"] = json!(found.items[0].stable_id);
    meta["freeCards"][1]["reference"]["catalogRevision"] = json!(found.catalog_revision);
    events::new_file(root.join("新条目.txt"), b"change");
    assert!(save(&host, s, &state, &meta, "confirm").is_err());
    meta["freeCards"][1]["reference"]["catalogRevision"] = json!(candidates().catalog_revision);
    let confirmed = save(&host, s, &state, &meta, "confirm").unwrap();
    let rows = host.hub_canvas_targets(s, batch(&q, &confirmed)).unwrap();
    assert_eq!(rows.entries.len(), 1);
    assert_eq!(rows.entries[0].stable_id, found.items[0].stable_id);
    assert_eq!(rows.unresolved[0].stable_id, source.stable_id);
    let resolved = reviewed(&confirmed).unwrap();
    assert_eq!(resolved.stable_id, found.items[0].stable_id);
    assert_eq!(resolved.rel_path, ["合同.txt"]);
    assert_eq!(resolved.catalog_revision, rows.catalog_revision);
    assert!(host
        .hub_todo_upsert(
            s,
            selected_input(&resolved),
            write_guard(&confirmed, "cannot-write")
        )
        .is_err());
    assert!(wire(&confirmed)["freeCards"][1]
        .get("reconnectFrom")
        .is_none());
    assert_eq!(
        wire(&confirmed)["freeCards"][2]["reference"]["stableId"],
        source.stable_id
    );
    let mut original = record(&q, &source);
    original.expected_revision = confirmed.revision;
    assert!(matches!(
        host.hub_target_resolve(s, original),
        Err(Error::Query { code: "AMBIGUOUS" })
    ));
    // 撤销回失联占位，不能用旧记录指向同名替换项。重做只能恢复已确认过的那个身份。
    let undone = save(&host, s, &confirmed, &wire(&state), "undo-confirm").unwrap();
    let old = host.hub_canvas_targets(s, batch(&q, &undone)).unwrap();
    assert!(old.entries.is_empty());
    assert_eq!(old.unresolved[0].stable_id, source.stable_id);
    let redone = save(&host, s, &undone, &wire(&confirmed), "redo-confirm").unwrap();
    let mut remove = wire(&redone);
    remove["freeCards"].as_array_mut().unwrap().remove(1);
    let deleted = save(&host, s, &redone, &remove, "delete-confirmed").unwrap();
    assert!(reviewed(&deleted).is_err());
    assert!(reviewed(&confirmed).is_err());
    let restored = save(&host, s, &deleted, &wire(&confirmed), "undo-delete").unwrap();
    let rows = host.hub_canvas_targets(s, batch(&q, &restored)).unwrap();
    assert_eq!(rows.entries[0].stable_id, found.items[0].stable_id);
    assert_eq!(rows.unresolved[0].stable_id, source.stable_id);
    let removed = save(&host, s, &restored, &remove, "redo-delete").unwrap();
    assert_eq!(wire(&removed), remove);
    let again = save(&host, s, &removed, &wire(&confirmed), "restore-again").unwrap();
    let mut unrelated = wire(&again);
    unrelated["freeCards"][0]["content"] = json!("无关备注");
    let edited = save(&host, s, &again, &unrelated, "unrelated").unwrap();
    assert!(edited.revision > again.revision);
    let refreshed = reviewed(&edited).unwrap();
    assert_eq!(refreshed.stable_id, resolved.stable_id);
    assert_eq!(refreshed.revision, edited.revision);
    events::rename(root.join("合同.txt"), outside.path().join("第二件.txt"));
    events::new_file(root.join("合同.txt"), b"source");
    assert!(reviewed(&edited).is_err());
}

#[test]
fn reference_folder_expands_only_verified_descendants_and_stops_after_revocation() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path().join("根");
    let dir = root.join("目录");
    fs::create_dir_all(dir.join("子级")).unwrap();
    fs::write(dir.join("子级/内容.txt"), b"source").unwrap();
    fs::write(root.join("旁支.txt"), b"private").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("旁支.txt"), dir.join("外链")).unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let mut q = link(&host, s, &root);
    q.kind = TargetKind::Folder;
    q.selector = Selector::Entry {
        rel_path: vec!["目录".into()],
    };
    let source = host.hub_target_resolve(s, q.clone()).unwrap();
    let initial = host.hub_state_read(s).unwrap();
    let saved = save(&host, s, &initial, &draft(&source), "create").unwrap();
    let expand = |state: &HubState, rel: Vec<&str>| {
        let mut read = query(&q, state);
        read["relPath"] = json!(rel);
        host.hub_reference_entries(s, serde_json::from_value(read).unwrap())
    };
    let top = expand(&saved, vec![]).unwrap();
    assert_eq!(top.listing.entries.len(), 1);
    assert_eq!(top.listing.entries[0].name, "子级");
    assert!(expand(&saved, vec![".."]).is_err());
    assert!(expand(&saved, vec!["外链"]).is_err());
    events::rename(&dir, root.join("改名"));
    let nested = expand(&saved, vec!["子级"]).unwrap();
    assert_eq!(
        nested.listing.entries[0].rel_path,
        ["改名", "子级", "内容.txt"]
    );
    let moved = files.path().join("离线");
    events::rename(&root, &moved);
    assert!(expand(&saved, vec![]).is_err());
    assert_eq!(
        host.hub_state_read(s).unwrap().projects[0].canvas_meta,
        saved.projects[0].canvas_meta
    );
    events::rename(moved, &root);
    assert!(expand(&saved, vec![]).is_ok());
    let removed = host
        .hub_project_unlink_folder(s, &q.project_id, &q.folder_id)
        .unwrap();
    assert!(expand(&removed, vec![]).is_err());
    assert_eq!(
        fs::read(root.join("改名/子级/内容.txt")).unwrap(),
        b"source"
    );
}

#[test]
fn cross_root_move_needs_confirmation_and_late_candidates_are_discarded() {
    let home = tempdir().unwrap();
    let originals = tempdir().unwrap();
    let other = tempdir().unwrap();
    fs::write(originals.path().join("合同.txt"), b"source").unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = link(&host, s, originals.path());
    let source = host.hub_target_resolve(s, q.clone()).unwrap();
    let initial = host.hub_state_read(s).unwrap();
    save(&host, s, &initial, &draft(&source), "create").unwrap();
    let state = host
        .hub_project_link_folder_path(s, &q.project_id, other.path(), None)
        .unwrap();
    let folder = &state.projects[0]
        .folders
        .iter()
        .find(|f| f.id != q.folder_id)
        .unwrap()
        .id;
    fs::rename(
        originals.path().join("合同.txt"),
        other.path().join("搬迁.txt"),
    )
    .unwrap();
    fs::write(other.path().join(".隐藏.txt"), b"private").unwrap();
    for n in 0..102 {
        fs::write(other.path().join(format!("副本{n}.txt")), b"copy").unwrap();
    }
    let old = host.hub_canvas_targets(s, batch(&q, &state)).unwrap();
    assert!(old.entries.is_empty());
    let find = |state: &HubState, folder: &str, name: &str| {
        let mut read = query(&q, state);
        read["folderId"] = json!(folder);
        read["name"] = json!(name);
        host.hub_reference_candidates(s, serde_json::from_value(read).unwrap())
    };
    assert!(find(&state, "unbound", "").is_err());
    assert!(find(&state, folder, "../").is_err());
    assert!(find(&state, folder, "隐藏").unwrap().items.is_empty());
    let all = find(&state, folder, "").unwrap();
    assert!(all.truncated);
    assert_eq!(all.items.len(), 100);
    let selected = find(&state, folder, "搬迁").unwrap();
    assert!(!selected.truncated);
    assert_eq!(selected.items.len(), 1);
    let mut meta = wire(&state);
    let original = meta["freeCards"][1]["reference"].clone();
    let mut target = original.clone();
    target["folderId"] = json!(folder);
    target["stableId"] = json!(selected.items[0].stable_id);
    target["catalogRevision"] = json!(selected.catalog_revision);
    meta["freeCards"][1]["reference"] = target;
    assert!(save(&host, s, &state, &meta, "confirm").is_err());
    meta["freeCards"][1]["reconnectFrom"] = original.clone();
    meta["freeCards"][1]["reconnectFrom"]["folderId"] = json!(folder);
    assert!(save(&host, s, &state, &meta, "confirm").is_err());
    meta["freeCards"][1]["reconnectFrom"] = original;
    let saved = save(&host, s, &state, &meta, "confirm").unwrap();
    let mut b = batch(&q, &saved);
    b.folder_id = folder.clone();
    let rows = host.hub_canvas_targets(s, b).unwrap();
    assert_eq!(rows.entries[0].rel_path, ["搬迁.txt"]);
    assert_eq!(rows.entries.len(), 1);
    assert_eq!(
        host.hub_canvas_targets(s, batch(&q, &saved))
            .unwrap()
            .unresolved
            .len(),
        1
    );
    assert!(find(&state, folder, "").is_err());
    let peer = host.clone();
    let session = s.clone();
    let project = q.project_id.clone();
    let revoke = folder.clone();
    let checked = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let observed = checked.clone();
    scan_checks::BEFORE_RECORD.set(Some(Box::new(move || observed.set(observed.get() + 1))));
    let late = checked.clone();
    super::super::super::tests::reads::intervene(move || {
        // 100 个可展示候选及一个续页标记都已复核，确保撤权确实发生在返回前。
        assert_eq!(late.get(), 101);
        assert!(peer.inner.try_lock().is_ok());
        peer.hub_project_unlink_folder(&session, &project, &revoke)
            .unwrap();
    });
    assert!(find(&saved, folder, "副本").is_err());
    scan_checks::BEFORE_RECORD.take();
    assert_eq!(checked.get(), 101);
    assert!(!host.hub_state_read(s).unwrap().projects[0]
        .folders
        .iter()
        .any(|f| &f.id == folder));
    assert_eq!(fs::read(other.path().join("搬迁.txt")).unwrap(), b"source");
}

#[test]
fn reference_identity_cannot_travel_in_either_direction_through_a_package() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let export = tempdir().unwrap();
    fs::write(files.path().join("合同.txt"), b"source").unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = link(&host, s, files.path());
    let source = host.hub_target_resolve(s, q.clone()).unwrap();
    let initial = host.hub_state_read(s).unwrap();
    let saved = save(&host, s, &initial, &draft(&source), "create").unwrap();
    host.hub_package_export_to(s, export.path(), &HubPackageExportOptions::default())
        .unwrap();
    let dir = fs::read_dir(export.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let data = dir.join("data.json");
    let manifest = dir.join("folderweave-package.json");
    let raw = fs::read_to_string(&data).unwrap();
    assert!(!raw.contains(&source.stable_id));
    let mut pkg: HubPackageData = serde_json::from_str(&raw).unwrap();
    assert_eq!(pkg.projects[0].canvas_meta.free_cards.len(), 1);
    pkg.projects[0].updated_at += 1;
    let mut forged = saved.projects[0].clone();
    forged.id = "foreign".into();
    pkg.projects.push(forged);
    let bytes = serde_json::to_vec(&pkg).unwrap();
    let mut header: HubPackageManifest =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    header.data_sha256 = weave_app::sha256_hex(&bytes);
    header.counts = package_counts(&pkg);
    fs::write(data, bytes).unwrap();
    fs::write(manifest, serde_json::to_vec(&header).unwrap()).unwrap();
    let imported = host.hub_package_import_from(s, &dir, None).unwrap();
    let local = imported
        .state
        .projects
        .iter()
        .find(|p| p.id == q.project_id)
        .unwrap();
    assert_eq!(local.canvas_meta, saved.projects[0].canvas_meta);
    let foreign = imported
        .state
        .projects
        .iter()
        .find(|p| p.id == "foreign")
        .unwrap();
    assert!(foreign
        .canvas_meta
        .free_cards
        .iter()
        .all(|c| c.reference.is_none() && c.kind != "reference"));
    let restored = host.hub_backup_restore(s, &imported.backup_id).unwrap();
    assert_eq!(
        restored.projects[0].canvas_meta,
        saved.projects[0].canvas_meta
    );
}

#[test]
fn relative_filter_can_reach_the_101st_identical_name_without_accepting_os_paths() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path();
    fs::write(root.join("合同.txt"), b"source").unwrap();
    for n in 0..101 {
        let dir = root.join(format!("单位{n:03}"));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("图纸.DWG"), b"file").unwrap();
    }
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = link(&host, s, root);
    let source = host.hub_target_resolve(s, q.clone()).unwrap();
    let state = save(
        &host,
        s,
        &host.hub_state_read(s).unwrap(),
        &draft(&source),
        "create",
    )
    .unwrap();
    let find = |name: &str| {
        let mut request = query(&q, &state);
        request["name"] = json!(name);
        request["folderId"] = json!(q.folder_id);
        host.hub_reference_candidates(s, serde_json::from_value(request).unwrap())
    };
    let first = find("图纸").unwrap();
    assert_eq!(first.items.len(), 100);
    assert!(first.truncated);
    assert!(first.items.iter().all(|row| row.rel_path[0] != "单位100"));
    for path in [
        "/单位100",
        "../单位100",
        "单位100/..",
        "单位100/./图纸",
        "C:/单位100",
        r"\单位100",
        "单位100//图纸",
    ] {
        assert!(find(path).is_err(), "{path}");
    }
    let selected = find("100/图纸.dwg").unwrap();
    assert!(!selected.truncated);
    assert_eq!(selected.items.len(), 1);
    assert_eq!(selected.items[0].rel_path, ["单位100", "图纸.DWG"]);
}

#[test]
fn directory_listing_flags_only_visible_current_unverified_entries_without_disclosing_names() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path().join("根");
    let dir = root.join("目录");
    fs::create_dir_all(&dir).unwrap();
    let name = "未核实替换.txt";
    events::new_file(dir.join(name), b"source");
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let mut q = link(&host, s, &root);
    q.kind = TargetKind::Folder;
    q.selector = Selector::Entry {
        rel_path: vec!["目录".into()],
    };
    let source = host.hub_target_resolve(s, q.clone()).unwrap();
    let saved = save(
        &host,
        s,
        &host.hub_state_read(s).unwrap(),
        &draft(&source),
        "create",
    )
    .unwrap();
    let read = |show: bool| {
        let mut request = query(&q, &saved);
        request["relPath"] = json!([]);
        request["showHidden"] = json!(show);
        serde_json::to_value(
            host.hub_reference_entries(s, serde_json::from_value(request).unwrap())
                .unwrap(),
        )
        .unwrap()
    };
    assert_eq!(read(false)["entries"][0]["name"], name);
    events::rename(dir.join(name), files.path().join("移走"));
    events::new_file(dir.join(name), b"source");
    let reply = read(false);
    assert_eq!(reply["entries"], json!([]));
    assert!(!reply.to_string().contains(name));
    assert_eq!(reply["hasUnverified"], true);
    events::rename(dir.join(name), files.path().join("另移走"));
    assert_eq!(read(false)["hasUnverified"], false);
    events::new_file(dir.join(".隐藏"), b"source");
    read(true);
    events::rename(dir.join(".隐藏"), files.path().join("隐藏原件"));
    events::new_file(dir.join(".隐藏"), b"same");
    assert_eq!(read(false)["hasUnverified"], false);
}

#[test]
fn read_can_descend_into_a_long_existing_name_while_rejecting_traversal() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path();
    let long = "长".repeat(70);
    fs::create_dir(root.join(&long)).unwrap();
    fs::write(root.join(&long).join("内容.txt"), b"contents").unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let mut q = link(&host, s, root);
    q.kind = TargetKind::Folder;
    q.selector = Selector::Entry { rel_path: vec![] };
    let source = host.hub_target_resolve(s, q.clone()).unwrap();
    let saved = save(
        &host,
        s,
        &host.hub_state_read(s).unwrap(),
        &draft(&source),
        "create",
    )
    .unwrap();
    let read = |rel: &[&str]| {
        let mut request = query(&q, &saved);
        request["relPath"] = json!(rel);
        host.hub_reference_entries(s, serde_json::from_value(request).unwrap())
    };
    assert_eq!(read(&[]).unwrap().listing.entries[0].name, long);
    for bad in [".", "..", "../目录", "/tmp", r"..\目录", "C:"] {
        assert!(read(&[bad]).is_err());
    }
    assert_eq!(read(&[&long]).unwrap().listing.entries[0].name, "内容.txt");
}

#[test]
fn paging_reaches_the_short_suffix_and_requires_the_same_catalog_revision() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let root = files.path();
    fs::write(root.join("合同.txt"), b"source").unwrap();
    for n in 0..=100 {
        let dir = if n == 100 {
            root.join("z")
        } else {
            root.join(format!("a{n:03}/z"))
        };
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("合同.txt"), b"candidate").unwrap();
    }
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = link(&host, s, root);
    let source = host.hub_target_resolve(s, q.clone()).unwrap();
    let saved = save(
        &host,
        s,
        &host.hub_state_read(s).unwrap(),
        &draft(&source),
        "create",
    )
    .unwrap();
    let page = |offset: Option<usize>, revision: Option<&str>| {
        let mut request = query(&q, &saved);
        request["folderId"] = json!(q.folder_id);
        request["name"] = json!("z/合同.txt");
        if let Some(offset) = offset {
            request["offset"] = json!(offset);
        }
        if let Some(revision) = revision {
            request["expectedCatalogRevision"] = json!(revision);
        }
        host.hub_reference_candidates(s, serde_json::from_value(request).unwrap())
    };
    let first = page(None, None).unwrap();
    assert_eq!(first.items.len(), 100);
    assert!(first.truncated);
    assert_eq!(serde_json::to_value(&first).unwrap()["offset"], 0);
    assert!(matches!(
        page(Some(100), None),
        Err(Error::Query {
            code: "INVALID_INPUT"
        })
    ));
    assert!(matches!(
        page(Some(100), Some("")),
        Err(Error::Query {
            code: "INVALID_INPUT"
        })
    ));
    let revision = Some(first.catalog_revision.as_str());
    let last = page(Some(100), revision).unwrap();
    assert_eq!(serde_json::to_value(&last).unwrap()["offset"], 100);
    assert_eq!(last.items.len(), 1);
    assert!(!last.truncated);
    assert_eq!(last.items[0].rel_path, ["z", "合同.txt"]);
    assert!(first
        .items
        .iter()
        .all(|i| i.stable_id != last.items[0].stable_id));
    let empty = page(Some(101), revision).unwrap();
    assert!(!empty.truncated && empty.items.is_empty());
    fs::write(root.join("新件.txt"), b"new").unwrap();
    assert!(matches!(
        page(Some(100), revision),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    assert!(matches!(
        page(Some(0), revision),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
}

#[test]
fn revoke_during_candidate_verification_skips_remaining_files_including_offset() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    for name in ["合同.txt", "甲.txt", "乙.txt", "丙.txt"] {
        fs::write(files.path().join(name), "合成").unwrap();
    }
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let tab = host
        .selected(s, host.begin(s).unwrap(), Some(files.path()))
        .unwrap()
        .unwrap();
    let peer = host
        .window(&host.detach(s, &tab.cursor, None).unwrap())
        .unwrap();
    let q = link(&host, s, files.path());
    let source = host.hub_target_resolve(s, q.clone()).unwrap();
    let state = save(
        &host,
        s,
        &host.hub_state_read(s).unwrap(),
        &draft(&source),
        "create",
    )
    .unwrap();
    let mut input = query(&q, &state);
    input["folderId"] = json!(q.folder_id);
    input["offset"] = json!(2);
    input["expectedCatalogRevision"] = json!(source.catalog_revision);
    let checked = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let observed = checked.clone();
    let session = s.clone();
    scan_checks::BEFORE_RECORD.set(Some(Box::new(move || {
        observed.set(observed.get() + 1);
        if observed.get() == 2 {
            peer.hub_project_unlink_folder(&session, &q.project_id, &q.folder_id)
                .unwrap();
        }
    })));
    let result = host.hub_reference_candidates(s, serde_json::from_value(input).unwrap());
    scan_checks::BEFORE_RECORD.take();
    assert_eq!(checked.get(), 2);
    assert!(matches!(
        result,
        Err(Error::Catalog(
            weave_app::browser::catalog::CatalogError::Cancelled
        ))
    ));
}
