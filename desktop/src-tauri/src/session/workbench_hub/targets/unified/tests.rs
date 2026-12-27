use super::super::super::tests::write_guard;
use super::*;
use crate::session::workbench_hub::tests::events;
use serde_json::{from_value, json, Value};
use tempfile::tempdir;
fn query(state: &HubState, expression: &str) -> Value {
    json!({"spaceId":state.space_id,"expectedRevision":state.revision,"jobId":Uuid::new_v4(),"expression":expression})
}
fn run(host: &Desktop, s: &str, q: Value) -> Result<Value> {
    host.hub_search(s, from_value(q).unwrap(), Arc::new(|| {}))
        .map(|v| json!(v))
}
fn resolve(host: &Desktop, s: &str, v: &Value, i: usize) -> Result<Value> {
    host.hub_search_resolve(
        s,
        v["jobId"].as_str().unwrap(),
        v["generation"].as_str().unwrap(),
        v["hits"][i]["hitId"].as_str().unwrap(),
    )
    .map(|x| json!(x))
}

#[test]
fn same_title_knowledge_uses_exact_ids_body_not_history_and_rejects_expired_results() {
    let home = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    for body in ["校对意见甲", "校对意见乙"] {
        host.hub_knowledge_upsert(
            s,
            from_value(json!({"title":"竣工记录","content":body})).unwrap(),
        )
        .unwrap();
    }
    let state = host.hub_state_read(s).unwrap();
    let v = run(&host, s, query(&state, "jungongjilu")).unwrap();
    assert_eq!(v["total"], 2);
    let a = resolve(&host, s, &v, 0).unwrap();
    let b = resolve(&host, s, &v, 1).unwrap();
    assert_ne!(a["id"], b["id"]);
    assert_eq!(a["kind"], "knowledge");
    assert_eq!(a["title"], "竣工记录");
    assert!(a["folderId"].is_null());
    let v2 = run(&host, s, query(&state, "校对意见 !乙")).unwrap();
    assert_eq!(v2["total"], 1);
    assert_eq!(
        v2["hits"][0]["id"],
        state
            .knowledge_pages
            .iter()
            .find(|p| p.content.ends_with('甲'))
            .unwrap()
            .id
    );
    assert!(resolve(&host, s, &v, 0).is_err());
    host.hub_note_upsert(
        s,
        from_value(json!({"content":"独立便签"})).unwrap(),
        write_guard(&state, "note"),
    )
    .unwrap();
    assert!(resolve(&host, s, &v2, 0).is_err());
    assert!(run(&host, s, query(&state, "记录")).is_err());
    let switched = host.change(|store| store.create(s, "第二空间")).unwrap();
    assert!(resolve(&host, s, &v2, 0).is_err());
    assert_eq!(
        run(
            &host,
            &switched.session,
            query(&host.hub_state_read(&switched.session).unwrap(), "记录")
        )
        .unwrap()["total"],
        0
    );
}

#[test]
fn jobs_cancel_invalid_syntax_and_private_fields_never_reach_results() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let state = h.hub_state_read(s).unwrap();
    let body = json!({"name":"陈工","org":"事务所","phone":"13800001234","email":"private@example.invalid","wechat":"wechathidden","customFields":{"身份":"secrethidden"}});
    let state = h
        .hub_contact_upsert(s, from_value(body).unwrap(), write_guard(&state, "contact"))
        .unwrap();
    let q = query(&state, "陈工");
    let view = run(&h, s, q).unwrap();
    assert_eq!(view["hits"][0]["kind"], "contact");
    assert!(h
        .hub_search_cancel(s, view["jobId"].as_str().unwrap())
        .unwrap());
    assert!(resolve(&h, s, &view, 0).is_err());
    for content in [
        "13800001234",
        "private@example.invalid",
        "wechathidden",
        "secrethidden",
    ] {
        assert_eq!(run(&h, s, query(&state, content)).unwrap()["total"], 0);
        assert!(!view.to_string().contains(content));
    }
    assert!(matches!(
        run(&h, s, query(&state, "size:太大")),
        Err(Error::Query {
            code: "INVALID_QUERY"
        })
    ));
    let q = query(&state, "陈工");
    h.hub_search_cancel(s, q["jobId"].as_str().unwrap())
        .unwrap();
    assert!(run(&h, s, q).is_err());
}

#[test]
fn unopened_files_use_real_catalog_filters_and_exact_revalidated_routes() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let outside = tempdir().unwrap();
    for name in ["甲", "乙", "隐藏"] {
        fs::create_dir(root.path().join(name)).unwrap();
        fs::write(root.path().join(name).join("竣工报告.txt"), "纯正文口令").unwrap();
    }
    fs::write(root.path().join(".gitignore"), "隐藏/\n").unwrap();
    fs::write(root.path().join(".私有.txt"), "忽略").unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = super::super::tests::link(&h, s, root.path());
    let state = h.hub_state_read(s).unwrap();
    let v = run(
        &h,
        s,
        query(
            &state,
            "type:file project:合成项目 ext:txt size:>1B 竣工 !旧版",
        ),
    )
    .unwrap();
    assert_eq!(v["total"], 2, "{v}");
    let a = resolve(&h, s, &v, 0).unwrap();
    let b = resolve(&h, s, &v, 1).unwrap();
    assert_eq!(a["folderId"], q.folder_id);
    assert_ne!(a["relPath"], b["relPath"]);
    assert_ne!(a["id"], b["id"]);
    assert!(
        !v.to_string().contains("隐藏") && !v.to_string().contains(root.path().to_str().unwrap())
    );
    let old = root
        .path()
        .join(a["relPath"][0].as_str().unwrap())
        .join("竣工报告.txt");
    fs::rename(&old, outside.path().join("旧件")).unwrap();
    fs::write(old, "纯正文口令").unwrap();
    assert!(resolve(&h, s, &v, 0).is_err());
    for term in ["纯正文口令", ".私有.txt", "隐藏/竣工报告"] {
        assert_eq!(run(&h, s, query(&state, term)).unwrap()["total"], 0);
    }
    let v = run(&h, s, query(&state, "竣工")).unwrap();
    let revoked = h
        .hub_project_unlink_folder(s, &q.project_id, &q.folder_id)
        .unwrap();
    assert!(resolve(&h, s, &v, 0).is_err());
    assert_eq!(run(&h, s, query(&revoked, "竣工")).unwrap()["total"], 0);
}

#[test]
fn body_results_use_only_authorized_already_indexed_text_in_this_window() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    fs::write(root.path().join("材料.txt"), "绝密合成正文").unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let tab = h
        .selected(s, h.begin(s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    super::super::tests::link(&h, s, root.path());
    let state = h.hub_state_read(s).unwrap();
    let text = || run(&h, s, query(&state, "合成正文")).unwrap();
    let allow = |types: Value| {
        h.search_control(s,from_value(json!({"revision":h.search_settings(s).unwrap().revision,"action":"text","cursor":tab.cursor,"scope":"root","types":types})).unwrap()).unwrap()
    };
    assert_eq!(text()["total"], 0);
    allow(json!(["txt"]));
    assert_eq!(text()["total"], 0);
    assert_eq!(h.search_read(s, "build", "合成正文").unwrap().total, 1);
    let v = text();
    assert_eq!(v["hits"][0]["source"], "body");
    assert!(resolve(&h, s, &v, 0).is_ok());
    allow(json!([]));
    assert!(resolve(&h, s, &v, 0).is_err());
    assert_eq!(text()["total"], 0);
}

#[test]
fn cross_root_version_is_one_real_group_not_a_proposal_and_needs_visible_evidence() {
    let home = tempdir().unwrap();
    let left = tempdir().unwrap();
    let right = tempdir().unwrap();
    fs::write(left.path().join("合同 V1.pdf"), "样本一").unwrap();
    fs::write(right.path().join("合同 V2.dwg"), "样本二").unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = super::super::tests::link(&h, s, left.path());
    let p = &q.project_id;
    let before = h
        .hub_project_link_folder_path(s, p, right.path(), None)
        .unwrap();
    let preview=json!(h.hub_versions_read(s,from_value(json!({"spaceId":q.space_id,"expectedRevision":before.revision,"projectId":p,"jobId":Uuid::new_v4()})).unwrap()).unwrap());
    let files = preview["files"].as_array().unwrap();
    let selections=files.iter().map(|f|json!({"stableId":f["stableId"],"folderId":f["folderId"],"catalogRevision":f["catalogRevision"]})).collect::<Vec<_>>();
    let input = json!({"projectId":p,"action":{"op":"create","name":"真实归档版本","members":[files[0]["stableId"],files[1]["stableId"]]},"selections":selections});
    let made = h
        .hub_versions_edit(
            s,
            from_value(input).unwrap(),
            write_guard(&before, "create"),
        )
        .unwrap();
    let mut ask = query(&made, "真实归档版本");
    ask["kind"] = json!("version");
    let view = run(&h, s, ask).unwrap();
    assert_eq!(view["total"], 1);
    let hit = resolve(&h, s, &view, 0).unwrap();
    assert_eq!(hit["projectId"], *p);
    assert_eq!(hit["kind"], "version");
    let raw = h.load_hub_state_raw(&q.space_id).unwrap();
    assert_eq!(hit["id"], raw.version_index[p].groups[0].id);
    let mut state = made.clone();
    for folder in &made.projects[0].folders {
        state = h.hub_project_unlink_folder(s, p, &folder.id).unwrap();
    }
    assert!(resolve(&h, s, &view, 0).is_err());
    assert_eq!(
        run(&h, s, query(&state, "真实归档版本")).unwrap()["total"],
        0
    );
}

#[test]
fn object_kinds_round_trip_ids_and_the_existing_field_filter_grammar() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = super::super::tests::link(&h, s, root.path());
    let p = &q.project_id;
    let state=h.hub_library_item_upsert(s,from_value(json!({"title":"内部标准","typeId":"type-standards","projectIds":[p],"tags":["归档"]})).unwrap()).unwrap();
    let state = h
        .hub_todo_upsert(
            s,
            from_value(json!({"title":"起草报告","tags":["归档"],"progress":30,"projectId":p}))
                .unwrap(),
            write_guard(&state, "todo"),
        )
        .unwrap();
    let state=h.hub_project_canvas_meta_save(s,p,from_value(json!({"topics":[{"id":"a","name":"交接主题"}],"freeCards":[{"id":"b","kind":"text","content":"文本内容","title":"说明卡","x":1,"y":2}],"links":[{"fromKey":"topic:a","toKey":"card:b","id":"l","label":"审批依据"}]})).unwrap(),write_guard(&state,"card")).unwrap();
    for (kind, term, id) in [
        ("project", "合成项目", p.as_str()),
        (
            "library",
            "tag:归档 project:合成项目 !报告",
            state.library_items[0].id.as_str(),
        ),
        (
            "todo",
            "tag:归档 status:inProgress project:合成项目 起草",
            state.todos[0].id.as_str(),
        ),
        ("topic", "交接", "a"),
        ("card", "文本内容", "b"),
        ("link", "审批依据", "l"),
    ] {
        let mut ask = query(&state, term);
        ask["kind"] = json!(kind);
        let view = run(&h, s, ask).unwrap();
        assert_eq!(view["total"], 1, "{kind} {view}");
        let hit = resolve(&h, s, &view, 0).unwrap();
        assert_eq!(hit["id"], id);
        assert_eq!(hit["kind"], kind);
    }
}

#[test]
fn result_limit_cache_reuse_expiry_and_no_unrelated_offline_failure() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let lost = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    for i in 0..105 {
        fs::write(root.path().join(format!("合成{i}.txt")), "样本").unwrap();
    }
    let q = super::super::tests::link(&h, s, root.path());
    let state = h
        .hub_project_link_folder_path(s, &q.project_id, lost.path(), None)
        .unwrap();
    drop(lost);
    let view = run(&h, s, query(&state, "ext:txt")).unwrap();
    assert_eq!(view["total"], 105);
    assert_eq!(view["hits"].as_array().unwrap().len(), 100);
    assert_eq!(view["partial"], true);
    assert_eq!(view["truncated"], true);
    let cached = || {
        h.active(s)
            .unwrap()
            .window(&h.label)
            .unwrap()
            .unified
            .active
            .as_ref()
            .unwrap()
            .roots
            .as_ref()
            .unwrap()[0]
            .cache_key
    };
    let key = cached();
    let view = run(&h, s, query(&state, "regex:合成99")).unwrap();
    assert_eq!(cached(), key);
    assert_eq!(view["total"], 1);
    assert_eq!(resolve(&h, s, &view, 0).unwrap()["title"], "合成99.txt");
    let ignore = root.path().join(".gitignore");
    let change = || {
        fs::write(&ignore, "合成99.txt\n").unwrap();
        // 不等文件事件就验证旧结果失效，仅让下一次扫描避开夹具自身的变更通知。
        assert!(resolve(&h, s, &view, 0).is_err());
    };
    #[cfg(target_os = "macos")]
    weave_app::browser::catalog::test_fs_events::after_create_write(&ignore, change);
    #[cfg(not(target_os = "macos"))]
    change();
    let v = run(&h, s, query(&state, "regex:合成99")).unwrap();
    assert_eq!(v["total"], 0);
}

#[test]
fn cancellation_and_cross_window_revocation_abort_a_root_in_flight() {
    for revoke in [false, true] {
        let home = tempdir().unwrap();
        let root = tempdir().unwrap();
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let tab = h
            .selected(s, h.begin(s).unwrap(), Some(root.path()))
            .unwrap()
            .unwrap();
        let peer = h.window(&h.detach(s, &tab.cursor, None).unwrap()).unwrap();
        let q = super::super::tests::link(&h, s, root.path());
        let state = h.hub_state_read(s).unwrap();
        let ask = query(&state, "合成");
        let job = ask["jobId"].as_str().unwrap().to_string();
        let sess = s.clone();
        let origin = h.clone();
        super::super::super::tests::reads::intervene(move || {
            if revoke {
                peer.hub_project_unlink_folder(&sess, &q.project_id, &q.folder_id)
                    .unwrap();
            } else {
                assert!(origin.hub_search_cancel(&sess, &job).unwrap());
            }
        });
        assert!(matches!(
            run(&h, s, ask),
            Err(Error::Catalog(CatalogError::Cancelled))
        ));
    }
}

fn canvas_fixture(h: &Desktop, s: &str, root: &Path) -> (HubState, HubTargetQuery) {
    events::create(root.join("分支"), |p| fs::create_dir(p).unwrap());
    events::new_file(root.join("分支/合同.txt"), "样本");
    let mut q = super::super::tests::link(h, s, root);
    q.selector = Selector::Entry {
        rel_path: vec!["分支".into(), "合同.txt".into()],
    };
    let t = h.hub_target_resolve(s, q.clone()).unwrap();
    let target = json!({"spaceId":t.space_id,"projectId":t.project_id,"folderId":t.folder_id,"kind":t.kind,"stableId":t.stable_id,"catalogRevision":t.catalog_revision});
    let folder_target = |path: Vec<String>| {
        let d = h
            .hub_target_resolve(
                s,
                HubTargetQuery {
                    kind: TargetKind::Folder,
                    selector: Selector::Entry { rel_path: path },
                    ..q.clone()
                },
            )
            .unwrap();
        json!({"spaceId":d.space_id,"projectId":d.project_id,"folderId":d.folder_id,"kind":d.kind,"stableId":d.stable_id,"catalogRevision":d.catalog_revision})
    };
    let top = folder_target(vec![]);
    let branch = folder_target(vec!["分支".into()]);
    let meta = json!({
        "topics":[{"id":"t","name":"交付主题"}],
        "freeCards":[{"id":"ref","kind":"reference","topicKey":"topic:t","reference":target}],
        "nodeStyles":{
            (format!("{}::分支",t.folder_id)):{"pinned":true},
            (format!("target:{}",top["stableId"].as_str().unwrap())):{"note":"需复核备注","target":top},
            (format!("target:{}",branch["stableId"].as_str().unwrap())):{"note":"分目录备注","target":branch},
            (format!("target:{}",t.stable_id)):{"note":"归档原件备注","target":target},
            "card:ref":{"note":"引用待校对"},
            "topic:t":{"note":"主题待校对"}
        },
        "links":[{"id":"edge","label":"同号审校","fromKey":format!("project:{}",q.project_id),"toKey":format!("target:{}",t.stable_id),"toTarget":target},
        {"id":"to-ref","label":"引用依据","fromKey":"topic:t","toKey":"card:ref"}]
    });
    let state = h.hub_state_read(s).unwrap();
    (
        h.hub_project_canvas_meta_save(
            s,
            &q.project_id,
            from_value(meta).unwrap(),
            write_guard(&state, "canvas"),
        )
        .unwrap(),
        q,
    )
}

fn by_kind(h: &Desktop, s: &str, state: &HubState, kind: &str, term: &str) -> Value {
    let mut ask = query(state, term);
    ask["kind"] = json!(kind);
    run(h, s, ask).unwrap()
}

#[test]
fn verified_file_and_reference_links_are_routable_but_not_after_replacement() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let old = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (state, q) = canvas_fixture(&h, s, root.path());
    for (kind, term, id) in [
        ("link", "同号审校", "edge"),
        ("link", "引用依据", "to-ref"),
        ("card", "引用待校对", "ref"),
        ("card", "合同", "ref"),
        ("topic", "主题待校对", "t"),
    ] {
        let v = by_kind(&h, s, &state, kind, term);
        assert_eq!(v["total"], 1, "{term}: {v}");
        let hit = resolve(&h, s, &v, 0).unwrap();
        assert_eq!(hit["id"], id);
        assert_eq!(hit["projectId"], q.project_id);
        assert!(
            hit["folderId"].is_null()
                && hit["catalogRevision"].is_null()
                && hit["relPath"].is_null()
        );
    }
    events::rename(
        root.path().join("分支/合同.txt"),
        root.path().join("分支/改名.txt"),
    );
    let v = by_kind(&h, s, &state, "card", "改名");
    assert_eq!(resolve(&h, s, &v, 0).unwrap()["title"], "改名.txt");
    let v = by_kind(&h, s, &state, "link", "同号审校");
    assert_eq!(v["total"], 1);
    events::rename(root.path().join("分支/改名.txt"), old.path().join("原件"));
    events::new_file(root.path().join("分支/改名.txt"), "样本");
    assert!(resolve(&h, s, &v, 0).is_err());
    for term in ["同号审校", "引用依据", "引用待校对"] {
        assert_eq!(
            run(&h, s, query(&state, term)).unwrap()["total"],
            0,
            "{term}"
        );
    }
}

#[test]
fn canvas_notes_use_verified_record_routes_and_hidden_ancestors_suppress_dependencies() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (state, q) = canvas_fixture(&h, s, root.path());
    for (kind, term, path) in [
        ("folder", "需复核备注", json!([])),
        ("folder", "分目录备注", json!(["分支"])),
        ("file", "归档原件备注", json!(["分支", "合同.txt"])),
    ] {
        let v = by_kind(&h, s, &state, kind, term);
        assert_eq!(v["total"], 1, "{term}: {v}");
        let hit = resolve(&h, s, &v, 0).unwrap();
        assert_eq!(hit["source"], "note");
        assert_eq!(hit["relPath"], path);
        let target = h
            .hub_target_resolve(
                s,
                HubTargetQuery {
                    expected_revision: state.revision,
                    kind: if kind == "file" {
                        TargetKind::File
                    } else {
                        TargetKind::Folder
                    },
                    selector: Selector::Entry {
                        rel_path: from_value(path).unwrap(),
                    },
                    ..q.clone()
                },
            )
            .unwrap();
        assert_eq!(hit["id"], target.stable_id);
        assert_eq!(hit["catalogRevision"], target.catalog_revision);
    }
    let mut meta = state.projects[0].canvas_meta.clone();
    meta.node_styles
        .get_mut(&format!("{}::分支", q.folder_id))
        .unwrap()
        .hidden = true;
    let hidden = h
        .hub_project_canvas_meta_save(s, &q.project_id, meta, write_guard(&state, "hide"))
        .unwrap();
    for term in [
        "分目录备注",
        "归档原件备注",
        "同号审校",
        "引用依据",
        "引用待校对",
    ] {
        assert_eq!(
            run(&h, s, query(&hidden, term)).unwrap()["total"],
            0,
            "{term}"
        );
    }
}

#[test]
fn peer_pause_invalidates_published_results_and_cancels_in_flight_search() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let tab = h
        .selected(s, h.begin(s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let peer = h.window(&h.detach(s, &tab.cursor, None).unwrap()).unwrap();
    let (state, _) = canvas_fixture(&h, s, root.path());
    let before = run(&h, s, query(&state, "合同")).unwrap();
    assert!(resolve(&h, s, &before, 0).is_ok());
    let sess = s.clone();
    let pause = move |paused| {
        peer.search_control(&sess,from_value(json!({"action":"workspace","revision":peer.search_settings(&sess).unwrap().revision,"paused":paused})).unwrap()).unwrap()
    };
    pause(true);
    assert!(resolve(&h, s, &before, 0).is_err());
    let paused = run(&h, s, query(&state, "合同")).unwrap();
    assert_eq!(paused["paused"], true);
    assert_eq!(paused["total"], 0);
    pause(false);
    super::super::super::tests::reads::intervene(move || pause(true));
    assert!(matches!(
        run(&h, s, query(&state, "合同")),
        Err(Error::Catalog(CatalogError::Cancelled))
    ));
}

#[test]
fn cross_root_link_requires_both_verified_ids_even_if_names_match() {
    let home = tempdir().unwrap();
    let left = tempdir().unwrap();
    let right = tempdir().unwrap();
    for d in [&left, &right] {
        fs::write(d.path().join("合同.txt"), "同名").unwrap();
    }
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let mut q = super::super::tests::link(&h, s, left.path());
    let p = q.project_id.clone();
    let initial = h
        .hub_project_link_folder_path(s, &p, right.path(), None)
        .unwrap();
    q.expected_revision = initial.revision;
    let second = initial.projects[0]
        .folders
        .iter()
        .find(|f| f.id != q.folder_id)
        .unwrap();
    let get = |folder_id: &str| {
        let t = h
            .hub_target_resolve(
                s,
                HubTargetQuery {
                    folder_id: folder_id.into(),
                    ..q.clone()
                },
            )
            .unwrap();
        json!({"spaceId":t.space_id,"projectId":p,"folderId":folder_id,"kind":"file","stableId":t.stable_id,"catalogRevision":t.catalog_revision})
    };
    let a = get(&q.folder_id);
    let b = get(&second.id);
    let meta = json!({"links":[{"id":"across","label":"跨根依据","fromKey":format!("target:{}",a["stableId"].as_str().unwrap()),"toKey":format!("target:{}",b["stableId"].as_str().unwrap()),"fromTarget":a,"toTarget":b}]});
    let state = h
        .hub_project_canvas_meta_save(
            s,
            &p,
            from_value(meta).unwrap(),
            write_guard(&initial, "across"),
        )
        .unwrap();
    let v = by_kind(&h, s, &state, "link", "跨根依据");
    assert_eq!(v["total"], 1);
    assert_eq!(resolve(&h, s, &v, 0).unwrap()["id"], "across");
    let revoked = h.hub_project_unlink_folder(s, &p, &second.id).unwrap();
    assert!(resolve(&h, s, &v, 0).is_err());
    assert_eq!(by_kind(&h, s, &revoked, "link", "跨根依据")["total"], 0);
}

#[test]
fn confirming_replacement_allows_only_the_reconnected_card_to_be_found() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let old = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (state, q) = canvas_fixture(&h, s, root.path());
    events::rename(root.path().join("分支/合同.txt"), old.path().join("旧"));
    events::new_file(root.path().join("分支/合同.txt"), "样本");
    assert_eq!(by_kind(&h, s, &state, "card", "引用待校对")["total"], 0);
    let candidates=h.hub_reference_candidates(s,from_value(json!({"spaceId":q.space_id,"projectId":q.project_id,"folderId":q.folder_id,"cardId":"ref","expectedRevision":state.revision,"name":"合同"})).unwrap()).unwrap();
    assert!(candidates.items[0].review);
    let mut meta = json!(state.projects[0].canvas_meta);
    let card = &mut meta["freeCards"][0];
    card["reconnectFrom"] = card["reference"].clone();
    card["reference"]["stableId"] = json!(candidates.items[0].stable_id);
    card["reference"]["catalogRevision"] = json!(candidates.catalog_revision);
    let saved = h
        .hub_project_canvas_meta_save(
            s,
            &q.project_id,
            from_value(meta).unwrap(),
            write_guard(&state, "reconnect"),
        )
        .unwrap();
    let v = by_kind(&h, s, &saved, "card", "引用待校对");
    assert_eq!(v["total"], 1);
    assert_eq!(resolve(&h, s, &v, 0).unwrap()["id"], "ref");
    assert_eq!(by_kind(&h, s, &saved, "link", "同号审校")["total"], 0);
    assert_eq!(by_kind(&h, s, &saved, "link", "引用依据")["total"], 1);
    assert_eq!(by_kind(&h, s, &saved, "file", "归档原件备注")["total"], 0);
}

thread_local! {
    static BEFORE_PUBLISH: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const {std::cell::RefCell::new(None)};
}
pub(super) fn before_publish() {
    if let Some(f) = BEFORE_PUBLISH.take() {
        f();
    }
}

#[test]
fn revocation_after_matching_stops_before_publication() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let tab = h
        .selected(s, h.begin(s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let peer = h.window(&h.detach(s, &tab.cursor, None).unwrap()).unwrap();
    let (state, q) = canvas_fixture(&h, s, root.path());
    let sess = s.clone();
    BEFORE_PUBLISH.set(Some(Box::new(move || {
        peer.hub_project_unlink_folder(&sess, &q.project_id, &q.folder_id)
            .unwrap();
    })));
    let answer = run(&h, s, query(&state, "同号审校"));
    assert!(
        matches!(answer, Err(Error::Catalog(CatalogError::Cancelled))),
        "{answer:?}"
    );
    assert!(h
        .active(s)
        .unwrap()
        .window(&h.label)
        .unwrap()
        .unified
        .active
        .is_none());
}

#[test]
fn pause_during_record_verification_stops_the_remaining_checks() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let tab = h
        .selected(s, h.begin(s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let peer = h.window(&h.detach(s, &tab.cursor, None).unwrap()).unwrap();
    for n in 0..8 {
        fs::write(root.path().join(format!("额外{n}")), b"sample").unwrap();
    }
    let (state, _) = canvas_fixture(&h, s, root.path());
    let sess = s.clone();
    let checks = std::rc::Rc::new(std::cell::Cell::new(0));
    let seen = checks.clone();
    scan_checks::BEFORE_RECORD.set(Some(Box::new(move ||{
        seen.set(seen.get()+1);
        if seen.get()==2{
            peer.search_control(&sess,from_value(json!({"action":"workspace","revision":peer.search_settings(&sess).unwrap().revision,"paused":true})).unwrap()).unwrap();
        }
    })));
    let answer = run(&h, s, query(&state, "同号审校"));
    scan_checks::BEFORE_RECORD.set(None);
    assert_eq!(checks.get(), 2);
    assert!(
        matches!(answer, Err(Error::Catalog(CatalogError::Cancelled))),
        "{answer:?}"
    );
}

mod quota;

#[test]
fn stable_note_search_follows_only_the_renamed_original_and_forgets_cleared_notes() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (state, q) = canvas_fixture(&h, s, root.path());
    let mut stored = h.load_hub_state_raw(&state.space_id).unwrap();
    let legacy = format!("{}::分支/合同.txt", q.folder_id);
    stored.projects[0].canvas_meta.node_styles.insert(
        legacy.clone(),
        from_value(json!({"note":"旧路径草案","color":"red","pinned":true})).unwrap(),
    );
    h.persist_hub_state(&mut stored).unwrap();
    drop(h);
    events::rename(
        root.path().join("分支/合同.txt"),
        root.path().join("原件.txt"),
    );
    events::new_file(root.path().join("分支/合同.txt"), "样本");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let state = h.hub_state_read(s).unwrap();
    assert_eq!(by_kind(&h, s, &state, "file", "旧路径草案")["total"], 0);
    let hits = by_kind(&h, s, &state, "file", "归档原件备注");
    assert_eq!(hits["total"], 1);
    let hit = resolve(&h, s, &hits, 0).unwrap();
    assert_eq!(hit["relPath"], json!(["原件.txt"]));
    let mut wire = json!(state.projects[0].canvas_meta);
    let key = format!("target:{}", hit["id"].as_str().unwrap());
    wire["nodeStyles"][&key]["note"] = json!("");
    wire["nodeStyles"][&key]["target"]["catalogRevision"] = hit["catalogRevision"].clone();
    let cleared = h
        .hub_project_canvas_meta_save(
            s,
            &q.project_id,
            from_value(wire).unwrap(),
            write_guard(&state, "note-clear"),
        )
        .unwrap();
    assert_eq!(
        cleared.projects[0].canvas_meta.node_styles[&legacy].note,
        "旧路径草案"
    );
    assert_eq!(by_kind(&h, s, &cleared, "file", "归档原件备注")["total"], 0);
}

#[test]
fn blank_canvas_reference_and_link_resolve_only_while_verified_and_visible() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (state, q) = canvas_fixture(&h, s, root.path());
    let mut meta = state.projects[0].canvas_meta.clone();
    meta.free_cards[0].topic_key = None;
    let blank = h
        .hub_project_canvas_meta_save(s, &q.project_id, meta, write_guard(&state, "detach"))
        .unwrap();
    for (kind, term, id) in [
        ("card", "合同", "ref"),
        ("card", "引用待校对", "ref"),
        ("link", "引用依据", "to-ref"),
    ] {
        let v = by_kind(&h, s, &blank, kind, term);
        assert_eq!(v["total"], 1, "{term}");
        let hit = resolve(&h, s, &v, 0).unwrap();
        assert_eq!(hit["id"], id);
        assert_eq!(hit["projectId"], q.project_id);
        assert!(hit["relPath"].is_null());
    }
    let mut meta = blank.projects[0].canvas_meta.clone();
    meta.node_styles.get_mut("card:ref").unwrap().hidden = true;
    let hidden = h
        .hub_project_canvas_meta_save(s, &q.project_id, meta, write_guard(&blank, "hide"))
        .unwrap();
    assert_eq!(by_kind(&h, s, &hidden, "card", "合同")["total"], 0);
    assert_eq!(by_kind(&h, s, &hidden, "link", "引用依据")["total"], 0);
    let visible = h
        .hub_project_canvas_meta_save(
            s,
            &q.project_id,
            blank.projects[0].canvas_meta.clone(),
            write_guard(&hidden, "show"),
        )
        .unwrap();
    let result = by_kind(&h, s, &visible, "card", "合同");
    let revoked = h
        .hub_project_unlink_folder(s, &q.project_id, &q.folder_id)
        .unwrap();
    assert!(resolve(&h, s, &result, 0).is_err());
    assert_eq!(by_kind(&h, s, &revoked, "card", "合同")["total"], 0);
    assert_eq!(by_kind(&h, s, &revoked, "link", "引用依据")["total"], 0);
}
