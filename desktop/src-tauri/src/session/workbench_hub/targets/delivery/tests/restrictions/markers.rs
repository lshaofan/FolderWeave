use super::*;

#[test]
fn names_and_cleaned_names_including_folders_packages_and_zip_members_use_one_policy() {
    let (home, root, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    let names = [
        "禁止外传.txt",
        "联系138-0013-8000.txt",
        "禁止（副本）外传.txt",
        "PRIVATE-label.txt",
    ];
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    events::new_file(root.path().join("合同.txt"), b"public");
    for name in names {
        events::new_file(root.path().join(name), b"payload");
    }
    fs::create_dir(root.path().join("禁止外传")).unwrap();
    events::new_file(root.path().join("禁止外传/公开.txt"), b"content");
    let (state, q, wire) = setup(&h, s, root.path(), out.path());
    for name in names {
        let mut input = wire.clone();
        input["selection"][0] = endpoint(&h, s, &q, &q.folder_id, TargetKind::File, &[name]);
        let p = h
            .hub_delivery_preview(s, from_value(input).unwrap())
            .unwrap();
        assert!(!p.can_apply, "{name}");
        assert!(
            p.items[0].output_name.is_none()
                && p.items[0].sha256.is_none()
                && p.items[0].rel_path.is_none()
        );
        assert!(h
            .hub_delivery_apply(s, &p.preview_id, true, true, write_guard(&state, "ship"))
            .is_err());
        let mut pkg = wire.clone();
        pkg["outputName"] = json!(name);
        assert!(
            h.hub_delivery_preview(s, from_value(pkg).unwrap()).is_err(),
            "{name}"
        );
        let nested = format!("folder/{name}");
        let bytes = weave_app::archive::build_zip_bytes(&[(&nested, b"ok")]).unwrap();
        assert!(
            !privacy::permitted("records.zip", &bytes, &mut Default::default(), 0),
            "{name}"
        );
    }
    let mut input = wire;
    input["selection"][0] = endpoint(
        &h,
        s,
        &q,
        &q.folder_id,
        TargetKind::File,
        &["禁止外传", "公开.txt"],
    );
    assert!(
        !h.hub_delivery_preview(s, from_value(input).unwrap())
            .unwrap()
            .can_apply
    );
    assert!(fs::read_dir(out.path()).unwrap().next().is_none());
}

enum Case {
    UnlinkChild,
    UnlinkParent,
    Renamed,
    Replaced,
    ReauthorizedReplacement,
    HiddenChild,
    HiddenParent,
}

fn assert_overlap(case: Case) {
    let (home, root, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    let child = root.path().join("子");
    fs::create_dir(&child).unwrap();
    events::new_file(root.path().join("合同.txt"), b"public");
    events::new_file(child.join("旧稿.txt"), b"draft");
    events::new_file(child.join("定稿.txt"), b"final");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (_, mut q, mut wire) = setup(&h, s, root.path(), out.path());
    let state = h
        .hub_project_link_folder_path(s, &q.project_id, &child, None)
        .unwrap();
    let child_id = state.projects[0]
        .folders
        .iter()
        .find(|f| f.id != q.folder_id && f.id != wire["destination"]["folderId"])
        .unwrap()
        .id
        .clone();
    let parent_id = q.folder_id.clone();
    let leave_child = matches!(case, Case::UnlinkParent | Case::HiddenParent);
    let prefix = if leave_child { vec!["子"] } else { vec![] };
    if !leave_child {
        q.folder_id = child_id.clone();
    }
    q.expected_revision = state.revision;
    let entry = |n| {
        endpoint(
            &h,
            s,
            &q,
            &q.folder_id,
            TargetKind::File,
            &prefix.iter().copied().chain([n]).collect::<Vec<_>>(),
        )
    };
    if matches!(case, Case::HiddenChild | Case::HiddenParent) {
        let mut meta = state.projects[0].canvas_meta.clone();
        let key = format!(
            "{}::{}旧稿.txt",
            q.folder_id,
            if leave_child { "子/" } else { "" }
        );
        meta.node_styles.insert(
            key,
            HubCanvasNodeMeta {
                hidden: true,
                ..Default::default()
            },
        );
        h.hub_project_canvas_meta_save(s, &q.project_id, meta, write_guard(&state, "hide"))
            .unwrap();
    } else {
        finalize(&h, s, &state, &q, &entry("定稿.txt"), &entry("旧稿.txt"));
    }
    let mut sub = "子";
    match case {
        Case::UnlinkParent | Case::UnlinkChild | Case::HiddenParent | Case::HiddenChild => {
            h.hub_project_unlink_folder(s, &q.project_id, &q.folder_id)
                .unwrap();
        }
        _ => {
            sub = "新";
            events::rename(&child, root.path().join(sub));
            if matches!(case, Case::Replaced | Case::ReauthorizedReplacement) {
                events::create(&child, |p| fs::create_dir(p).unwrap());
                events::new_file(child.join("外来.txt"), b"other");
                if matches!(case, Case::ReauthorizedReplacement) {
                    h.hub_project_link_folder_path(s, &q.project_id, &child, None)
                        .unwrap();
                }
            }
        }
    }
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let state = h.hub_state_read(s).unwrap();
    q.expected_revision = state.revision;
    wire["expectedRevision"] = json!(state.revision);
    if !leave_child {
        wire["selection"][0] = endpoint(&h, s, &q, &parent_id, TargetKind::File, &["合同.txt"]);
        assert!(
            h.hub_delivery_preview(s, from_value(wire.clone()).unwrap())
                .unwrap()
                .can_apply
        );
    }
    let (folder, path) = if leave_child {
        (child_id, vec!["旧稿.txt"])
    } else {
        (parent_id, vec![sub, "旧稿.txt"])
    };
    wire["folderId"] = json!(folder);
    wire["selection"][0] = endpoint(&h, s, &q, &folder, TargetKind::File, &path);
    let preview = h
        .hub_delivery_preview(s, from_value(wire).unwrap())
        .unwrap();
    assert!(!preview.can_apply);
    assert!(preview.items[0].sha256.is_none() && preview.items[0].rel_path.is_none());
    assert!(fs::read_dir(out.path()).unwrap().next().is_none());
}
#[test]
fn removed_child_does_not_free_its_old_draft() {
    assert_overlap(Case::UnlinkChild);
}
#[test]
fn removed_parent_does_not_free_its_old_draft() {
    assert_overlap(Case::UnlinkParent);
}
#[test]
fn renamed_child_still_enforces_its_own_versions() {
    assert_overlap(Case::Renamed);
}
#[test]
fn occupying_the_old_path_does_not_release_the_real_child() {
    assert_overlap(Case::Replaced);
}
#[test]
fn authorizing_the_replacement_does_not_release_the_real_child() {
    assert_overlap(Case::ReauthorizedReplacement);
}
#[test]
fn withdrawn_hidden_parent_cannot_be_bypassed() {
    assert_overlap(Case::HiddenParent);
}
#[test]
fn withdrawn_hidden_child_cannot_be_bypassed() {
    assert_overlap(Case::HiddenChild);
}

#[test]
fn regrant_allows_unrelated_file_preserves_hiding_without_exporting_denials() {
    let (home, root, out, exchange) = (
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
    );
    events::new_file(root.path().join("合同.txt"), b"public");
    events::new_file(root.path().join("备忘.txt"), b"hidden");
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (state, mut q, mut wire) = setup(&h, s, root.path(), out.path());
    let mut meta = state.projects[0].canvas_meta.clone();
    meta.node_styles.insert(
        format!("{}::备忘.txt", q.folder_id),
        HubCanvasNodeMeta {
            hidden: true,
            ..Default::default()
        },
    );
    h.hub_project_canvas_meta_save(s, &q.project_id, meta, write_guard(&state, "hide"))
        .unwrap();
    h.hub_project_unlink_folder(s, &q.project_id, &q.folder_id)
        .unwrap();
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let state = h.hub_state_read(s).unwrap();
    let entries = &state.delivery_denials[&q.project_id];
    assert_eq!(entries.len(), 1);
    let (old_id, key) = entries.first().unwrap();
    assert_eq!(old_id, &q.folder_id);
    assert_eq!(key, &Browser::probe_root(root.path()).unwrap());
    let private = |text: &str| assert!(!text.contains("deliveryDenials") && !text.contains(key));
    private(&json!(state).to_string());
    h.hub_package_export_to(s, exchange.path(), &Default::default())
        .unwrap();
    let package = fs::read_dir(exchange.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let mut count = 0;
    for file in fs::read_dir(package)
        .unwrap()
        .flatten()
        .filter(|e| e.path().is_file())
    {
        private(&fs::read_to_string(file.path()).unwrap());
        count += 1;
    }
    assert!(count > 0);
    let linked = h
        .hub_project_link_folder_path(s, &q.project_id, root.path(), None)
        .unwrap();
    let new_id = &linked.projects[0]
        .folders
        .iter()
        .find(|f| f.id != wire["destination"]["folderId"])
        .unwrap()
        .id;
    assert_ne!(new_id, old_id);
    q.expected_revision = linked.revision;
    wire["expectedRevision"] = json!(linked.revision);
    wire["folderId"] = json!(new_id);
    for (name, permitted) in [("合同.txt", true), ("备忘.txt", false)] {
        wire["selection"][0] = endpoint(&h, s, &q, new_id, TargetKind::File, &[name]);
        let p = h
            .hub_delivery_preview(s, from_value(wire.clone()).unwrap())
            .unwrap();
        assert_eq!(p.can_apply, permitted);
        if !permitted {
            assert!(p.items[0].sha256.is_none());
        }
    }
}

fn enrolled_alias(hidden: bool) {
    let (home, base, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    let before = base.path().join("原始");
    let after = base.path().join("改名");
    fs::create_dir(&before).unwrap();
    for name in ["合同.txt", "旧稿.txt", "定稿.txt"] {
        events::new_file(before.join(name), name.as_bytes());
    }
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let (state, mut q, mut wire) = setup(&h, s, &before, out.path());
    if hidden {
        let mut meta = state.projects[0].canvas_meta.clone();
        meta.node_styles.insert(
            format!("{}::旧稿.txt", q.folder_id),
            HubCanvasNodeMeta {
                hidden: true,
                ..Default::default()
            },
        );
        h.hub_project_canvas_meta_save(s, &q.project_id, meta, write_guard(&state, "hide"))
            .unwrap();
    } else {
        let entry = |name| endpoint(&h, s, &q, &q.folder_id, TargetKind::File, &[name]);
        finalize(&h, s, &state, &q, &entry("定稿.txt"), &entry("旧稿.txt"));
    }
    events::rename(&before, &after);
    let linked = h
        .hub_project_link_folder_path(s, &q.project_id, &after, None)
        .unwrap();
    let new_id = &linked.projects[0]
        .folders
        .iter()
        .find(|f| f.id != q.folder_id && f.id != wire["destination"]["folderId"])
        .unwrap()
        .id;
    assert_eq!(
        linked.root_bindings[&q.folder_id].root_key,
        linked.root_bindings[new_id].root_key
    );
    assert!(linked.delivery_denials.is_empty());
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    q.expected_revision = linked.revision;
    wire["expectedRevision"] = json!(linked.revision);
    wire["folderId"] = json!(new_id);
    for (name, allowed) in [("合同.txt", true), ("旧稿.txt", false)] {
        wire["selection"][0] = endpoint(&h, s, &q, new_id, TargetKind::File, &[name]);
        let p = h
            .hub_delivery_preview(s, from_value(wire.clone()).unwrap())
            .unwrap();
        assert_eq!(p.can_apply, allowed, "{name}");
        if !allowed {
            assert!(p.items[0].sha256.is_none());
            assert_eq!(
                p.items[0].blocked_reason,
                Some(if hidden {
                    "RESTRICTED"
                } else {
                    "VERSION_CONFLICT"
                })
            );
        }
    }
}
#[test]
fn renamed_still_enrolled_root_cannot_bypass_version() {
    enrolled_alias(false);
}
#[test]
fn renamed_still_enrolled_root_cannot_bypass_hiding() {
    enrolled_alias(true);
}
