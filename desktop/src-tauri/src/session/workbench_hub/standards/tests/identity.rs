use super::*;

fn export(h: &Desktop, s: &str, out: &Path) -> PathBuf {
    h.hub_package_export_to(s, out, &Default::default())
        .unwrap();
    fs::read_dir(out).unwrap().next().unwrap().unwrap().path()
}

fn rewrite(path: &Path, modify: impl FnOnce(&mut Value)) {
    let target = path.join("data.json");
    let manifest = path.join("folderweave-package.json");
    let mut doc: Value = serde_json::from_slice(&fs::read(&target).unwrap()).unwrap();
    modify(&mut doc);
    let data = serde_json::to_vec(&doc).unwrap();
    fs::write(target, &data).unwrap();
    let mut meta: HubPackageManifest =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    meta.data_sha256 = weave_app::sha256_hex(&data);
    fs::write(manifest, serde_json::to_vec(&meta).unwrap()).unwrap();
}

fn with_project(h: &Desktop, s: &str) -> HubState {
    let state = h
        .hub_project_create(
            s,
            HubProjectCreateInput {
                name: "甲".into(),
                ..Default::default()
            },
        )
        .unwrap();
    edit(
        h,
        s,
        &state,
        "a",
        json!({"title":"原规范","code":"A","projectIds":[state.projects[0].id]}),
    )
    .unwrap()
}

#[test]
fn existing_successor_in_one_block_does_not_duplicate_or_abort_other_choices() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = with_project(&h, s);
    let p = preview(&h, s, &st, catalog()).unwrap();
    let st = h
        .hub_standards_apply(
            s,
            from_value(json!({"previewId":p["previewId"]})).unwrap(),
            write_guard(&st, "publish"),
        )
        .unwrap();
    let a = &st.library_items[0].id;
    let c = &st.library_items[2].id;
    let st=h.knowledge_upsert(s,from_value(json!({"title":"依据","blocks":[{"type":"paragraph","text":"一","id":"p1"},{"type":"paragraph","text":"二","id":"p2"}],"references":[{"kind":"library","targetId":a,"blockId":"p1"},{"kind":"library","targetId":c,"blockId":"p1"},{"kind":"library","targetId":a,"blockId":"p2"}]})).unwrap(),write_guard(&st,"page")).unwrap();
    let input = json!({"itemId":a,"replacementId":c,"targets":[{"kind":"project","projectId":st.projects[0].id},{"kind":"knowledge","pageId":st.knowledge_pages[0].id,"blockId":"p1"}]});
    let after = h
        .hub_standard_replace(s, from_value(input).unwrap(), write_guard(&st, "replace"))
        .unwrap();
    let page = &after.knowledge_pages[0];
    assert_eq!(page.references.len(), 2);
    assert_eq!(page.references[0].target_id, *c);
    assert_eq!(page.references[1], st.knowledge_pages[0].references[2]);
    assert_eq!(page.versions.last().unwrap().references.len(), 3);
    assert_eq!(
        after.library_items[2].project_ids,
        st.library_items[0].project_ids
    );
}

#[test]
fn reimport_cannot_retarget_live_or_historical_knowledge_after_deletion() {
    for legacy in [false, true] {
        let (home, out) = (tempdir().unwrap(), tempdir().unwrap());
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let st = with_project(&h, s);
        let a = &st.library_items[0].id;
        let st=h.knowledge_upsert(s,from_value(json!({"title":"依据","blocks":[{"type":"paragraph","text":"一","id":"p"}],"references":[{"kind":"library","targetId":a,"blockId":"p"}],"saveVersion":true})).unwrap(),write_guard(&st,"page")).unwrap();
        let st = if legacy {
            h.knowledge_upsert(
                s,
                from_value(json!({"id":st.knowledge_pages[0].id,"references":[]})).unwrap(),
                write_guard(&st, "unlink"),
            )
            .unwrap()
        } else {
            st
        };
        let snap = h.hub_backup_create(s, None).unwrap();
        let dir = export(&h, s, out.path());
        rewrite(&dir, |v| {
            v["libraryItems"][0]["createdAt"] = json!(1);
            v["libraryItems"][0]["title"] = json!("无关新资料");
        });
        h.library_item_delete(s, a, write_guard(&st, "delete"))
            .unwrap();
        if legacy {
            let mut old = h.load_hub_state_raw(&st.space_id).unwrap();
            old.activities.clear();
            h.persist_hub_state(&mut old).unwrap();
        }
        drop(h);
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let raw = h.hub_state_path(&st.space_id);
        let before = fs::read(&raw).unwrap();
        assert!(
            h.hub_package_import_from(s, &dir, None).is_err(),
            "legacy={legacy}"
        );
        assert_eq!(before, fs::read(&raw).unwrap());
        if !legacy {
            let restored = h.hub_backup_restore(s, &snap.id).unwrap();
            assert_eq!(
                restored.knowledge_pages[0].references[0].available,
                Some(true)
            );
        }
    }
}

#[test]
fn package_does_not_remove_associations_to_unrepresented_active_projects() {
    let (home, out) = (tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = with_project(&h, s);
    let dir = export(&h, s, out.path());
    rewrite(&dir, |doc| {
        doc["projects"] = json!([]);
        doc["libraryItems"][0]["projectIds"] = json!([]);
        doc["libraryItems"][0]["updatedAt"] = json!(st.library_items[0].updated_at + 10);
        doc["libraryItems"][0]["title"] = json!("新标题");
    });
    let updated = h.hub_package_import_from(s, &dir, None).unwrap().state;
    assert_eq!(updated.library_items[0].title, "新标题");
    assert_eq!(
        updated.library_items[0].project_ids,
        st.library_items[0].project_ids
    );
}

#[test]
fn package_project_cannot_claim_unresolved_links_or_replace_an_existing_identity() {
    for orphan in [false, true] {
        let (home, out) = (tempdir().unwrap(), tempdir().unwrap());
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let st = with_project(&h, s);
        let dir = export(&h, s, out.path());
        let mut raw = h.load_hub_state_raw(&st.space_id).unwrap();
        raw.library_items[0].project_ids.push("unresolved".into());
        h.persist_hub_state(&mut raw).unwrap();
        rewrite(&dir, |doc| {
            doc["libraryItems"] = json!([]);
            if orphan {
                doc["projects"][0]["id"] = json!("unresolved");
            }
            doc["projects"][0]["createdAt"] = json!(1);
            doc["projects"][0]["updatedAt"] = json!(st.projects[0].updated_at + 100);
        });
        assert!(
            h.hub_package_import_from(s, &dir, None).is_err(),
            "orphan={orphan}"
        );
        assert_eq!(raw, h.load_hub_state_raw(&st.space_id).unwrap());
    }
}

#[test]
fn private_project_restore_can_resume_its_own_known_knowledge_links() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = with_project(&h, s);
    let project = &st.projects[0].id;
    let st=h.knowledge_upsert(s,from_value(json!({"title":"项目说明","blocks":[{"type":"paragraph","text":"甲","id":"p"}],"references":[{"kind":"project","targetId":project,"blockId":"p"}]})).unwrap(),write_guard(&st,"page")).unwrap();
    let removed = h
        .project_remove(s, project, write_guard(&st, "remove"))
        .unwrap();
    assert_eq!(
        removed.knowledge_pages[0].references[0].available,
        Some(false)
    );
    let restored = h
        .hub_project_restore(s, project, write_guard(&removed, "restore"))
        .unwrap();
    assert_eq!(
        restored.knowledge_pages[0].references[0].available,
        Some(true)
    );
}
