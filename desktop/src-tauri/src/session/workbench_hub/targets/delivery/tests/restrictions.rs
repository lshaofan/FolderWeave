use super::*;

fn finalize(
    h: &Desktop,
    s: &str,
    state: &HubState,
    q: &HubTargetQuery,
    current: &Value,
    prior: &Value,
) -> HubState {
    let edit = |state: &HubState, action: Value, targets: Vec<&Value>, op: &str| {
        let selections=targets.iter().map(|t|json!({"folderId":q.folder_id,"stableId":t["stableId"],"catalogRevision":t["catalogRevision"]})).collect::<Vec<_>>();
        h.hub_versions_edit(
            s,
            from_value(json!({"projectId":q.project_id,"action":action,"selections":selections}))
                .unwrap(),
            write_guard(state, op),
        )
        .unwrap()
    };
    let made = edit(
        state,
        json!({"op":"create","name":"交付稿","members":[prior["stableId"],current["stableId"]]}),
        vec![prior, current],
        "group",
    );
    let group = &made.version_index[&q.project_id].groups[0].id;
    edit(
        &made,
        json!({"op":"setFinal","groupId":group,"recordId":current["stableId"]}),
        vec![current],
        "final",
    )
}
#[test]
fn overlapping_grants_cannot_bypass_the_parent_or_child_scope() {
    for branch in ["子", "内部/资料"] {
        let (home, root, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
        let sub = root.path().join(branch);
        fs::create_dir_all(&sub).unwrap();
        events::new_file(sub.join("旧稿.txt"), b"draft");
        events::new_file(root.path().join("合同.txt"), b"contract");
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let (initial, mut q, mut wire) = setup(&h, s, root.path(), out.path());
        if branch == "子" {
            let old = endpoint(
                &h,
                s,
                &q,
                &q.folder_id,
                TargetKind::File,
                &["子", "旧稿.txt"],
            );
            finalize(&h, s, &initial, &q, &wire["selection"][0], &old);
        }
        let state = h
            .hub_project_link_folder_path(s, &q.project_id, &sub, None)
            .unwrap();
        q.expected_revision = state.revision;
        let child = &state.projects[0]
            .folders
            .iter()
            .find(|f| f.id != q.folder_id && f.id != wire["destination"]["folderId"])
            .unwrap()
            .id;
        wire["expectedRevision"] = json!(state.revision);
        let sibling = h
            .hub_delivery_preview(s, from_value(wire.clone()).unwrap())
            .unwrap();
        assert!(sibling.can_apply);
        for (folder, path) in [
            (child, vec!["旧稿.txt"]),
            (
                &q.folder_id,
                branch.split('/').chain(["旧稿.txt"]).collect(),
            ),
        ] {
            wire["folderId"] = json!(folder);
            wire["selection"][0] = endpoint(&h, s, &q, folder, TargetKind::File, &path);
            let p = h
                .hub_delivery_preview(s, from_value(wire.clone()).unwrap())
                .unwrap();
            assert!(!p.can_apply);
            assert_eq!(p.items[0].blocked_reason, Some("RESTRICTED"));
            assert!(p.items[0].sha256.is_none() && p.items[0].rel_path.is_none());
        }
    }
}
#[test]
fn missing_member_in_a_directory_needs_explicit_exclusion() {
    let (home, root, out, moved) = (
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
    );
    events::new_file(root.path().join("合同.txt"), b"contract");
    events::new_file(root.path().join("定稿.txt"), b"final");
    events::new_file(root.path().join("旧稿.txt"), b"old");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (initial, mut q, mut wire) = setup(&h, s, root.path(), out.path());
    let absent = endpoint(&h, s, &q, &q.folder_id, TargetKind::File, &["定稿.txt"]);
    let old = endpoint(&h, s, &q, &q.folder_id, TargetKind::File, &["旧稿.txt"]);
    let saved = finalize(&h, s, &initial, &q, &absent, &old);
    q.expected_revision = saved.revision;
    wire["expectedRevision"] = json!(saved.revision);
    events::rename(root.path().join("定稿.txt"), moved.path().join("定稿.txt"));
    wire["selection"][0] = endpoint(&h, s, &q, &q.folder_id, TargetKind::Folder, &[]);
    let p = h
        .hub_delivery_preview(s, from_value(wire.clone()).unwrap())
        .unwrap();
    assert!(!p.can_apply);
    let missing = p
        .items
        .iter()
        .find(|x| x.stable_id == absent["stableId"])
        .unwrap();
    assert_eq!(missing.blocked_reason, Some("UNVERIFIED"));
    assert!(missing.rel_path.is_none() && missing.sha256.is_none());
    wire["exclude"] = json!([missing.stable_id, old["stableId"]]);
    let p = h
        .hub_delivery_preview(s, from_value(wire).unwrap())
        .unwrap();
    assert!(p.can_apply);
    assert_eq!(p.items.len(), 1);
}
#[test]
fn output_visibility_includes_the_package_and_all_sidecars() {
    for (mode, name, hidden) in [
        ("zip", "内部交接", ""),
        ("zip", "交接资料", "zip"),
        ("folder", "交接资料", "json"),
        ("folder", "交接资料", "csv"),
    ] {
        let (home, root, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
        events::new_file(root.path().join("合同.txt"), b"contract");
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let (state, q, mut wire) = setup(&h, s, root.path(), out.path());
        if !hidden.is_empty() {
            let mut meta = state.projects[0].canvas_meta.clone();
            meta.hidden_exts.push(hidden.into());
            let saved = h
                .hub_project_canvas_meta_save(s, &q.project_id, meta, write_guard(&state, "hide"))
                .unwrap();
            wire["expectedRevision"] = json!(saved.revision);
        }
        wire["mode"] = json!(mode);
        wire["outputName"] = json!(name);
        assert!(matches!(
            h.hub_delivery_preview(s, from_value(wire).unwrap()),
            Err(Error::Query {
                code: "INVALID_INPUT"
            })
        ));
        assert!(fs::read_dir(out.path()).unwrap().next().is_none());
    }
}
#[test]
fn explicit_sensitive_text_and_nested_metadata_cannot_be_acknowledged_away() {
    let nested = weave_app::archive::build_zip_bytes(&[(
        "docProps/custom.xml",
        b"<value>owner@example.invalid</value>",
    )])
    .unwrap();
    let archive = weave_app::archive::build_zip_bytes(&[("files/report.docx", &nested)]).unwrap();
    for bytes in [
        "内部成本 23 元".as_bytes(),
        b"path: /Users/user/test",
        b"worker@example.invalid",
        b"tel 13800138000",
        archive.as_slice(),
    ] {
        let (home, root, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
        events::new_file(root.path().join("合同.txt"), bytes);
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let (state, _, mut wire) = setup(&h, s, root.path(), out.path());
        for mode in ["zip", "folder"] {
            wire["mode"] = json!(mode);
            let p = h
                .hub_delivery_preview(s, from_value(wire.clone()).unwrap())
                .unwrap();
            assert!(!p.can_apply);
            assert_eq!(p.items[0].blocked_reason, Some("RESTRICTED"));
            assert!(p.items[0].sha256.is_none() && p.items[0].rel_path.is_none());
            assert!(matches!(
                h.hub_delivery_apply(s, &p.preview_id, true, true, write_guard(&state, "ship")),
                Err(Error::Query {
                    code: "DELIVERY_BLOCKED"
                })
            ));
        }
        assert!(fs::read_dir(out.path()).unwrap().next().is_none());
    }
}

fn interrupted_commit(phase: &str) {
    let (home, root, out, moved) = (
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
    );
    events::new_file(root.path().join("合同.txt"), b"contract");
    let dir = out.path().join("收件");
    events::create(&dir, |d| fs::create_dir(d).unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (state, q, mut wire) = setup(&h, s, root.path(), out.path());
    wire["destination"] = endpoint(
        &h,
        s,
        &q,
        wire["destination"]["folderId"].as_str().unwrap(),
        TargetKind::Folder,
        &["收件"],
    );
    let p = h
        .hub_delivery_preview(s, from_value(wire).unwrap())
        .unwrap();
    let old = moved.path().join("原目录");
    let target = dir.clone();
    let foreign = old.clone();
    let replace = move |_: &Path| {
        fs::rename(&target, foreign).unwrap();
        fs::create_dir(&target).unwrap();
        fs::write(target.join("外来.txt"), b"foreign").unwrap();
    };
    match phase {
        "before" => apply::AFTER_READY.set(Some(Box::new(replace))),
        "after" => apply::AFTER_PUBLISH.set(Some(Box::new(replace))),
        "damaged" => {
            let dir = dir.clone();
            apply::AFTER_READY.set(Some(Box::new(move |_| {
                let tmp = fs::read_dir(dir).unwrap().next().unwrap().unwrap().path();
                fs::write(tmp, b"foreign").unwrap();
            })))
        }
        _ => apply::AFTER_PUBLISH.set(Some(Box::new(|tmp| fs::remove_file(tmp).unwrap()))),
    }
    let result = h.hub_delivery_apply(s, &p.preview_id, true, true, write_guard(&state, "ship"));
    let expected = if matches!(phase, "before" | "damaged") {
        "DELIVERY_STAGING_REMAINS"
    } else {
        "DELIVERY_OUTPUT_UNRECORDED"
    };
    assert!(
        matches!(&result,Err(Error::Query{code}) if *code==expected),
        "{:?}",
        result.err()
    );
    let saved = h.load_hub_state_raw(&q.space_id).unwrap();
    assert_eq!(saved.revision, state.revision);
    assert!(saved.deliveries.is_empty() && saved.operations.is_empty());
    if matches!(phase, "before" | "after") {
        assert_eq!(fs::read(dir.join("外来.txt")).unwrap(), b"foreign");
        assert_eq!(old.join("交接资料.zip").exists(), phase == "after");
        assert!(!dir.join("交接资料.zip").exists());
    } else if phase == "damaged" {
        let tmp = fs::read_dir(dir).unwrap().next().unwrap().unwrap().path();
        assert_eq!(fs::read(tmp).unwrap(), b"foreign");
    } else {
        assert!(dir.join("交接资料.zip").is_file());
    }
}
#[test]
fn move_after_ready_blocks_publication() {
    interrupted_commit("before");
}
#[test]
fn move_after_publish_prevents_a_receipt() {
    interrupted_commit("after");
}
#[test]
fn changed_stage_reports_a_possible_residue() {
    interrupted_commit("damaged");
}
#[test]
fn receipt_failure_reports_the_published_output() {
    interrupted_commit("receipt");
}

#[test]
fn office_relationships_do_not_hide_sensitive_metadata_or_block_safe_documents() {
    for (xml, allowed) in [
        ("<w:t>公开信息</w:t>", true),
        ("<w:t>内</w:t><w:t>部</w:t>", false),
    ] {
        let bytes = weave_app::archive::build_zip_bytes(&[
            ("_rels/.rels", b"<rels/>"),
            ("word/document.xml", xml.as_bytes()),
        ])
        .unwrap();
        assert_eq!(
            privacy::permitted("项目.docx", &bytes, &mut Default::default(), 0),
            allowed
        );
    }
}

mod markers;

#[test]
fn outbound_restricted_final_and_folder_stay_blocked_through_alias_and_unlink() {
    for parent in [false, true] {
        let (home, root, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
        let before = root.path().join("原名");
        fs::create_dir_all(before.join("子")).unwrap();
        events::new_file(before.join("合同.txt"), b"prior");
        events::new_file(before.join("子/定稿.txt"), b"final");
        events::new_file(before.join("普通.txt"), b"other");
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let (initial, mut q, wire) = setup(&h, s, &before, out.path());
        let target = endpoint(
            &h,
            s,
            &q,
            &q.folder_id,
            TargetKind::File,
            &["子", "定稿.txt"],
        );
        let state = finalize(&h, s, &initial, &q, &target, &wire["selection"][0]);
        q.expected_revision = state.revision;
        let restricted = if parent {
            endpoint(&h, s, &q, &q.folder_id, TargetKind::Folder, &["子"])
        } else {
            target
        };
        let key = format!("target:{}", restricted["stableId"].as_str().unwrap());
        let meta=from_value(json!({"nodeStyles":{(&key):{"visibility":if parent{"private"}else{"internal"},"target":restricted}}})).unwrap();
        let st = h
            .hub_project_canvas_meta_save(s, &q.project_id, meta, write_guard(&state, "private"))
            .unwrap();
        let check = |st: &HubState, folder: &str| {
            let mut q = q.clone();
            q.expected_revision = st.revision;
            let mut wire = wire.clone();
            wire["expectedRevision"] = json!(st.revision);
            wire["folderId"] = json!(folder);
            for (path, allow) in [(vec!["子", "定稿.txt"], false), (vec!["普通.txt"], true)] {
                wire["selection"][0] = endpoint(&h, s, &q, folder, TargetKind::File, &path);
                let pv = h
                    .hub_delivery_preview(s, from_value(wire.clone()).unwrap())
                    .unwrap();
                assert_eq!(pv.can_apply, allow, "{path:?}");
                if !allow {
                    assert_eq!(pv.items[0].blocked_reason, Some("RESTRICTED"));
                    assert!(pv.items[0].sha256.is_none() && pv.items[0].rel_path.is_none());
                }
            }
        };
        check(&st, &q.folder_id);
        let after = root.path().join("新名");
        events::rename(&before, &after);
        let st = h
            .hub_project_link_folder_path(s, &q.project_id, &after, None)
            .unwrap();
        let new = &st.projects[0].folders.last().unwrap().id;
        check(&st, new);
        let st = h
            .hub_project_unlink_folder(s, &q.project_id, &q.folder_id)
            .unwrap();
        check(&st, new);
        assert_eq!(fs::read_dir(out.path()).unwrap().count(), 0);
    }
}
