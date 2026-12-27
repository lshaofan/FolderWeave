use super::*;

#[test]
fn outdated_or_wrong_window_and_occupied_output_never_publish_another_copy() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let out = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let page = h
        .selected(s, h.begin(s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let label = h.detach(s, &page.cursor, None).unwrap();
    let peer = h.window(&label).unwrap();
    let st = fixture(&h, s);
    let get = |q| from_value(json!({"previewId":preview(&h,s,q)["previewId"]})).unwrap();
    let old = get(query(&st, "all", &[]));
    let g = write_guard(&st, "share");
    assert!(peer.hub_canvas_share_check(s, &old, &g).is_err());
    let item = get(query(&st, "selection", &["card:plan"]));
    assert!(h.hub_canvas_share_check(s, &old, &g).is_err());
    let dest = out.path().join("保留.html");
    fs::write(&dest, b"occupied").unwrap();
    assert!(matches!(
        h.hub_canvas_share_export_to(s, &item, &g, &dest),
        Err(Error::Query {
            code: "TARGET_EXISTS"
        })
    ));
    assert_eq!(fs::read(&dest).unwrap(), b"occupied");
    assert!(h.hub_canvas_share_check(s, &item, &g).is_ok());
    peer.hub_project_touch(s, &st.projects[0].id).unwrap();
    assert!(h
        .hub_canvas_share_export_to(s, &item, &g, &out.path().join("晚到.html"))
        .is_err());
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 1);
    h.destroy_window(&label);
}
#[test]
fn shared_topic_aliases_cannot_release_an_internal_title_or_its_edges() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let mut st = fixture(&h, s);
    for alias in ["card:rootA", "topic:rootA"] {
        let mut meta = st.projects[0].canvas_meta.clone();
        meta.free_cards[0].id = "rootA".into();
        meta.links[0].from_key = "card:rootA".into();
        meta.node_styles.clear();
        meta.node_styles.insert(
            alias.into(),
            HubCanvasNodeMeta {
                visibility: Some(Visibility::Internal),
                ..Default::default()
            },
        );
        st = h
            .hub_project_canvas_meta_save(s, &st.projects[0].id, meta, write_guard(&st, alias))
            .unwrap();
        let result = preview(&h, s, query(&st, "all", &[])).to_string();
        for secret in ["计划管理", "资料复核", "校核后复查"] {
            assert!(!result.contains(secret))
        }
    }
}
#[test]
fn overlap_and_revocation_cannot_reveal_private_titles_or_follow_symlinks() {
    let home = tempdir().unwrap();
    let source = tempdir().unwrap();
    let output = tempdir().unwrap();
    let child = source.path().join("子目录");
    fs::create_dir(&child).unwrap();
    fs::write(child.join("子项哨兵.md"), b"sensitive").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(child.join("子项哨兵.md"), source.path().join("链接哨兵.md"))
        .unwrap();
    events::new_file(source.path().join("旁支.md"), b"body");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = fixture(&h, s);
    let p = &st.projects[0].id;
    let a = h
        .hub_project_link_folder_path(s, p, source.path(), None)
        .unwrap();
    let b = h.hub_project_link_folder_path(s, p, &child, None).unwrap();
    let outer = &a.projects[0].folders[0].id;
    let inner = &b.projects[0].folders[1].id;
    let mut meta = b.projects[0].canvas_meta.clone();
    meta.node_styles.insert(
        format!("{inner}::"),
        HubCanvasNodeMeta {
            visibility: Some(Visibility::Private),
            ..Default::default()
        },
    );
    let st = h
        .hub_project_canvas_meta_save(s, p, meta, write_guard(&b, "restricted"))
        .unwrap();
    let check = |st: &HubState| {
        let mut q = query(st, "all", &[]);
        q["visibleKeys"] = json!([
            format!("{inner}::子项哨兵.md"),
            format!("{outer}::子目录/子项哨兵.md"),
            format!("{outer}::旁支.md"),
            format!("{outer}::链接哨兵.md")
        ]);
        let pv = preview(&h, s, q);
        assert!(!pv.to_string().contains("子项哨兵"));
        assert!(!pv.to_string().contains("链接哨兵"));
        assert!(pv.to_string().contains("旁支.md"), "{pv}");
        pv
    };
    check(&st);
    let only_parent = h.hub_project_unlink_folder(s, p, inner).unwrap();
    let pv = check(&only_parent);
    let input = from_value(json!({"previewId":pv["previewId"]})).unwrap();
    h.hub_project_unlink_folder(s, p, outer).unwrap();
    assert!(h
        .hub_canvas_share_export_to(
            s,
            &input,
            &write_guard(&only_parent, "stale"),
            &output.path().join("stale.html")
        )
        .is_err());
    assert_eq!(fs::read_dir(output.path()).unwrap().count(), 0);
}
#[test]
fn only_the_current_verified_final_is_named_without_reading_its_content() {
    let home = tempdir().unwrap();
    let source = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = fixture(&h, s);
    let p = &st.projects[0].id;
    fs::write(source.path().join("一版.txt"), b"first").unwrap();
    events::new_file(source.path().join("二版.txt"), b"second");
    let st = h
        .hub_project_link_folder_path(s, p, source.path(), None)
        .unwrap();
    let folder = &st.projects[0].folders[0].id;
    let view = |st: &HubState| {
        json!(h.hub_versions_read(s,from_value(json!({"spaceId":st.space_id,"projectId":p,"expectedRevision":st.revision,"jobId":Uuid::new_v4()})).unwrap()).unwrap())
    };
    let versions = view(&st);
    let files = versions["files"].as_array().unwrap();
    let selected:Vec<_>=files.iter().map(|f|json!({"stableId":f["stableId"],"folderId":folder,"catalogRevision":f["catalogRevision"]})).collect();
    let members: Vec<_> = files.iter().map(|f| f["stableId"].clone()).collect();
    let grouped=h.hub_versions_edit(s,from_value(json!({"projectId":p,"action":{"op":"create","name":"方案","members":members},"selections":selected})).unwrap(),write_guard(&st,"group")).unwrap();
    let read = |st: &HubState| {
        let mut q = query(st, "all", &[]);
        q["visibleKeys"] = json!([format!("{folder}::一版.txt"), format!("{folder}::二版.txt")]);
        preview(&h, s, q).to_string()
    };
    assert!(!read(&grouped).contains("版.txt"));
    let group = &view(&grouped)["groups"][0]["id"];
    let approved=h.hub_versions_edit(s,from_value(json!({"projectId":p,"action":{"op":"setFinal","groupId":group,"recordId":members[1]},"selections":[selected[1]]})).unwrap(),write_guard(&grouped,"approve")).unwrap();
    let html = read(&approved);
    assert!(
        html.contains(files[1]["relPath"][0].as_str().unwrap()),
        "{html}"
    );
    assert!(!html.contains(files[0]["relPath"][0].as_str().unwrap()));
}

#[test]
fn hidden_progress_is_absent_from_nodes_connections_and_html() {
    let home = tempdir().unwrap();
    let out = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = fixture(&h, s);
    let p = &st.projects[0].id;
    let st = h
        .project_update(
            s,
            p,
            from_value(json!({"progressMode":"manual","progress":37})).unwrap(),
            write_guard(&st, "progress"),
        )
        .unwrap();
    let mut prefs = st.prefs;
    prefs.field_labels.insert(
        "progress".into(),
        HubFieldDisplay {
            label: "进度".into(),
            visibility: "hidden".into(),
        },
    );
    let st = h.hub_prefs_save(s, prefs).unwrap();
    assert_eq!(st.projects[0].progress, 37);
    let mut meta = st.projects[0].canvas_meta.clone();
    meta.free_cards[2].content = "已推进 37%".into();
    meta.links[0].label = "已推进 37 %".into();
    let st = h
        .hub_project_canvas_meta_save(s, p, meta, write_guard(&st, "hidden"))
        .unwrap();
    let pv = preview(&h, s, query(&st, "all", &[]));
    assert!(!pv.to_string().contains("已推进"));
    let path = out.path().join("分享.html");
    let input = from_value(json!({"previewId":pv["previewId"]})).unwrap();
    h.hub_canvas_share_export_to(s, &input, &write_guard(&st, "share"), &path)
        .unwrap();
    assert!(!fs::read_to_string(path).unwrap().contains("已推进"));
}

#[test]
fn pulled_topic_is_one_branch_for_both_keys_and_all_references() {
    let home = tempdir().unwrap();
    let source = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = fixture(&h, s);
    let p = &st.projects[0].id;
    fs::write(source.path().join("甲.txt"), b"a").unwrap();
    events::new_file(source.path().join("乙.txt"), b"b");
    let st = h
        .hub_project_link_folder_path(s, p, source.path(), None)
        .unwrap();
    let folder = &st.projects[0].folders[0].id;
    let reference = |id: &str, name: &str, parent: &str| {
        let t=h.hub_target_resolve(s,from_value(json!({"spaceId":st.space_id,"projectId":p,"folderId":folder,"expectedRevision":st.revision,"kind":"file","selector":{"by":"entry","relPath":[name]}})).unwrap()).unwrap();
        json!({"id":id,"kind":"reference","topicKey":parent,"reference":{"spaceId":st.space_id,"projectId":p,"folderId":folder,"kind":"file","stableId":t.stable_id,"catalogRevision":t.catalog_revision}})
    };
    let meta=from_value(json!({"topics":[{"id":"a","name":"会签"}],"freeCards":[{"id":"a","kind":"topic","title":"会签"},reference("old","甲.txt","topic:a"),reference("new","乙.txt","card:a")],"links":[{"id":"a1","fromKey":"card:a","toKey":"card:new","label":"新件说明"}]})).unwrap();
    let st = h
        .hub_project_canvas_meta_save(s, p, meta, write_guard(&st, "pull"))
        .unwrap();
    for key in ["topic:a", "card:a"] {
        let pv = preview(&h, s, query(&st, "branch", &[key]));
        assert_eq!(pv["nodes"].as_array().unwrap().len(), 3, "{pv}");
        assert_eq!(pv["nodes"][0]["sourceKey"], "topic:a");
        for i in 1..=2 {
            assert_eq!(pv["nodes"][i]["parentId"], pv["nodes"][0]["id"]);
        }
        assert_eq!(pv["links"][0]["fromId"], pv["nodes"][0]["id"]);
        let pv = preview(&h, s, query(&st, "selection", &[key]));
        assert_eq!(pv["nodes"].as_array().unwrap().len(), 1);
        let mut q = query(&st, "all", &[]);
        q["excludeKeys"] = json!([key]);
        assert_eq!(preview(&h, s, q)["canExport"], false);
    }
}

#[test]
fn pulled_directories_and_media_are_private_in_workspace_exchange() {
    let home = tempdir().unwrap();
    let source = tempdir().unwrap();
    let out = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = fixture(&h, s);
    let p = &st.projects[0].id;
    let child = source.path().join("封存哨兵");
    fs::create_dir(&child).unwrap();
    fs::write(child.join("照片哨兵.png"), b"image").unwrap();
    events::new_file(child.join("视频哨兵.mp4"), b"video");
    let st = h
        .hub_project_link_folder_path(s, p, source.path(), None)
        .unwrap();
    let folder = &st.projects[0].folders[0].id;
    let meta=from_value(json!({"freeCards":[
        {"id":"a","kind":"pulled","title":"封存哨兵","content":"封存哨兵","refFolderId":folder,"refRelPath":["封存哨兵"]},
        {"id":"b","kind":"image","title":"照片哨兵","content":"封存哨兵 / 照片哨兵.png","refFolderId":folder,"refRelPath":["封存哨兵","照片哨兵.png"]},
        {"id":"c","kind":"video","title":"视频哨兵","content":"封存哨兵 / 视频哨兵.mp4","refFolderId":folder,"refRelPath":["封存哨兵","视频哨兵.mp4"]}
    ]})).unwrap();
    let st = h
        .hub_project_canvas_meta_save(s, p, meta, write_guard(&st, "pull"))
        .unwrap();
    let mut meta = st.projects[0].canvas_meta.clone();
    meta.node_styles.insert(
        format!("{folder}::封存哨兵"),
        HubCanvasNodeMeta {
            visibility: Some(Visibility::Private),
            ..Default::default()
        },
    );
    h.hub_project_canvas_meta_save(s, p, meta, write_guard(&st, "restrict"))
        .unwrap();
    h.hub_package_export_to(s, out.path(), &HubPackageExportOptions::default())
        .unwrap();
    let package = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let text = fs::read_to_string(package.join("data.json")).unwrap();
    for secret in ["封存哨兵", "照片哨兵", "视频哨兵"] {
        assert!(!text.contains(secret), "{secret}")
    }
    assert_eq!(
        h.hub_state_read(s).unwrap().projects[0]
            .canvas_meta
            .free_cards
            .len(),
        3
    );
}

fn restricted_source(h: &Desktop, s: &str, source: &Path) -> HubState {
    let st = fixture(h, s);
    let p = &st.projects[0].id;
    let child = source.join("封存哨兵");
    fs::create_dir(&child).unwrap();
    events::new_file(child.join("照片哨兵.png"), b"private bytes");
    let st = h.hub_project_link_folder_path(s, p, source, None).unwrap();
    let f = &st.projects[0].folders[0].id;
    let t=h.hub_target_resolve(s,from_value(json!({"spaceId":st.space_id,"projectId":p,"folderId":f,"expectedRevision":st.revision,"kind":"folder","selector":{"by":"entry","relPath":["封存哨兵"]}})).unwrap()).unwrap();
    let target = format!("target:{}", t.stable_id);
    let child = format!("{f}::封存哨兵/照片哨兵.png");
    let meta=from_value(json!({
        "topics":[{"id":"safe","name":"流程","itemKeys":[child]}],
        "nodeStyles":{(&child):{"pinned":true},(&target):{"visibility":"private","target":{"spaceId":st.space_id,"projectId":p,"folderId":f,"kind":"folder","stableId":t.stable_id,"catalogRevision":t.catalog_revision}}}
    })).unwrap();
    let st = h
        .hub_project_canvas_meta_save(s, p, meta, write_guard(&st, "restrict"))
        .unwrap();
    let mut raw = h.load_hub_state_raw(&st.space_id).unwrap();
    raw.projects[0].canvas_meta.links.push(
        from_value(json!({"id":"old","fromKey":"topic:safe","toKey":child,"label":"旧连线哨兵"}))
            .unwrap(),
    );
    h.persist_hub_state(&mut raw).unwrap();
    raw
}

#[test]
fn outbound_restricted_parent_excludes_legacy_paths_from_package() {
    let (home, source, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = restricted_source(&h, s, source.path());
    h.hub_package_export_to(s, out.path(), &Default::default())
        .unwrap();
    let dir = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let text = fs::read_to_string(dir.join("data.json")).unwrap();
    for secret in ["封存哨兵", "照片哨兵", "旧连线哨兵"] {
        assert!(!text.contains(secret), "{secret}")
    }
    assert!(text.contains("流程"));
    let before = fs::read(dir.join("data.json")).unwrap();
    for dest in [dir.as_path(), out.path()] {
        assert!(matches!(
            h.hub_package_export_to(s, dest, &Default::default()),
            Err(Error::Query {
                code: "PACKAGE_VISIBILITY_CONFLICT"
            })
        ));
    }
    assert_eq!(before, fs::read(dir.join("data.json")).unwrap());
    assert_eq!(
        st.projects[0].canvas_meta,
        h.hub_state_read(s).unwrap().projects[0].canvas_meta
    );
}

#[test]
fn outbound_restricted_tree_is_never_copied_into_package() {
    let (home, source, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    restricted_source(&h, s, source.path());
    let options = HubPackageExportOptions {
        include_project_folders: true,
        ..Default::default()
    };
    assert!(matches!(
        h.hub_package_export_to(s, out.path(), &options),
        Err(Error::Query {
            code: "PACKAGE_VISIBILITY_CONFLICT"
        })
    ));
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 0);
}

#[test]
fn outbound_private_topic_legacy_paths_veto_public_references_and_direct_selections() {
    let (home, source) = (tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = fixture(&h, s);
    let p = &st.projects[0].id;
    events::new_file(source.path().join("青岚哨兵.txt"), b"private");
    events::new_file(source.path().join("旁支.txt"), b"other");
    let st = h
        .hub_project_link_folder_path(s, p, source.path(), None)
        .unwrap();
    let f = &st.projects[0].folders[0].id;
    let key = format!("{f}::青岚哨兵.txt");
    let t=h.hub_target_resolve(s,from_value(json!({"spaceId":st.space_id,"projectId":p,"folderId":f,"expectedRevision":st.revision,"kind":"file","selector":{"by":"entry","relPath":["青岚哨兵.txt"]}})).unwrap()).unwrap();
    let meta=from_value(json!({"topics":[{"id":"a","name":"受限","itemKeys":[key]},{"id":"b","name":"流程"}],"freeCards":[{"id":"r","kind":"reference","topicKey":"topic:b","reference":{"spaceId":st.space_id,"projectId":p,"folderId":f,"kind":"file","stableId":t.stable_id,"catalogRevision":t.catalog_revision}}],"nodeStyles":{"topic:a":{"visibility":"private"}}})).unwrap();
    let st = h
        .hub_project_canvas_meta_save(s, p, meta, write_guard(&st, "restrict"))
        .unwrap();
    for (scope, keys) in [
        ("all", vec![]),
        ("branch", vec!["topic:b"]),
        ("selection", vec![key.as_str()]),
    ] {
        let mut q = query(&st, scope, &keys);
        q["visibleKeys"] = json!([key, format!("{f}::旁支.txt")]);
        let result = preview(&h, s, q).to_string();
        assert!(!result.contains("青岚哨兵"), "{result}");
        assert_eq!(result.contains("旁支.txt"), scope == "all");
    }
}

#[test]
fn outbound_private_text_allows_folder_selection_but_never_overwrites_an_old_package() {
    let (home, source, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = fixture(&h, s);
    events::new_file(source.path().join("公开说明.txt"), b"public");
    h.hub_project_link_folder_path(s, &st.projects[0].id, source.path(), None)
        .unwrap();
    let options = HubPackageExportOptions {
        include_project_folders: true,
        ..Default::default()
    };
    assert_eq!(
        h.hub_package_export_to(s, out.path(), &options)
            .unwrap()
            .bundled_project_files,
        1
    );
    let dir = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let original = fs::read(dir.join("data.json")).unwrap();
    assert!(matches!(
        h.hub_package_export_to(s, &dir, &options),
        Err(Error::Query {
            code: "PACKAGE_ALREADY_EXISTS"
        })
    ));
    let next = h.hub_package_export_to(s, out.path(), &options).unwrap();
    assert_eq!(next.bundled_project_files, 1);
    assert!(!next.incremental);
    assert_eq!(fs::read(dir.join("data.json")).unwrap(), original);
    let body = fs::read_to_string(dir.join("data.json")).unwrap();
    assert!(!body.contains("后代哨兵"));
}

#[test]
fn outbound_legacy_library_rechecks_file_scope_and_preserves_local_attachment_on_merge() {
    let (home, source, other) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = restricted_source(&h, s, source.path());
    let name = "照片哨兵.png";
    let restricted = source.path().join("封存哨兵").join(name);
    let other_file = other.path().join(name);
    fs::write(&other_file, b"other directory").unwrap();
    let allowed_dir = source.path().join("旁支");
    fs::create_dir(&allowed_dir).unwrap();
    let allowed = allowed_dir.join(name);
    events::new_file(&allowed, b"same project sibling");
    let attach = |title: &str, path: &Path, mode: &str| {
        let st = h
            .hub_library_item_upsert(
                s,
                HubLibraryItemUpsertInput {
                    title: Some(title.into()),
                    type_id: Some("type-standards".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        let id = &st
            .library_items
            .iter()
            .find(|i| i.title == title)
            .unwrap()
            .id;
        h.hub_library_attach_file_path(s, id, path, Some(mode))
            .unwrap();
        id.clone()
    };
    let private = attach("甲", &restricted, "reference");
    let sibling = attach("乙", &allowed, "reference");
    let elsewhere = attach("丙", &other_file, "reference");
    let managed = attach("丁", &restricted, "managed_copy");
    let missing = attach("戊", &other_file, "reference");
    let mut paths = h.all_private_paths(&st.space_id).unwrap();
    paths.remove(&format!("lib:{missing}"));
    h.save_private_paths(&st.space_id, &paths).unwrap();
    for include in [false, true] {
        let out = tempdir().unwrap();
        let result = h
            .hub_package_export_to(
                s,
                out.path(),
                &HubPackageExportOptions {
                    include_library_files: include,
                    ..Default::default()
                },
            )
            .unwrap();
        let dir = fs::read_dir(out.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let file = dir.join("data.json");
        let mut doc: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        let data = doc["libraryItems"].as_array_mut().unwrap();
        let filename = |id: &str| dir.join("library-files").join(id).join(name);
        for id in [&private, &missing] {
            let row = data.iter_mut().find(|item| item["id"] == *id).unwrap();
            assert!(row["attachedFileName"].is_null(), "{row}");
            assert!(!filename(id).exists());
            row["updatedAt"] = json!(now_ms() + 10_000);
            row["title"] = json!("外部修改");
            row["storageMode"] = json!("managed_copy");
        }
        for (id, bytes) in [
            (&sibling, b"same project sibling".as_slice()),
            (&elsewhere, b"other directory"),
            (&managed, b"private bytes"),
        ] {
            assert_eq!(
                data.iter().find(|item| item["id"] == *id).unwrap()["attachedFileName"],
                name
            );
            assert_eq!(filename(id).exists(), include);
            if include {
                assert_eq!(fs::read(filename(id)).unwrap(), bytes);
            }
        }
        assert_eq!(result.bundled_library_files, if include { 3 } else { 0 });
        if include {
            let bytes = serde_json::to_vec(&doc).unwrap();
            let manifest = dir.join("folderweave-package.json");
            let mut record: HubPackageManifest =
                serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
            record.data_sha256 = weave_app::sha256_hex(&bytes);
            fs::write(file, bytes).unwrap();
            fs::write(manifest, serde_json::to_vec(&record).unwrap()).unwrap();
            h.hub_package_import_from(s, &dir, None).unwrap();
            let imported = h.hub_state_read(s).unwrap();
            let item = imported
                .library_items
                .iter()
                .find(|i| i.id == private)
                .unwrap();
            assert_eq!(item.title, "外部修改");
            assert_eq!(item.attached_file_name.as_deref(), Some(name));
            assert_eq!(item.storage_mode, "reference");
            assert_eq!(
                h.load_private_paths(&st.space_id).unwrap()[&format!("lib:{private}")],
                restricted
            );
            assert_eq!(fs::read(&restricted).unwrap(), b"private bytes");
        }
    }
}

#[test]
fn narrow_scope_recovers_from_oversized_cards_edges_and_rendered_keys() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = fixture(&h, s);
    let p = &st.projects[0].id;
    let cards: Vec<_> = (0..2001)
        .map(|i| json!({"kind":"topic","id":format!("n{i}"),"title":format!("节点{i}")}))
        .collect();
    let links:Vec<_>=(0..4001).map(|i|json!({"id":format!("l{i}"),"fromKey":"card:n1","toKey":"card:n2","label":"另一分支"})).collect();
    let meta = from_value(
        json!({"freeCards":cards,"links":links,"nodeStyles":{"card:n3":{"visibility":"private"}}}),
    )
    .unwrap();
    let st = h
        .hub_project_canvas_meta_save(s, p, meta, write_guard(&st, "large"))
        .unwrap();
    let too_large = |q: Value| {
        assert!(matches!(
            h.hub_canvas_share_preview(s, from_value(q).unwrap()),
            Err(Error::Query {
                code: "REPORT_TOO_LARGE"
            })
        ))
    };
    too_large(query(&st, "all", &[]));
    too_large(query(&st, "selection", &["card:n1", "card:n2"]));
    let visible: Vec<_> = (0..2090)
        .map(|i| format!("root{}::文件{i}.txt", i / 190))
        .collect();
    for mode in ["selection", "branch"] {
        let mut q = query(&st, mode, &["card:n0"]);
        for keys in [json!([]), json!(visible)] {
            q["visibleKeys"] = keys;
            let pv = preview(&h, s, q.clone());
            assert_eq!(pv["nodes"].as_array().unwrap().len(), 1);
            assert_eq!(pv["nodes"][0]["title"], "节点0");
            assert_eq!(pv["links"], json!([]));
        }
        q["keys"] = json!(["card:n3"]);
        assert_eq!(preview(&h, s, q)["canExport"], false);
    }
}

#[test]
fn outbound_legacy_library_reference_to_a_restricted_topic_cannot_be_bundled() {
    for legacy in [false, true] {
        let (home, source, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let st = fixture(&h, s);
        let p = &st.projects[0].id;
        let path = source.path().join("青岚哨兵.md");
        events::new_file(&path, b"private");
        let st = h
            .hub_project_link_folder_path(s, p, source.path(), None)
            .unwrap();
        let f = &st.projects[0].folders[0].id;
        let t=h.hub_target_resolve(s,from_value(json!({"spaceId":st.space_id,"projectId":p,"folderId":f,"expectedRevision":st.revision,"kind":"file","selector":{"by":"entry","relPath":["青岚哨兵.md"]}})).unwrap()).unwrap();
        let meta = if legacy {
            from_value(json!({"topics":[{"id":"a","name":"全部","itemKeys":[format!("target:{}",t.stable_id)]}],"nodeStyles":{"topic:a":{"visibility":"private"}}})).unwrap()
        } else {
            from_value(json!({"topics":[{"id":"a","name":"全部"}],"freeCards":[{"id":"r","kind":"reference","topicKey":"topic:a","reference":{"spaceId":st.space_id,"projectId":p,"folderId":f,"kind":"file","stableId":t.stable_id,"catalogRevision":t.catalog_revision}}],"nodeStyles":{"topic:a":{"visibility":"internal"}}})).unwrap()
        };
        h.hub_project_canvas_meta_save(s, p, meta, write_guard(&st, "restrict"))
            .unwrap();
        let st = h
            .hub_library_item_upsert(
                s,
                HubLibraryItemUpsertInput {
                    title: Some("条目".into()),
                    type_id: Some("type-standards".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        h.hub_library_attach_file_path(s, &st.library_items[0].id, &path, Some("reference"))
            .unwrap();
        let result = h
            .hub_package_export_to(s, out.path(), &Default::default())
            .unwrap();
        assert_eq!(result.bundled_library_files, 0);
        let dir = fs::read_dir(out.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert!(!fs::read_to_string(dir.join("data.json"))
            .unwrap()
            .contains("青岚哨兵"));
    }
}
