use super::*;

const LIMIT: usize = 32 * 1024 * 1024;

fn hardlink_results(hardlinks: usize, ordinary: bool) {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let source = outside.path().join("同一原件");
    fs::write(&source, b"x").unwrap();
    for i in 0..hardlinks {
        fs::hard_link(&source, root.path().join(format!("a{i:03}.txt"))).unwrap();
    }
    if ordinary {
        fs::write(root.path().join("z.txt"), b"x").unwrap();
    }
    super::super::super::tests::link(&h, s, root.path());
    let state = h.hub_state_read(s).unwrap();
    let v = by_kind(&h, s, &state, "file", "ext:txt");
    assert_eq!(v["total"], usize::from(ordinary), "{v}");
    assert_eq!(
        v["hits"].as_array().unwrap().len(),
        usize::from(ordinary),
        "{v}"
    );
    assert_eq!(v["truncated"], false);
    if ordinary {
        assert_eq!(resolve(&h, s, &v, 0).unwrap()["title"], "z.txt");
    }
}

#[test]
fn unverified_tail_is_not_counted() {
    hardlink_results(101, false);
}
#[test]
fn the_first_hundred_unverified_names_do_not_displace_real_hits() {
    hardlink_results(100, true);
}

fn with_text_grant(count: usize, exercise: impl FnOnce(&Desktop, &str, &HubState)) {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let data = vec![b'x'; 1024 * 1024];
    for n in 0..count {
        events::new_file(root.path().join(format!("{n}.txt")), &data);
    }
    let tab = h
        .selected(s, h.begin(s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    super::super::super::tests::link(&h, s, root.path());
    if count == 33 {
        let metadata = h.search_read(s, "measure", "").unwrap().bytes;
        let size = (LIMIT - metadata) / count;
        assert!((1_000_000..data.len()).contains(&size));
        for n in 0..count {
            let path = root.path().join(format!("{n}.txt"));
            let resize = || {
                fs::OpenOptions::new()
                    .write(true)
                    .open(&path)
                    .unwrap()
                    .set_len(size as u64)
                    .unwrap()
            };
            #[cfg(target_os = "macos")]
            weave_app::browser::catalog::test_fs_events::after_write(&path, resize);
            #[cfg(not(target_os = "macos"))]
            resize();
        }
    }
    h.search_control(s,from_value(json!({"revision":h.search_settings(s).unwrap().revision,"action":"text","cursor":tab.cursor,"scope":"root","types":["txt"]})).unwrap()).unwrap();
    exercise(&h, s, &h.hub_state_read(s).unwrap());
}

#[test]
fn b13_first_does_not_allow_a_second_copy_beyond_the_window_budget() {
    with_text_grant(17, |h, s, state| {
        let tab = h.search_read(s, "b13", "").unwrap();
        assert!(tab.bytes > LIMIT / 2 && tab.bytes < LIMIT);
        let v = by_kind(h, s, state, "file", "ext:txt");
        assert_eq!(v["partial"], true);
        assert_eq!(v["total"], 0);
        assert_eq!(h.search_read(s, "reuse", "").unwrap().bytes, tab.bytes);
    });
}

#[test]
fn workbench_first_prevents_b13_publication_until_released() {
    with_text_grant(33, |h, s, state| {
        let v = by_kind(h, s, state, "file", "ext:txt");
        assert_eq!(v["total"], 33);
        assert!(matches!(
            h.search_read(s, "full", ""),
            Err(Error::Catalog(CatalogError::CatalogLimit))
        ));
        assert!(h
            .hub_search_cancel(s, v["jobId"].as_str().unwrap())
            .unwrap());
        let tab = h.search_read(s, "retry", "").unwrap();
        assert!((LIMIT - 32..=LIMIT).contains(&tab.bytes), "{}", tab.bytes);
    });
}

#[test]
fn a_group_budget_overflow_cannot_publish_an_earlier_hit_without_its_root() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    for i in 0..4 {
        fs::write(root.path().join(format!("{i}.txt")), b"sample").unwrap();
    }
    let q = super::super::super::tests::link(&h, s, root.path());
    let mut state = h.load_hub_state_raw(&q.space_id).unwrap();
    let names = ["A组", "B组"];
    let mut targets = serde_json::Map::new();
    let mut groups = vec![];
    for (i, name) in names.iter().enumerate() {
        let mut members = vec![];
        for n in [2 * i, 2 * i + 1] {
            let answer = h
                .hub_target_resolve(
                    s,
                    HubTargetQuery {
                        selector: Selector::Entry {
                            rel_path: vec![format!("{n}.txt")],
                        },
                        ..q.clone()
                    },
                )
                .unwrap();
            targets.insert(answer.stable_id.clone(),json!({"kind":"file","spaceId":q.space_id,"projectId":q.project_id,"folderId":q.folder_id,"stableId":answer.stable_id}));
            members.push(answer.stable_id);
        }
        groups.push(
            json!({"id":Uuid::new_v4(),"name":name,"members":members,"finalId":null,"history":[]}),
        );
    }
    state.version_index.insert(
        q.project_id.clone(),
        from_value(json!({"groups":groups,"targets":targets})).unwrap(),
    );
    state.validate_versions().unwrap();
    let charged =
        LIMIT - state.projects[0].name.len() - state.projects[0].code.len() - names[0].len();
    let view = View {
        space_id: q.space_id,
        revision: q.expected_revision,
        job_id: Uuid::new_v4().to_string(),
        generation: String::new(),
        total: 0,
        truncated: false,
        partial: false,
        paused: false,
        hits: vec![],
    };
    let mut search = Search {
        host: &h,
        session: s,
        state,
        expression: Expression::parse("组").unwrap(),
        kind: Some(Kind::Version),
        token: Arc::new(AtomicBool::new(false)),
        view,
        charged,
    };
    let (task, _stop) = h.active(s).unwrap().tasks.preview_task().unwrap();
    task.ready(&h.root).unwrap();
    let result = search.files(&task, Arc::new(|| {}), vec![]);
    assert!(
        matches!(result, Err(Error::Catalog(CatalogError::CatalogLimit))),
        "发布了 {} 个无根命中",
        search.view.total
    );
}

fn unavailable_git_prefix(folder: &str) {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let hidden = root.path().join(folder);
    fs::create_dir_all(hidden.join(".git")).unwrap();
    fs::write(hidden.join("额外.txt"), b"blocked").unwrap();
    for i in 0..100 {
        fs::write(root.path().join(format!("m{i:03}.txt")), b"eligible").unwrap();
    }
    super::super::super::tests::link(&h, s, root.path());
    let state = h.hub_state_read(s).unwrap();
    for _ in 0..2 {
        let v = by_kind(&h, s, &state, "file", "ext:txt");
        assert_eq!(v["total"], 100);
        assert_eq!(v["hits"].as_array().unwrap().len(), 100);
        assert_eq!(v["truncated"], false);
        assert_eq!(v["partial"], true);
        assert!(!v.to_string().contains("额外"));
        assert_eq!(resolve(&h, s, &v, 0).unwrap()["title"], "m000.txt");
    }
    let v = by_kind(&h, s, &state, "file", "额外");
    assert_eq!(v["total"], 0);
    assert_eq!(fs::read(hidden.join("额外.txt")).unwrap(), b"blocked");
}

#[test]
fn unavailable_git_before_the_page_does_not_poison_other_hits() {
    unavailable_git_prefix("a");
}

#[test]
fn unavailable_git_after_the_page_does_not_leak_through_the_count() {
    unavailable_git_prefix("z");
}
