use super::*;
use crate::session::workbench_hub::tests::write_guard;
use serde_json::{from_value, json, Value};
use tempfile::tempdir;
fn edit(h: &Desktop, s: &str, st: &HubState, op: &str, input: Value) -> Result<HubState> {
    h.library_item_upsert(s, from_value(input).unwrap(), write_guard(st, op))
}
#[test]
fn manual_dates_and_chain_are_guarded_and_cannot_cycle_or_disappear() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let first=edit(&h,s,&st,"a",json!({"title":"规范","code":"A","date":"2024-01-02","effectiveDate":"2024-02-29","expiryDate":"2030-01-01","validity":"upcoming"})).unwrap();
    assert_eq!(
        json!(first)["libraryItems"][0]["effectiveDate"],
        "2024-02-29"
    );
    assert_eq!(first.library_items[0].validity, "upcoming");
    let a = &first.library_items[0].id;
    for input in [
        json!({"id":a,"effectiveDate":"2025-02-29"}),
        json!({"id":a,"expiryDate":"2024-01-01"}),
        json!({"id":a,"supersededById":a}),
        json!({"id":a,"supersededById":"none"}),
    ] {
        assert!(edit(&h, s, &first, "invalid", input).is_err());
    }
    let second = edit(&h, s, &first, "b", json!({"title":"规范","code":"B"})).unwrap();
    let b = &second.library_items[1].id;
    let linked = edit(&h, s, &second, "link", json!({"id":a,"supersededById":b})).unwrap();
    assert_eq!(linked.library_items[0].validity, "superseded");
    assert!(matches!(
        edit(&h, s, &linked, "loop", json!({"id":b,"supersededById":a})),
        Err(Error::Query {
            code: "REPLACEMENT_CYCLE"
        })
    ));
    assert!(matches!(
        h.library_item_delete(s, b, write_guard(&linked, "del")),
        Err(Error::Query {
            code: "STANDARD_IN_USE"
        })
    ));
    let cleared = edit(
        &h,
        s,
        &linked,
        "reset",
        json!({"id":a,"supersededById":"","validity":"unverified"}),
    )
    .unwrap();
    assert_eq!(json!(cleared)["libraryItems"][0]["supersededById"], "");
}

fn catalog() -> Value {
    json!({"version":1,"sourceName":"本地目录","entries":[
    {"standardCode":"A","title":"标准","supersededByCode":"B"},
    {"standardCode":"B","title":"标准","supersededByCode":"C"},
    {"standardCode":"C","title":"标准","issuer":"发布单位","effectiveDate":"20240229","validity":"active"},
    {"standardCode":"D","title":"猜测为现行"}]})
}
fn preview(h: &Desktop, s: &str, st: &HubState, doc: Value) -> Result<Value> {
    Ok(json!(h.hub_standards_preview(
        s,
        from_value(
            json!({"spaceId":st.space_id,"expectedRevision":st.revision,"text":doc.to_string()})
        )
        .unwrap()
    )?))
}
fn scope(st: &HubState, item: &str) -> ImpactQuery {
    from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision,"itemId":item})).unwrap()
}
#[test]
fn catalog_applies_atomically_and_confirmation_only_replaces_selected_blocks() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h
        .hub_project_create(
            s,
            HubProjectCreateInput {
                name: "项目".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let project = &st.projects[0].id;
    let st = edit(
        &h,
        s,
        &st,
        "old",
        json!({"title":"已有","code":"A","projectIds":[project],"notes":"秘密"}),
    )
    .unwrap();
    let a = &st.library_items[0].id;
    let st=h.knowledge_upsert(s,from_value(json!({"title":"旧依据","blocks":[{"type":"paragraph","text":"一","id":"p1"},{"type":"paragraph","text":"二","id":"p2"}],"references":[{"kind":"library","targetId":a,"blockId":"p1"},{"kind":"library","targetId":a,"blockId":"p2"}]})).unwrap(),write_guard(&st,"page")).unwrap();
    let page = &st.knowledge_pages[0].id;
    let p = preview(&h, s, &st, catalog()).unwrap();
    assert!(!p.to_string().contains("秘密"));
    assert_eq!(p["createdCount"], 3);
    assert_eq!(p["updatedCount"], 1);
    assert_eq!(p["items"][0]["id"], *a);
    assert_eq!(p["items"][2]["effectiveDate"], "2024-02-29");
    assert_eq!(p["items"][3]["validity"], "unverified");
    assert_eq!(h.hub_state_read(s).unwrap().revision, st.revision);
    let apply = || {
        h.hub_standards_apply(
            s,
            from_value(json!({"previewId":p["previewId"]})).unwrap(),
            write_guard(&st, "apply"),
        )
    };
    let linked = apply().unwrap();
    assert_eq!(linked, apply().unwrap());
    let c = &linked.library_items[2].id;
    let impact = json!(h.hub_standard_impact(s, scope(&linked, a)).unwrap());
    assert_eq!(impact["targets"].as_array().unwrap().len(), 3);
    assert_eq!(impact["chain"], json!([a, linked.library_items[1].id, c]));
    assert_eq!(impact["latestId"], *c);
    let input = json!({"itemId":a,"replacementId":c,"targets":[{"kind":"project","projectId":project},{"kind":"knowledge","pageId":page,"blockId":"p2"}]});
    let replace = |id: &str| {
        h.hub_standard_replace(
            s,
            from_value(input.clone()).unwrap(),
            write_guard(&linked, id),
        )
    };
    let after = replace("replace").unwrap();
    assert_eq!(after, replace("replace").unwrap());
    assert!(matches!(
        replace("stale"),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    assert_eq!(after.library_items[0].notes, "秘密");
    assert!(after.library_items[0].project_ids.is_empty());
    assert_eq!(
        after.library_items[2].project_ids,
        std::slice::from_ref(project)
    );
    let k = &after.knowledge_pages[0];
    assert_eq!(k.references[0].target_id, *a);
    assert_eq!(k.references[1].target_id, *c);
    assert_eq!(k.versions.last().unwrap().references[1].target_id, *a);
    let ver = k.versions.last().unwrap().id.clone();
    let restored = h
        .knowledge_restore_version(s, page, &ver, write_guard(&after, "restore"))
        .unwrap();
    assert_eq!(restored.knowledge_pages[0].references[1].target_id, *a);
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let reminders = json!(h
        .hub_standard_reminders(
            s,
            from_value(json!({"spaceId":restored.space_id,"expectedRevision":restored.revision}))
                .unwrap()
        )
        .unwrap());
    assert_eq!(reminders["items"].as_array().unwrap().len(), 1);
    assert_eq!(reminders["items"][0]["itemId"], *a);
    assert_eq!(reminders["items"][0]["impactCount"], 2);
}

#[test]
fn preview_is_window_bound_and_preserves_private_local_notes_and_tags() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let st = edit(
        &h,
        s,
        &st,
        "old",
        json!({"title":"A","code":"A","notes":"本地备注","tags":["本地标签"]}),
    )
    .unwrap();
    let mut doc = catalog();
    for idx in [0, 1] {
        doc["entries"][idx]["notes"] = json!("目录注解");
        doc["entries"][idx]["tags"] = json!(["目录标签"]);
    }
    let p = preview(&h, s, &st, doc).unwrap();
    assert!(!p.to_string().contains("本地备注"));
    assert!(!p.to_string().contains("本地标签"));
    let apply = |host: &Desktop| {
        host.hub_standards_apply(
            s,
            from_value(json!({"previewId":p["previewId"]})).unwrap(),
            write_guard(&st, "apply"),
        )
    };
    h.lock()
        .unwrap()
        .windows
        .insert("peer".into(), Window::default());
    let peer = h.window("peer").unwrap();
    assert!(apply(&peer).is_err());
    let after = apply(&h).unwrap();
    assert_eq!(after.library_items[0].notes, "本地备注");
    assert_eq!(after.library_items[0].tags, ["本地标签"]);
    assert_eq!(after.library_items[1].notes, "目录注解");
    assert_eq!(p["items"][1]["tags"], json!(["目录标签"]));
    assert_eq!(p["items"][1]["notes"], json!("目录注解"));
    assert!(matches!(
        edit(&peer, s, &st, "old-window", json!({"title":"过时"})),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
}

#[test]
fn preview_rejects_ambiguous_codes_cycles_unknown_fields_and_overflow() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let mut cycle = catalog();
    cycle["entries"][2]["supersededByCode"] = json!("A");
    assert!(matches!(
        preview(&h, s, &st, cycle),
        Err(Error::Query {
            code: "REPLACEMENT_CYCLE"
        })
    ));
    let mut dup = catalog();
    dup["entries"][1]["standardCode"] = json!(" a ");
    assert!(matches!(
        preview(&h, s, &st, dup),
        Err(Error::Query { code: "AMBIGUOUS" })
    ));
    let mut path = catalog();
    path["entries"][1]["sourcePath"] = json!("/fake");
    assert!(preview(&h, s, &st, path).is_err());
    let mut too_big = catalog();
    too_big["sourceName"] = json!("a".repeat(1024 * 1024));
    assert!(matches!(
        preview(&h, s, &st, too_big),
        Err(Error::Query {
            code: "STANDARDS_LIMIT"
        })
    ));
    let mut too_many = catalog();
    too_many["entries"] = json!(vec![catalog()["entries"][0].clone(); 501]);
    assert!(matches!(
        preview(&h, s, &st, too_many),
        Err(Error::Query {
            code: "STANDARDS_LIMIT"
        })
    ));
    assert_eq!(h.hub_state_read(s).unwrap(), st);
}

#[test]
fn invalid_chain_or_swapped_identity_is_rejected_in_backups_and_exchange_packages() {
    let (home, out) = (tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let p = preview(&h, s, &st, catalog()).unwrap();
    let st = h
        .hub_standards_apply(
            s,
            from_value(json!({"previewId":p["previewId"]})).unwrap(),
            write_guard(&st, "publish"),
        )
        .unwrap();
    let original = h.hub_state_path(&st.space_id);
    let bytes = fs::read(&original).unwrap();
    let snap = h.hub_backup_create(s, None).unwrap();
    let backup = h.hub_backups_dir(&st.space_id).join(&snap.filename);
    h.hub_package_export_to(s, out.path(), &Default::default())
        .unwrap();
    let dir = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let manifest = dir.join("folderweave-package.json");
    for (path, local) in [(backup, true), (dir.join("data.json"), false)] {
        let original_doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let load = |next: &Value| {
            let data = serde_json::to_vec(next).unwrap();
            fs::write(&path, &data).unwrap();
            if local {
                h.hub_backup_restore(s, &snap.id)
            } else {
                let mut meta: HubPackageManifest =
                    serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
                meta.data_sha256 = weave_app::sha256_hex(&data);
                fs::write(&manifest, serde_json::to_vec(&meta).unwrap()).unwrap();
                h.hub_package_import_from(s, &dir, None).map(|r| r.state)
            }
        };
        for (key, value) in [
            ("supersededById", json!(st.library_items[0].id)),
            ("expiryDate", json!("2025-02-29")),
            ("validity", json!("arbitrary")),
            ("createdAt", json!(1)),
        ] {
            let mut next = original_doc.clone();
            let body = if local { &mut next["state"] } else { &mut next };
            body["libraryItems"][0][key] = value;
            body["libraryItems"][0]["updatedAt"] = json!(st.library_items[0].updated_at + 100);
            assert!(load(&next).is_err(), "{key} local={local}");
            assert_eq!(fs::read(&original).unwrap(), bytes);
        }
        fs::write(path, serde_json::to_vec(&original_doc).unwrap()).unwrap();
    }
    let restored = h.hub_backup_restore(s, &snap.id).unwrap();
    assert_eq!(restored.library_items, st.library_items);
}

#[test]
fn old_exchange_titles_do_not_reset_new_chain_but_explicit_clears_do() {
    let (home, out) = (tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let p = preview(&h, s, &st, catalog()).unwrap();
    let st = h
        .hub_standards_apply(
            s,
            from_value(json!({"previewId":p["previewId"]})).unwrap(),
            write_guard(&st, "publish"),
        )
        .unwrap();
    h.hub_package_export_to(s, out.path(), &Default::default())
        .unwrap();
    let dir = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let manifest = dir.join("folderweave-package.json");
    let path = dir.join("data.json");
    let mut doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let import = |doc: &Value| {
        let data = serde_json::to_vec(doc).unwrap();
        fs::write(&path, &data).unwrap();
        let mut meta: HubPackageManifest =
            serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
        meta.data_sha256 = weave_app::sha256_hex(&data);
        fs::write(&manifest, serde_json::to_vec(&meta).unwrap()).unwrap();
        h.hub_package_import_from(s, &dir, None).unwrap().state
    };
    for (i, row) in doc["libraryItems"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        row["title"] = json!("旧客户端的新标题");
        row["validity"] = json!("unverified");
        row["updatedAt"] = json!(st.library_items[i].updated_at + 10);
        for key in ["effectiveDate", "expiryDate", "supersededById"] {
            row.as_object_mut().unwrap().remove(key);
        }
    }
    let updated = import(&doc);
    assert_eq!(updated.library_items[0].title, "旧客户端的新标题");
    assert_eq!(
        updated.library_items[0].superseded_by_id,
        st.library_items[1].id
    );
    assert_eq!(updated.library_items[0].validity, "superseded");
    assert_eq!(updated.library_items[2].effective_date, "2024-02-29");
    for (i, row) in doc["libraryItems"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        row["updatedAt"] = json!(updated.library_items[i].updated_at + 10);
        for key in ["effectiveDate", "expiryDate", "supersededById"] {
            row[key] = json!("");
        }
    }
    let cleared = import(&doc);
    assert!(cleared.library_items[0].superseded_by_id.is_empty());
    assert!(cleared.library_items[2].effective_date.is_empty());
}

#[test]
fn calendar_day_boundaries_gate_the_final_revision_and_deduplicate_impacts() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h
        .hub_project_create(
            s,
            HubProjectCreateInput {
                name: "同名".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let mut doc = catalog();
    doc["entries"][2]["expiryDate"] = json!("2024-03-30");
    doc["entries"][3]["expiryDate"] = json!("2024-03-31");
    let p = preview(&h, s, &st, doc).unwrap();
    let mut st = h
        .hub_standards_apply(
            s,
            from_value(json!({"previewId":p["previewId"]})).unwrap(),
            write_guard(&st, "publish"),
        )
        .unwrap();
    let a = st.library_items[0].id.clone();
    let c = st.library_items[2].id.clone();
    st.library_items[0].project_ids = vec![st.projects[0].id.clone(); 2];
    st.library_items[0].expiry_date = "2024-02-20".into();
    assert_eq!(impact(&st, &a, "2024-02-28").unwrap().latest_id, None);
    assert_eq!(
        impact(&st, &a, "2024-02-29").unwrap().latest_id.as_ref(),
        Some(&c)
    );
    assert_eq!(impact(&st, &a, "2024-03-30").unwrap().latest_id, Some(c));
    assert_eq!(impact(&st, &a, "2024-03-31").unwrap().latest_id, None);
    let result = reminders(&st, "2024-02-29".into()).unwrap();
    assert_eq!(result.items.len(), 2);
    assert_eq!(result.items[0].reason, "superseded");
    assert_eq!(result.items[0].impact_count, 1);
    assert_eq!(result.items[1].days_until_expiry, Some(30));
    assert_eq!(result.items[1].reason, "expiring");
    let result = reminders(&st, "2024-03-31".into()).unwrap();
    assert_eq!(result.items[1].reason, "expired");
    assert_eq!(result.items[2].days_until_expiry, Some(0));
}

#[test]
fn removed_projects_and_trashed_pages_cannot_be_replaced_or_counted() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h
        .hub_project_create(
            s,
            HubProjectCreateInput {
                name: "项目".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let project = &st.projects[0].id;
    let st = edit(
        &h,
        s,
        &st,
        "old",
        json!({"title":"依据","code":"A","projectIds":[project]}),
    )
    .unwrap();
    let a = &st.library_items[0].id;
    let st=h.knowledge_upsert(s,from_value(json!({"title":"依据","blocks":[{"type":"paragraph","text":"内容","id":"p"}],"references":[{"kind":"library","targetId":a,"blockId":"p"}]})).unwrap(),write_guard(&st,"page")).unwrap();
    let page = &st.knowledge_pages[0].id;
    let p = preview(&h, s, &st, catalog()).unwrap();
    let st = h
        .hub_standards_apply(
            s,
            from_value(json!({"previewId":p["previewId"]})).unwrap(),
            write_guard(&st, "publish"),
        )
        .unwrap();
    let targets = h.hub_standard_impact(s, scope(&st, a)).unwrap().targets;
    assert_eq!(targets.len(), 2);
    let c = &st.library_items[2].id;
    let removed = h
        .project_remove(s, project, write_guard(&st, "remove"))
        .unwrap();
    let removed = h
        .knowledge_trash(s, page, false, write_guard(&removed, "trash"))
        .unwrap();
    assert!(h
        .hub_standard_impact(s, scope(&removed, a))
        .unwrap()
        .targets
        .is_empty());
    assert!(reminders(&removed, "2026-01-01".into())
        .unwrap()
        .items
        .is_empty());
    for target in targets {
        let input = from_value(json!({"itemId":a,"replacementId":c,"targets":[target]})).unwrap();
        assert!(h
            .hub_standard_replace(s, input, write_guard(&removed, "reject"))
            .is_err());
    }
    let restored = h
        .hub_project_restore(s, project, write_guard(&removed, "restore"))
        .unwrap();
    let restored = h
        .knowledge_trash(s, page, true, write_guard(&restored, "undo-trash"))
        .unwrap();
    assert_eq!(
        h.hub_standard_impact(s, scope(&restored, a))
            .unwrap()
            .targets
            .len(),
        2
    );
}

#[test]
fn old_unavailable_projects_survive_only_for_the_original_record() {
    let (home, out) = (tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h
        .hub_project_create(
            s,
            HubProjectCreateInput {
                name: "可用".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let active = &st.projects[0].id;
    let st = edit(
        &h,
        s,
        &st,
        "seed",
        json!({"title":"旧规范","code":"旧","projectIds":[active]}),
    )
    .unwrap();
    let id = &st.library_items[0].id;
    let mut old = h.load_hub_state_raw(&st.space_id).unwrap();
    old.library_items[0].project_ids.push("old-missing".into());
    old.library_items[0].date = "2026-01".into();
    old.library_items[0].validity = "superseded".into();
    h.persist_hub_state(&mut old).unwrap();
    let st = h.hub_state_read(s).unwrap();
    assert!(!json!(st).to_string().contains("old-missing"));
    let raw_ids = || {
        h.load_hub_state_raw(&st.space_id)
            .unwrap()
            .library_items
            .remove(0)
            .project_ids
    };
    let full=edit(&h,s,&st,"edit",json!({"id":id,"title":"新标题","projectIds":[active,"old-missing"],"date":"2026-01","validity":"superseded"})).unwrap();
    assert_eq!(
        full.library_items[0].project_ids,
        std::slice::from_ref(active)
    );
    assert_eq!(raw_ids(), old.library_items[0].project_ids);
    let partial = edit(&h, s, &full, "remove", json!({"id":id,"projectIds":[]})).unwrap();
    assert!(partial.library_items[0].project_ids.is_empty());
    assert_eq!(raw_ids(), ["old-missing"]);
    let copied = edit(&h, s, &partial, "omitted", json!({"id":id,"title":"再改"})).unwrap();
    assert!(copied.library_items[0].project_ids.is_empty());
    assert_eq!(raw_ids(), ["old-missing"]);
    assert!(h
        .hub_standard_impact(s, scope(&copied, id))
        .unwrap()
        .targets
        .is_empty());
    for input in [
        json!({"title":"另建","projectIds":["old-missing"]}),
        json!({"id":id,"projectIds":["other-missing"]}),
    ] {
        assert!(matches!(
            edit(&h, s, &copied, "forged", input),
            Err(Error::Query { code: "NOT_FOUND" })
        ));
    }
    let linked = edit(
        &h,
        s,
        &copied,
        "add",
        json!({"id":id,"projectIds":[active]}),
    )
    .unwrap();
    assert_eq!(linked.library_items[0].project_ids.len(), 1);
    assert_eq!(raw_ids().len(), 2);
    let snap = h.hub_backup_create(s, None).unwrap();
    let restored = h.hub_backup_restore(s, &snap.id).unwrap();
    assert_eq!(
        restored.library_items[0].project_ids,
        std::slice::from_ref(active)
    );
    assert_eq!(raw_ids().len(), 2);
    assert_eq!(
        h.hub_standard_impact(s, scope(&restored, id))
            .unwrap()
            .targets
            .len(),
        1
    );
    h.hub_package_export_to(s, out.path(), &Default::default())
        .unwrap();
    let dir = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let doc = fs::read_to_string(dir.join("data.json")).unwrap();
    assert!(!doc.contains("old-missing"));
    assert!(doc.contains(active));
}

mod identity;

#[test]
fn manual_dates_and_expiry_reminders_use_the_standard_calendar_starting_in_1900() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let st=edit(&h,s,&st,"old",json!({"title":"旧规范","date":"1900-01-01","effectiveDate":"1960-02-29","expiryDate":"1969-12-31","validity":"effective"})).unwrap();
    let id = &st.library_items[0].id;
    let dates = reminders(&st, "1970-01-01".into()).unwrap();
    assert_eq!(dates.items[0].days_until_expiry, Some(-1));
    assert_eq!(dates.items[0].reason, "expired");
    for input in [
        json!({"id":id,"date":"1899-12-31"}),
        json!({"id":id,"date":"1900-02-29"}),
        json!({"id":id,"date":"1961-01-01"}),
        json!({"id":id,"effectiveDate":"1959-02-29"}),
        json!({"id":id,"expiryDate":"1959-12-31"}),
    ] {
        assert!(edit(&h, s, &st, "invalid", input).is_err());
    }
}

#[test]
fn pre_epoch_catalog_dates_are_normalized_and_compared_in_g02() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let mut doc = catalog();
    doc["entries"][2]["publishedDate"] = json!("1960-01-01");
    doc["entries"][2]["effectiveDate"] = json!("1961-01-01");
    doc["entries"][2]["expiryDate"] = json!("19620228");
    let p = preview(&h, s, &st, doc.clone()).unwrap();
    assert_eq!(p["items"][2]["expiryDate"], "1962-02-28");
    doc["entries"][2]["publishedDate"] = json!("1961-01-02");
    assert!(preview(&h, s, &st, doc).is_err());
}
