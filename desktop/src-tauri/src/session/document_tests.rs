use super::*;
use serde_json::json;
use std::fs;
use tempfile::{tempdir, TempDir};
use weave_app::workspace::AccessMode;

struct Fixture {
    home: TempDir,
    root: TempDir,
    host: Desktop,
    s: String,
    page: Page,
}
impl Fixture {
    fn new(manage: bool) -> Self {
        let home = tempdir().unwrap();
        let root = tempdir().unwrap();
        fs::create_dir(root.path().join("送审")).unwrap();
        fs::write(root.path().join("方案-v1.txt"), "初稿").unwrap();
        fs::write(root.path().join("送审/方案-v2.pdf"), "合成稿").unwrap();
        let host = Desktop::new(home.path().into());
        let mut s = host.current().unwrap().session;
        if manage {
            s = host
                .change(|db| db.set_mode(&s, AccessMode::Manage))
                .unwrap()
                .session;
        }
        let page = host
            .selected(&s, host.begin(&s).unwrap(), Some(root.path()))
            .unwrap()
            .unwrap();
        host.project_save(&s, &page.cursor, "合成", StorageHint::Project, false)
            .unwrap();
        Self {
            home,
            root,
            host,
            s,
            page,
        }
    }
}
#[test]
fn documents_versions_bind_authorized_members_and_reject_old_window_edits() {
    let f = Fixture::new(false);
    let h = &f.host;
    let s = &f.s;
    let c = &f.page.cursor;
    let peer = h.window(&h.detach(s, c, None).unwrap()).unwrap();
    let peer_page = peer.initial(s).unwrap().unwrap().page;
    let old = peer.versions_read(s, &peer_page.cursor).unwrap();
    let first = h.versions_read(s, c).unwrap();
    let ids: Vec<_> = first.files.iter().map(|r| r.id.clone()).collect();
    let create = |revision: &str| {
        serde_json::from_value(json!({"version":1,"operationId":uuid::Uuid::new_v4(),"revision":revision,"action":{"op":"create","name":"方案","members":ids}})).unwrap()
    };
    assert!(peer.versions_edit(s, c, create(&first.revision)).is_err());
    h.versions_edit(s, c, create(&first.revision)).unwrap();
    assert!(peer
        .versions_edit(s, &peer_page.cursor, create(&old.revision))
        .is_err());
    let v = h.versions_read(s, c).unwrap();
    assert_eq!(v.groups.len(), 1);
    assert_eq!(v.groups[0].final_id, None);
}
#[test]
fn documents_rename_requires_full_mode_and_binds_confirmation_to_issuing_tab() {
    let locked = Fixture::new(false);
    let v = locked
        .host
        .file_review(&locked.s, &locked.page.cursor)
        .unwrap();
    let id = &v
        .items
        .iter()
        .find(|i| i.path == ["方案-v1.txt"])
        .unwrap()
        .id;
    assert!(locked
        .host
        .rename_preview(&locked.s, &locked.page.cursor, id, "终稿.txt")
        .is_err());
    let f = Fixture::new(true);
    let h = &f.host;
    let s = &f.s;
    let c = &f.page.cursor;
    let peer = h.window(&h.detach(s, c, None).unwrap()).unwrap();
    let peer_page = peer.initial(s).unwrap().unwrap().page;
    let v = h.file_review(s, c).unwrap();
    let id = &v
        .items
        .iter()
        .find(|i| i.path == ["方案-v1.txt"])
        .unwrap()
        .id;
    let preview = h.rename_preview(s, c, id, "终稿.txt").unwrap();
    // 跨窗口、未确认、以及 macOS 未确认 APFS 风险边界时均拒绝执行且零快照零改名
    assert!(peer
        .rename_execute(s, &peer_page.cursor, &preview.token, true, true)
        .is_err());
    assert!(h.rename_execute(s, c, &preview.token, false, true).is_err());
    if cfg!(target_os = "macos") {
        assert!(h.rename_execute(s, c, &preview.token, true, false).is_err());
    }
    assert!(!f.root.path().join("终稿.txt").exists());
    assert_eq!(h.snapshots_read(s, c).unwrap().snapshots.len(), 0);

    let data = serde_json::to_value(&preview).unwrap();
    assert_eq!(data["executionSupported"], true);
    assert_eq!(data["requiresRiskAck"], cfg!(target_os = "macos"));
    assert_eq!(data["preSnapshotRequired"], true);
    assert_eq!(data["impact"]["versionGroups"], 0);

    // C06 方案 B：确认风险后先自动捕获受保护 C04 快照留底，再完成改名，并支持完整撤销
    let op = h.rename_execute(s, c, &preview.token, true, true).unwrap();
    assert_eq!(op.state, "completed");
    assert!(op.can_undo);
    let pre_snap_id = op
        .pre_snapshot_id
        .as_deref()
        .expect("forward rename must capture protected C04 snapshot");
    let snaps = h.snapshots_read(s, c).unwrap();
    assert_eq!(snaps.snapshots.len(), 1);
    assert_eq!(snaps.snapshots[0].id, pre_snap_id);
    assert!(snaps.snapshots[0].protected);
    let verified = h.snapshots_verify(s, c, pre_snap_id).unwrap();
    assert!(verified.verified);
    assert!(!f.root.path().join("方案-v1.txt").exists());
    assert_eq!(
        fs::read_to_string(f.root.path().join("终稿.txt")).unwrap(),
        "初稿"
    );

    // 撤销预演与执行（同样需要风险确认）恢复原文件名，且受保护快照持续保留
    let undo_preview = h.rename_undo_preview(s, c, &op.id).unwrap();
    if cfg!(target_os = "macos") {
        assert!(h
            .rename_execute(s, c, &undo_preview.token, true, false)
            .is_err());
    }
    let undo_op = h
        .rename_execute(s, c, &undo_preview.token, true, true)
        .unwrap();
    assert_eq!(undo_op.state, "completed");
    assert_eq!(undo_op.undo_of.as_deref(), Some(op.id.as_str()));
    assert!(!f.root.path().join("终稿.txt").exists());
    assert_eq!(
        fs::read_to_string(f.root.path().join("方案-v1.txt")).unwrap(),
        "初稿"
    );
    assert!(h.snapshots_verify(s, c, pre_snap_id).unwrap().verified);

    // P1-1 回归：超长文件名（> 120 字符且 <= 255 字节）自动安全截断快照备注并顺利改名
    let long_target = format!("{}.txt", "long_plan_name_".repeat(10));
    let long_preview = h.rename_preview(s, c, id, &long_target).unwrap();
    let long_op = h
        .rename_execute(s, c, &long_preview.token, true, true)
        .unwrap();
    assert_eq!(long_op.state, "completed");
    assert!(long_op.pre_snapshot_id.is_some());
    assert!(f.root.path().join(&long_target).exists());

    // P0-R1 回归：Git 仓库私有存储项目中的普通 C04 手动快照捕获与重放不受 rename 规则限制
    use weave_app::first_save::snapshots::CaptureRequest;
    let git_home = tempdir().unwrap();
    let git_root = tempdir().unwrap();
    fs::create_dir(git_root.path().join(".git")).unwrap();
    fs::write(git_root.path().join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::write(git_root.path().join("readme.txt"), "git-repo-body").unwrap();
    let git_host = Desktop::new(git_home.path().to_owned());
    let gs = git_host.current().unwrap().session;
    let gp = git_host
        .selected(&gs, git_host.begin(&gs).unwrap(), Some(git_root.path()))
        .unwrap()
        .unwrap();
    git_host
        .project_save(&gs, &gp.cursor, "Git项目", StorageHint::Private, false)
        .unwrap();
    let gview = git_host.snapshots_read(&gs, &gp.cursor).unwrap();
    let gf = &gview.files[0].id;
    let gop = uuid::Uuid::new_v4().to_string();
    let gcap = git_host
        .snapshots_capture(
            &gs,
            &gp.cursor,
            CaptureRequest {
                version: 1,
                operation_id: gop.clone(),
                revision: gview.revision.clone(),
                record_id: gf.clone(),
                note: Some("Git私有存储快照".into()),
            },
        )
        .unwrap();
    assert!(!gcap.replayed);
    assert!(gcap.snapshot.protected);
    let greplay = git_host
        .snapshots_capture(
            &gs,
            &gp.cursor,
            CaptureRequest {
                version: 1,
                operation_id: gop,
                revision: gview.revision,
                record_id: gf.clone(),
                note: Some("Git私有存储快照".into()),
            },
        )
        .unwrap();
    assert!(greplay.replayed);
    assert!(
        git_host
            .snapshots_verify(&gs, &gp.cursor, &gcap.snapshot.id)
            .unwrap()
            .verified
    );
}

#[test]
fn documents_rename_checks_broken_rules_and_only_authorized_git_markers() {
    let f = Fixture::new(true);
    let h = &f.host;
    let s = &f.s;
    let c = &f.page.cursor;
    let v = h.file_review(s, c).unwrap();
    let id = &v
        .items
        .iter()
        .find(|i| i.path == ["方案-v1.txt"])
        .unwrap()
        .id;
    let plan = h.rename_preview(s, c, id, "已改名.txt").unwrap();
    let active = h.current().unwrap().active_id;
    fs::write(
        f.home.path().join(format!("ignore-{active}.jsonl")),
        b"{bad\n",
    )
    .unwrap();
    assert!(h.rename_execute(s, c, &plan.token, true, true).is_err());
    assert!(h.rename_preview(s, c, id, "已改名.txt").is_err());
    assert!(f.root.path().join("方案-v1.txt").is_file());
    for bare in [false, true] {
        let f = Fixture::new(true);
        let h = &f.host;
        let s = &f.s;
        let unrelated = tempdir().unwrap();
        let path = unrelated.path().join("子目录");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("示例.txt"), "合成").unwrap();
        let p = h
            .selected(s, h.begin(s).unwrap(), Some(&path))
            .unwrap()
            .unwrap();
        h.project_save(s, &p.cursor, "子项目", StorageHint::Project, false)
            .unwrap();
        let v = h.file_review(s, &p.cursor).unwrap();
        let id = &v.items.iter().find(|i| i.path == ["示例.txt"]).unwrap().id;
        h.rename_preview(s, &p.cursor, id, "修改.txt").unwrap();
        // 普通上级工作树不扩展授权。已有目录入口始终拒绝进入裸仓管理区。
        let marker = |root: &std::path::Path| {
            if bare {
                for d in ["objects", "refs"] {
                    fs::create_dir(root.join(d)).unwrap();
                }
                fs::write(root.join("HEAD"), "ref: refs/heads/main").unwrap();
            } else {
                fs::create_dir(root.join(".git")).unwrap();
            }
        };
        marker(unrelated.path());
        if bare {
            assert!(h.rename_preview(s, &p.cursor, id, "修改.txt").is_err());
            fs::remove_file(unrelated.path().join("HEAD")).unwrap();
        } else {
            h.rename_preview(s, &p.cursor, id, "修改.txt").unwrap();
        }
        marker(&path);
        assert!(h.rename_preview(s, &p.cursor, id, "修改.txt").is_err());
        assert_eq!(fs::read_to_string(path.join("示例.txt")).unwrap(), "合成");
    }
}

#[test]
fn documents_corrupt_global_log_blocks_catalog_and_preserves_ignored_members() {
    let f = Fixture::new(true);
    let (h, s, c) = (&f.host, &f.s, &f.page.cursor);
    let initial = h.versions_read(s, c).unwrap();
    let id = &initial
        .files
        .iter()
        .find(|row| row.path == ["方案-v1.txt"])
        .unwrap()
        .id;
    let revision = h.ignore_current(s, c).unwrap().revision;
    let page = h
        .ignore_save(
            s,
            c,
            serde_json::from_value(json!({
                "version":1,"scope":"global","revision":revision,"followGit":true,"allowFile":false,
                "rules":[{"kind":"extension","value":"txt"}]
            }))
            .unwrap(),
        )
        .unwrap();
    let c = &page.cursor;
    let filtered = h.versions_read(s, c).unwrap();
    assert!(!filtered.files.iter().any(|row| &row.id == id));
    let log = f
        .home
        .path()
        .join(format!("ignore-{}.jsonl", h.current().unwrap().active_id));
    let good = fs::read(&log).unwrap();
    for bad in [
        b"{bad\n".to_vec(),
        [good.clone(), b"{incomplete".to_vec()].concat(),
    ] {
        fs::write(&log, bad).unwrap();
        assert!(h.versions_read(s, c).is_err());
        assert!(h.rename_preview(s, c, id, "预演.txt").is_err());
    }
    fs::write(log, good).unwrap();
    assert_eq!(
        h.versions_read(s, c).unwrap().files.len(),
        filtered.files.len()
    );
}

#[test]
fn documents_versions_replay_preserves_refreshed_catalog() {
    let f = Fixture::new(false);
    let (h, s, c) = (&f.host, &f.s, &f.page.cursor);
    let v = h.versions_read(s, c).unwrap();
    let command = json!({
        "version":1, "revision":v.revision, "operationId":Uuid::new_v4(),
        "action":{"op":"create","name":"已确认","members":v.files.iter().map(|r| &r.id).collect::<Vec<_>>()}
    });
    let send = || {
        h.versions_edit(s, c, serde_json::from_value(command.clone()).unwrap())
            .unwrap()
    };
    assert!(send());
    h.versions_read(s, c).unwrap();
    let revision = || {
        h.active(s)
            .unwrap()
            .tab(&h.label, c)
            .unwrap()
            .catalog_revision
            .clone()
    };
    let current = revision();
    assert!(current.is_some());
    assert!(!send());
    assert_eq!(revision(), current);
}

#[test]
fn documents_snapshots_deduplicate_verify_and_preserve_final_after_restart() {
    let f = Fixture::new(false);
    let body = "同内容合成定稿正文-2026";
    fs::write(f.root.path().join("方案-v1.txt"), body).unwrap();
    fs::write(f.root.path().join("送审/方案-v2.pdf"), body).unwrap();
    let (h, s, c) = (&f.host, &f.s, &f.page.cursor);
    let v = h.versions_read(s, c).unwrap();
    let first_id = v
        .files
        .iter()
        .find(|row| row.path == ["方案-v1.txt"])
        .unwrap()
        .id
        .clone();
    let second_id = v
        .files
        .iter()
        .find(|row| row.path == ["送审", "方案-v2.pdf"])
        .unwrap()
        .id
        .clone();
    h.versions_edit(
        s,
        c,
        serde_json::from_value(json!({
            "version": 1,
            "operationId": Uuid::new_v4(),
            "revision": v.revision,
            "action": { "op": "create", "name": "方案", "members": [&first_id, &second_id] }
        }))
        .unwrap(),
    )
    .unwrap();
    let v2 = h.versions_read(s, c).unwrap();
    let group_id = v2.groups[0].id.clone();
    h.versions_edit(
        s,
        c,
        serde_json::from_value(json!({
            "version": 1,
            "operationId": Uuid::new_v4(),
            "revision": v2.revision,
            "action": { "op": "setFinal", "groupId": group_id, "recordId": first_id }
        }))
        .unwrap(),
    )
    .unwrap();

    let stamp_a = fs::metadata(f.root.path().join("方案-v1.txt"))
        .unwrap()
        .modified()
        .unwrap();
    let stamp_b = fs::metadata(f.root.path().join("送审/方案-v2.pdf"))
        .unwrap()
        .modified()
        .unwrap();

    let snap1 = h.snapshots_read(s, c).unwrap();
    assert!(snap1.can_capture);
    assert!(!snap1.summary.auto_enabled);
    let r1 = h
        .snapshots_capture(
            s,
            c,
            serde_json::from_value(json!({
                "version": 1,
                "operationId": Uuid::new_v4(),
                "revision": snap1.revision,
                "recordId": first_id,
                "note": "首份留底"
            }))
            .unwrap(),
        )
        .unwrap();
    assert!(!r1.reused_blob);
    assert!(!r1.replayed);
    assert!(r1.snapshot.protected);

    let snap2 = h.snapshots_read(s, c).unwrap();
    let r2 = h
        .snapshots_capture(
            s,
            c,
            serde_json::from_value(json!({
                "version": 1,
                "operationId": Uuid::new_v4(),
                "revision": snap2.revision,
                "recordId": second_id
            }))
            .unwrap(),
        )
        .unwrap();
    assert!(r2.reused_blob);
    assert!(!r2.replayed);
    assert_eq!(r1.snapshot.sha256, r2.snapshot.sha256);
    assert_eq!(r2.summary.total_snapshots, 2);
    assert_eq!(r2.summary.protected_snapshots, 2);
    assert_eq!(r2.summary.unique_blobs, 1);
    assert_eq!(r2.summary.dedup_bytes, body.len() as u64);
    assert_eq!(r2.summary.logical_bytes, (body.len() * 2) as u64);
    assert_eq!(r2.summary.saved_bytes, body.len() as u64);

    // 原件与定稿不变
    assert_eq!(
        fs::read_to_string(f.root.path().join("方案-v1.txt")).unwrap(),
        body
    );
    assert_eq!(
        fs::metadata(f.root.path().join("方案-v1.txt"))
            .unwrap()
            .modified()
            .unwrap(),
        stamp_a
    );
    assert_eq!(
        fs::metadata(f.root.path().join("送审/方案-v2.pdf"))
            .unwrap()
            .modified()
            .unwrap(),
        stamp_b
    );

    // 模拟重启并核验（先显式释放原宿主以释放应用数据锁）
    let Fixture {
        home, root, host, ..
    } = f;
    drop(host);
    let restarted = Desktop::new(home.path().into());
    let rs = restarted.current().unwrap().session;
    let rp = restarted
        .selected(&rs, restarted.begin(&rs).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let after_versions = restarted.versions_read(&rs, &rp.cursor).unwrap();
    assert_eq!(
        after_versions.groups[0].final_id.as_deref(),
        Some(first_id.as_str())
    );
    let after_snaps = restarted.snapshots_read(&rs, &rp.cursor).unwrap();
    assert_eq!(after_snaps.summary.total_snapshots, 2);
    assert_eq!(after_snaps.summary.unique_blobs, 1);
    for entry in &after_snaps.snapshots {
        let verified = restarted
            .snapshots_verify(&rs, &rp.cursor, &entry.id)
            .unwrap();
        assert!(verified.verified);
        assert_eq!(verified.sha256, r1.snapshot.sha256);
    }
}

#[test]
fn documents_snapshots_replay_cross_window_and_readonly_boundaries() {
    let f = Fixture::new(false);
    let (h, s, c) = (&f.host, &f.s, &f.page.cursor);
    let peer = h.window(&h.detach(s, c, None).unwrap()).unwrap();
    let peer_page = peer.initial(s).unwrap().unwrap().page;
    let peer_view = peer.snapshots_read(s, &peer_page.cursor).unwrap();
    let first = h.snapshots_read(s, c).unwrap();
    let file_id = first.files[0].id.clone();
    let op_id = Uuid::new_v4();
    let payload = json!({
        "version": 1,
        "operationId": op_id,
        "revision": first.revision,
        "recordId": file_id,
        "note": "重放检查"
    });
    // 跨窗复用另一窗的游标被拒
    assert!(peer
        .snapshots_capture(s, c, serde_json::from_value(payload.clone()).unwrap())
        .is_err());
    let created = h
        .snapshots_capture(s, c, serde_json::from_value(payload.clone()).unwrap())
        .unwrap();
    assert!(!created.replayed);
    // 刷新后记录目录修订，重放同号同参不使目录失效
    h.snapshots_read(s, c).unwrap();
    let cat_rev = || {
        h.active(s)
            .unwrap()
            .tab(&h.label, c)
            .unwrap()
            .catalog_revision
            .clone()
    };
    let before_rev = cat_rev();
    assert!(before_rev.is_some());
    let replayed = h
        .snapshots_capture(s, c, serde_json::from_value(payload).unwrap())
        .unwrap();
    assert!(replayed.replayed);
    assert_eq!(replayed.snapshot.id, created.snapshot.id);
    assert_eq!(cat_rev(), before_rev);
    // 同号异参拒绝
    assert!(h
        .snapshots_capture(
            s,
            c,
            serde_json::from_value(json!({
                "version": 1,
                "operationId": op_id,
                "revision": first.revision,
                "recordId": file_id,
                "note": "改参数"
            }))
            .unwrap(),
        )
        .is_err());
    // 对端旧修订被拒
    assert!(peer
        .snapshots_capture(
            s,
            &peer_page.cursor,
            serde_json::from_value(json!({
                "version": 1,
                "operationId": Uuid::new_v4(),
                "revision": peer_view.revision,
                "recordId": file_id
            }))
            .unwrap(),
        )
        .is_err());
    // 完全只读模式可查看与核验，拒绝捕获
    let ro_session = h
        .change(|db| db.set_mode(s, AccessMode::ReadOnly))
        .unwrap()
        .session;
    let ro_page = h
        .selected(
            &ro_session,
            h.begin(&ro_session).unwrap(),
            Some(f.root.path()),
        )
        .unwrap()
        .unwrap();
    let ro_view = h.snapshots_read(&ro_session, &ro_page.cursor).unwrap();
    assert!(!ro_view.can_capture);
    assert_eq!(ro_view.summary.total_snapshots, 1);
    assert!(
        h.snapshots_verify(&ro_session, &ro_page.cursor, &created.snapshot.id)
            .unwrap()
            .verified
    );
    assert!(h
        .snapshots_capture(
            &ro_session,
            &ro_page.cursor,
            serde_json::from_value(json!({
                "version": 1,
                "operationId": Uuid::new_v4(),
                "revision": ro_view.revision,
                "recordId": file_id
            }))
            .unwrap(),
        )
        .is_err());
}
