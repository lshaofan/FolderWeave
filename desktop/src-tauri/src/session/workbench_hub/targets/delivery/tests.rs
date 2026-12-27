use super::super::super::tests::{events, write_guard};
use super::*;
use serde_json::{from_value, json, Value};
use tempfile::tempdir;

fn endpoint(
    h: &Desktop,
    s: &str,
    q: &HubTargetQuery,
    folder: &str,
    kind: TargetKind,
    path: &[&str],
) -> Value {
    let t = h
        .hub_target_resolve(
            s,
            HubTargetQuery {
                folder_id: folder.into(),
                kind,
                selector: Selector::Entry {
                    rel_path: path.iter().map(|p| p.to_string()).collect(),
                },
                ..q.clone()
            },
        )
        .unwrap();
    json!({"spaceId":q.space_id,"projectId":q.project_id,"folderId":folder,"kind":kind,"catalogRevision":t.catalog_revision,"stableId":t.stable_id})
}
fn setup(h: &Desktop, s: &str, root: &Path, out: &Path) -> (HubState, HubTargetQuery, Value) {
    let mut q = super::super::tests::link(h, s, root);
    let state = h
        .hub_project_link_folder_path(s, &q.project_id, out, None)
        .unwrap();
    q.expected_revision = state.revision;
    let dest = &state.projects[0]
        .folders
        .iter()
        .find(|f| f.id != q.folder_id)
        .unwrap()
        .id;
    let file = endpoint(h, s, &q, &q.folder_id, TargetKind::File, &["合同.txt"]);
    let folder = endpoint(h, s, &q, dest, TargetKind::Folder, &[]);
    let wire = json!({"spaceId":q.space_id,"projectId":q.project_id,"folderId":q.folder_id,"expectedRevision":state.revision,"selection":[file],"destination":folder,"recipient":"现场验收组","purpose":"交接核对","outputName":"交接资料","mode":"zip"});
    (state, q, wire)
}
#[test]
fn zip_one_selection_replays_and_checks_after_restart() {
    let (home, root, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    events::new_file(root.path().join("合同.txt"), b"contract");
    events::new_file(root.path().join("未选.txt"), b"ignored");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (state, q, wire) = setup(&h, s, root.path(), out.path());
    let preview = h
        .hub_delivery_preview(s, from_value(wire).unwrap())
        .unwrap();
    assert!(preview.can_apply);
    assert_eq!(preview.items.len(), 1);
    let apply = || {
        h.hub_delivery_apply(
            s,
            &preview.preview_id,
            true,
            false,
            write_guard(&state, "ship"),
        )
    };
    let after = apply().unwrap();
    assert_eq!(after.revision, apply().unwrap().revision);
    assert!(out.path().join("交接资料.zip").is_file());
    assert_eq!(fs::read(root.path().join("合同.txt")).unwrap(), b"contract");
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let query =
        json!({"spaceId":q.space_id,"projectId":q.project_id,"expectedRevision":after.revision});
    let list = h
        .hub_delivery_history(s, from_value(query.clone()).unwrap())
        .unwrap();
    assert_eq!(list.len(), 1);
    let history = json!(h
        .hub_activity_read(s, from_value(query.clone()).unwrap())
        .unwrap());
    let sent: Vec<_> = history["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == "delivery")
        .collect();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["objectId"], list[0].delivery_id);
    assert_eq!(sent[0]["title"], "交接资料.zip");
    assert!(!history.to_string().contains("现场验收组"));
    let mut check = query;
    check["deliveryId"] = json!(list[0].delivery_id);
    let result = h.hub_delivery_check(s, from_value(check).unwrap()).unwrap();
    assert_eq!(result.package_status, "verified");
    assert_eq!(result.items.len(), 1);
    assert_eq!(result.items[0].status, "unchanged");
    assert_eq!(
        result.items[0].target.as_ref().unwrap().stable_id,
        preview.items[0].stable_id
    );
    let hidden = h
        .hub_project_canvas_meta_save(
            s,
            &q.project_id,
            HubProjectCanvasMeta {
                hidden_exts: vec!["zip".into()],
                ..Default::default()
            },
            write_guard(&after, "hide-package"),
        )
        .unwrap();
    let feed=json!(h.hub_activity_read(s,from_value(json!({"spaceId":q.space_id,"projectId":q.project_id,"expectedRevision":hidden.revision,"kinds":["delivery"]})).unwrap()).unwrap());
    assert_eq!(feed["events"][0]["available"], false);
    assert!(!feed.to_string().contains("交接资料.zip"));
    assert!(!feed.to_string().contains(&list[0].delivery_id));
}

fn check_wire(state: &HubState, q: &HubTargetQuery, id: &str) -> Check {
    from_value(json!({"spaceId":q.space_id,"projectId":q.project_id,"expectedRevision":state.revision,"deliveryId":id})).unwrap()
}
#[test]
fn root_and_copy_name_are_screened_before_opening_source() {
    for (folder, name) in [("内部文件", "合同.txt"), ("对外", "内（副本）部.txt")] {
        let (home, root, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
        let source = root.path().join(folder);
        fs::create_dir(&source).unwrap();
        events::new_file(source.join("合同.txt"), b"original");
        if name != "合同.txt" {
            events::new_file(source.join(name), b"hidden");
        }
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let (state, q, mut wire) = setup(&h, s, &source, out.path());
        wire["selection"][0] = endpoint(&h, s, &q, &q.folder_id, TargetKind::File, &[name]);
        let p = h
            .hub_delivery_preview(s, from_value(wire).unwrap())
            .unwrap();
        assert!(!p.can_apply, "{folder} / {name}");
        assert!(p.items[0].sha256.is_none());
        assert!(p.items[0].output_name.is_none());
        assert!(h
            .hub_delivery_apply(s, &p.preview_id, true, true, write_guard(&state, "bad"))
            .is_err());
        assert!(!out.path().join("交接资料.zip").exists());
    }
}
#[test]
fn folder_excludes_restricted_items_and_keeps_private_fields_out_of_every_export() {
    let (home, root, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    events::new_file(root.path().join("合同.txt"), b"contract");
    events::new_file(root.path().join("私密.txt"), b"secret");
    events::new_file(root.path().join("图片（副本）.jpg"), b"photo");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (state, q, mut wire) = setup(&h, s, root.path(), out.path());
    wire["selection"][0] = endpoint(&h, s, &q, &q.folder_id, TargetKind::Folder, &[]);
    wire["mode"] = json!("folder");
    wire["notes"] = json!("内部备忘");
    let p = h
        .hub_delivery_preview(s, from_value(wire.clone()).unwrap())
        .unwrap();
    assert!(!p.can_apply);
    let denied = p
        .items
        .iter()
        .find(|x| x.blocked_reason == Some("RESTRICTED"))
        .unwrap();
    assert!(denied.sha256.is_none() && denied.rel_path.is_none());
    assert!(!json!(&p).to_string().contains("私密"));
    wire["exclude"] = json!([denied.stable_id]);
    let p = h
        .hub_delivery_preview(s, from_value(wire).unwrap())
        .unwrap();
    assert!(p.can_apply);
    assert_eq!(p.risks, ["LOCATION_METADATA"]);
    let apply =
        |ack| h.hub_delivery_apply(s, &p.preview_id, true, ack, write_guard(&state, "folder"));
    assert!(matches!(
        apply(false),
        Err(Error::Query {
            code: "RISK_ACK_REQUIRED"
        })
    ));
    assert!(!out.path().join("交接资料").exists());
    let after = apply(true).unwrap();
    let package = out.path().join("交接资料");
    assert_eq!(fs::read_dir(&package).unwrap().count(), 5);
    assert_eq!(fs::read(package.join("图片.jpg")).unwrap(), b"photo");
    assert!(!package.join("私密.txt").exists());
    for n in source::EXTRA {
        let content = fs::read_to_string(package.join(n)).unwrap();
        assert!(content.contains("合同.txt") && content.contains(&sha256_hex(b"contract")));
        for secret in [
            "现场验收组",
            "交接核对",
            "内部备忘",
            &q.folder_id,
            root.path().to_str().unwrap(),
            "私密",
        ] {
            assert!(!content.contains(secret));
        }
    }
    assert!(!json!(&after).to_string().contains("现场验收组"));
    let check = || {
        h.hub_delivery_check(s, check_wire(&after, &q, &p.preview_id))
            .unwrap()
    };
    assert_eq!(check().package_status, "verified");
    events::new_file(package.join("额外.txt"), b"extra");
    assert_eq!(check().package_status, "changed");
    let view=json!(h.hub_search(s,from_value(json!({"jobId":Uuid::new_v4(),"spaceId":q.space_id,"expectedRevision":after.revision,"expression":"现场验收组","kind":"delivery"})).unwrap(),Arc::new(||{})).unwrap());
    assert_eq!(view["total"], 1);
    let hit = json!(h
        .hub_search_resolve(
            s,
            view["jobId"].as_str().unwrap(),
            view["generation"].as_str().unwrap(),
            view["hits"][0]["hitId"].as_str().unwrap()
        )
        .unwrap());
    assert_eq!(hit["id"], p.preview_id);
    assert_eq!(hit["projectId"], q.project_id);
}
#[test]
fn final_selection_is_rechecked_before_publication_and_historical_target_never_switches() {
    let (home, root, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    events::new_file(root.path().join("合同.txt"), b"contract");
    events::new_file(root.path().join("第二稿.txt"), b"draft");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (state, q, mut wire) = setup(&h, s, root.path(), out.path());
    let a = &wire["selection"][0].clone();
    let b = &endpoint(&h, s, &q, &q.folder_id, TargetKind::File, &["第二稿.txt"]);
    let change = |st: &HubState, action: Value, items: Vec<&Value>, op: &str| {
        let choices=items.iter().map(|item|json!({"stableId":item["stableId"],"catalogRevision":item["catalogRevision"],"folderId":q.folder_id})).collect::<Vec<_>>();
        h.hub_versions_edit(
            s,
            from_value(json!({"projectId":q.project_id,"action":action,"selections":choices}))
                .unwrap(),
            write_guard(st, op),
        )
        .unwrap()
    };
    let ask = |st: &HubState, wire: &mut Value| {
        wire["expectedRevision"] = json!(st.revision);
        h.hub_delivery_preview(s, from_value(wire.clone()).unwrap())
            .unwrap()
    };
    let group = change(
        &state,
        json!({"op":"create","name":"合同","members":[a["stableId"],b["stableId"]]}),
        vec![a, b],
        "group",
    );
    assert_eq!(
        ask(&group, &mut wire).items[0].blocked_reason,
        Some("NO_FINAL")
    );
    let id = &group.version_index[&q.project_id].groups[0].id;
    let set = |st: &HubState, t: &Value, op: &str| {
        change(
            st,
            json!({"op":"setFinal","groupId":id,"recordId":t["stableId"]}),
            vec![t],
            op,
        )
    };
    let old = set(&group, a, "first");
    let p = ask(&old, &mut wire);
    let new = set(&old, b, "second");
    assert!(h
        .hub_delivery_apply(s, &p.preview_id, true, true, write_guard(&old, "stale"))
        .is_err());
    assert_eq!(
        ask(&new, &mut wire).items[0].blocked_reason,
        Some("NOT_FINAL")
    );
    assert!(!out.path().join("交接资料.zip").exists());
    wire["selection"][0] = b.clone();
    let p = ask(&new, &mut wire);
    assert!(p.can_apply);
    let sent = h
        .hub_delivery_apply(s, &p.preview_id, true, true, write_guard(&new, "ship"))
        .unwrap();
    let changed = set(&sent, a, "third");
    let report = json!(h
        .hub_delivery_check(s, check_wire(&changed, &q, &p.preview_id))
        .unwrap());
    assert_eq!(report["items"][0]["finalChanged"], true);
    assert_eq!(report["items"][0]["target"]["stableId"], b["stableId"]);
    let unlinked = h
        .hub_project_unlink_folder(s, &q.project_id, &q.folder_id)
        .unwrap();
    let report = json!(h
        .hub_delivery_check(s, check_wire(&unlinked, &q, &p.preview_id))
        .unwrap());
    assert_eq!(report["items"][0]["status"], "unavailable");
    assert!(report["items"][0]["target"].is_null());
    let rebound = h
        .hub_project_link_folder_path(s, &q.project_id, root.path(), None)
        .unwrap();
    let out_id = wire["destination"]["folderId"].as_str().unwrap();
    let folder = &rebound.projects[0]
        .folders
        .iter()
        .find(|f| f.id != out_id)
        .unwrap()
        .id;
    let fresh = HubTargetQuery {
        expected_revision: rebound.revision,
        ..q.clone()
    };
    wire["destination"] = endpoint(&h, s, &fresh, out_id, TargetKind::Folder, &[]);
    wire["folderId"] = json!(folder);
    wire["selection"][0] = endpoint(&h, s, &fresh, folder, TargetKind::File, &["第二稿.txt"]);
    wire["outputName"] = json!("新交付");
    let rechecked = ask(&rebound, &mut wire);
    assert_eq!(rechecked.items[0].blocked_reason, Some("VERSION_CONFLICT"));
    assert!(rechecked.items[0].sha256.is_none());
}

#[test]
fn rejected_publish_and_late_occupants_leave_no_owned_staging_entries() {
    for zip in [true, false] {
        for occupied in [false, true] {
            let out = tempdir().unwrap();
            let d = TransferDir::open(out.path(), &Browser::probe_root(out.path()).unwrap(), &[])
                .unwrap();
            let entries = BTreeMap::from([("公开.txt".to_owned(), b"payload".to_vec())]);
            let result = d.publish_delivery(
                "out",
                &entries,
                zip,
                |_| {
                    if occupied {
                        fs::write(out.path().join("out"), b"foreign").unwrap();
                    }
                    occupied
                },
                || true,
            );
            assert!(result.is_err());
            assert_eq!(
                fs::read_dir(out.path()).unwrap().count(),
                usize::from(occupied)
            );
            if occupied {
                assert_eq!(fs::read(out.path().join("out")).unwrap(), b"foreign");
            }
        }
    }
}
#[test]
fn changed_staging_is_neither_published_nor_deleted() {
    for zip in [true, false] {
        let out = tempdir().unwrap();
        let d =
            TransferDir::open(out.path(), &Browser::probe_root(out.path()).unwrap(), &[]).unwrap();
        let entries = BTreeMap::from([("公开.txt".to_owned(), b"payload".to_vec())]);
        let mut path = PathBuf::new();
        assert!(d
            .publish_delivery(
                "out",
                &entries,
                zip,
                |_| {
                    let p = fs::read_dir(out.path())
                        .unwrap()
                        .next()
                        .unwrap()
                        .unwrap()
                        .path();
                    path = if zip { p } else { p.join("公开.txt") };
                    fs::write(&path, b"foreign").unwrap();
                    true
                },
                || true
            )
            .is_err());
        assert!(!out.path().join("out").exists());
        assert_eq!(fs::read(path).unwrap(), b"foreign");
    }
}
#[test]
fn workspace_exchange_omits_delivery_records_and_private_output_stages() {
    let (home, root, out, exchange) = (
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
    );
    events::new_file(root.path().join("合同.txt"), b"contract");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (state, _, wire) = setup(&h, s, root.path(), out.path());
    let p = h
        .hub_delivery_preview(s, from_value(wire).unwrap())
        .unwrap();
    h.hub_delivery_apply(s, &p.preview_id, true, true, write_guard(&state, "ship"))
        .unwrap();
    let a = out
        .path()
        .join(format!(".folderweave-recovery-{}", Uuid::new_v4()));
    let b = out
        .path()
        .join(format!(".folderweave-recovery-{}", Uuid::new_v4()));
    fs::write(a, b"partial").unwrap();
    fs::create_dir(&b).unwrap();
    fs::write(b.join("partial.txt"), b"partial").unwrap();
    let result = h
        .hub_package_export_to(
            s,
            exchange.path(),
            &HubPackageExportOptions {
                include_project_folders: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(result.bundled_project_files, 2);
    let pkg = fs::read_dir(exchange.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    for e in fs::read_dir(pkg)
        .unwrap()
        .flatten()
        .filter(|e| e.path().is_file())
    {
        let data = fs::read_to_string(e.path()).unwrap();
        for secret in ["现场验收组", "交接核对", &p.preview_id, "deliveries"] {
            assert!(!data.contains(secret));
        }
    }
}

#[test]
fn change_or_replacement_after_preview_cannot_publish_or_leave_a_receipt() {
    use weave_app::browser::catalog::test_fs_events::after_write;
    for replace in [true, false] {
        let (home, root, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
        let path = root.path().join("合同.txt");
        events::new_file(&path, b"contract");
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let (state, q, wire) = setup(&h, s, root.path(), out.path());
        let p = h
            .hub_delivery_preview(s, from_value(wire).unwrap())
            .unwrap();
        if replace {
            events::rename(&path, root.path().join("原件.txt"));
            events::new_file(&path, b"contract");
        } else {
            after_write(&path, || fs::write(&path, b"modified").unwrap());
        }
        assert!(h
            .hub_delivery_apply(s, &p.preview_id, true, true, write_guard(&state, "stale"))
            .is_err());
        assert!(fs::read_dir(out.path()).unwrap().next().is_none());
        let saved = h.load_hub_state_raw(&q.space_id).unwrap();
        assert_eq!(saved.revision, state.revision);
        assert!(saved.deliveries.is_empty() && !saved.operations.contains_key("stale"));
    }
}

#[test]
fn modification_and_rename_compare_original_identity_not_new_occupant_or_its_content() {
    use weave_app::browser::catalog::test_fs_events::after_write;
    let (home, root, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    let path = root.path().join("合同.txt");
    events::new_file(&path, b"contract");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (state, q, wire) = setup(&h, s, root.path(), out.path());
    let p = h
        .hub_delivery_preview(s, from_value(wire).unwrap())
        .unwrap();
    let sent = h
        .hub_delivery_apply(s, &p.preview_id, true, true, write_guard(&state, "ship"))
        .unwrap();
    assert!(matches!(
        h.hub_delivery_apply(s, &p.preview_id, true, false, write_guard(&state, "ship")),
        Err(Error::Query {
            code: "OPERATION_CONFLICT"
        })
    ));
    let renamed = root.path().join("修订件.txt");
    events::rename(&path, &renamed);
    events::new_file(&path, b"contract");
    after_write(&renamed, || fs::write(&renamed, b"revision").unwrap());
    let report = h
        .hub_delivery_check(s, check_wire(&sent, &q, &p.preview_id))
        .unwrap();
    assert_eq!(report.items[0].status, "changed");
    let t = report.items[0].target.as_ref().unwrap();
    assert_eq!(t.stable_id, p.items[0].stable_id);
    assert_eq!(t.rel_path, ["修订件.txt"]);
    assert_eq!(t.revision, sent.revision);
    assert_eq!(report.package_status, "verified");
    let entries =
        weave_app::archive::list_zip_entries(&fs::read(out.path().join("交接资料.zip")).unwrap())
            .unwrap();
    assert_eq!(entries.len(), 4);
    assert!(entries.iter().any(|x| x.name == "合同.txt"));
}

#[test]
fn native_project_final_changed_by_other_window_invalidates_issued_package() {
    let (home, root, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    events::new_file(root.path().join("合同.txt"), b"contract");
    events::new_file(root.path().join("附录.txt"), b"appendix");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let page = h
        .selected(s, h.begin(s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let c = &page.cursor;
    h.project_save(s, c, "独立工程", StorageHint::Project, false)
        .unwrap();
    let peer = h.window(&h.detach(s, c, None).unwrap()).unwrap();
    let edit = |rev: &str, action: Value| {
        h.versions_edit(
            s,
            c,
            from_value(
                json!({"version":1,"operationId":Uuid::new_v4(),"revision":rev,"action":action}),
            )
            .unwrap(),
        )
        .unwrap();
    };
    let native = h.versions_read(s, c).unwrap();
    let ids: Vec<_> = native.files.iter().map(|f| f.id.clone()).collect();
    edit(
        &native.revision,
        json!({"op":"create","name":"对外稿","members":ids}),
    );
    let native = h.versions_read(s, c).unwrap();
    let gid = &native.groups[0].id;
    let (state, q, wire) = setup(&peer, s, root.path(), out.path());
    let file_scope = q
        .scope(&state.root_bindings[&q.folder_id].root_key)
        .unwrap();
    let i = ids
        .iter()
        .position(|id| record_identity(&file_scope, id) == wire["selection"][0]["stableId"])
        .unwrap();
    edit(
        &native.revision,
        json!({"op":"setFinal","groupId":gid,"recordId":ids[i]}),
    );
    let p = peer
        .hub_delivery_preview(s, from_value(wire.clone()).unwrap())
        .unwrap();
    assert!(
        p.can_apply
            && p.items[0]
                .group_id
                .as_ref()
                .unwrap()
                .starts_with("project:")
    );
    assert!(h
        .hub_delivery_apply(s, &p.preview_id, true, true, write_guard(&state, "other"))
        .is_err());
    edit(
        &h.versions_read(s, c).unwrap().revision,
        json!({"op":"setFinal","groupId":gid,"recordId":ids[1-i]}),
    );
    assert!(peer
        .hub_delivery_apply(s, &p.preview_id, true, true, write_guard(&state, "moved"))
        .is_err());
    assert!(fs::read_dir(out.path()).unwrap().next().is_none());
    assert_eq!(
        peer.hub_delivery_preview(s, from_value(wire).unwrap())
            .unwrap()
            .items[0]
            .blocked_reason,
        Some("NOT_FINAL")
    );
}

#[test]
fn recursive_destination_bad_scope_and_duplicate_content_are_rejected() {
    let (home, root, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    events::new_file(root.path().join("合同.txt"), b"contract");
    events::new_file(root.path().join("复印件.txt"), b"contract");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (_, q, mut wire) = setup(&h, s, root.path(), out.path());
    let mut forged = wire.clone();
    forged["selection"][0]["spaceId"] = json!("other");
    assert!(h
        .hub_delivery_preview(s, from_value(forged).unwrap())
        .is_err());
    let mut arbitrary = wire.clone();
    arbitrary["destination"]["path"] = json!("/arbitrary");
    assert!(from_value::<Query>(arbitrary).is_err());
    let fake = wire.clone();
    let mut invalid = fake;
    invalid["outputName"] = json!("../outside");
    assert!(h
        .hub_delivery_preview(s, from_value(invalid).unwrap())
        .is_err());
    wire["selection"][0] = endpoint(&h, s, &q, &q.folder_id, TargetKind::Folder, &[]);
    let p = h
        .hub_delivery_preview(s, from_value(wire.clone()).unwrap())
        .unwrap();
    assert!(
        !p.can_apply
            && p.items
                .iter()
                .any(|x| x.blocked_reason == Some("DUPLICATE_CONTENT"))
    );
    wire["destination"] = wire["selection"][0].clone();
    assert!(h
        .hub_delivery_preview(s, from_value(wire).unwrap())
        .is_err());
    assert!(fs::read_dir(out.path()).unwrap().next().is_none());
}

#[test]
fn late_native_conflict_on_unselected_sibling_root_prevents_delivery() {
    let (home, root, extra, out) = (
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
    );
    events::new_file(root.path().join("合同.txt"), b"contract");
    events::new_file(extra.path().join("附录.txt"), b"appendix");
    events::new_file(extra.path().join("修订.txt"), b"extra");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let page = h
        .selected(s, h.begin(s).unwrap(), Some(extra.path()))
        .unwrap()
        .unwrap();
    let c = &page.cursor;
    h.project_save(s, c, "独立工程", StorageHint::Project, false)
        .unwrap();
    let (_, mut q, mut wire) = setup(&h, s, root.path(), out.path());
    let state = h
        .hub_project_link_folder_path(s, &q.project_id, extra.path(), None)
        .unwrap();
    q.expected_revision = state.revision;
    let extra_id = &state.projects[0]
        .folders
        .iter()
        .find(|f| f.id != q.folder_id && f.id != wire["destination"]["folderId"])
        .unwrap()
        .id;
    let b = endpoint(&h, s, &q, extra_id, TargetKind::File, &["附录.txt"]);
    let a = wire["selection"][0].clone();
    let edit = |st: &HubState, action: Value, items: Vec<&Value>, op: &str| {
        let choices=items.iter().map(|t|json!({"folderId":t["folderId"],"stableId":t["stableId"],"catalogRevision":t["catalogRevision"]})).collect::<Vec<_>>();
        h.hub_versions_edit(
            s,
            from_value(json!({"projectId":q.project_id,"action":action,"selections":choices}))
                .unwrap(),
            write_guard(st, op),
        )
        .unwrap()
    };
    let made = edit(
        &state,
        json!({"op":"create","name":"跨目录","members":[a["stableId"],b["stableId"]]}),
        vec![&a, &b],
        "group",
    );
    let group = &made.version_index[&q.project_id].groups[0].id;
    let saved = edit(
        &made,
        json!({"op":"setFinal","groupId":group,"recordId":a["stableId"]}),
        vec![&a],
        "final",
    );
    wire["expectedRevision"] = json!(saved.revision);
    let p = h
        .hub_delivery_preview(s, from_value(wire.clone()).unwrap())
        .unwrap();
    assert!(p.can_apply);
    let native = h.versions_read(s, c).unwrap();
    let ids: Vec<_> = native.files.iter().map(|f| f.id.clone()).collect();
    h.versions_edit(s,c,from_value(json!({"version":1,"operationId":Uuid::new_v4(),"revision":native.revision,"action":{"op":"create","name":"另一组","members":ids}})).unwrap()).unwrap();
    assert!(h
        .hub_delivery_apply(s, &p.preview_id, true, true, write_guard(&saved, "ship"))
        .is_err());
    assert!(!out.path().join("交接资料.zip").exists());
    let p = h
        .hub_delivery_preview(s, from_value(wire).unwrap())
        .unwrap();
    assert_eq!(p.items[0].blocked_reason, Some("VERSION_CONFLICT"));
    assert!(p.items[0].sha256.is_none());
}

#[test]
fn a_package_hidden_after_delivery_is_not_read_back() {
    let (home, root, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    events::new_file(root.path().join("合同.txt"), b"contract");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (state, q, wire) = setup(&h, s, root.path(), out.path());
    let folder = wire["destination"]["folderId"].as_str().unwrap().to_owned();
    let p = h
        .hub_delivery_preview(s, from_value(wire).unwrap())
        .unwrap();
    let after = h
        .hub_delivery_apply(s, &p.preview_id, true, true, write_guard(&state, "ship"))
        .unwrap();
    let mut meta = after.projects[0].canvas_meta.clone();
    meta.node_styles.insert(
        format!("{folder}::交接资料.zip"),
        HubCanvasNodeMeta {
            hidden: true,
            ..Default::default()
        },
    );
    let hidden = h
        .hub_project_canvas_meta_save(s, &q.project_id, meta, write_guard(&after, "hide"))
        .unwrap();
    let report = h
        .hub_delivery_check(s, check_wire(&hidden, &q, &p.preview_id))
        .unwrap();
    assert_eq!(report.package_status, "unavailable");
}

mod journey;
mod restrictions;

thread_local! {
    pub(super) static AFTER_GRAPH: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
    pub(super) static REOPEN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[test]
fn unlink_after_graph_resolution_stops_before_any_overlap_reopen() {
    let (home, root, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    events::new_file(root.path().join("合同.txt"), b"contract");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let page = h
        .selected(s, h.begin(s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let peer = h.window(&h.detach(s, &page.cursor, None).unwrap()).unwrap();
    let (state, q, wire) = setup(&h, s, root.path(), out.path());
    assert_eq!(state.root_bindings.len(), 2);
    let session = s.clone();
    REOPEN.set(0);
    AFTER_GRAPH.set(Some(Box::new(move || {
        assert!(peer.inner.try_lock().is_ok());
        peer.hub_project_unlink_folder(&session, &q.project_id, &q.folder_id)
            .unwrap();
    })));
    let result = h.hub_delivery_preview(s, from_value(wire).unwrap());
    assert!(AFTER_GRAPH.take().is_none());
    assert_eq!(REOPEN.get(), 0);
    assert!(matches!(
        result,
        Err(Error::Catalog(
            weave_app::browser::catalog::CatalogError::Cancelled
        ))
    ));
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
fn ux_two_real_batches_compare_and_publish_only_changed_files() {
    use weave_app::browser::catalog::test_fs_events::after_write;
    let (home, root, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    let path = root.path().join("合同.txt");
    events::new_file(&path, b"first");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (st, mut q, mut wire) = setup(&h, s, root.path(), out.path());
    let before = h
        .hub_delivery_preview(s, from_value(wire.clone()).unwrap())
        .unwrap();
    let st = h
        .hub_delivery_apply(
            s,
            &before.preview_id,
            true,
            true,
            write_guard(&st, "ux-base"),
        )
        .unwrap();
    // 在第二次定位目标目录前等第一批改名发布事件抵达目录监听器。
    events::new_file(out.path().join("复核记录.txt"), b"ready");
    q.expected_revision = st.revision;
    wire["baseline"] = json!(before.preview_id);
    wire["mode"] = json!("folder");
    wire["outputName"] = json!("增量交付");
    wire["expectedRevision"] = json!(st.revision);
    let dest = wire["destination"]["folderId"]
        .as_str()
        .unwrap()
        .to_string();
    wire["destination"] = endpoint(&h, s, &q, &dest, TargetKind::Folder, &[]);
    wire["selection"][0] = endpoint(&h, s, &q, &q.folder_id, TargetKind::File, &["合同.txt"]);
    assert!(h
        .hub_delivery_preview(s, from_value(wire.clone()).unwrap())
        .is_err());
    after_write(&path, || fs::write(&path, b"second").unwrap());
    wire["selection"][0] = endpoint(&h, s, &q, &q.folder_id, TargetKind::File, &["合同.txt"]);
    let after = h
        .hub_delivery_preview(s, from_value(wire).unwrap())
        .unwrap();
    let st = h
        .hub_delivery_apply(
            s,
            &after.preview_id,
            true,
            true,
            write_guard(&st, "ux-next"),
        )
        .unwrap();
    let diff = h
        .hub_delivery_compare(
            s,
            from_value(
                json!({"spaceId":q.space_id,"projectId":q.project_id,"expectedRevision":st.revision,
        "beforeId":before.preview_id,"afterId":after.preview_id}),
            )
            .unwrap(),
        )
        .unwrap();
    assert_eq!(json!(diff)[0]["change"], "content");
    let folder = out.path().join("增量交付");
    assert_eq!(fs::read(folder.join("合同.txt")).unwrap(), b"second");
    let manifest: Value =
        serde_json::from_slice(&fs::read(folder.join("delivery-manifest.json")).unwrap()).unwrap();
    assert!(manifest["baselineCreatedAt"].is_number());
    assert_eq!(manifest["items"].as_array().unwrap().len(), 1);
}
