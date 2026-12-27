use super::*;
use crate::session::workbench_hub::tests::events;
use serde_json::{from_value, json, Value};
use tempfile::tempdir;

fn request(q: &HubTargetQuery) -> Value {
    json!({"spaceId":q.space_id,"expectedRevision":q.expected_revision,"projectId":q.project_id,"folderId":q.folder_id,"relPath":[],"groupBy":"none"})
}
fn page(host: &Desktop, s: &str, query: &Value) -> Result<Value> {
    host.hub_folder_page(s, from_value(query.clone()).unwrap())
        .map(|v| json!(v))
}

#[test]
fn visible_direct_counts_pages_and_album_match_and_expire() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = super::super::tests::link(&host, s, root.path());
    let mut query = request(&q);
    let empty = page(&host, s, &query).unwrap();
    assert_eq!(empty["complete"], true);
    assert_eq!(empty["totalCount"], 0);
    for n in 0..207 {
        fs::write(root.path().join(format!("可见{n:03}.txt")), b"x").unwrap();
    }
    fs::create_dir(root.path().join("材料")).unwrap();
    fs::write(root.path().join("材料/次级.txt"), b"child").unwrap();
    fs::write(root.path().join(".gitignore"), "忽略*\n").unwrap();
    fs::create_dir(root.path().join("忽略目录")).unwrap();
    fs::write(root.path().join("忽略目录/隐私"), b"secret").unwrap();
    for name in ["忽略.txt", ".隐藏", "~$临时.docx"] {
        fs::write(root.path().join(name), b"private").unwrap();
    }
    // 最后一件样本的创建和写入均已送达后，才建立新的分页快照。
    events::new_file(root.path().join(".folderweave-private"), b"private");
    query["summaryOnly"] = json!(true);
    query["groupBy"] = json!("type");
    let summary = page(&host, s, &query).unwrap();
    assert_eq!(summary["scope"], "direct");
    assert_eq!(summary["fileCount"], 207);
    assert_eq!(summary["folderCount"], 1);
    assert_eq!(summary["totalCount"], 208);
    assert_eq!(summary["types"][0]["count"], 207);
    assert_eq!(summary["entries"], json!([]));
    query["summaryOnly"] = json!(false);
    query["snapshotId"] = summary["snapshotId"].clone();
    query["groupKey"] = summary["types"][0]["key"].clone();
    let first = page(&host, s, &query).unwrap();
    assert_eq!(first["matchedCount"], 207);
    assert_eq!(first["entries"].as_array().unwrap().len(), 200);
    assert_eq!(first["entries"][0]["relPath"], json!(["可见000.txt"]));
    query["offset"] = json!(200);
    let second = page(&host, s, &query).unwrap();
    assert_eq!(second["entries"].as_array().unwrap().len(), 7);
    assert_eq!(second["truncated"], false);
    assert_eq!(second["entries"][6]["name"], "可见206.txt");
    let mut bad = query.clone();
    bad["snapshotId"] = json!(null);
    assert!(page(&host, s, &bad).is_err());
    let new_file = root.path().join("新件.txt");
    let write_and_check = || {
        fs::write(&new_file, b"new").unwrap();
        assert!(matches!(
            page(&host, s, &query),
            Err(Error::Workspace(WorkspaceError::StaleRevision))
        ));
    };
    // 旧页必须立即失效。新页开始前再等本次写入事件，避免迟到通知误伤新快照。
    #[cfg(target_os = "macos")]
    weave_app::browser::catalog::test_fs_events::after_create_write(&new_file, write_and_check);
    #[cfg(not(target_os = "macos"))]
    write_and_check();
    let mut query = request(&q);
    query["includeName"] = json!("可见206.txt");
    let fresh = page(&host, s, &query).unwrap();
    assert_eq!(fresh["totalCount"], 209);
    assert_eq!(fresh["entries"][200]["name"], "可见206.txt");
    assert_eq!(fresh["groups"], json!([]));
    assert!(fresh["entries"][0]["childCount"].is_null());
    let legacy = host
        .hub_project_folder_entries(
            s,
            &q.project_id,
            &q.folder_id,
            vec![],
            false,
            Some("可见206.txt"),
        )
        .unwrap();
    assert_eq!(json!(legacy.entries), fresh["entries"]);
    for name in ["忽略目录", "..", ".git", ".folderweave"] {
        assert!(host
            .hub_project_folder_entries(
                s,
                &q.project_id,
                &q.folder_id,
                vec![name.into()],
                true,
                None
            )
            .is_err());
    }
}

#[test]
fn tags_are_bound_to_real_records_and_edits_expire_the_page() {
    use weave_app::metadata::Scope;
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    events::new_file(root.path().join("稿件.txt"), b"source");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let tab = h
        .selected(s, h.begin(s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let cursor = &tab.cursor;
    h.project_save(s, cursor, "合成项目", StorageHint::Project, false)
        .unwrap();
    let catalog = h.catalog(s, cursor, None).unwrap().unwrap();
    let id = &catalog.records[0].id;
    let edit = |scope: Scope, action| {
        let current = h.metadata(s, cursor, scope).unwrap().data.unwrap();
        let input=from_value(json!({"version":1,"revision":current.revision,"scope":scope,"confirmed":true,"action":action})).unwrap();
        h.apply_metadata(s, cursor, &catalog.revision, input)
            .unwrap()
            .data
            .unwrap()
    };
    let mut ids = vec![];
    for (scope, name) in [(Scope::Project, "项目校对"), (Scope::Space, "空间签署")] {
        let view = edit(
            scope,
            json!({"op":"createTag","name":name,"icon":"flag","color":"#445566","parentId":null}),
        );
        ids.push(view.tags[0].id.clone());
        edit(
            scope,
            json!({"op":"tag","tagIds":[view.tags[0].id],"recordIds":[id],"remove":false}),
        );
    }
    let q = super::super::tests::link(&h, s, root.path());
    let mut req = request(&q);
    req["groupBy"] = json!("tag");
    let first = page(&h, s, &req).unwrap();
    assert_eq!(first["fileCount"], 1);
    let groups = first["groups"].to_string();
    assert!(
        groups.contains("项目校对") && groups.contains("空间签署"),
        "{groups}"
    );
    req["snapshotId"] = first["snapshotId"].clone();
    edit(
        Scope::Project,
        json!({"op":"tag","tagIds":[ids[0]],"recordIds":[id],"remove":true}),
    );
    assert!(page(&h, s, &req).is_err());
    req["snapshotId"] = json!(null);
    let outside = tempdir().unwrap();
    events::rename(root.path().join("稿件.txt"), outside.path().join("旧"));
    events::new_file(root.path().join("稿件.txt"), b"source");
    assert!(!page(&h, s, &req).unwrap()["groups"]
        .to_string()
        .contains("空间签署"));
}

#[test]
fn preference_visibility_version_status_day_and_private_hiding_apply_before_total() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    for name in ["甲.txt", "乙.txt", "丙.pdf"] {
        fs::write(root.path().join(name), b"text").unwrap();
    }
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = super::super::tests::link(&host, s, root.path());
    let state = host.hub_state_read(s).unwrap();
    let styles = json!({"hiddenExts":["pdf"],"nodeStyles":{(format!("{}::甲.txt",q.folder_id)):{"versionStatus":"final"},(format!("{}::乙.txt",q.folder_id)):{"hidden":true}}});
    let saved = host
        .hub_project_canvas_meta_save(
            s,
            &q.project_id,
            from_value(styles).unwrap(),
            super::super::super::tests::write_guard(&state, "style"),
        )
        .unwrap();
    let mut query = request(&q);
    query["expectedRevision"] = json!(saved.revision);
    query["groupBy"] = json!("version");
    let filtered = page(&host, s, &query).unwrap();
    assert_eq!(filtered["fileCount"], 1);
    assert_eq!(filtered["groups"][0]["label"], "定稿");
    query["showHidden"] = json!(true);
    query["groupBy"] = json!("date");
    let date = page(&host, s, &query).unwrap();
    assert_eq!(date["fileCount"], 3);
    assert!(date["groups"][0]["label"]
        .as_str()
        .unwrap()
        .ends_with(" UTC"));
    let revoked = host
        .hub_project_unlink_folder(s, &q.project_id, &q.folder_id)
        .unwrap();
    query["snapshotId"] = date["snapshotId"].clone();
    query["expectedRevision"] = json!(revoked.revision);
    assert!(page(&host, s, &query).is_err());
}

#[test]
fn hidden_rules_match_desktop_unicode_trim_and_ascii_case() {
    let prefs = HubFileDisplayPrefs {
        custom_rules: vec!["\u{85}内部.docx".into(), "ä.docx".into()],
        ..Default::default()
    };
    assert!(should_hide_entry("内部.docx", false, &prefs));
    assert!(!should_hide_entry("Ä.docx", false, &prefs));
}

#[test]
fn summary_uses_all_direct_children_and_reapplies_ignore_on_descent() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = super::super::tests::link(&host, s, root.path());
    for n in 0..202 {
        fs::write(root.path().join(format!("{n}.txt")), b"x").unwrap();
    }
    let folder = root.path().join("子资料");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join(".gitignore"), "保密*\n").unwrap();
    fs::write(folder.join("保密.docx"), b"secret").unwrap();
    events::new_file(folder.join("存档.docx"), b"y");
    let summary = host
        .hub_project_folder_summary(s, &q.project_id, &q.folder_id, vec![], false)
        .unwrap();
    assert_eq!(summary.direct_file_count, 202);
    assert_eq!(summary.direct_folder_count, 1);
    assert_eq!(summary.recursive_file_count, 203);
    assert_eq!(summary.recursive_total_bytes, 203);
}

#[test]
fn confirmed_versions_use_one_visible_group_and_unavailable_members_do_not_inflate_it() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    for n in 1..=2 {
        fs::write(root.path().join(format!("方案 V{n}.txt")), format!("{n}")).unwrap();
    }
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = super::super::tests::link(&host, s, root.path());
    let initial = host.hub_state_read(s).unwrap();
    let view=json!(host.hub_versions_read(s,from_value(json!({"spaceId":initial.space_id,"expectedRevision":initial.revision,"projectId":q.project_id,"jobId":Uuid::new_v4()})).unwrap()).unwrap());
    let files = view["files"].as_array().unwrap();
    let selections:Vec<_>=files.iter().map(|f|json!({"stableId":f["stableId"],"folderId":f["folderId"],"catalogRevision":f["catalogRevision"]})).collect();
    let members: Vec<_> = files.iter().map(|f| f["stableId"].clone()).collect();
    let saved=host.hub_versions_edit(s,from_value(json!({"projectId":q.project_id,"action":{"op":"create","name":"方案版本","members":members},"selections":selections})).unwrap(),super::super::super::tests::write_guard(&initial,"create")).unwrap();
    let mut req = request(&q);
    req["groupBy"] = json!("version");
    req["expectedRevision"] = json!(saved.revision);
    let grouped = page(&host, s, &req).unwrap();
    assert_eq!(grouped["groups"][0]["label"], "方案版本");
    assert_eq!(grouped["groups"][0]["count"], 2);
    events::remove_file(root.path().join("方案 V2.txt"));
    assert_eq!(page(&host, s, &req).unwrap()["groups"][0]["count"], 1);
}

#[test]
fn replacing_ignore_contents_invalidates_a_page_even_before_the_directory_event() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    fs::write(root.path().join("材料.txt"), b"private").unwrap();
    fs::write(root.path().join(".gitignore"), "旧.txt\n").unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = super::super::tests::link(&host, s, root.path());
    let mut req = request(&q);
    let first = page(&host, s, &req).unwrap();
    assert_eq!(first["totalCount"], 1);
    req["snapshotId"] = first["snapshotId"].clone();
    fs::write(root.path().join(".gitignore"), "材料.txt\n").unwrap();
    assert!(matches!(
        page(&host, s, &req),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    req["snapshotId"] = json!(null);
    assert_eq!(page(&host, s, &req).unwrap()["totalCount"], 0);
}

#[test]
fn a_bounded_read_marks_partial_and_a_fresh_empty_result_is_complete() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = super::super::tests::link(&host, s, root.path());
    let read = host
        .begin_folder_read(s, &q.project_id, &q.folder_id)
        .unwrap();
    for name in ["一", "二"] {
        fs::write(root.path().join(name), b"x").unwrap();
    }
    let mut directory = Directory::open(&read.root, &read.observed_key, &host.root).unwrap();
    directory
        .prepare(host.active(s).unwrap().store().unwrap(), s)
        .unwrap();
    let partial = directory.read(&[], 1, |_, _, _| true).unwrap();
    assert!(!partial.complete);
    assert_eq!(partial.entries.len(), 1);
    let empty = directory.read(&[], 1, |_, _, _| false).unwrap();
    assert!(empty.complete && empty.entries.is_empty());
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stage {
    Captured,
    Queued,
    Ready,
    Opening,
    Enumerate,
    Label,
    Walk,
    Verify,
}
type Hook = Box<dyn FnMut(Stage)>;
thread_local! {static HOOK:std::cell::RefCell<Option<Hook>>=const{std::cell::RefCell::new(None)};}
pub(super) fn stage(stage: Stage) {
    HOOK.with_borrow_mut(|hook| {
        if let Some(f) = hook {
            f(stage)
        }
    });
}

fn interrupt_at(stop: Stage, nth: usize, mode: Mode, close: bool) {
    use std::{cell::Cell, rc::Rc};
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    for i in 1..=3 {
        fs::write(root.path().join(format!("方案 V{i}.txt")), "合成").unwrap();
        fs::create_dir(root.path().join(format!("目录{i}"))).unwrap();
        fs::write(root.path().join(format!("目录{i}/资料.txt")), "合成").unwrap();
    }
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let tab = h
        .selected(s, h.begin(s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    if mode == Mode::Tag {
        use weave_app::metadata::Scope;
        let cursor = &tab.cursor;
        h.project_save(s, cursor, "合成项目", StorageHint::Project, false)
            .unwrap();
        let catalog = h.catalog(s, cursor, None).unwrap().unwrap();
        let ids: Vec<_> = catalog
            .records
            .iter()
            .filter(|r| r.kind == "file" && r.path.len() == 1)
            .map(|r| &r.id)
            .collect();
        let edit = |action: Value| {
            let current = h.metadata(s, cursor, Scope::Project).unwrap().data.unwrap();
            let input=from_value(json!({"version":1,"revision":current.revision,"scope":"project","confirmed":true,"action":action})).unwrap();
            h.apply_metadata(s, cursor, &catalog.revision, input)
                .unwrap()
                .data
                .unwrap()
        };
        let tags = edit(
            json!({"op":"createTag","name":"已审","icon":"flag","color":"#445566","parentId":null}),
        );
        edit(json!({"op":"tag","tagIds":[tags.tags[0].id],"recordIds":ids,"remove":false}));
    }
    let label = h.detach(s, &tab.cursor, None).unwrap();
    let reader = h.window(&label).unwrap();
    let q = super::super::tests::link(&h, s, root.path());
    let mut req = request(&q);
    if mode == Mode::Version {
        let initial = h.hub_state_read(s).unwrap();
        let preview=json!(h.hub_versions_read(s,from_value(json!({"spaceId":q.space_id,"expectedRevision":q.expected_revision,"projectId":q.project_id,"jobId":Uuid::new_v4()})).unwrap()).unwrap());
        let files: Vec<_> = preview["files"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["relPath"].as_array().unwrap().len() == 1)
            .collect();
        let selections:Vec<_>=files.iter().map(|f|json!({"stableId":f["stableId"],"folderId":f["folderId"],"catalogRevision":f["catalogRevision"]})).collect();
        let members: Vec<_> = files.iter().map(|f| &f["stableId"]).collect();
        let saved=h.hub_versions_edit(s,from_value(json!({"projectId":q.project_id,"action":{"op":"create","name":"方案版本","members":members},"selections":selections})).unwrap(),super::super::super::tests::write_guard(&initial,"create")).unwrap();
        req["expectedRevision"] = json!(saved.revision);
    }
    req["groupBy"] = json!(mode);
    let seen = Rc::new(Cell::new(0usize));
    let visits = seen.clone();
    let session = s.clone();
    let grant = q.clone();
    let owner = h.clone();
    HOOK.set(Some(Box::new(move |phase| {
        assert!(visits.get() < nth, "{stop:?} 撤权后继续读取 {phase:?}");
        if phase == stop {
            visits.set(visits.get() + 1);
            if visits.get() == nth {
                if close {
                    owner.destroy_window(&label);
                } else {
                    owner
                        .hub_project_unlink_folder(&session, &grant.project_id, &grant.folder_id)
                        .unwrap();
                }
            }
        }
    })));
    let result = if matches!(stop, Stage::Walk | Stage::Verify) {
        reader
            .hub_project_folder_summary(s, &q.project_id, &q.folder_id, vec![], false)
            .map(|_| ())
    } else {
        page(&reader, s, &req).map(|_| ())
    };
    HOOK.take();
    assert_eq!(seen.get(), nth, "{stop:?} 未经过指定检查点，{result:?}");
    assert!(
        matches!(
            result,
            Err(Error::Catalog(
                weave_app::browser::catalog::CatalogError::Cancelled
            ))
        ),
        "{stop:?}: {result:?}"
    );
    if !close {
        assert!(reader
            .active(s)
            .unwrap()
            .window(&reader.label)
            .unwrap()
            .folder_pages
            .is_empty());
    }
}
#[test]
fn revoke_after_capture_and_while_waiting_never_opens_old_root() {
    for stop in [Stage::Captured, Stage::Queued, Stage::Ready] {
        interrupt_at(stop, 1, Mode::None, false);
    }
}
#[test]
fn closed_window_cannot_continue_a_pending_page() {
    interrupt_at(Stage::Ready, 1, Mode::None, true);
}
#[test]
fn revoked_tag_group_stops_record_verification() {
    interrupt_at(Stage::Label, 2, Mode::Tag, false);
}
#[test]
fn revoked_version_group_stops_record_verification() {
    interrupt_at(Stage::Label, 2, Mode::Version, false);
}
#[test]
fn revoked_summary_stops_descending() {
    interrupt_at(Stage::Walk, 2, Mode::None, false);
}
#[test]
fn revoked_summary_stops_rechecking_descendants() {
    interrupt_at(Stage::Verify, 2, Mode::None, false);
}

#[test]
fn revoke_while_listing_stops_before_the_next_child_even_on_short_pages() {
    interrupt_at(Stage::Enumerate, 2, Mode::None, false);
}

#[test]
fn natural_order_precedes_paging_grouping_and_single_name_lookup() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    for n in (1..=201).rev() {
        fs::write(root.path().join(format!("file{n}.txt")), b"x").unwrap();
    }
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let q = super::super::tests::link(&h, s, root.path());
    let mut req = request(&q);
    req["groupBy"] = json!("type");
    let first = page(&h, s, &req).unwrap();
    assert_eq!(first["entries"][98]["name"], "file99.txt");
    assert_eq!(first["entries"][199]["name"], "file200.txt");
    assert_eq!(first["groups"][0]["count"], 201);
    let mut next = req.clone();
    next["snapshotId"] = first["snapshotId"].clone();
    next["offset"] = json!(200);
    let last = page(&h, s, &next).unwrap();
    assert_eq!(last["entries"].as_array().unwrap().len(), 1);
    assert_eq!(last["entries"][0]["name"], "file201.txt");
    next["groupKey"] = first["groups"][0]["key"].clone();
    assert_eq!(page(&h, s, &next).unwrap()["entries"], last["entries"]);
    for (name, len) in [("file99.txt", 200), ("file201.txt", 201)] {
        let listed = h
            .hub_project_folder_entries(s, &q.project_id, &q.folder_id, vec![], false, Some(name))
            .unwrap();
        assert_eq!(listed.entries.len(), len);
        assert_eq!(listed.entries.iter().filter(|e| e.name == name).count(), 1);
        assert_eq!(
            listed.entries.last().unwrap().name,
            format!("file{len}.txt")
        );
    }
}

#[test]
fn unicode_extension_hiding_matches_counts_grouping_summary_and_supplement() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    for name in ["a.Ä", "b.ä", "c.txt"] {
        fs::write(root.path().join(name), "合成").unwrap();
    }
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = super::super::tests::link(&host, s, root.path());
    let initial = host.hub_state_read(s).unwrap();
    let saved = host
        .hub_project_canvas_meta_save(
            s,
            &q.project_id,
            from_value(json!({"hiddenExts":["ä"]})).unwrap(),
            super::super::super::tests::write_guard(&initial, "hide"),
        )
        .unwrap();
    let mut req = request(&q);
    req["expectedRevision"] = json!(saved.revision);
    req["groupBy"] = json!("type");
    req["includeName"] = json!("a.Ä");
    let filtered = page(&host, s, &req).unwrap();
    assert_eq!(filtered["fileCount"], 1);
    assert_eq!(filtered["totalCount"], 1);
    assert_eq!(filtered["entries"][0]["name"], "c.txt");
    assert_eq!(filtered["groups"][0]["count"], 1);
    let summary = host
        .hub_project_folder_summary(s, &q.project_id, &q.folder_id, vec![], false)
        .unwrap();
    assert_eq!(summary.recursive_file_count, 1);
    req["showHidden"] = json!(true);
    let all = page(&host, s, &req).unwrap();
    assert_eq!(all["fileCount"], 3);
    assert_eq!(all["entries"][0]["ext"], "ä");
}

#[test]
fn pinned_and_timeline_priorities_still_outrank_numeric_name() {
    use std::time::{Duration, UNIX_EPOCH};
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    for (n, seconds) in [(1, 1), (2, 2), (10, 2), (30, 3), (40, 1)] {
        let file = fs::File::create(root.path().join(format!("文档{n}.txt"))).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_secs(1_700_000_000 + seconds))
            .unwrap();
    }
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let q = super::super::tests::link(&host, s, root.path());
    let initial = host.hub_state_read(s).unwrap();
    let styles = json!({"nodeStyles":{(format!("{}::",q.folder_id)):{"sortMode":"timeline"},(format!("{}::文档40.txt",q.folder_id)):{"pinned":true}}});
    let saved = host
        .hub_project_canvas_meta_save(
            s,
            &q.project_id,
            from_value(styles).unwrap(),
            super::super::super::tests::write_guard(&initial, "order"),
        )
        .unwrap();
    let mut req = request(&q);
    req["expectedRevision"] = json!(saved.revision);
    let view = page(&host, s, &req).unwrap();
    let names: Vec<_> = view["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "文档40.txt",
            "文档30.txt",
            "文档2.txt",
            "文档10.txt",
            "文档1.txt"
        ]
    );
}

#[test]
fn numeric_runs_have_a_total_order_even_with_zeroes_and_oversized_numbers() {
    let expected = [
        "a0",
        "a00",
        "A2",
        "a2",
        "a02",
        "a2b3",
        "a2b10",
        "a10",
        "a99999999999999999999",
        "a100000000000000000000",
    ];
    let mut actual = expected;
    actual.reverse();
    actual.sort_by_cached_key(|name| natural_name_key(name));
    assert_eq!(actual, expected);
}

mod orders;
