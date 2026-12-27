use super::*;

fn create(
    h: &Desktop,
    s: &str,
    state: &HubState,
    q: &HubTargetQuery,
    kind: &str,
    name: &str,
) -> Value {
    let mut input = ask(h, s, state, q, &[], "create");
    input.as_object_mut().unwrap().remove("sources");
    input["create"] = json!({"kind":kind,"name":name});
    input
}

#[test]
fn six_formats_require_confirmation_and_recover_across_restarts() {
    for kind in ["docx", "xlsx", "md", "csv", "txt", "folder"] {
        let (home, root, h, s, q) = fixture();
        let state = h.hub_state_read(&s).unwrap();
        let name = if kind == "folder" {
            "新建".to_string()
        } else {
            format!("新建.{kind}")
        };
        let output = root.path().join("out").join(&name);
        let v = preview(&h, &s, create(&h, &s, &state, &q, kind, "新建")).unwrap();
        assert_eq!(v["operation"], "create");
        assert_eq!(v["items"][0]["source"], Value::Null);
        assert_eq!(
            v["items"][0]["destination"]["relPath"],
            json!(["out", name])
        );
        assert_eq!(v["items"][0]["createKind"], kind);
        assert!(v["canApply"].as_bool().unwrap());
        assert!(!v.to_string().contains(root.path().to_str().unwrap()));
        let id = v["batchId"].as_str().unwrap();
        assert!(h
            .hub_transfer_apply(
                &s,
                write_guard(&state, "no"),
                v["previewId"].as_str().unwrap(),
                false
            )
            .is_err());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 3);
        assert!(!output.exists());
        let done = confirm(&h, &s, &state, &v, "create").unwrap();
        assert_eq!(confirm(&h, &s, &state, &v, "create").unwrap(), done);
        assert_eq!(
            h.hub_transfer_history(&s, &state.space_id).unwrap()[0].count,
            1
        );
        if kind == "folder" {
            assert!(output.is_dir())
        } else {
            let expected = match kind {
                "docx" => weave_preview::blank::docx().unwrap(),
                "xlsx" => weave_preview::blank::xlsx().unwrap(),
                "md" => b"# \n".to_vec(),
                "csv" => vec![239, 187, 191],
                _ => vec![],
            };
            assert_eq!(fs::read(&output).unwrap(), expected);
        }
        drop(h);
        let h = Desktop::new(home.path().into());
        let s = h.current().unwrap().session;
        let undo = preview(&h, &s, history(&done, id, "undo")).unwrap();
        let undone = confirm(&h, &s, &done, &undo, "undo").unwrap();
        assert!(!output.exists());
        let redo = preview(&h, &s, history(&undone, id, "redo")).unwrap();
        confirm(&h, &s, &undone, &redo, "redo").unwrap();
        assert!(output.exists());
    }
}

#[test]
fn legacy_create_must_not_bypass_guarded_confirmation() {
    let (_home, root, h, s, q) = fixture();
    assert!(matches!(
        h.hub_project_folder_create_item(&s, &q.project_id, &q.folder_id, vec![], "txt", "越权"),
        Err(Error::Query {
            code: "PREVIEW_REQUIRED"
        })
    ));
    assert!(!root.path().join("越权.txt").exists());
}

#[test]
fn create_rejects_invalid_names_and_occupied_or_replaced_destinations() {
    for mode in [
        "occupied", "parent", "git", "gitLate", "root", "readonly", "organize",
    ] {
        let (_home, root, h, s, q) = fixture();
        let state = h.hub_state_read(&s).unwrap();
        let out = root.path().join("out");
        let file = out.join("测试.DOCX");
        if mode == "git" {
            fs::create_dir(out.join(".git")).unwrap();
        }
        let input = create(&h, &s, &state, &q, "docx", "测试.DOCX");
        if mode == "git" {
            assert!(preview(&h, &s, input).is_err());
            assert!(!file.exists());
            continue;
        }
        if mode == "occupied" {
            for name in [
                "",
                "..",
                "a/b",
                "a:b",
                "AUX",
                " a",
                "a.",
                ".Git",
                ".folderweave",
                "foo\\bar",
                "x\n",
            ] {
                let mut bad = input.clone();
                bad["create"]["name"] = json!(name);
                assert!(preview(&h, &s, bad).is_err(), "{name}");
            }
        }
        let plan = preview(&h, &s, input.clone()).unwrap();
        assert_eq!(plan["items"][0]["name"], "测试.DOCX");
        match mode {
            "occupied" => fs::write(&file, b"other").unwrap(),
            "parent" => {
                fs::rename(&out, root.path().join("original")).unwrap();
                fs::create_dir(&out).unwrap();
            }
            "gitLate" => fs::create_dir(out.join(".git")).unwrap(),
            "root" => {
                h.hub_project_unlink_folder(&s, &q.project_id, &q.folder_id)
                    .unwrap();
            }
            "readonly" | "organize" => {
                let switched = h
                    .change(|store| {
                        store.set_mode(
                            &s,
                            if mode == "readonly" {
                                AccessMode::ReadOnly
                            } else {
                                AccessMode::Organize
                            },
                        )
                    })
                    .unwrap();
                assert!(preview(&h, &switched.session, input).is_err());
            }
            _ => unreachable!(),
        }
        assert!(confirm(&h, &s, &state, &plan, "no").is_err(), "{mode}");
        if mode == "occupied" {
            assert_eq!(fs::read(&file).unwrap(), b"other");
            let v = preview(&h, &s, create(&h, &s, &state, &q, "docx", "测试.DOCX")).unwrap();
            assert_eq!(v["items"][0]["conflict"], "TARGET_EXISTS");
        } else {
            assert!(!file.exists())
        }
    }
}

#[test]
fn changed_or_replaced_creation_and_nonempty_directory_are_never_taken_by_undo() {
    for kind in ["docx", "txt", "folder"] {
        let (_home, root, h, s, q) = fixture();
        let state = h.hub_state_read(&s).unwrap();
        let plan = preview(&h, &s, create(&h, &s, &state, &q, kind, "原件")).unwrap();
        let state = confirm(&h, &s, &state, &plan, "write").unwrap();
        let file = root
            .path()
            .join("out")
            .join(plan["items"][0]["name"].as_str().unwrap());
        let id = plan["batchId"].as_str().unwrap();
        let undo = preview(&h, &s, history(&state, id, "undo")).unwrap();
        match kind {
            "folder" => fs::write(file.join(".hidden"), b"child").unwrap(),
            "txt" => {
                fs::rename(&file, root.path().join("old")).unwrap();
                fs::write(&file, b"").unwrap();
            }
            _ => fs::write(&file, b"edited").unwrap(),
        }
        assert!(confirm(&h, &s, &state, &undo, "undo").is_err());
        let blocked = preview(&h, &s, history(&state, id, "undo")).unwrap();
        assert_eq!(blocked["canApply"], false);
        assert_eq!(blocked["items"][0]["conflict"], "SOURCE_CHANGED");
        assert!(file.exists());
        if kind == "folder" {
            assert_eq!(fs::read(file.join(".hidden")).unwrap(), b"child")
        }
    }
}

#[test]
fn interruption_before_receipt_or_after_publish_recovers_only_original_creation() {
    for before in [true, false] {
        let (home, root, h, s, q) = fixture();
        let state = h.hub_state_read(&s).unwrap();
        let plan = preview(&h, &s, create(&h, &s, &state, &q, "xlsx", "工作")).unwrap();
        let file = root.path().join("out/工作.xlsx");
        BEFORE_RECEIPT.set(before);
        STOP.set(!before);
        let interrupt = || {
            assert!(matches!(
                confirm(&h, &s, &state, &plan, "initial"),
                Err(Error::Query {
                    code: "TRANSFER_PENDING"
                })
            ));
        };
        if before {
            // 新建模板先写入根目录下的恢复槽，确认后才移动到 out。
            after_generated_write(root.path(), || {
                interrupt();
                let vault = fs::read_dir(root.path())
                    .unwrap()
                    .map(|e| e.unwrap().path())
                    .find(|p| {
                        p.file_name()
                            .unwrap()
                            .to_string_lossy()
                            .starts_with(".folderweave-recovery-")
                    })
                    .expect("应存在本次新建的恢复目录");
                fs::read_dir(vault).unwrap().next().unwrap().unwrap().path()
            });
        } else {
            weave_app::browser::catalog::test_fs_events::after_rename(&file, interrupt);
        }
        assert_eq!(file.exists(), !before);
        drop(h);
        let h = Desktop::new(home.path().into());
        let s = h.current().unwrap().session;
        let pending = h.hub_state_read(&s).unwrap();
        let v = preview(
            &h,
            &s,
            history(&pending, plan["batchId"].as_str().unwrap(), "resume"),
        )
        .unwrap();
        assert_eq!(v["items"][0]["completed"], !before);
        let done = confirm(&h, &s, &pending, &v, "resume").unwrap();
        assert_eq!(confirm(&h, &s, &state, &plan, "initial").unwrap(), done);
        assert_eq!(
            fs::read(file).unwrap(),
            weave_preview::blank::xlsx().unwrap()
        );
    }
}

#[test]
fn interrupted_folder_publication_reserves_the_new_directory_until_resumed() {
    let (_home, root, h, s, q) = fixture();
    let state = h.hub_state_read(&s).unwrap();
    let v = preview(&h, &s, create(&h, &s, &state, &q, "folder", "暂存")).unwrap();
    STOP.set(true);
    assert!(matches!(
        confirm(&h, &s, &state, &v, "create"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    let state = h.hub_state_read(&s).unwrap();
    let mut child = create(&h, &s, &state, &q, "txt", "其他");
    child["destination"]["relPath"] = json!(["out", "暂存"]);
    assert!(matches!(
        preview(&h, &s, child),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    let resume = preview(
        &h,
        &s,
        history(&state, v["batchId"].as_str().unwrap(), "resume"),
    )
    .unwrap();
    confirm(&h, &s, &state, &resume, "resume").unwrap();
    assert_eq!(
        fs::read_dir(root.path().join("out/暂存")).unwrap().count(),
        0
    );
}

#[test]
fn late_occupant_and_parallel_window_cannot_steal_creation_or_undo() {
    let (_home, root, h, s, q) = fixture();
    let tab = h
        .selected(&s, h.begin(&s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let peer = h.window(&h.detach(&s, &tab.cursor, None).unwrap()).unwrap();
    let state = h.hub_state_read(&s).unwrap();
    let input = create(&h, &s, &state, &q, "txt", "并发");
    let first = preview(&h, &s, input.clone()).unwrap();
    let other = preview(&peer, &s, input).unwrap();
    let output = root.path().join("out/并发.txt");
    let collision = output.clone();
    BEFORE_MOVE.with(|f| {
        *f.borrow_mut() = Some(Box::new(move || fs::write(collision, b"other").unwrap()))
    });
    assert!(matches!(
        confirm(&h, &s, &state, &first, "one"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    assert!(confirm(&peer, &s, &state, &other, "two").is_err());
    assert_eq!(fs::read(&output).unwrap(), b"other");
    let pending = h.hub_state_read(&s).unwrap();
    let id = first["batchId"].as_str().unwrap();
    assert_eq!(
        preview(&h, &s, history(&pending, id, "resume")).unwrap()["canApply"],
        false
    );
    move_occupant(&output, &root.path().join("原占位"));
    let resume = preview_once(&h, &s, history(&pending, id, "resume")).unwrap();
    let done = confirm(&h, &s, &pending, &resume, "resume").unwrap();
    let undo = preview(&h, &s, history(&done, id, "undo")).unwrap();
    let changed = output.clone();
    BEFORE_MOVE
        .with(|f| *f.borrow_mut() = Some(Box::new(move || fs::write(changed, b"late").unwrap())));
    assert!(confirm(&h, &s, &done, &undo, "undo").is_err());
    assert_eq!(fs::read(&output).unwrap(), b"late");
}

#[test]
fn controlled_children_allow_parent_undo_and_ordered_redo_after_restart() {
    for action in ["copy", "create", "move"] {
        let (home, root, h, s, q) = fixture();
        let state = h.hub_state_read(&s).unwrap();
        let parent = preview(&h, &s, create(&h, &s, &state, &q, "folder", "A")).unwrap();
        let p_id = parent["batchId"].as_str().unwrap();
        let state = confirm(&h, &s, &state, &parent, "parent").unwrap();
        let mut input = if action == "create" {
            create(&h, &s, &state, &q, "txt", "b")
        } else {
            ask(&h, &s, &state, &q, &["b.txt"], action)
        };
        input["destination"]["relPath"] = json!(["out", "A"]);
        let child = preview(&h, &s, input).unwrap();
        let c_id = child["batchId"].as_str().unwrap();
        let state = confirm(&h, &s, &state, &child, "child").unwrap();
        let dir = root.path().join("out/A");
        assert!(dir.join("b.txt").exists());
        assert_eq!(
            preview(&h, &s, history(&state, p_id, "undo")).unwrap()["canApply"],
            false
        );
        let undo = preview(&h, &s, history(&state, c_id, "undo")).unwrap();
        let state = confirm(&h, &s, &state, &undo, "undo-child").unwrap();
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0, "{action}");
        let undo = preview(&h, &s, history(&state, p_id, "undo")).unwrap();
        assert_eq!(undo["canApply"], true, "{action}: {undo}");
        let mut state = confirm(&h, &s, &state, &undo, "undo-parent").unwrap();
        assert!(!dir.exists());
        drop(h);
        let h = Desktop::new(home.path().into());
        let s = h.current().unwrap().session;
        for (id, op) in [(p_id, "redo-parent"), (c_id, "redo-child")] {
            let rows = h.hub_transfer_history(&s, &state.space_id).unwrap();
            assert_eq!(
                rows.iter()
                    .find(|r| r.status == Status::Undone)
                    .unwrap()
                    .batch_id,
                id
            );
            let plan = preview(&h, &s, history(&state, id, "redo")).unwrap();
            state = confirm(&h, &s, &state, &plan, op).unwrap();
        }
        assert!(dir.join("b.txt").exists());
        assert_eq!(root.path().join("b.txt").exists(), action != "move");
    }
}

#[test]
fn external_directory_change_is_not_forgiven_by_controlled_children() {
    for phase in ["before", "during", "after", "replacement"] {
        let (_home, root, h, s, q) = fixture();
        let state = h.hub_state_read(&s).unwrap();
        let parent = preview(&h, &s, create(&h, &s, &state, &q, "folder", "A")).unwrap();
        let p_id = parent["batchId"].as_str().unwrap();
        let state = confirm(&h, &s, &state, &parent, "parent").unwrap();
        let dir = root.path().join("out/A");
        let touch = || {
            fs::File::open(&dir)
                .unwrap()
                .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(2_100_000_000))
                .unwrap()
        };
        if phase == "before" {
            touch();
        }
        let mut input = create(&h, &s, &state, &q, "txt", "b");
        input["destination"]["relPath"] = json!(["out", "A"]);
        let child = preview(&h, &s, input).unwrap();
        let c_id = child["batchId"].as_str().unwrap();
        let state = confirm(&h, &s, &state, &child, "child").unwrap();
        if phase == "during" {
            touch();
        }
        let undo = preview(&h, &s, history(&state, c_id, "undo")).unwrap();
        let state = confirm(&h, &s, &state, &undo, "undo-child").unwrap();
        if phase == "after" {
            touch();
        }
        if phase == "replacement" {
            fs::rename(&dir, root.path().join("original")).unwrap();
            fs::create_dir(&dir).unwrap();
        }
        let blocked = preview(&h, &s, history(&state, p_id, "undo")).unwrap();
        assert_eq!(blocked["canApply"], false, "{phase}");
        assert_eq!(blocked["items"][0]["conflict"], "SOURCE_CHANGED");
        assert!(dir.is_dir());
    }
}

#[test]
fn interrupted_move_out_of_a_created_parent_records_only_the_controlled_changes() {
    let (home, root, h, s, q) = fixture();
    let state = h.hub_state_read(&s).unwrap();
    let parent = preview(&h, &s, create(&h, &s, &state, &q, "folder", "A")).unwrap();
    let state = confirm(&h, &s, &state, &parent, "parent").unwrap();
    let mut child = create(&h, &s, &state, &q, "txt", "子件");
    child["destination"]["relPath"] = json!(["out", "A"]);
    let child = preview(&h, &s, child).unwrap();
    let state = confirm(&h, &s, &state, &child, "child").unwrap();
    let mut mv = ask(&h, &s, &state, &q, &["子件.txt"], "move");
    mv["sources"][0]["relPath"] = json!(["out", "A", "子件.txt"]);
    let mv = preview(&h, &s, mv).unwrap();
    STOP.set(true);
    assert!(matches!(
        confirm(&h, &s, &state, &mv, "move"),
        Err(Error::Query {
            code: "TRANSFER_PENDING"
        })
    ));
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = h.current().unwrap().session;
    let mut state = h.hub_state_read(&s).unwrap();
    let dir = root.path().join("out/A");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    for (plan, action, op) in [
        (&mv, "resume", "resume"),
        (&parent, "undo", "parent-undo"),
        (&parent, "redo", "parent-redo"),
        (&mv, "undo", "move-undo"),
        (&child, "undo", "child-undo"),
        (&parent, "undo", "parent-last"),
    ] {
        let v = preview(
            &h,
            &s,
            history(&state, plan["batchId"].as_str().unwrap(), action),
        )
        .unwrap();
        assert_eq!(v["canApply"], true, "{op}: {v}");
        state = confirm(&h, &s, &state, &v, op).unwrap();
    }
    assert!(!dir.exists());
}

#[test]
fn interrupted_before_created_never_reclaims_unknown_slots_or_occupied_destination() {
    for kind in ["docx", "folder"] {
        let (home, root, mut h, mut s, q) = fixture();
        let mut state = h.hub_state_read(&s).unwrap();
        let mut plan = preview(&h, &s, create(&h, &s, &state, &q, kind, "待续")).unwrap();
        let id = plan["batchId"].as_str().unwrap().to_string();
        let dest = root
            .path()
            .join("out")
            .join(plan["items"][0]["name"].as_str().unwrap());
        let mut retained = Vec::new();
        for op in ["first", "second"] {
            BEFORE_CREATED.set(true);
            assert!(matches!(
                confirm(&h, &s, &state, &plan, op),
                Err(Error::Query {
                    code: "TRANSFER_PENDING"
                })
            ));
            assert!(!dest.exists());
            drop(h);
            h = Desktop::new(home.path().into());
            s = h.current().unwrap().session;
            state = h.hub_state_read(&s).unwrap();
            let private = fs::read_dir(root.path())
                .unwrap()
                .map(|e| e.unwrap().path())
                .filter(|e| {
                    e.file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with(".folderweave-recovery-")
                })
                .collect::<Vec<_>>();
            assert_eq!(private.len(), retained.len() + 1);
            let vault = private
                .iter()
                .find(|v| !retained.iter().any(|(old, _)| old == *v))
                .unwrap();
            let slot = fs::read_dir(vault).unwrap().next().unwrap().unwrap().path();
            let unknown = if kind == "folder" {
                slot.join("外部占用")
            } else {
                slot
            };
            fs::write(&unknown, b"foreign").unwrap();
            retained.push((vault.clone(), unknown));
            fs::write(&dest, b"occupant").unwrap();
            let blocked = preview(&h, &s, history(&state, &id, "resume")).unwrap();
            assert_eq!(blocked["items"][0]["conflict"], "TARGET_EXISTS");
            assert_eq!(fs::read(&dest).unwrap(), b"occupant");
            move_occupant(&dest, &root.path().join(op));
            plan = preview(&h, &s, history(&state, &id, "resume")).unwrap();
            assert_eq!(plan["canApply"], true, "{plan}");
            assert_eq!(plan["items"][0]["completed"], false);
            assert_eq!(h.hub_state_read(&s).unwrap(), state);
            assert!(!dest.exists());
            assert_eq!(
                fs::read_dir(root.path()).unwrap().count(),
                3 + 2 * retained.len()
            );
        }
        let done = confirm(&h, &s, &state, &plan, "final").unwrap();
        assert_eq!(confirm(&h, &s, &state, &plan, "final").unwrap(), done);
        if kind == "folder" {
            assert_eq!(fs::read_dir(&dest).unwrap().count(), 0)
        } else {
            assert_eq!(
                fs::read(&dest).unwrap(),
                weave_preview::blank::docx().unwrap()
            )
        }
        let undo = preview(&h, &s, history(&done, &id, "undo")).unwrap();
        confirm(&h, &s, &done, &undo, "undo").unwrap();
        assert!(!dest.exists());
        for (_, unknown) in retained {
            assert_eq!(fs::read(unknown).unwrap(), b"foreign")
        }
    }
}

#[test]
fn permission_only_change_blocks_undo_even_if_the_target_is_still_writable() {
    use std::os::unix::fs::PermissionsExt;
    for kind in ["txt", "folder", "parent"] {
        let (_home, root, h, s, q) = fixture();
        let mut state = h.hub_state_read(&s).unwrap();
        let v = preview(
            &h,
            &s,
            create(
                &h,
                &s,
                &state,
                &q,
                if kind == "txt" { "txt" } else { "folder" },
                "目标",
            ),
        )
        .unwrap();
        let id = v["batchId"].as_str().unwrap();
        state = confirm(&h, &s, &state, &v, "create").unwrap();
        let path = root
            .path()
            .join("out")
            .join(v["items"][0]["name"].as_str().unwrap());
        let initial = fs::metadata(&path).unwrap();
        let changed = initial.permissions().mode() ^ 0o040;
        fs::set_permissions(&path, fs::Permissions::from_mode(changed)).unwrap();
        assert!(!fs::metadata(&path).unwrap().permissions().readonly());
        assert_eq!(
            initial.modified().unwrap(),
            fs::metadata(&path).unwrap().modified().unwrap()
        );
        if kind == "parent" {
            let mut input = create(&h, &s, &state, &q, "txt", "child");
            input["destination"]["relPath"] = json!(["out", "目标"]);
            let child = preview(&h, &s, input).unwrap();
            state = confirm(&h, &s, &state, &child, "child").unwrap();
            let undo = preview(
                &h,
                &s,
                history(&state, child["batchId"].as_str().unwrap(), "undo"),
            )
            .unwrap();
            state = confirm(&h, &s, &state, &undo, "undo-child").unwrap();
        }
        let blocked = preview(&h, &s, history(&state, id, "undo")).unwrap();
        assert_eq!(blocked["items"][0]["conflict"], "SOURCE_CHANGED", "{kind}");
        assert!(confirm(&h, &s, &state, &blocked, "refuse").is_err());
        assert_eq!(fs::metadata(path).unwrap().permissions().mode(), changed);
    }
}

// 先订阅再移走占位，等真实目录事件到达。后面的确认只调用一次。
fn move_occupant(from: &Path, to: &Path) {
    weave_app::browser::catalog::test_fs_events::after_rename(to, || fs::rename(from, to).unwrap());
}

#[test]
fn legacy_creation_without_mode_still_checks_identity_and_supports_undo() {
    for kind in ["txt", "folder"] {
        let (_home, root, h, s, q) = fixture();
        let initial = h.hub_state_read(&s).unwrap();
        let plan = preview(&h, &s, create(&h, &s, &initial, &q, kind, "旧件")).unwrap();
        let id = plan["batchId"].as_str().unwrap();
        let state = confirm(&h, &s, &initial, &plan, "old").unwrap();
        let mut raw = h.load_hub_state_raw(&state.space_id).unwrap();
        let mut old = json!(raw.transfers[id]);
        let stamp = &mut old["creation"]["ready"];
        assert!(stamp.as_object_mut().unwrap().remove("mode").is_some());
        raw.transfers
            .insert(id.to_owned(), from_value(old).unwrap());
        h.persist_hub_state(&mut raw).unwrap();
        let undo = preview(&h, &s, history(&raw, id, "undo")).unwrap();
        let undone = confirm(&h, &s, &raw, &undo, "undo-legacy").unwrap();
        let path = root
            .path()
            .join("out")
            .join(plan["items"][0]["name"].as_str().unwrap());
        assert!(!path.exists());
        let redo = preview(&h, &s, history(&undone, id, "redo")).unwrap();
        let redone = confirm(&h, &s, &undone, &redo, "redo-legacy").unwrap();
        fs::rename(&path, root.path().join("移出")).unwrap();
        if kind == "txt" {
            fs::write(&path, b"").unwrap()
        } else {
            fs::create_dir(&path).unwrap()
        }
        assert_eq!(
            preview(&h, &s, history(&redone, id, "undo")).unwrap()["canApply"],
            false
        );
    }
}

fn without_creation_modes(h: &Desktop, state: &HubState, id: &str) -> HubState {
    let mut raw = h.load_hub_state_raw(&state.space_id).unwrap();
    let mut old = json!(raw.transfers[id]);
    let c = &mut old["creation"];
    if let Some(ready) = c["ready"].as_object_mut() {
        assert!(ready.remove("mode").is_some());
    }
    assert!(c["stage"][1]["created"]
        .as_object_mut()
        .unwrap()
        .remove("mode")
        .is_some());
    raw.transfers
        .insert(id.to_owned(), from_value(old).unwrap());
    h.persist_hub_state(&mut raw).unwrap();
    raw
}

fn chmod_still_writable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(path).unwrap().permissions().mode();
    weave_app::browser::catalog::test_fs_events::after_metadata(path, || {
        fs::set_permissions(path, fs::Permissions::from_mode(mode ^ 0o040)).unwrap()
    });
    assert!(!fs::metadata(path).unwrap().permissions().readonly());
}

#[test]
fn legacy_creation_preview_binds_permissions_without_changing_history() {
    for kind in ["md", "folder"] {
        let (_home, root, h, s, q) = fixture();
        let state = h.hub_state_read(&s).unwrap();
        let plan = preview(&h, &s, create(&h, &s, &state, &q, kind, "旧件")).unwrap();
        let id = plan["batchId"].as_str().unwrap();
        let done = confirm(&h, &s, &state, &plan, "create").unwrap();
        let raw = without_creation_modes(&h, &done, id);
        let path = root
            .path()
            .join("out")
            .join(plan["items"][0]["name"].as_str().unwrap());
        let undo = preview(&h, &s, history(&raw, id, "undo")).unwrap();
        assert_eq!(undo["canApply"], true);
        assert_eq!(h.load_hub_state_raw(&raw.space_id).unwrap(), raw);
        chmod_still_writable(&path);
        assert!(
            confirm(&h, &s, &raw, &undo, "stale-undo").is_err(),
            "{kind}"
        );
        assert!(path.exists());
        assert_eq!(h.load_hub_state_raw(&raw.space_id).unwrap(), raw);

        events::rename(&path, root.path().join("原件"));
        if kind == "md" {
            events::new_file(&path, b"# \n");
        } else {
            events::create(&path, |p| fs::create_dir(p).unwrap());
        }
        let blocked = preview(&h, &s, history(&raw, id, "undo")).unwrap();
        assert_eq!(blocked["items"][0]["conflict"], "SOURCE_CHANGED");
    }
}

#[test]
fn legacy_creation_redo_keeps_verified_permissions_across_restart() {
    for kind in ["md", "folder"] {
        let (home, root, h, s, q) = fixture();
        let state = h.hub_state_read(&s).unwrap();
        let plan = preview(&h, &s, create(&h, &s, &state, &q, kind, "旧件")).unwrap();
        let id = plan["batchId"].as_str().unwrap();
        let done = confirm(&h, &s, &state, &plan, "create").unwrap();
        let undo = preview(&h, &s, history(&done, id, "undo")).unwrap();
        let undone = confirm(&h, &s, &done, &undo, "undo").unwrap();
        let raw = without_creation_modes(&h, &undone, id);
        let redo = preview(&h, &s, history(&raw, id, "redo")).unwrap();
        let redone = confirm(&h, &s, &raw, &redo, "redo").unwrap();
        drop(h);
        let path = root
            .path()
            .join("out")
            .join(plan["items"][0]["name"].as_str().unwrap());
        chmod_still_writable(&path);
        let h = Desktop::new(home.path().into());
        let s = h.current().unwrap().session;
        let blocked = preview(&h, &s, history(&redone, id, "undo")).unwrap();
        assert_eq!(blocked["items"][0]["conflict"], "SOURCE_CHANGED", "{kind}");
        assert!(path.exists());
    }
}

#[test]
fn legacy_creation_resume_rechecks_permissions_on_the_unpublished_slot() {
    for (kind, change) in [
        ("md", true),
        ("folder", true),
        ("md", false),
        ("folder", false),
    ] {
        let (home, root, h, s, q) = fixture();
        let state = h.hub_state_read(&s).unwrap();
        let plan = preview(&h, &s, create(&h, &s, &state, &q, kind, "旧件")).unwrap();
        let id = plan["batchId"].as_str().unwrap();
        BEFORE_RECEIPT.set(true);
        let generated = weave_app::browser::catalog::test_fs_events::after_generated_slot(
            root.path(),
            kind == "folder",
            || {
                assert!(matches!(
                    confirm(&h, &s, &state, &plan, "interrupt"),
                    Err(Error::Query {
                        code: "TRANSFER_PENDING"
                    })
                ));
                let vault = fs::read_dir(root.path())
                    .unwrap()
                    .map(|e| e.unwrap().path())
                    .find(|p| {
                        p.file_name()
                            .unwrap()
                            .to_string_lossy()
                            .starts_with(".folderweave-recovery-")
                    })
                    .unwrap();
                fs::read_dir(vault).unwrap().next().unwrap().unwrap().path()
            },
        );
        let raw = without_creation_modes(&h, &state, id);
        let stage = &json!(raw.transfers[id])["creation"]["stage"];
        let slot = root
            .path()
            .join(format!(
                ".folderweave-recovery-{}",
                stage[0]["id"].as_str().unwrap()
            ))
            .join(stage[1]["slot"].as_str().unwrap());
        assert_eq!(generated, slot);
        drop(h);
        let h = Desktop::new(home.path().into());
        let s = h.current().unwrap().session;
        let resume = preview(&h, &s, history(&raw, id, "resume")).unwrap();
        assert_eq!(resume["canApply"], true);
        let path = root
            .path()
            .join("out")
            .join(plan["items"][0]["name"].as_str().unwrap());
        if !change {
            let done = confirm(&h, &s, &raw, &resume, "resume").unwrap();
            if kind == "md" {
                assert_eq!(fs::read(&path).unwrap(), b"# \n");
            } else {
                assert!(path.is_dir());
            }
            chmod_still_writable(&path);
            let undo = preview(&h, &s, history(&done, id, "undo")).unwrap();
            assert_eq!(undo["items"][0]["conflict"], "SOURCE_CHANGED");
            continue;
        }
        chmod_still_writable(&slot);
        assert!(confirm(&h, &s, &raw, &resume, "resume").is_err(), "{kind}");
        assert!(slot.exists());
        assert!(!path.exists());
        assert_eq!(h.load_hub_state_raw(&raw.space_id).unwrap(), raw);
    }
}

#[test]
fn directory_ignore_after_creation_redacts_only_folder_activity_and_reports() {
    for kind in ["txt", "folder"] {
        let (_home, root, h, s, q) = fixture();
        let state = h.hub_state_read(&s).unwrap();
        let name = "青岚资料.txt";
        let v = preview(&h, &s, create(&h, &s, &state, &q, kind, name)).unwrap();
        let done = confirm(&h, &s, &state, &v, "new").unwrap();
        let page = h
            .selected(&s, h.begin(&s).unwrap(), Some(root.path()))
            .unwrap()
            .unwrap();
        let query = json!({"spaceId":done.space_id,"expectedRevision":done.revision,"projectId":q.project_id,"kinds":["file"]});
        let feed = || {
            json!(h
                .hub_activity_read(&s, from_value(query.clone()).unwrap())
                .unwrap())
        };
        assert_eq!(feed()["events"][0]["title"], name);
        let edit=from_value(json!({"version":1,"scope":"global","revision":h.ignore_current(&s,&page.cursor).unwrap().revision,
            "rules":[{"kind":"directory","value":name}],"followGit":true,"allowFile":false})).unwrap();
        h.ignore_save(&s, &page.cursor, edit).unwrap();
        let rows = feed();
        assert_eq!(rows["events"][0]["available"], kind == "txt");
        assert_eq!(rows.to_string().contains(name), kind == "txt");
        let mut request = query;
        request["format"] = json!("markdown");
        request["from"] = rows["today"].clone();
        request["to"] = rows["today"].clone();
        let preview = json!(h
            .hub_activity_report_preview(&s, from_value(request).unwrap())
            .unwrap());
        assert_eq!(preview["count"], 1);
        assert_eq!(preview.to_string().contains(name), kind == "txt");
    }
}

#[test]
fn nested_root_hides_new_file_activity_even_after_hiding_grant_is_revoked() {
    for select_parent in [true, false] {
        let (_home, root, h, s, mut q) = fixture();
        let child = root.path().join("out");
        events::create(child.join("out"), |p| fs::create_dir(p).unwrap());
        let state = h
            .hub_project_link_folder_path(&s, &q.project_id, &child, None)
            .unwrap();
        let child_id = state.projects[0]
            .folders
            .iter()
            .find(|r| r.id != q.folder_id)
            .unwrap()
            .id
            .clone();
        let hidden = if select_parent {
            format!("{child_id}::证据.txt")
        } else {
            format!("{}::out", q.folder_id)
        };
        let other = if select_parent {
            child_id
        } else {
            std::mem::replace(&mut q.folder_id, child_id)
        };
        let v = preview(&h, &s, create(&h, &s, &state, &q, "txt", "证据")).unwrap();
        let done = confirm(&h, &s, &state, &v, "create").unwrap();
        let feed = |st: &HubState| {
            json!(h.hub_activity_read(&s,from_value(json!({"spaceId":st.space_id,"projectId":q.project_id,"expectedRevision":st.revision,"kinds":["file"]})).unwrap()).unwrap())
        };
        assert!(feed(&done).to_string().contains("证据.txt"));
        let mut meta = HubProjectCanvasMeta::default();
        meta.node_styles.insert(
            hidden,
            HubCanvasNodeMeta {
                hidden: true,
                ..Default::default()
            },
        );
        let masked = h
            .hub_project_canvas_meta_save(&s, &q.project_id, meta, write_guard(&done, "hide"))
            .unwrap();
        assert!(!feed(&masked).to_string().contains("证据.txt"));
        let removed = h
            .hub_project_unlink_folder(&s, &q.project_id, &other)
            .unwrap();
        assert!(!feed(&removed).to_string().contains("证据.txt"));
    }
}

#[test]
fn activity_requires_batch_roots_even_if_folder_id_and_filename_are_reused() {
    for copy_to_other_root in [false, true] {
        let (_home, root, h, s, q) = fixture();
        let peers = tempdir().unwrap();
        let other = peers.path().join("other");
        let (state, request, name) = if copy_to_other_root {
            fs::create_dir(&other).unwrap();
            let state = h
                .hub_project_link_folder_path(&s, &q.project_id, &other, None)
                .unwrap();
            let id = &state.projects[0]
                .folders
                .iter()
                .find(|f| f.id != q.folder_id)
                .unwrap()
                .id;
            let dest = resolve(
                &h,
                &s,
                HubTargetQuery {
                    expected_revision: state.revision,
                    folder_id: id.clone(),
                    kind: TargetKind::Folder,
                    selector: Selector::Entry { rel_path: vec![] },
                    ..q.clone()
                },
            )
            .unwrap();
            let mut request = ask(&h, &s, &state, &q, &["合同.txt"], "copy");
            request["destination"] = json!({"projectId":q.project_id,"folderId":id,"relPath":[],"catalogRevision":dest.catalog_revision});
            (state, request, "合同.txt")
        } else {
            let state = h.hub_state_read(&s).unwrap();
            let request = create(&h, &s, &state, &q, "txt", "青岚说明");
            (state, request, "青岚说明.txt")
        };
        let v = preview(&h, &s, request).unwrap();
        let done = confirm(&h, &s, &state, &v, "apply").unwrap();
        let check = |st: &HubState, visible: bool| {
            let mut query = json!({"spaceId":st.space_id,"expectedRevision":st.revision,"projectId":q.project_id,"kinds":["file"]});
            let feed = json!(h
                .hub_activity_read(&s, from_value(query.clone()).unwrap())
                .unwrap());
            assert_eq!(feed["events"][0]["available"], visible);
            assert_eq!(feed.to_string().contains(name), visible);
            assert_eq!(
                feed.to_string().contains(v["batchId"].as_str().unwrap()),
                visible
            );
            query["format"] = json!("markdown");
            query["from"] = feed["today"].clone();
            query["to"] = feed["today"].clone();
            let report = json!(h
                .hub_activity_report_preview(&s, from_value(query).unwrap())
                .unwrap());
            assert_eq!(report["count"], 1);
            assert_eq!(report.to_string().contains(name), visible);
        };
        let relink = || {
            let st = h
                .hub_project_link_folder_path(&s, &q.project_id, root.path(), None)
                .unwrap();
            assert_eq!(st.projects[0].folders[0].id, q.folder_id);
            resolve(
                &h,
                &s,
                HubTargetQuery {
                    expected_revision: st.revision,
                    kind: TargetKind::Folder,
                    selector: Selector::Entry { rel_path: vec![] },
                    ..q.clone()
                },
            )
            .unwrap();
            st
        };
        check(&done, true);
        let original = peers.path().join("original");
        fs::rename(root.path(), &original).unwrap();
        fs::create_dir(root.path()).unwrap();
        fs::create_dir(root.path().join("out")).unwrap();
        let path = if copy_to_other_root {
            root.path().join(name)
        } else {
            root.path().join("out").join(name)
        };
        events::new_file(&path, b"replacement");
        check(&relink(), false);
        assert_eq!(fs::read(&path).unwrap(), b"replacement");
        fs::rename(root.path(), peers.path().join("replacement")).unwrap();
        events::rename(&original, root.path());
        check(&relink(), true);
    }
}

#[test]
fn outbound_report_hides_file_while_local_activity_remains_available() {
    let (_home, root, h, s, q) = fixture();
    let state = h.hub_state_read(&s).unwrap();
    let name = "青岚资料.txt";
    let v = preview(&h, &s, create(&h, &s, &state, &q, "txt", name)).unwrap();
    let done = confirm(&h, &s, &state, &v, "new").unwrap();
    let t=h.hub_target_resolve(&s,from_value(json!({"spaceId":done.space_id,"expectedRevision":done.revision,"projectId":q.project_id,"folderId":q.folder_id,"kind":"file","selector":{"by":"entry","relPath":["out",name]}})).unwrap()).unwrap();
    let key = format!("target:{}", t.stable_id);
    let meta=from_value(json!({"nodeStyles":{(&key):{"visibility":"internal","target":{"spaceId":done.space_id,"projectId":q.project_id,"folderId":q.folder_id,"kind":"file","stableId":t.stable_id,"catalogRevision":t.catalog_revision}}}})).unwrap();
    let st = h
        .hub_project_canvas_meta_save(&s, &q.project_id, meta, write_guard(&done, "internal"))
        .unwrap();
    let mut request = json!({"spaceId":st.space_id,"expectedRevision":st.revision,"projectId":q.project_id,"kinds":["file"]});
    let local = json!(h
        .hub_activity_read(&s, from_value(request.clone()).unwrap())
        .unwrap());
    assert!(local.to_string().contains(name));
    request["format"] = json!("markdown");
    request["from"] = local["today"].clone();
    request["to"] = local["today"].clone();
    let pv = json!(h
        .hub_activity_report_preview(&s, from_value(request.clone()).unwrap())
        .unwrap());
    assert!(!pv.to_string().contains(name), "{pv}");
    assert_eq!(pv["count"], 1);
    events::rename(
        root.path().join("out").join(name),
        root.path().join("out/新名.txt"),
    );
    let renamed=h.hub_target_resolve(&s,from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision,"projectId":q.project_id,"folderId":q.folder_id,"kind":"file","selector":{"by":"entry","relPath":["out","新名.txt"]}})).unwrap()).unwrap();
    assert_eq!(renamed.stable_id, t.stable_id);
    let pv = json!(h
        .hub_activity_report_preview(&s, from_value(request.clone()).unwrap())
        .unwrap());
    assert!(!pv.to_string().contains(name), "{pv}");
    assert_eq!(pv["count"], 1);

    let outside = tempdir().unwrap();
    events::rename(
        root.path().join("out/新名.txt"),
        outside.path().join("移出.txt"),
    );
    events::new_file(root.path().join("out/旁支.txt"), b"other");
    let refresh = || {
        h.hub_target_resolve(&s,from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision,"projectId":q.project_id,"folderId":q.folder_id,"kind":"file","selector":{"by":"entry","relPath":["out","旁支.txt"]}})).unwrap()).unwrap()
    };
    refresh();
    let check = || {
        let pv = json!(h
            .hub_activity_report_preview(&s, from_value(request.clone()).unwrap())
            .unwrap());
        assert!(!pv.to_string().contains(name), "{pv}");
        assert_eq!(pv["count"], 1);
    };
    check();
    events::new_file(root.path().join("out/新名.txt"), b"replacement");
    refresh();
    check();
}
