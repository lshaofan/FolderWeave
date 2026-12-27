use super::*;
use crate::session::workbench_hub::tests::write_guard;
use serde_json::{from_value, json, Value};
use tempfile::tempdir;
fn pick(h: &Desktop, s: &str, st: &HubState, p: &Path, role: &str) -> Value {
    json!(h
        .hub_register_library_pick(
            s,
            from_value(
                json!({"spaceId":st.space_id,"expectedRevision":st.revision,"purpose":role})
            )
            .unwrap(),
            p.into()
        )
        .unwrap())["pickId"]
        .clone()
}
fn preview(h: &Desktop, s: &str, st: &HubState, p: &Path) -> Value {
    let token = pick(h, s, st, p, "source");
    json!(h
        .hub_library_import_preview(
            s,
            from_value(
                json!({"spaceId":st.space_id,"expectedRevision":st.revision,"sourcePickId":token})
            )
            .unwrap()
        )
        .unwrap())
}
fn selection(preview: &Value, mode: &str) -> Value {
    let items:Vec<_>=preview["items"].as_array().unwrap().iter().filter(|v|v["duplicateOf"].is_null()).map(|v|json!({"rowId":v["rowId"],"title":"校正名","code":v["code"],"typeId":v["typeId"],"storageMode":mode})).collect();
    json!({"previewId":preview["previewId"],"items":items})
}
fn sources(h: &Desktop, s: &str, st: &HubState, id: &str) -> Value {
    json!(h
        .hub_library_sources(
            s,
            from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision,"itemId":id}))
                .unwrap()
        )
        .unwrap())
}
#[test]
fn real_directory_preview_correct_dedupe_and_replay_with_all_sources() {
    let home = tempdir().unwrap();
    let src = tempdir().unwrap();
    let p = &src.path().join("待导入");
    fs::create_dir(p).unwrap();
    for (d, bytes) in [("a", "甲"), ("b", "乙")] {
        fs::create_dir(p.join(d)).unwrap();
        fs::write(p.join(d).join("GB 50016-2014 建筑设计防火规范.txt"), bytes).unwrap();
    }
    fs::write(p.join("同内容副本.txt"), "甲").unwrap();
    fs::write(p.join("财务报表 现行有效.txt"), "财务").unwrap();
    fs::write(p.join(".密件"), "不得读取").unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let pr = preview(&h, s, &st, p);
    assert_eq!(pr["items"].as_array().unwrap().len(), 4);
    assert_eq!(pr["items"][0]["code"], "GB 50016-2014");
    assert_eq!(pr["items"][0]["title"], "建筑设计防火规范");
    assert_eq!(pr["items"][0]["sameNameConflict"], true);
    assert_eq!(pr["items"][2]["duplicateOf"], pr["items"][0]["rowId"]);
    assert_eq!(h.hub_state_read(s).unwrap().revision, st.revision);
    assert!(!pr.to_string().contains(p.to_str().unwrap()));
    let input = selection(&pr, "reference");
    let apply = || {
        h.hub_library_import_apply(
            s,
            from_value(input.clone()).unwrap(),
            write_guard(&st, "register"),
        )
    };
    let reply = apply().unwrap();
    let new = &reply.state;
    assert_eq!(new.library_items.len(), 3);
    assert!(new.library_items.iter().all(|x| x.title == "校正名"
        && x.validity == "unverified"
        && x.storage_mode == "reference"));
    assert_eq!(reply.items.len(), 4);
    assert_eq!(json!(reply), json!(apply().unwrap()));
    let id = &reply.items[0].item_id;
    assert_eq!(
        sources(&h, s, new, id)["sources"].as_array().unwrap().len(),
        2
    );
    let re = preview(&h, s, new, p);
    assert_eq!(re["items"][0]["existingItemId"], *id);
    assert_eq!(fs::read(p.join("同内容副本.txt")).unwrap(), "甲".as_bytes());
    assert!(!json!(reply).to_string().contains(p.to_str().unwrap()));
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
fn managed_copies_do_not_overwrite_and_survive_original_change_and_reboot() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let src = root.path().join("来件");
    let dest = root.path().join("托管");
    fs::create_dir(&dest).unwrap();
    fs::create_dir(&src).unwrap();
    fs::write(dest.join("已有.txt"), "不许覆盖").unwrap();
    for (folder, body) in [("甲", "版本一"), ("乙", "版本二")] {
        fs::create_dir(src.join(folder)).unwrap();
        fs::write(src.join(folder).join("已有.txt"), body).unwrap();
    }
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let mut input = selection(&preview(&h, s, &st, &src), "managed_copy");
    input["managedPickId"] = pick(&h, s, &st, &dest, "managed");
    let reply = h
        .hub_library_import_apply(s, from_value(input).unwrap(), write_guard(&st, "copy"))
        .unwrap();
    assert_eq!(reply.state.library_items.len(), 2);
    assert!(reply
        .state
        .library_items
        .iter()
        .all(|v| v.storage_mode == "managed_copy"));
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let after = h.hub_state_read(s).unwrap();
    assert_eq!(
        fs::read(dest.join("已有.txt")).unwrap(),
        "不许覆盖".as_bytes()
    );
    for row in reply.items {
        let current = sources(&h, s, &after, &row.item_id);
        let path = |p: &Path, entry: &Value| {
            entry["relPath"]
                .as_array()
                .unwrap()
                .iter()
                .fold(p.to_owned(), |d, item| d.join(item.as_str().unwrap()))
        };
        let original = path(&src, &current["sources"][0]);
        let managed = path(&dest, &current["managed"]);
        let expected = fs::read(&original).unwrap();
        assert_eq!(fs::read(&managed).unwrap(), expected);
        fs::write(original, "原件修改").unwrap();
        assert_eq!(fs::read(&managed).unwrap(), expected);
        let view = sources(&h, s, &after, &row.item_id);
        assert_eq!(view["managed"]["status"], "current");
        assert_eq!(view["sources"][0]["status"], "changed");
    }
}

fn sample() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let root = tempdir().unwrap();
    let src = root.path().join("选定");
    let dst = root.path().join("托管");
    fs::create_dir(&src).unwrap();
    fs::create_dir(&dst).unwrap();
    fs::write(src.join("原件.txt"), "不能认领替换件").unwrap();
    (root, src, dst)
}

#[test]
fn item_deletion_old_attach_and_private_restore_never_switch_imported_sources() {
    let home = tempdir().unwrap();
    let (_root, src, out) = sample();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let input = selection(&preview(&h, s, &st, &src), "reference");
    let imported = h
        .hub_library_import_apply(
            s,
            from_value(input.clone()).unwrap(),
            write_guard(&st, "initial"),
        )
        .unwrap();
    let id = &imported.items[0].item_id;
    let backup = h.hub_backup_create(s, None).unwrap();
    let restored = h.hub_backup_restore(s, &backup.id).unwrap();
    assert_eq!(
        sources(&h, s, &restored, id)["sources"][0]["status"],
        "current"
    );
    assert!(h
        .hub_library_attach_file_path(s, id, &src.join("原件.txt"), Some("managed_copy"))
        .is_err());
    assert!(h
        .hub_library_item_upsert(
            s,
            from_value(json!({"id":id,"storageMode":"managed_copy"})).unwrap()
        )
        .is_err());
    h.hub_package_export_to(s, &out, &Default::default())
        .unwrap();
    let dir = fs::read_dir(&out).unwrap().next().unwrap().unwrap().path();
    let raw = fs::read_to_string(dir.join("data.json")).unwrap();
    assert!(
        !raw.contains("libraryImport")
            && !raw.contains("lib-origin:")
            && !raw.contains(src.to_str().unwrap())
    );
    let other = tempdir().unwrap();
    let peer = Desktop::new(other.path().to_owned());
    let ps = &peer.current().unwrap().session;
    let imported = peer.hub_package_import_from(ps, &dir, None).unwrap().state;
    assert_eq!(sources(&peer, ps, &imported, id)["sources"], json!([]));
    let deleted = h.hub_library_item_delete(s, id).unwrap();
    assert!(fs::read(src.join("原件.txt")).is_ok());
    let replay = h
        .hub_library_import_apply(s, from_value(input).unwrap(), write_guard(&st, "initial"))
        .unwrap();
    assert_eq!(replay.state.revision, deleted.revision);
    assert!(replay.state.library_items.is_empty());
    assert!(preview(&h, s, &deleted, &src)["items"][0]["existingItemId"].is_null());
    let restored = h.hub_backup_restore(s, &backup.id).unwrap();
    assert_eq!(sources(&h, s, &restored, id)["sources"], json!([]));
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
fn crash_before_receipt_reuses_only_the_unchanged_batch_after_regrant() {
    for replace in [false, true] {
        let home = tempdir().unwrap();
        let (_root, src, dest) = sample();
        let run = |stop: bool| {
            let h = Desktop::new(home.path().into());
            let s = &h.current().unwrap().session;
            let st = h.hub_state_read(s).unwrap();
            assert!(st.library_items.is_empty());
            let mut payload = selection(&preview(&h, s, &st, &src), "managed_copy");
            payload["managedPickId"] = pick(&h, s, &st, &dest, "managed");
            managed::STOP_AFTER_PUBLISH.set(stop);
            h.hub_library_import_apply(
                s,
                from_value(payload).unwrap(),
                write_guard(&st, if stop { "first" } else { "retry" }),
            )
        };
        assert!(matches!(
            run(true),
            Err(Error::Query {
                code: "LIBRARY_OUTPUT_UNRECORDED"
            })
        ));
        let batch = fs::read_dir(&dest).unwrap().next().unwrap().unwrap().path();
        let entry = fs::read_dir(batch).unwrap().next().unwrap().unwrap().path();
        if replace {
            fs::rename(&entry, entry.with_extension("old")).unwrap();
            fs::write(&entry, "外来占位").unwrap();
            assert!(matches!(
                run(false),
                Err(Error::Query {
                    code: "MANAGED_COPY_CHANGED"
                })
            ));
            assert_eq!(fs::read(&entry).unwrap(), "外来占位".as_bytes());
        } else {
            assert_eq!(run(false).unwrap().state.library_items.len(), 1);
            assert_eq!(fs::read(&entry).unwrap(), "不能认领替换件".as_bytes());
        }
        assert_eq!(fs::read_dir(&dest).unwrap().count(), 1);
    }
}

#[test]
fn changed_bytes_stale_revisions_and_revoked_windows_are_rejected() {
    let home = tempdir().unwrap();
    let (_root, src, dest) = sample();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let request = selection(&preview(&h, s, &st, &src), "reference");
    let run = |host: &Desktop, st: &HubState| {
        host.hub_library_import_apply(
            s,
            from_value(request.clone()).unwrap(),
            write_guard(st, "check"),
        )
    };
    h.lock()
        .unwrap()
        .windows
        .insert("peer".into(), Window::default());
    assert!(run(&h.window("peer").unwrap(), &st).is_err());
    fs::rename(src.join("原件.txt"), dest.join("原件.txt")).unwrap();
    fs::copy(dest.join("原件.txt"), src.join("原件.txt")).unwrap();
    assert!(matches!(
        run(&h, &st),
        Err(Error::Query {
            code: "SOURCE_CHANGED"
        })
    ));
    let changed = h
        .hub_project_create(s, from_value(json!({"name":"另窗修改"})).unwrap())
        .unwrap();
    assert!(run(&h, &st).is_err());
    assert!(run(&h, &changed).is_err());
    let ro = h
        .change(|store| store.set_mode(s, AccessMode::ReadOnly))
        .unwrap();
    assert!(run(&h, &st).is_err());
    assert!(h.hub_register_library_pick(&ro.session,from_value(json!({"spaceId":st.space_id,"expectedRevision":changed.revision,"purpose":"source"})).unwrap(),src).is_err());
    assert!(h
        .hub_state_read(&ro.session)
        .unwrap()
        .library_items
        .is_empty());
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
fn drop_accepts_a_single_real_directory_not_a_file_or_alias() {
    use std::ffi::{c_char, CString};
    unsafe extern "C" {
        fn FWLibraryDirectory(path: *const c_char) -> bool;
    }
    let (_root, src, dest) = sample();
    let alias = dest.join("外链");
    std::os::unix::fs::symlink(&src, &alias).unwrap();
    let accepts = |path: &Path| {
        let c = CString::new(path.as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: 仅把测试目录的 NUL 结尾字符串传给同步验证器。
        unsafe { FWLibraryDirectory(c.as_ptr()) }
    };
    assert!(accepts(&src));
    assert!(!accepts(&alias));
    assert!(!accepts(&src.join("原件.txt")));
}

#[test]
fn grant_paths_never_become_project_paths_or_resurrect_after_removal() {
    let home = tempdir().unwrap();
    let (_root, src, _) = sample();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let input = selection(&preview(&h, s, &st, &src), "reference");
    let reply = h
        .hub_library_import_apply(s, from_value(input).unwrap(), write_guard(&st, "private"))
        .unwrap();
    assert!(!h
        .load_private_paths(&st.space_id)
        .unwrap()
        .values()
        .any(|p| p == &src.canonicalize().unwrap()));
    h.hub_library_item_delete(s, &reply.items[0].item_id)
        .unwrap();
    assert!(!h
        .all_private_paths(&st.space_id)
        .unwrap()
        .values()
        .any(|p| p == &src.canonicalize().unwrap()));
}
#[test]
fn removing_an_older_managed_entry_does_not_delete_its_copy() {
    let home = tempdir().unwrap();
    let (_root, src, _) = sample();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let state = h
        .hub_library_item_upsert(s, from_value(json!({"title":"早期托管"})).unwrap())
        .unwrap();
    let id = &state.library_items[0].id;
    let old = h.hub_backup_create(s, None).unwrap();
    h.hub_library_attach_file_path(s, id, &src.join("原件.txt"), Some("managed_copy"))
        .unwrap();
    let paths = h.load_private_paths(&state.space_id).unwrap();
    let file = &paths[&format!("lib:{id}")];
    let bytes = fs::read(file).unwrap();
    h.hub_library_item_delete(s, id).unwrap();
    assert_eq!(fs::read(file).unwrap(), bytes);
    assert!(matches!(
        h.hub_library_item_upsert(s, from_value(json!({"id":id,"title":"同号新建"})).unwrap()),
        Err(Error::Query { code: "NOT_FOUND" })
    ));
    // 合法旧档可恢复同号记录，但这不应重新授权此前保留的附件。
    h.hub_backup_restore(s, &old.id).unwrap();
    assert!(!h
        .load_private_paths(&state.space_id)
        .unwrap()
        .contains_key(&format!("lib:{id}")));
    fs::write(src.join("原件.txt"), "另一件").unwrap();
    h.hub_library_attach_file_path(s, id, &src.join("原件.txt"), Some("managed_copy"))
        .unwrap();
    assert_eq!(fs::read(file).unwrap(), bytes);
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
fn a_reference_can_be_upgraded_but_the_copy_cannot_be_redirected_or_silently_replaced() {
    let home = tempdir().unwrap();
    let (_root, src, dest) = sample();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let mut payload = selection(&preview(&h, s, &st, &src), "reference");
    let old = h
        .hub_library_import_apply(
            s,
            from_value(payload.clone()).unwrap(),
            write_guard(&st, "ref"),
        )
        .unwrap();
    payload["items"][0]["title"] = json!("操作号不能复用");
    assert!(matches!(
        h.hub_library_import_apply(s, from_value(payload).unwrap(), write_guard(&st, "ref")),
        Err(Error::Query {
            code: "OPERATION_CONFLICT"
        })
    ));
    let upgrade = |st: &HubState, dst: &Path, op: &str| {
        let mut input = selection(&preview(&h, s, st, &src), "managed_copy");
        input["managedPickId"] = pick(&h, s, st, dst, "managed");
        h.hub_library_import_apply(s, from_value(input).unwrap(), write_guard(st, op))
    };
    assert!(upgrade(&old.state, &src, "overlap").is_err());
    let reply = upgrade(&old.state, &dest, "upgrade").unwrap();
    let id = &old.items[0].item_id;
    assert_eq!(reply.items[0].item_id, *id);
    assert_eq!(reply.state.library_items.len(), 1);
    let info = sources(&h, s, &reply.state, id);
    let copied = info["managed"]["relPath"]
        .as_array()
        .unwrap()
        .iter()
        .fold(dest.clone(), |d, v| d.join(v.as_str().unwrap()));
    let other = dest.parent().unwrap().join("另一目录");
    fs::create_dir(&other).unwrap();
    assert!(matches!(
        upgrade(&reply.state, &other, "redirect"),
        Err(Error::Query {
            code: "STORAGE_MODE_CONFLICT"
        })
    ));
    fs::write(&copied, "已在外部更改").unwrap();
    assert!(matches!(
        upgrade(&reply.state, &dest, "modified"),
        Err(Error::Query {
            code: "MANAGED_COPY_CHANGED"
        })
    ));
    h.hub_library_item_delete(s, id).unwrap();
    assert_eq!(fs::read(&copied).unwrap(), "已在外部更改".as_bytes());
}

#[test]
fn final_publication_rechecks_a_reference_after_the_lock_free_hash_pass() {
    let home = tempdir().unwrap();
    let (_root, src, dest) = sample();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let payload = selection(&preview(&h, s, &st, &src), "reference");
    crate::session::workbench_hub::tests::reads::intervene(move || {
        fs::rename(src.join("原件.txt"), dest.join("原件.txt")).unwrap();
        fs::copy(dest.join("原件.txt"), src.join("原件.txt")).unwrap();
    });
    let result =
        h.hub_library_import_apply(s, from_value(payload).unwrap(), write_guard(&st, "race"));
    assert!(matches!(
        result,
        Err(Error::Query {
            code: "SOURCE_CHANGED"
        })
    ));
    assert_eq!(h.hub_state_read(s).unwrap().revision, st.revision);
}

fn rewrite_preserving_clock(path: &Path, data: &[u8]) {
    let before = fs::metadata(path).unwrap();
    assert_eq!(before.len(), data.len() as u64);
    fs::write(path, data).unwrap();
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(before.modified().unwrap())
        .unwrap();
}

#[test]
fn restored_mtime_and_same_length_do_not_authorize_changed_content() {
    let home = tempdir().unwrap();
    let (_root, src, _) = sample();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let payload = selection(&preview(&h, s, &st, &src), "reference");
    crate::session::workbench_hub::tests::reads::intervene(move || {
        rewrite_preserving_clock(&src.join("原件.txt"), "已经修改的文件".as_bytes());
    });
    let result =
        h.hub_library_import_apply(s, from_value(payload).unwrap(), write_guard(&st, "digest"));
    assert!(matches!(
        result,
        Err(Error::Query {
            code: "SOURCE_CHANGED"
        })
    ));
    assert_eq!(h.hub_state_read(s).unwrap().revision, st.revision);
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
fn mixed_publication_rechecks_references_before_receipt_and_reuses_the_copy() {
    use crate::session::workbench_hub::tests::reads::intervene;
    let home = tempdir().unwrap();
    let (_root, src, dest) = sample();
    let file = src.join("另件.txt");
    fs::write(&file, b"alpha").unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let pr = preview(&h, s, &st, &src);
    let mut input = selection(&pr, "managed_copy");
    let index = pr["items"]
        .as_array()
        .unwrap()
        .iter()
        .position(|v| v["relPath"][0] == "另件.txt")
        .unwrap();
    input["items"][index]["storageMode"] = json!("reference");
    input["managedPickId"] = pick(&h, s, &st, &dest, "managed");
    let submit = || {
        h.hub_library_import_apply(
            s,
            from_value(input.clone()).unwrap(),
            write_guard(&st, "mixed"),
        )
    };
    let changed = file.clone();
    intervene(move || intervene(move || rewrite_preserving_clock(&changed, b"bravo")));
    assert!(matches!(
        submit(),
        Err(Error::Query {
            code: "LIBRARY_OUTPUT_UNRECORDED"
        })
    ));
    assert!(h.hub_state_read(s).unwrap().library_items.is_empty());
    let before = fs::read_dir(&dest).unwrap().next().unwrap().unwrap().path();
    rewrite_preserving_clock(&file, b"alpha");
    assert_eq!(submit().unwrap().state.library_items.len(), 2);
    assert!(before.is_dir());
    assert_eq!(fs::read_dir(dest).unwrap().count(), 1);
}

#[test]
fn scan_limits_are_not_access_denials() {
    for depth in [false, true] {
        let home = tempdir().unwrap();
        let (_root, src, _) = sample();
        if depth {
            let dir = (0..33).fold(src.clone(), |d, _| d.join("d"));
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("file.txt"), "test").unwrap();
        } else {
            fs::File::create(src.join("过大.bin"))
                .unwrap()
                .set_len(64 * 1024 * 1024 + 1)
                .unwrap();
        }
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let st = h.hub_state_read(s).unwrap();
        let token = pick(&h, s, &st, &src, "source");
        let result = h.hub_library_import_preview(
            s,
            from_value(
                json!({"spaceId":st.space_id,"expectedRevision":st.revision,"sourcePickId":token}),
            )
            .unwrap(),
        );
        assert_eq!(json!(result.unwrap_err())["code"], "LIBRARY_LIMIT");
        assert_eq!(h.hub_state_read(s).unwrap().revision, st.revision);
    }
}

fn interrupt_removal(home: &tempfile::TempDir, h: &Desktop, st: &HubState) {
    let path = h.hub_state_path(&st.space_id);
    let parent = path.parent().unwrap().to_owned();
    let displaced = home.path().join("interrupted");
    crate::session::workbench_hub::tests::reads::intervene(move || {
        let tmp = fs::read_dir(parent)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .find(|f| f.extension().is_some_and(|s| s == "tmp"))
            .unwrap();
        fs::rename(tmp, displaced).unwrap();
    });
}

#[test]
fn removal_late_failure_clears_grants_and_allows_the_same_retry() {
    let home = tempdir().unwrap();
    let (_root, src, _) = sample();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let input = selection(&preview(&h, s, &st, &src), "reference");
    let created = h
        .hub_library_import_apply(
            s,
            from_value(input).unwrap(),
            write_guard(&st, "registered"),
        )
        .unwrap();
    let id = &created.items[0].item_id;
    let permit = Arc::downgrade(
        &h.active(s)
            .unwrap()
            .window(&h.label)
            .unwrap()
            .library_picks
            .reads,
    );
    interrupt_removal(&home, &h, &st);
    let submit = || h.library_item_delete(s, id, write_guard(&created.state, "remove"));
    assert!(matches!(
        submit(),
        Err(Error::Query {
            code: "ROOTS_REVOKED"
        })
    ));
    assert_eq!(permit.strong_count(), 0);
    assert_eq!(
        h.hub_state_read(s).unwrap().revision,
        created.state.revision
    );
    assert_eq!(
        sources(&h, s, &created.state, id)["sources"][0]["status"],
        "missing"
    );
    assert!(submit().unwrap().library_items.is_empty());
}

#[test]
fn two_windows_cannot_replay_an_edit_or_delete_over_newer_imports() {
    let home = tempdir().unwrap();
    let (_root, src, _) = sample();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let page = h
        .selected(s, h.begin(s).unwrap(), Some(&src))
        .unwrap()
        .unwrap();
    let peer = h.window(&h.detach(s, &page.cursor, None).unwrap()).unwrap();
    let st = h.hub_state_read(s).unwrap();
    let data = selection(&preview(&h, s, &st, &src), "reference");
    let imported = h
        .hub_library_import_apply(s, from_value(data).unwrap(), write_guard(&st, "registered"))
        .unwrap();
    let id = &imported.items[0].item_id;
    let prev = &imported.state;
    assert!(matches!(
        peer.hub_require_writable_library_item(s, id),
        Err(Error::Query {
            code: "STORAGE_MODE_CONFLICT"
        })
    ));
    let edit = |h: &Desktop, st: &HubState, op: &str, title: &str| {
        h.library_item_upsert(
            s,
            from_value(json!({"id":id,"title":title})).unwrap(),
            write_guard(st, op),
        )
    };
    let latest = edit(&h, prev, "edit", "校正").unwrap();
    assert_eq!(
        edit(&peer, prev, "edit", "校正").unwrap().revision,
        latest.revision
    );
    assert!(matches!(
        edit(&peer, prev, "edit", "错值"),
        Err(Error::Query {
            code: "OPERATION_CONFLICT"
        })
    ));
    assert!(matches!(
        peer.library_item_delete(s, id, write_guard(prev, "old-remove")),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    assert!(matches!(
        edit(&peer, prev, "old-edit", "迟到"),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    let mut wrong = write_guard(&latest, "wrong");
    wrong.space_id.push_str("-other");
    assert!(matches!(
        peer.library_item_delete(s, id, wrong),
        Err(Error::Workspace(WorkspaceError::StaleSession))
    ));
    let g = write_guard(&latest, "remove");
    let removed = h.library_item_delete(s, id, g.clone()).unwrap();
    assert!(removed.library_items.is_empty());
    assert_eq!(
        peer.library_item_delete(s, id, g).unwrap().revision,
        removed.revision
    );
    assert!(matches!(
        edit(&peer, &removed, "revive", "迟到"),
        Err(Error::Query { code: "NOT_FOUND" })
    ));
    assert!(edit(&peer, prev, "edit", "校正")
        .unwrap()
        .library_items
        .is_empty());
    let add = || {
        peer.library_item_upsert(
            s,
            from_value(json!({"title":"新建"})).unwrap(),
            write_guard(&removed, "add"),
        )
    };
    let new = add().unwrap();
    assert_ne!(new.library_items[0].id, *id);
    assert_eq!(new, add().unwrap());
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
fn interrupted_deletion_of_one_managed_record_does_not_share_or_revoke_sibling_access() {
    for shared_legacy in [false, true] {
        let home = tempdir().unwrap();
        let (_root, src, dest) = sample();
        fs::write(src.join("A-copy.txt"), "不能认领替换件").unwrap();
        fs::write(src.join("B.txt"), "独立内容").unwrap();
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let st = h.hub_state_read(s).unwrap();
        let mut input = selection(&preview(&h, s, &st, &src), "managed_copy");
        input["managedPickId"] = pick(&h, s, &st, &dest, "managed");
        let reply = h
            .hub_library_import_apply(s, from_value(input).unwrap(), write_guard(&st, "register"))
            .unwrap();
        let a = &reply.items[0].item_id;
        let b = &reply.items[1].item_id;
        assert_ne!(a, b);
        let mut saved = h.load_hub_state_raw(&st.space_id).unwrap();
        let mut paths = h.all_private_paths(&st.space_id).unwrap();
        if shared_legacy {
            // 模拟试验版在同一次目录授权下，所有资料行共用来源键及托管键。
            let shared_src = format!("{RESERVED}{}", Uuid::new_v4());
            let shared_dest = format!("{RESERVED}{}", Uuid::new_v4());
            paths.retain(|id, _| !id.starts_with(RESERVED));
            paths.insert(shared_src.clone(), src.canonicalize().unwrap());
            paths.insert(shared_dest.clone(), dest.canonicalize().unwrap());
            for record in saved.library_import.records.values_mut() {
                for origin in &mut record.sources {
                    origin.path_id = shared_src.clone();
                }
                record.managed.as_mut().unwrap().path_id = shared_dest.clone();
            }
            h.persist_hub_state(&mut saved).unwrap();
        }
        let legacy_path = src.join("B.txt");
        paths.insert("lib:other".into(), legacy_path.clone());
        atomic_write_json(&h.hub_paths_file(&st.space_id), &paths).unwrap();
        let inspect = |h: &Desktop, s: &str, state: &HubState, id: &str, expected: &str| {
            let result = sources(h, s, state, id);
            let originals = result["sources"].as_array().unwrap();
            assert_eq!(originals.len(), if id == a { 2 } else { 1 });
            for item in originals {
                assert_eq!(item["status"], expected);
            }
            assert_eq!(result["managed"]["status"], expected);
        };
        inspect(&h, s, &saved, a, "current");
        inspect(&h, s, &saved, b, "current");
        let guard = write_guard(&saved, "revoke-a");
        interrupt_removal(&home, &h, &saved);
        assert!(matches!(
            h.library_item_delete(s, a, guard.clone()),
            Err(Error::Query {
                code: "ROOTS_REVOKED"
            })
        ));
        drop(h);
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let resumed = h.hub_state_read(s).unwrap();
        assert_eq!(resumed.revision, saved.revision);
        inspect(&h, s, &resumed, a, "missing");
        inspect(&h, s, &resumed, b, "current");
        let committed = h.library_item_delete(s, a, guard.clone()).unwrap();
        assert_eq!(committed.library_items.len(), 1);
        assert_eq!(committed.library_items[0].id, *b);
        assert_eq!(
            h.library_item_delete(s, a, guard).unwrap().revision,
            committed.revision
        );
        inspect(&h, s, &committed, b, "current");
        assert_eq!(
            h.load_private_paths(&st.space_id).unwrap()["lib:other"],
            legacy_path
        );
        assert_eq!(
            fs::read_dir(fs::read_dir(&dest).unwrap().next().unwrap().unwrap().path())
                .unwrap()
                .count(),
            2
        );
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
fn interrupted_managed_copy_recovers_original_names_when_primary_source_changes() {
    use std::os::unix::fs::MetadataExt;
    fn snapshot(dir: &Path) -> Vec<(String, u64, Vec<u8>)> {
        let mut files: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| {
                let p = e.unwrap().path();
                (
                    p.file_name().unwrap().to_str().unwrap().to_owned(),
                    fs::metadata(&p).unwrap().ino(),
                    fs::read(&p).unwrap(),
                )
            })
            .collect();
        files.sort();
        files
    }
    for missing in [false, true] {
        let home = tempdir().unwrap();
        let (root, src, dest) = sample();
        fs::rename(src.join("原件.txt"), src.join("A.txt")).unwrap();
        fs::copy(src.join("A.txt"), src.join("C.txt")).unwrap();
        fs::write(src.join("B.txt"), b"another").unwrap();
        let original = snapshot(&src);
        let run = |first: bool| {
            let h = Desktop::new(home.path().into());
            let s = &h.current().unwrap().session;
            let st = h.hub_state_read(s).unwrap();
            assert!(st.library_items.is_empty());
            let preview = preview(&h, s, &st, &src);
            let mut input = selection(&preview, "managed_copy");
            assert_eq!(input["items"].as_array().unwrap().len(), 2);
            if first {
                input["items"][0]["rowId"] = preview["items"][2]["rowId"].clone();
            }
            input["managedPickId"] = pick(&h, s, &st, &dest, "managed");
            managed::STOP_AFTER_PUBLISH.set(first);
            h.hub_library_import_apply(
                s,
                from_value(input).unwrap(),
                write_guard(&st, if first { "first" } else { "retry" }),
            )
        };
        assert!(matches!(
            run(true),
            Err(Error::Query {
                code: "LIBRARY_OUTPUT_UNRECORDED"
            })
        ));
        let batch = fs::read_dir(&dest).unwrap().next().unwrap().unwrap().path();
        let ino = fs::metadata(&batch).unwrap().ino();
        let published = snapshot(&batch);
        assert_eq!(published.len(), 2);
        assert_eq!(published[0].0, "001-B.txt");
        assert_eq!(published[1].0, "002-C.txt");
        if missing {
            let moved = root.path().join("已移走");
            fs::rename(&batch, &moved).unwrap();
            assert!(matches!(
                run(false),
                Err(Error::Query {
                    code: "MANAGED_COPY_CHANGED"
                })
            ));
            assert_eq!(fs::read_dir(&dest).unwrap().count(), 0);
            assert_eq!(snapshot(&moved), published);
        } else {
            let reply = run(false).unwrap();
            assert_eq!(fs::read_dir(&dest).unwrap().count(), 1);
            assert_eq!(fs::metadata(&batch).unwrap().ino(), ino);
            assert_eq!(snapshot(&batch), published);
            assert_eq!(reply.items.len(), 3);
            assert_eq!(reply.state.library_items.len(), 2);
            let h = Desktop::new(home.path().into());
            let s = &h.current().unwrap().session;
            for (index, (name, origins)) in
                [("002-C.txt", 2), ("001-B.txt", 1)].into_iter().enumerate()
            {
                let detail = sources(&h, s, &reply.state, &reply.items[index].item_id);
                assert_eq!(detail["managed"]["status"], "current");
                assert_eq!(detail["managed"]["relPath"][1], name);
                let rows = detail["sources"].as_array().unwrap();
                assert_eq!(rows.len(), origins);
                assert!(rows.iter().all(|item| item["status"] == "current"));
            }
        }
        assert_eq!(snapshot(&src), original);
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
fn new_import_after_completed_removal_never_adopts_the_previous_batch() {
    use std::os::unix::fs::MetadataExt;
    let home = tempdir().unwrap();
    let (_root, src, dest) = sample();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let save = |state: &HubState, op: &str| {
        let mut input = selection(&preview(&h, s, state, &src), "managed_copy");
        input["managedPickId"] = pick(&h, s, state, &dest, "managed");
        let reply = h
            .hub_library_import_apply(s, from_value(input).unwrap(), write_guard(state, op))
            .unwrap();
        let id = &reply.items[0].item_id;
        let detail = sources(&h, s, &reply.state, id);
        let file = detail["managed"]["relPath"]
            .as_array()
            .unwrap()
            .iter()
            .fold(dest.clone(), |p, n| p.join(n.as_str().unwrap()));
        (reply.state, id.clone(), file)
    };
    let (created, old_id, old_file) = save(&h.hub_state_read(s).unwrap(), "first");
    let old_ino = fs::metadata(&old_file).unwrap().ino();
    let removed = h
        .library_item_delete(s, &old_id, write_guard(&created, "remove"))
        .unwrap();
    let (_, new_id, new_file) = save(&removed, "fresh");
    assert_ne!(new_id, old_id);
    assert_eq!(fs::metadata(old_file).unwrap().ino(), old_ino);
    assert_ne!(fs::metadata(new_file).unwrap().ino(), old_ino);
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 2);
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn import_to_ready(home: &tempfile::TempDir, src: &Path, dest: &Path) -> Result<Reply> {
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let state = h.hub_state_read(s).unwrap();
    assert!(state.library_items.is_empty());
    let mut payload = selection(&preview(&h, s, &state, src), "managed_copy");
    payload["managedPickId"] = pick(&h, s, &state, dest, "managed");
    h.hub_library_import_apply(
        s,
        from_value(payload).unwrap(),
        write_guard(&state, "interrupted"),
    )
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
fn ready_interruption_reuses_only_the_proven_unpublished_directory() {
    use std::os::unix::fs::MetadataExt;
    for replace in [false, true] {
        let home = tempdir().unwrap();
        let (root, src, dest) = sample();
        let run = || import_to_ready(&home, &src, &dest);
        managed::READY_FAULT.set(Some(managed::ReadyFault::Interrupt));
        let err = std::panic::catch_unwind(run).unwrap_err();
        assert!(matches!(
            err.downcast_ref::<managed::ReadyFault>(),
            Some(managed::ReadyFault::Interrupt)
        ));
        let stage = fs::read_dir(&dest).unwrap().next().unwrap().unwrap().path();
        assert!(stage
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with(".folderweave-recovery-"));
        let before = fs::metadata(&stage).unwrap().ino();
        let entry = stage.join("001-原件.txt");
        let before_entry = fs::metadata(&entry).unwrap().ino();
        if replace {
            let moved = root.path().join("外部保留");
            fs::rename(&stage, &moved).unwrap();
            fs::create_dir(&stage).unwrap();
            fs::copy(moved.join("001-原件.txt"), &entry).unwrap();
            let foreign = fs::metadata(&entry).unwrap().ino();
            assert!(matches!(
                run(),
                Err(Error::Query {
                    code: "MANAGED_COPY_CHANGED"
                })
            ));
            assert_eq!(fs::metadata(&entry).unwrap().ino(), foreign);
            assert_eq!(fs::read_dir(&dest).unwrap().count(), 1);
            fs::rename(&stage, root.path().join("外来目录")).unwrap();
            fs::rename(&moved, &stage).unwrap();
        }
        let reply = run().unwrap();
        assert_eq!(reply.state.library_items.len(), 1);
        assert!(!stage.exists());
        let batch = fs::read_dir(&dest).unwrap().next().unwrap().unwrap().path();
        assert!(batch
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("织档资料-"));
        assert_eq!(fs::metadata(&batch).unwrap().ino(), before);
        assert_eq!(
            fs::metadata(batch.join("001-原件.txt")).unwrap().ino(),
            before_entry
        );
        assert_eq!(fs::read_dir(&dest).unwrap().count(), 1);
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
fn ready_rejected_and_discarded_can_publish_once_on_retry() {
    let home = tempdir().unwrap();
    let (_root, src, dest) = sample();
    let run = || import_to_ready(&home, &src, &dest);
    managed::READY_FAULT.set(Some(managed::ReadyFault::RejectJournal));
    assert!(matches!(run(), Err(Error::Folder(BrowseError::StalePage))));
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 0);
    let reply = run().unwrap();
    assert_eq!(reply.state.library_items.len(), 1);
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 1);
    assert_eq!(
        fs::read(src.join("原件.txt")).unwrap(),
        "不能认领替换件".as_bytes()
    );
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
fn ready_rejection_before_host_records_failure_still_recovers_after_restart() {
    let home = tempdir().unwrap();
    let (_root, src, dest) = sample();
    let run = || import_to_ready(&home, &src, &dest);
    managed::READY_FAULT.set(Some(managed::ReadyFault::FailAfterReturn));
    let err = std::panic::catch_unwind(run).unwrap_err();
    assert!(matches!(
        err.downcast_ref::<managed::ReadyFault>(),
        Some(managed::ReadyFault::FailAfterReturn)
    ));
    let reply = run().unwrap();
    assert_eq!(reply.state.library_items.len(), 1);
    assert_eq!(fs::read_dir(dest).unwrap().count(), 1);
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
fn registered_ready_failure_preserves_slot_and_blocks_when_both_locations_are_missing() {
    let home = tempdir().unwrap();
    let (root, src, dest) = sample();
    let run = || import_to_ready(&home, &src, &dest);
    managed::READY_FAULT.set(Some(managed::ReadyFault::Reject));
    assert!(matches!(
        run(),
        Err(Error::Query {
            code: "LIBRARY_STAGING_REMAINS"
        })
    ));
    let stage = fs::read_dir(&dest).unwrap().next().unwrap().unwrap().path();
    let moved = root.path().join("原位之外");
    fs::rename(&stage, &moved).unwrap();
    assert!(matches!(
        run(),
        Err(Error::Query {
            code: "MANAGED_COPY_CHANGED"
        })
    ));
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 0);
    fs::rename(moved, stage).unwrap();
    assert_eq!(run().unwrap().state.library_items.len(), 1);
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 1);
}
