use super::*;

fn save(h: &Desktop, s: &str, q: &HubTargetQuery, meta: Value, id: &str) -> Result<HubState> {
    h.hub_project_canvas_meta_save(
        s,
        &q.project_id,
        from_value(meta).unwrap(),
        HubWriteGuard {
            space_id: q.space_id.clone(),
            expected_revision: q.expected_revision,
            operation_id: id.into(),
        },
    )
}
fn proof(h: &Desktop, s: &str, q: &HubTargetQuery) -> Value {
    let mut r = request(q);
    r["includeOrder"] = json!(true);
    page(h, s, &r).unwrap()["orderProof"].clone()
}
fn edited(p: &Value) -> Value {
    let mut m = p["members"].as_array().unwrap().clone();
    m.rotate_right(1);
    json!({"orders":[{"root":p["root"],"members":m,"numbered":true,
       "reasons":[{"from":m[0]["stableId"],"to":m[1]["stableId"],"reason":"收齐反馈后核对"}]}]})
}

#[test]
fn manual_order_precedes_paging_reopens_and_does_not_write_business_or_disk_history() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    for n in 0..200 {
        fs::write(root.path().join(format!("a{n}.txt")), b"original").unwrap();
    }
    events::new_file(root.path().join("a200.txt"), b"original");
    let mut q = super::super::super::tests::link(&h, s, root.path());
    let p = proof(&h, s, &q);
    assert_eq!(p["members"].as_array().unwrap().len(), 201);
    let before = h.load_hub_state_raw(&q.space_id).unwrap();
    let m = edited(&p);
    let done = save(&h, s, &q, m.clone(), "arrange").unwrap();
    assert_eq!(save(&h, s, &q, m, "arrange").unwrap(), done);
    let after = h.load_hub_state_raw(&q.space_id).unwrap();
    assert_eq!(before.activities, after.activities);
    assert!(h.hub_transfer_history(s, &q.space_id).unwrap().is_empty());
    let canvas = json!(done.projects[0].canvas_meta);
    assert_eq!(canvas["orders"][0]["mode"], "manual");
    assert!(!canvas.to_string().contains("catalogRevision"));
    q.expected_revision = done.revision;
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let mut req = request(&q);
    let v = page(&h, s, &req).unwrap();
    assert_eq!(v["entries"][0]["name"], "a200.txt");
    assert_eq!(v["entries"][0]["rank"], 1);
    assert_eq!(v["entries"][1]["reasonBefore"], "收齐反馈后核对");
    req["offset"] = json!(200);
    req["snapshotId"] = v["snapshotId"].clone();
    let next = page(&h, s, &req).unwrap();
    assert_eq!(next["entries"][0]["name"], "a199.txt");
    assert_eq!(next["entries"][0]["rank"], 201);
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 201);
}

fn three(root: &Path, h: &Desktop, s: &str) -> HubTargetQuery {
    for (n, when) in [("a.txt", 10), ("b.txt", 30), ("c.txt", 20)] {
        let f = fs::File::create(root.join(n)).unwrap();
        f.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(when))
            .unwrap();
    }
    events::new_file(root.join(".ignored"), b"hidden");
    super::super::super::tests::link(h, s, root)
}
fn revise(h: &Desktop, s: &str, q: &mut HubTargetQuery, meta: Value, id: &str) -> Value {
    let next = save(h, s, q, meta, id).unwrap();
    q.expected_revision = next.revision;
    json!(next.projects[0].canvas_meta)
}
fn names(v: &Value) -> Vec<&str> {
    v["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect()
}
#[test]
fn automatic_modes_do_not_replace_manual_sequence_or_shift_reasons_on_undo_redo() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let mut q = three(root.path(), &h, s);
    let p = proof(&h, s, &q);
    let first = revise(&h, s, &mut q, edited(&p), "first");
    let mut other = first.clone();
    let p = proof(&h, s, &q);
    other["orders"][0]["mode"] = json!("name");
    other["orders"][0]["root"] = p["root"].clone();
    other["orders"][0]["members"] = p["members"].clone();
    let by_name = revise(&h, s, &mut q, other, "by-name");
    let name = page(&h, s, &request(&q)).unwrap();
    assert_eq!(names(&name), ["a.txt", "b.txt", "c.txt"]);
    assert!(!name.to_string().contains("收齐反馈"));
    let mut times = by_name.clone();
    times["orders"][0]["mode"] = json!("timeline");
    times["orders"][0]["root"] = p["root"].clone();
    times["orders"][0]["members"] = p["members"].clone();
    let timeline = revise(&h, s, &mut q, times, "timeline");
    let v = page(&h, s, &request(&q)).unwrap();
    assert_eq!(names(&v), ["b.txt", "c.txt", "a.txt"]);
    assert_eq!(v["entries"][2]["reasonBefore"], "收齐反馈后核对");
    assert_eq!(by_name, revise(&h, s, &mut q, by_name.clone(), "undo"));
    assert_eq!(timeline, revise(&h, s, &mut q, timeline.clone(), "redo"));
    revise(&h, s, &mut q, by_name, "undo2");
    revise(&h, s, &mut q, first.clone(), "undo3");
    let m = page(&h, s, &request(&q)).unwrap();
    assert_eq!(names(&m), ["c.txt", "a.txt", "b.txt"]);
    assert_eq!(m["entries"][1]["reasonBefore"], "收齐反馈后核对");
    revise(&h, s, &mut q, json!({}), "clear");
    assert!(page(&h, s, &request(&q))
        .unwrap()
        .get("orderRootId")
        .is_none());
    assert_eq!(first, revise(&h, s, &mut q, first.clone(), "redo-initial"));
}

#[test]
fn renamed_members_keep_their_order_new_files_append_and_replacements_never_inherit() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let mut q = three(root.path(), &h, s);
    let p = proof(&h, s, &q);
    revise(&h, s, &mut q, edited(&p), "first");
    events::rename(root.path().join("c.txt"), root.path().join("m.txt"));
    events::new_file(root.path().join("0.txt"), b"new");
    let v = page(&h, s, &request(&q)).unwrap();
    assert_eq!(names(&v), ["m.txt", "a.txt", "b.txt", "0.txt"]);
    assert_eq!(v["entries"][1]["reasonBefore"], "收齐反馈后核对");
    let old = proof(&h, s, &q);
    let elsewhere = tempdir().unwrap();
    events::rename(root.path().join("m.txt"), elsewhere.path().join("old"));
    events::new_file(root.path().join("m.txt"), b"replacement");
    let v = page(&h, s, &request(&q)).unwrap();
    assert_eq!(names(&v), ["a.txt", "b.txt", "0.txt", "m.txt"]);
    assert!(!v.to_string().contains("收齐反馈"));
    assert!(save(&h, s, &q, edited(&old), "old").is_err());
    let mut r = request(&q);
    r["includeOrder"] = json!(true);
    assert!(page(&h, s, &r).is_err());
}

#[test]
fn offline_omission_survives_unrelated_save_and_relink_cannot_recover_old_reasons() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let parent = root.path().join("root");
    fs::create_dir(&parent).unwrap();
    let mut q = three(&parent, &h, s);
    let p = proof(&h, s, &q);
    let first = revise(&h, s, &mut q, edited(&p), "first");
    let backup = h.hub_backup_create(s, None).unwrap();
    let offline = root.path().join("offline");
    events::rename(&parent, &offline);
    let absent = h.hub_state_read(s).unwrap();
    assert!(absent.projects[0].canvas_meta.orders.is_empty());
    let mut saved_while_offline = json!(absent.projects[0].canvas_meta);
    assert_eq!(
        saved_while_offline["omittedOrderFolders"],
        json!([q.folder_id])
    );
    assert!(page(&h, s, &request(&q)).is_err());
    revise(&h, s, &mut q, json!({"hiddenExts":["pdf"]}), "offline-save");
    events::rename(&offline, &parent);
    saved_while_offline["hiddenExts"] = json!(["jpg"]);
    let rebound = revise(&h, s, &mut q, saved_while_offline, "save-after-recovery");
    assert!(rebound.get("omittedOrderFolders").is_none());
    assert_eq!(
        json!(h.hub_state_read(s).unwrap().projects[0].canvas_meta.orders),
        first["orders"]
    );
    events::rename(&parent, &offline);
    events::create(&parent, |p| fs::create_dir(p).unwrap());
    let next = h
        .hub_project_link_folder_path(s, &q.project_id, &parent, None)
        .unwrap();
    assert!(next.projects[0].canvas_meta.orders.is_empty());
    q.expected_revision = next.revision;
    assert!(save(&h, s, &q, first, "fake").is_err());
    assert!(h.hub_backup_restore(s, &backup.id).unwrap().projects[0]
        .canvas_meta
        .orders
        .is_empty());
}

#[test]
fn changed_orders_require_complete_same_parent_proof_and_directed_adjacent_reasons() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let sub = root.path().join("子目录");
    fs::create_dir(&sub).unwrap();
    fs::write(sub.join("外部.txt"), b"child").unwrap();
    let q = three(root.path(), &h, s);
    let p = proof(&h, s, &q);
    let mut nested = request(&q);
    nested["includeOrder"] = json!(true);
    nested["relPath"] = json!(["子目录"]);
    let other = page(&h, s, &nested).unwrap()["orderProof"].clone();
    assert_eq!(p["members"][0]["kind"], "folder");
    assert_eq!(p["members"][0], other["root"]);
    let valid = edited(&p);
    for i in 0..9 {
        let mut broken = valid.clone();
        let order = &mut broken["orders"][0];
        match i {
            0 => order["members"][2] = other["members"][0].clone(),
            1 => {
                order["members"].as_array_mut().unwrap().pop();
            }
            2 => order["reasons"][0]["to"] = order["members"][2]["stableId"].clone(),
            3 => order["members"][2]["projectId"] = json!("elsewhere"),
            4 => order["members"][2]["spaceId"] = json!("elsewhere"),
            5 => order["members"][2]["catalogRevision"] = json!("wrong"),
            6 => order["members"][3] = order["members"][2].clone(),
            7 => order["reasons"][0]["reason"] = json!(" ".repeat(30)),
            _ => order["reasons"][0]["reason"] = json!("字".repeat(513)),
        }
        assert!(save(&h, s, &q, broken, "bad").is_err(), "case {i}");
    }
    assert_eq!(h.hub_state_read(s).unwrap().revision, q.expected_revision);
    let done = save(&h, s, &q, valid, "good").unwrap();
    let mut redacted = done.projects[0].canvas_meta.clone();
    redacted.strip_private_items();
    assert!(redacted.orders.is_empty());
    let mut grouped = request(&q);
    grouped["groupBy"] = json!("type");
    grouped["expectedRevision"] = json!(done.revision);
    let v = page(&h, s, &grouped).unwrap();
    let key = v["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["count"] == 3)
        .unwrap()["key"]
        .clone();
    grouped["groupKey"] = key;
    grouped["snapshotId"] = v["snapshotId"].clone();
    let group = page(&h, s, &grouped).unwrap();
    assert_eq!(group["entries"][1]["rank"], 3);
    let export = tempdir().unwrap();
    h.hub_package_export_to(s, export.path(), &HubPackageExportOptions::default())
        .unwrap();
    let data = fs::read_dir(export.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
        .join("data.json");
    let raw = fs::read_to_string(data).unwrap();
    assert!(!raw.contains("收齐反馈"));
    assert!(!raw.contains(p["root"]["stableId"].as_str().unwrap()));
    let unlinked = h
        .hub_project_unlink_folder(s, &q.project_id, &q.folder_id)
        .unwrap();
    assert!(unlinked.projects[0].canvas_meta.orders.is_empty());
    nested["expectedRevision"] = json!(unlinked.revision);
    assert!(page(&h, s, &nested).is_err());
}
#[test]
fn over_limit_or_hidden_branch_is_never_issued_a_partial_proof() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let hidden = root.path().join(".hidden");
    fs::create_dir(&hidden).unwrap();
    for n in 0..2000 {
        fs::write(root.path().join(format!("row{n}")), b"x").unwrap();
    }
    events::new_file(root.path().join("final"), b"end");
    let q = super::super::super::tests::link(&h, s, root.path());
    let mut r = request(&q);
    assert_eq!(page(&h, s, &r).unwrap()["totalCount"], 2001);
    r["includeOrder"] = json!(true);
    assert!(matches!(
        page(&h, s, &r),
        Err(Error::Query {
            code: "ORDER_LIMIT"
        })
    ));
    r["relPath"] = json!([".hidden"]);
    assert!(page(&h, s, &r).is_err());
    r["showHidden"] = json!(true);
    assert!(page(&h, s, &r).is_err());
}

#[test]
fn renamed_subbranch_tracks_its_original_and_hidden_parent_cannot_issue_proof() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let parent = root.path().join("part");
    fs::create_dir(&parent).unwrap();
    fs::write(parent.join("a"), b"a").unwrap();
    events::new_file(parent.join("b"), b"b");
    let mut q = super::super::super::tests::link(&h, s, root.path());
    let mut req = request(&q);
    req["relPath"] = json!(["part"]);
    req["includeOrder"] = json!(true);
    let p = page(&h, s, &req).unwrap()["orderProof"].clone();
    let mut kept = revise(&h, s, &mut q, edited(&p), "arrange");
    events::rename(&parent, root.path().join("changed"));
    req["expectedRevision"] = json!(q.expected_revision);
    req["relPath"] = json!(["changed"]);
    req["includeOrder"] = json!(false);
    let v = page(&h, s, &req).unwrap();
    assert_eq!(names(&v), ["b", "a"]);
    assert_eq!(v["entries"][1]["reasonBefore"], "收齐反馈后核对");
    kept["nodeStyles"][format!("{}::changed", q.folder_id)] = json!({"hidden":true});
    revise(&h, s, &mut q, kept, "hide");
    req["expectedRevision"] = json!(q.expected_revision);
    req["includeOrder"] = json!(true);
    assert!(page(&h, s, &req).is_err());
    req["includeOrder"] = json!(false);
    assert!(matches!(
        page(&h, s, &req),
        Err(Error::Catalog(CatalogError::Browse(
            BrowseError::AccessDenied
        )))
    ));
    req["showHidden"] = json!(true);
    assert!(!page(&h, s, &req).unwrap().to_string().contains("收齐反馈"));
}

#[test]
fn offline_order_does_not_disable_another_roots_verified_undo_and_redo() {
    two_root_history(false)
}
#[test]
fn unchanged_offline_styles_references_and_links_allow_another_roots_history() {
    two_root_history(true)
}
fn two_root_history(with_targets: bool) {
    let home = tempdir().unwrap();
    let roots = tempdir().unwrap();
    let a = roots.path().join("a");
    let b = roots.path().join("b");
    let away = roots.path().join("away");
    fs::create_dir(&a).unwrap();
    fs::create_dir(&b).unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let mut qa = three(&a, &h, s);
    fs::write(b.join("x.txt"), b"first").unwrap();
    events::new_file(b.join("y.txt"), b"second");
    let linked = h
        .hub_project_link_folder_path(s, &qa.project_id, &b, None)
        .unwrap();
    qa.expected_revision = linked.revision;
    let mut qb = qa.clone();
    qb.folder_id = linked.projects[0]
        .folders
        .iter()
        .find(|f| f.id != qa.folder_id)
        .unwrap()
        .id
        .clone();
    let mut both = edited(&proof(&h, s, &qa));
    both["orders"]
        .as_array_mut()
        .unwrap()
        .push(edited(&proof(&h, s, &qb))["orders"][0].clone());
    let endpoint = both["orders"][0]["members"][0].clone();
    let key = format!("target:{}", endpoint["stableId"].as_str().unwrap());
    if with_targets {
        // 旧路径关系只能来自旧存档。稳定目标样式、引用和连线走真实保存入口。
        let path = h.hub_state_path(&qa.space_id);
        let mut old: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let legacy = json!({"id":"old","fromKey":format!("{}::a.txt",qa.folder_id),"toKey":format!("{}::b.txt",qa.folder_id)});
        old["projects"][0]["canvasMeta"]["links"] = json!([legacy]);
        fs::write(path, serde_json::to_vec(&old).unwrap()).unwrap();
        both["nodeStyles"] = json!({(&key):{"target":endpoint,"note":"原备注","color":"blue"}});
        both["freeCards"] = json!([{"id":"ref","kind":"reference","reference":endpoint}]);
        both["links"] = json!([legacy,{"id":"stable","fromKey":key,"fromTarget":endpoint,"toKey":format!("project:{}",qa.project_id)}]);
    }
    let original = revise(&h, s, &mut qb, both, "both");
    events::rename(&a, &away);
    let prior = json!(h.hub_state_read(s).unwrap().projects[0].canvas_meta);
    assert_eq!(prior["omittedOrderFolders"], json!([qa.folder_id]));
    assert_eq!(prior["orders"].as_array().unwrap().len(), 1);
    let mut edit = prior.clone();
    let proof_b = proof(&h, s, &qb);
    edit["orders"][0]["root"] = proof_b["root"].clone();
    edit["orders"][0]["members"] = proof_b["members"].clone();
    edit["orders"][0]["mode"] = json!("name");
    let after = revise(&h, s, &mut qb, edit, "change-b");
    assert_eq!(
        names(&page(&h, s, &request(&qb)).unwrap()),
        ["x.txt", "y.txt"]
    );
    if with_targets {
        for (field, index) in [("style", 0), ("card", 0), ("path", 0), ("target", 1)] {
            let mut forged = prior.clone();
            match field {
                "style" => forged["nodeStyles"][&key]["note"] = json!("越权"),
                "card" => forged["freeCards"][0]["id"] = json!("other"),
                _ => forged["links"][index]["label"] = json!("改写历史"),
            }
            assert!(
                save(&h, s, &qb, forged, "forged-offline").is_err(),
                "{field}"
            );
        }
    }
    assert_eq!(revise(&h, s, &mut qb, prior.clone(), "undo-b"), prior);
    assert_eq!(
        names(&page(&h, s, &request(&qb)).unwrap()),
        ["y.txt", "x.txt"]
    );
    assert_eq!(revise(&h, s, &mut qb, after.clone(), "redo-b"), after);
    let mut fake = prior.clone();
    fake["orders"][0]["reasons"][0]["reason"] = json!("伪造理由");
    assert!(save(&h, s, &qb, fake, "forged-b").is_err());
    events::rename(&away, &a);
    let rejoined = json!(h.hub_state_read(s).unwrap().projects[0].canvas_meta);
    assert_eq!(rejoined["orders"][0], original["orders"][0]);
    assert_eq!(rejoined["orders"][1], after["orders"][0]);
    assert_eq!(revise(&h, s, &mut qb, prior, "undo-b-rejoined"), original);
    if with_targets {
        // 连真实的历史也不能在 A 离线或被替换时重新引入 A 的引用或旧路径关系。
        for field in ["freeCards", "links"] {
            let mut removed = original.clone();
            removed[field].as_array_mut().unwrap().remove(0);
            revise(&h, s, &mut qb, removed, &format!("remove-{field}"));
            events::rename(&a, &away);
            assert!(save(&h, s, &qb, original.clone(), "offline-restore").is_err());
            events::create(&a, |d| fs::create_dir(d).unwrap());
            assert!(save(&h, s, &qb, original.clone(), "wrong-root").is_err());
            events::rename(&a, roots.path().join(format!("replacement-{field}")));
            events::rename(&away, &a);
            assert_eq!(
                revise(
                    &h,
                    s,
                    &mut qb,
                    original.clone(),
                    &format!("restore-{field}")
                ),
                original
            );
        }
    }
}

#[test]
fn member_aliases_require_one_saved_id_in_the_same_scope() {
    use crate::session::workbench_hub::targets::orders::selected_id;
    let ids = ["primary".to_owned(), "old".to_owned(), "peer".to_owned()];
    let current = record_identity("branch", "primary");
    let old = record_identity("branch", "old");
    let peer = record_identity("branch", "peer");
    assert_eq!(
        selected_id(&ids, "branch", &[&old].into()),
        Some((old.clone(), Some(current.clone())))
    );
    assert_eq!(selected_id(&ids, "branch", &[&old, &peer].into()), None);
    assert_eq!(selected_id(&ids, "branch", &[&old, &current].into()), None);
    assert_eq!(
        selected_id(&ids, "elsewhere", &[&old].into()),
        Some((record_identity("elsewhere", "primary"), None))
    );
}
