use super::*;
use crate::{
    browser::catalog::{Catalog, CatalogError},
    metadata::{Action as MetaAction, MetadataAccess, MetadataEdit, Scope},
    organization::{Details, OrganizationEdit},
    workspace::AccessMode,
};
use serde_json::{json, Value};
use std::{fs, path::Path};
use tempfile::{tempdir, TempDir};

struct Sample {
    root: TempDir,
    home: TempDir,
    browser: Browser,
    session: String,
    cursor: String,
    store: WorkspaceStore,
}

impl Sample {
    fn new_with_files(files: &[(&str, &[u8])]) -> Self {
        let root = tempdir().unwrap();
        let home = tempdir().unwrap();
        for (rel, content) in files {
            let path = root.path().join(rel);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(path, content).unwrap();
        }
        let (browser, page) = Browser::open(root.path()).unwrap();
        let mut store = WorkspaceStore::open(home.path()).unwrap();
        let session = store.current().unwrap().session;
        store
            .project_scope(&session)
            .unwrap()
            .save(
                &browser,
                &page.cursor,
                "快照项目",
                StorageHint::Project,
                false,
            )
            .unwrap();
        let mut s = Self {
            root,
            home,
            browser,
            session,
            cursor: page.cursor,
            store,
        };
        s.scan();
        s
    }

    fn scan(&mut self) {
        let mut catalog = Catalog::default();
        for attempt in 0..3 {
            let run = catalog
                .begin(&self.browser, &mut self.store, &self.session)
                .unwrap()
                .run()
                .unwrap();
            match catalog.commit(run, &self.browser, &mut self.store, &self.session) {
                Err(CatalogError::RescanRequired) if attempt < 2 => continue,
                result => {
                    result.unwrap();
                    return;
                }
            }
        }
        unreachable!()
    }

    fn read(&mut self) -> View {
        self.store
            .snapshots_read(&self.session, &self.browser, &self.cursor)
            .unwrap()
    }

    fn file_id(&mut self, rel: &str) -> String {
        let v = self.read();
        v.files
            .iter()
            .find(|f| f.path.join("/") == rel)
            .unwrap()
            .id
            .clone()
    }

    fn capture(&mut self, rel: &str, note: Option<&str>) -> Result<CaptureResult> {
        let v = self.read();
        let id = v
            .files
            .iter()
            .find(|f| f.path.join("/") == rel)
            .unwrap()
            .id
            .clone();
        self.store.capture_snapshot(
            &self.session,
            &self.browser,
            &self.cursor,
            CaptureRequest {
                version: 1,
                operation_id: Uuid::new_v4().to_string(),
                revision: v.revision,
                record_id: id,
                note: note.map(str::to_owned),
            },
        )
    }

    fn reopen(mut self) -> Self {
        drop(self.store);
        self.store = WorkspaceStore::open(self.home.path()).unwrap();
        self.session = self.store.current().unwrap().session;
        (self.browser, self.cursor) = Browser::open(self.root.path())
            .map(|(b, p)| (b, p.cursor))
            .unwrap();
        self.scan();
        self
    }
}

struct SpaceLimitGuard;

impl SpaceLimitGuard {
    fn set(limit: u64) -> Self {
        space::LIMIT.set(limit);
        Self
    }
}

impl Drop for SpaceLimitGuard {
    fn drop(&mut self) {
        space::LIMIT.set(u64::MAX);
    }
}

#[test]
fn snapshots_wire_format_matches_v1_contract() {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../../../tests/snapshots-v1.json")).unwrap();
    let view: View = serde_json::from_value(fixture["view"].clone()).unwrap();
    let req: CaptureRequest = serde_json::from_value(fixture["captureRequest"].clone()).unwrap();
    let res: CaptureResult = serde_json::from_value(fixture["captureResult"].clone()).unwrap();
    let ver: VerifyResult = serde_json::from_value(fixture["verifyResult"].clone()).unwrap();

    assert_eq!(serde_json::to_value(&view).unwrap(), fixture["view"]);
    assert_eq!(
        serde_json::to_value(&req).unwrap(),
        fixture["captureRequest"]
    );
    assert_eq!(
        serde_json::to_value(&res).unwrap(),
        fixture["captureResult"]
    );
    assert_eq!(serde_json::to_value(&ver).unwrap(), fixture["verifyResult"]);
    assert_eq!(
        serde_json::to_value(ProjectError::SnapshotLimit).unwrap(),
        json!({"code": "SNAPSHOT_LIMIT"})
    );
}

#[test]
fn manual_capture_deduplicates_within_project_survives_restart_and_preserves_originals_and_versions(
) {
    let payload = b"folderweave snapshot dedup payload 1234567890".repeat(64);
    let mut s = Sample::new_with_files(&[
        ("设计/方案-v1.txt", &payload),
        ("送审/方案-v2.txt", &payload),
    ]);

    // 先建立版本组并设置定稿，确认快照不改动版本组定稿或原件。
    let v_ver = s.store.versions(&s.session, &s.browser, &s.cursor).unwrap();
    let id_a = s.file_id("设计/方案-v1.txt");
    let id_b = s.file_id("送审/方案-v2.txt");
    s.store
        .edit_versions(
            &s.session,
            &s.browser,
            &s.cursor,
            versions::Edit {
                operation_id: Uuid::new_v4().to_string(),
                version: 1,
                revision: v_ver.revision,
                action: versions::Action::Create {
                    name: "方案".into(),
                    members: vec![id_a.clone(), id_b.clone()],
                },
            },
        )
        .unwrap();
    let v_ver = s.store.versions(&s.session, &s.browser, &s.cursor).unwrap();
    let group_id = v_ver.groups[0].id.clone();
    s.store
        .edit_versions(
            &s.session,
            &s.browser,
            &s.cursor,
            versions::Edit {
                operation_id: Uuid::new_v4().to_string(),
                version: 1,
                revision: v_ver.revision,
                action: versions::Action::SetFinal {
                    group_id: group_id.clone(),
                    record_id: Some(id_a.clone()),
                },
            },
        )
        .unwrap();

    let path_a = s.root.path().join("设计/方案-v1.txt");
    let path_b = s.root.path().join("送审/方案-v2.txt");
    let meta_before = |p: &Path| {
        let m = fs::metadata(p).unwrap();
        #[cfg(unix)]
        {
            (
                m.len(),
                m.modified().unwrap(),
                std::os::unix::fs::MetadataExt::ino(&m),
            )
        }
        #[cfg(not(unix))]
        {
            (m.len(), m.modified().unwrap(), 0u64)
        }
    };
    let before_a = meta_before(&path_a);
    let before_b = meta_before(&path_b);

    let first = s
        .capture("设计/方案-v1.txt", Some("  定稿前留底  "))
        .unwrap();
    assert!(!first.reused_blob);
    assert!(!first.replayed);
    assert_eq!(first.snapshot.trigger, SnapshotTrigger::Manual);
    assert!(first.snapshot.protected);
    assert_eq!(first.snapshot.note.as_deref(), Some("定稿前留底"));
    assert_eq!(first.summary.total_snapshots, 1);
    assert_eq!(first.summary.protected_snapshots, 1);
    assert_eq!(first.summary.unique_blobs, 1);
    assert_eq!(first.summary.logical_bytes, payload.len() as u64);
    assert_eq!(first.summary.dedup_bytes, payload.len() as u64);
    assert_eq!(first.summary.saved_bytes, 0);
    assert!(!first.summary.auto_enabled);

    let second = s.capture("送审/方案-v2.txt", Some("同内容复核")).unwrap();
    assert!(second.reused_blob);
    assert!(!second.replayed);
    assert_eq!(second.snapshot.sha256, first.snapshot.sha256);
    assert_eq!(second.snapshot.trigger, SnapshotTrigger::Manual);
    assert!(second.snapshot.protected);
    assert_eq!(second.summary.total_snapshots, 2);
    assert_eq!(second.summary.protected_snapshots, 2);
    assert_eq!(second.summary.unique_blobs, 1);
    assert_eq!(second.summary.logical_bytes, (payload.len() * 2) as u64);
    assert_eq!(second.summary.dedup_bytes, payload.len() as u64);
    assert_eq!(second.summary.saved_bytes, payload.len() as u64);
    assert!(!second.summary.auto_enabled);

    // .folderweave/snapshots 下仅存 1 份内容文件且逐字节一致。
    let snap_dir = s.root.path().join(LOCAL).join(SNAPSHOTS_DIR);
    let entries: Vec<_> = fs::read_dir(&snap_dir)
        .unwrap()
        .map(|e| e.unwrap())
        .collect();
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].file_name().to_str(),
        Some(first.snapshot.sha256.as_str())
    );
    assert_eq!(fs::read(entries[0].path()).unwrap(), payload);

    // 原件字节/mtime/inode 与版本组定稿均未受任何影响。
    assert_eq!(fs::read(&path_a).unwrap(), payload);
    assert_eq!(fs::read(&path_b).unwrap(), payload);
    assert_eq!(meta_before(&path_a), before_a);
    assert_eq!(meta_before(&path_b), before_b);
    let ver_after = s.store.versions(&s.session, &s.browser, &s.cursor).unwrap();
    assert_eq!(ver_after.groups[0].final_id.as_deref(), Some(id_a.as_str()));

    // 重启后核验两条快照均通过，数据完整。
    let mut s = s.reopen();
    let view = s.read();
    assert_eq!(view.snapshots.len(), 2);
    assert_eq!(view.summary, second.summary);
    for snap in &view.snapshots {
        let verified = s
            .store
            .verify_snapshot(&s.session, &s.browser, &s.cursor, &snap.id)
            .unwrap();
        assert!(verified.verified);
        assert_eq!(verified.sha256, first.snapshot.sha256);
        assert_eq!(verified.size, payload.len() as u64);
    }
    assert_eq!(
        fs::read(
            s.root
                .path()
                .join(LOCAL)
                .join(SNAPSHOTS_DIR)
                .join(&first.snapshot.sha256)
        )
        .unwrap(),
        payload
    );
}

#[test]
fn large_file_over_16mib_streams_outside_database_and_over_200mib_returns_snapshot_limit() {
    let size = 17 * 1024 * 1024; // 17 MiB > 16 MiB IMAGE_LIMIT
    let mut data = vec![0u8; size];
    for (i, chunk) in data.chunks_mut(4096).enumerate() {
        chunk[0] = (i & 0xff) as u8;
        chunk[1] = ((i >> 8) & 0xff) as u8;
    }
    let mut s = Sample::new_with_files(&[("大稿件.bin", &data)]);
    // 超过 200 MiB 的稀疏文件（不占用实际磁盘空间）
    let huge = s.root.path().join("超限.bin");
    fs::File::create(&huge)
        .unwrap()
        .set_len(MAX_SNAPSHOT_BYTES + 1)
        .unwrap();
    s.scan();

    let captured = s.capture("大稿件.bin", None).unwrap();
    assert_eq!(captured.snapshot.size, size as u64);
    assert!(!captured.reused_blob);

    // project.db 依然保持在 64 KiB 预算内！
    let db_len = fs::metadata(s.root.path().join(LOCAL).join("project.db"))
        .unwrap()
        .len();
    assert!(db_len <= DATABASE_LIMIT as u64, "db_len={db_len}");

    let verified = s
        .store
        .verify_snapshot(&s.session, &s.browser, &s.cursor, &captured.snapshot.id)
        .unwrap();
    assert!(verified.verified);
    assert_eq!(verified.size, size as u64);

    assert_eq!(s.capture("超限.bin", None), Err(SnapshotLimit));
}

#[test]
fn separate_projects_isolate_snapshot_storage_and_deduplication() {
    let content = b"shared content across independent projects";
    let mut a = Sample::new_with_files(&[("合同.txt", content)]);
    let mut b = Sample::new_with_files(&[("副本.txt", content)]);

    let cap_a = a.capture("合同.txt", None).unwrap();
    let cap_b = b.capture("副本.txt", None).unwrap();
    assert!(!cap_a.reused_blob);
    assert!(!cap_b.reused_blob);
    assert_eq!(cap_a.snapshot.sha256, cap_b.snapshot.sha256);

    let blob_a = a
        .root
        .path()
        .join(LOCAL)
        .join(SNAPSHOTS_DIR)
        .join(&cap_a.snapshot.sha256);
    let blob_b = b
        .root
        .path()
        .join(LOCAL)
        .join(SNAPSHOTS_DIR)
        .join(&cap_b.snapshot.sha256);
    assert_eq!(fs::read(&blob_a).unwrap(), content);
    assert_eq!(fs::read(&blob_b).unwrap(), content);

    // 破坏项目 A 的 blob 不影响项目 B 的核验。
    let mut corrupted = content.to_vec();
    corrupted[0] ^= 0xff;
    fs::write(&blob_a, &corrupted).unwrap();
    assert!(
        !a.store
            .verify_snapshot(&a.session, &a.browser, &a.cursor, &cap_a.snapshot.id)
            .unwrap()
            .verified
    );
    assert!(
        b.store
            .verify_snapshot(&b.session, &b.browser, &b.cursor, &cap_b.snapshot.id)
            .unwrap()
            .verified
    );
}

#[test]
fn source_mutations_during_prepare_stage_or_commit_are_rejected_without_tmp_residue() {
    let mut s = Sample::new_with_files(&[
        ("A.txt", b"original-aaaa"),
        ("B.txt", b"original-bbbb"),
        ("C.txt", b"original-cccc"),
        ("D.txt", b"original-dddd"),
    ]);

    // 1. prepare 与 run 之间同大小改写原件（同时改写内容，即使尝试保 mtime 也由第二遍检测）
    let v = s.read();
    let id_a = s.file_id("A.txt");
    let PreparedCapture::Stage(stager) = s
        .store
        .prepare_snapshot_capture(
            &s.session,
            &s.browser,
            &s.cursor,
            CaptureRequest {
                version: 1,
                operation_id: Uuid::new_v4().to_string(),
                revision: v.revision.clone(),
                record_id: id_a,
                note: None,
            },
        )
        .unwrap()
    else {
        panic!("expected stage");
    };
    let path_a = s.root.path().join("A.txt");
    fs::write(&path_a, b"mutated!-aaaa").unwrap();
    // 明确推动 mtime 以确保即使在同一 tick 内也会触发 stamp 变化
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    fs::File::options()
        .write(true)
        .open(&path_a)
        .unwrap()
        .set_modified(later)
        .unwrap();
    assert_eq!(stager.run(&|| true).err(), Some(IdentityChanged));

    // 2. 第一遍哈希与第二遍拷贝之间发生同大小原位改写（不改 mtime/inode，专测双遍哈希一致性！）
    let id_b = s.file_id("B.txt");
    let PreparedCapture::Stage(stager) = s
        .store
        .prepare_snapshot_capture(
            &s.session,
            &s.browser,
            &s.cursor,
            CaptureRequest {
                version: 1,
                operation_id: Uuid::new_v4().to_string(),
                revision: v.revision.clone(),
                record_id: id_b,
                note: None,
            },
        )
        .unwrap()
    else {
        panic!("expected stage");
    };
    let path_b = s.root.path().join("B.txt");
    let orig_mtime = fs::metadata(&path_b).unwrap().modified().unwrap();
    let err = stager
        .run_with_hook(&|| true, || {
            fs::write(&path_b, b"MUTATED!-bbbb").unwrap();
            let _ = fs::File::options()
                .write(true)
                .open(&path_b)
                .unwrap()
                .set_modified(orig_mtime);
        })
        .err();
    assert_eq!(err, Some(IdentityChanged));

    // 3. 替换原件（不同 inode）
    let id_c = s.file_id("C.txt");
    let PreparedCapture::Stage(stager) = s
        .store
        .prepare_snapshot_capture(
            &s.session,
            &s.browser,
            &s.cursor,
            CaptureRequest {
                version: 1,
                operation_id: Uuid::new_v4().to_string(),
                revision: v.revision.clone(),
                record_id: id_c,
                note: None,
            },
        )
        .unwrap()
    else {
        panic!("expected stage");
    };
    fs::rename(s.root.path().join("C.txt"), s.root.path().join("C-old.txt")).unwrap();
    fs::write(s.root.path().join("C.txt"), b"original-cccc").unwrap();
    assert_eq!(stager.run(&|| true).err(), Some(IdentityChanged));

    // 4. 新增硬链接（在 run 后 commit 前发生，验证 replace_database recheck 拦截并清理新建 blob）
    let id_d = s.file_id("D.txt");
    let PreparedCapture::Stage(stager) = s
        .store
        .prepare_snapshot_capture(
            &s.session,
            &s.browser,
            &s.cursor,
            CaptureRequest {
                version: 1,
                operation_id: Uuid::new_v4().to_string(),
                revision: v.revision,
                record_id: id_d,
                note: None,
            },
        )
        .unwrap()
    else {
        panic!("expected stage");
    };
    let staged = stager.run(&|| true).unwrap();
    fs::hard_link(
        s.root.path().join("D.txt"),
        s.root.path().join("D-link.txt"),
    )
    .unwrap();
    assert_eq!(
        s.store
            .commit_snapshot_capture(&s.session, &s.browser, &s.cursor, staged),
        Err(StorageChanged)
    );

    // 全程不产生半份历史、不残留 .tmp-* 文件。
    let snap_dir = s.root.path().join(LOCAL).join(SNAPSHOTS_DIR);
    if snap_dir.exists() {
        for entry in fs::read_dir(&snap_dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(!name.starts_with(".tmp-"), "residual tmp file: {name}");
        }
    }
    s.scan();
    let after = s.read();
    assert!(after.snapshots.is_empty());
    assert_eq!(after.summary.total_snapshots, 0);
}

#[test]
fn insufficient_space_blocks_new_blob_but_allows_dedup_reuse() {
    let payload = vec![0x5Au8; 512 * 1024]; // 512 KiB
    let other = vec![0xA5u8; 512 * 1024];
    let mut s = Sample::new_with_files(&[
        ("一.bin", &payload),
        ("二.bin", &payload),
        ("三.bin", &other),
    ]);

    // 先在空间充足时捕获第一份
    let first = s.capture("一.bin", None).unwrap();
    assert!(!first.reused_blob);

    // 将可用空间限制为 256 KiB（足够写数据库 128 KiB，不够再写 512 KiB 新正文）
    let _guard = SpaceLimitGuard::set(256 * 1024);

    // 新内容捕获被拒绝且不产生半份历史
    assert_eq!(s.capture("三.bin", None), Err(InsufficientSpace));
    assert_eq!(s.read().snapshots.len(), 1);

    // 复用已有同内容 blob 的去重捕获依然成功！
    let reused = s.capture("二.bin", Some("空间受限下复用")).unwrap();
    assert!(reused.reused_blob);
    assert_eq!(reused.summary.total_snapshots, 2);
    assert_eq!(reused.summary.unique_blobs, 1);
}

#[test]
fn interrupted_publish_and_crash_residue_recover_cleanly_without_half_history() {
    let payload = b"crash recovery snapshot payload";
    let mut s = Sample::new_with_files(&[("草稿.txt", payload)]);

    // 场景 A：blob 写入后、replace_database 前注入失败
    let v = s.read();
    let id = s.file_id("草稿.txt");
    let PreparedCapture::Stage(stager) = s
        .store
        .prepare_snapshot_capture(
            &s.session,
            &s.browser,
            &s.cursor,
            CaptureRequest {
                version: 1,
                operation_id: Uuid::new_v4().to_string(),
                revision: v.revision.clone(),
                record_id: id.clone(),
                note: None,
            },
        )
        .unwrap()
    else {
        panic!("expected stage");
    };
    let staged = stager.run(&|| true).unwrap();
    assert_eq!(
        s.store.commit_snapshot_capture_with_hook(
            &s.session,
            &s.browser,
            &s.cursor,
            staged,
            || Err(StorageError),
        ),
        Err(StorageError)
    );
    assert!(s.read().snapshots.is_empty());

    // 场景 B：模拟进程硬崩溃，留下已落盘的未引用 blob 和 .tmp-<uuid>
    let v = s.read();
    let PreparedCapture::Stage(stager) = s
        .store
        .prepare_snapshot_capture(
            &s.session,
            &s.browser,
            &s.cursor,
            CaptureRequest {
                version: 1,
                operation_id: Uuid::new_v4().to_string(),
                revision: v.revision,
                record_id: id,
                note: None,
            },
        )
        .unwrap()
    else {
        panic!("expected stage");
    };
    let crashed_staged = stager.run(&|| true).unwrap();
    let orphan_sha = crashed_staged.sha256.clone();
    drop(crashed_staged); // 模拟未提交即崩溃

    let tmp_residue = format!(".tmp-{}", Uuid::new_v4());
    fs::write(
        s.root
            .path()
            .join(LOCAL)
            .join(SNAPSHOTS_DIR)
            .join(&tmp_residue),
        b"partial-write",
    )
    .unwrap();

    // 重启后项目可正常打开，未引用 blob 和 .tmp-<uuid> 均不计入历史。
    let mut s = s.reopen();
    let reopened = s.read();
    assert!(reopened.snapshots.is_empty());
    assert_eq!(reopened.summary.total_snapshots, 0);

    // 再次捕获同内容：核验并复用已落盘的完整 blob 并正常提交！
    let recovered = s.capture("草稿.txt", Some("中断后恢复")).unwrap();
    assert!(recovered.reused_blob);
    assert_eq!(recovered.snapshot.sha256, orphan_sha);
    assert!(
        s.store
            .verify_snapshot(&s.session, &s.browser, &s.cursor, &recovered.snapshot.id)
            .unwrap()
            .verified
    );
}

#[test]
fn corrupted_same_size_blob_fails_verify_and_is_never_reused() {
    let payload = b"integrity check payload 0123456789abcdef";
    let mut s = Sample::new_with_files(&[("甲.txt", payload), ("乙.txt", payload)]);
    let first = s.capture("甲.txt", None).unwrap();

    // 同大小篡改 snapshots/<sha256>
    let blob_path = s
        .root
        .path()
        .join(LOCAL)
        .join(SNAPSHOTS_DIR)
        .join(&first.snapshot.sha256);
    let mut tampered = payload.to_vec();
    tampered[0] ^= 0x01;
    assert_eq!(tampered.len(), payload.len());
    fs::write(&blob_path, &tampered).unwrap();

    let verify = s
        .store
        .verify_snapshot(&s.session, &s.browser, &s.cursor, &first.snapshot.id)
        .unwrap();
    assert!(!verify.verified);
    assert_eq!(verify.sha256, first.snapshot.sha256);
    assert_eq!(verify.size, payload.len() as u64);

    // 后续同内容捕获拒绝复用损坏 blob
    assert_eq!(s.capture("乙.txt", None), Err(InvalidProject));
    assert_eq!(s.read().snapshots.len(), 1);
}

#[test]
fn operation_id_replays_idempotently_and_rejects_conflicting_parameters() {
    let mut s = Sample::new_with_files(&[("甲.txt", b"hello"), ("乙.txt", b"world")]);
    let v = s.read();
    let id_a = s.file_id("甲.txt");
    let id_b = s.file_id("乙.txt");
    let op_id = Uuid::new_v4().to_string();

    let req = CaptureRequest {
        version: 1,
        operation_id: op_id.clone(),
        revision: v.revision.clone(),
        record_id: id_a.clone(),
        note: Some("初次捕获".into()),
    };
    let first = s
        .store
        .capture_snapshot(&s.session, &s.browser, &s.cursor, req.clone())
        .unwrap();
    assert!(!first.replayed);

    // 相同 operation_id + 同参（含首尾空白规范化）：直接 Replayed，不读原件、不新增记录。
    let mut replay_req = req.clone();
    replay_req.note = Some("  初次捕获  ".into());
    let prepared = s
        .store
        .prepare_snapshot_capture(&s.session, &s.browser, &s.cursor, replay_req)
        .unwrap();
    let PreparedCapture::Replayed(replayed) = prepared else {
        panic!("expected Replayed without touching original");
    };
    assert!(replayed.replayed);
    assert_eq!(replayed.snapshot.id, first.snapshot.id);
    assert_eq!(replayed.summary.total_snapshots, 1);
    assert_eq!(s.read().snapshots.len(), 1);

    // 相同 operation_id + 异参：返回 OpConflict
    let conflict = CaptureRequest {
        version: 1,
        operation_id: op_id,
        revision: v.revision,
        record_id: id_b,
        note: Some("异参".into()),
    };
    assert_eq!(
        s.store
            .capture_snapshot(&s.session, &s.browser, &s.cursor, conflict),
        Err(OpConflict)
    );
}

#[test]
fn readonly_mode_temporary_copy_and_git_private_storage_boundaries() {
    // 1. 只读模式允许读取与核验，拒绝捕获
    let mut s = Sample::new_with_files(&[("文稿.txt", b"readonly test")]);
    let captured = s.capture("文稿.txt", None).unwrap();
    let switched = s.store.set_mode(&s.session, AccessMode::ReadOnly).unwrap();
    s.session = switched.session;
    let ro_view = s.read();
    assert!(!ro_view.can_capture);
    assert_eq!(ro_view.snapshots.len(), 1);
    assert!(
        s.store
            .verify_snapshot(&s.session, &s.browser, &s.cursor, &captured.snapshot.id)
            .unwrap()
            .verified
    );
    assert_eq!(s.capture("文稿.txt", None), Err(ReadOnly));

    // 2. 临时只读副本拒绝读取、捕获、核验
    let copy = tempdir().unwrap();
    fs::write(copy.path().join("文稿.txt"), b"readonly test").unwrap();
    fs::create_dir(copy.path().join(LOCAL)).unwrap();
    fs::create_dir(copy.path().join(LOCAL).join(SNAPSHOTS_DIR)).unwrap();
    for f in ["project.json", "project.db"] {
        fs::copy(
            s.root.path().join(LOCAL).join(f),
            copy.path().join(LOCAL).join(f),
        )
        .unwrap();
    }
    fs::copy(
        s.root
            .path()
            .join(LOCAL)
            .join(SNAPSHOTS_DIR)
            .join(&captured.snapshot.sha256),
        copy.path()
            .join(LOCAL)
            .join(SNAPSHOTS_DIR)
            .join(&captured.snapshot.sha256),
    )
    .unwrap();
    let switched = s.store.set_mode(&s.session, AccessMode::Organize).unwrap();
    s.session = switched.session;
    let (copy_browser, copy_page) = Browser::open(copy.path()).unwrap();
    assert_eq!(
        s.store
            .snapshots_read(&s.session, &copy_browser, &copy_page.cursor),
        Err(ReadOnly)
    );
    assert_eq!(
        s.store.verify_snapshot(
            &s.session,
            &copy_browser,
            &copy_page.cursor,
            &captured.snapshot.id
        ),
        Err(ReadOnly)
    );
    assert_eq!(
        s.store.capture_snapshot(
            &s.session,
            &copy_browser,
            &copy_page.cursor,
            CaptureRequest {
                version: 1,
                operation_id: Uuid::new_v4().to_string(),
                revision: "any".into(),
                record_id: captured.snapshot.record_id,
                note: None,
            }
        ),
        Err(ReadOnly)
    );

    // 3. Git 仓库使用本机私有存储保存快照，源仓库零写入
    let git_root = tempdir().unwrap();
    let git_home = tempdir().unwrap();
    let git_dir = git_root.path().join(".git");
    fs::create_dir_all(git_dir.join("objects")).unwrap();
    fs::create_dir_all(git_dir.join("refs")).unwrap();
    fs::write(git_dir.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::write(
        git_dir.join("config"),
        "[core]\n\trepositoryformatversion = 0\n",
    )
    .unwrap();
    fs::write(git_root.path().join("README.md"), b"git repo content").unwrap();
    let entries_before: Vec<_> = {
        let mut names: Vec<_> = fs::read_dir(git_root.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names.sort();
        names
    };
    let mut git_store = WorkspaceStore::open(git_home.path()).unwrap();
    let git_session = git_store.current().unwrap().session;
    let (git_browser, git_page) = Browser::open(git_root.path()).unwrap();
    git_store
        .project_scope(&git_session)
        .unwrap()
        .save(
            &git_browser,
            &git_page.cursor,
            "代码仓",
            StorageHint::Private,
            false,
        )
        .unwrap();
    let mut gs = Sample {
        root: git_root,
        home: git_home,
        browser: git_browser,
        session: git_session,
        cursor: git_page.cursor,
        store: git_store,
    };
    gs.scan();
    let git_cap = gs.capture("README.md", Some("私有快照")).unwrap();
    assert!(
        gs.store
            .verify_snapshot(&gs.session, &gs.browser, &gs.cursor, &git_cap.snapshot.id)
            .unwrap()
            .verified
    );
    let entries_after: Vec<_> = {
        let mut names: Vec<_> = fs::read_dir(gs.root.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names.sort();
        names
    };
    assert_eq!(entries_before, entries_after);
    assert!(!gs.root.path().join(LOCAL).exists());
    assert_eq!(
        fs::read_to_string(gs.root.path().join(".git/HEAD")).unwrap(),
        "ref: refs/heads/main\n"
    );
}

#[test]
fn subsequent_edits_preserve_snapshots_and_c02_reconnect_tracks_current_path_while_freezing_captured_path(
) {
    let mut s = Sample::new_with_files(&[
        ("草稿/原件.txt", b"snapshot target content"),
        ("草稿/伴侣.txt", b"companion content"),
        ("草稿/备用.txt", b"extra content"),
    ]);
    let cap = s.capture("草稿/原件.txt", Some("留底")).unwrap();
    let id_orig = cap.snapshot.record_id.clone();
    let id_pair = s.file_id("草稿/伴侣.txt");

    // 1. 已拍快照的文件在 file_review 中不能被选作其他失联记录的重连目标（can_target == false）
    let review = s
        .store
        .file_review(&s.session, &s.browser, &s.cursor)
        .unwrap();
    let orig_item = review.items.iter().find(|i| i.id == id_orig).unwrap();
    assert!(!orig_item.can_target);

    // 2. 编辑项目标签/属性、版本组、组织信息、画布后，快照元数据与 bindings 完整保留不丢失！
    let meta = s
        .store
        .metadata_current(&s.session, &s.browser, &s.cursor, Scope::Project)
        .unwrap();
    let meta = s
        .store
        .metadata_apply(
            &s.session,
            &s.browser,
            &s.cursor,
            MetadataEdit {
                version: 1,
                revision: meta.revision,
                scope: Scope::Project,
                confirmed: true,
                action: MetaAction::CreateTag {
                    name: "重要".into(),
                    parent_id: None,
                    color: "#225588".into(),
                    icon: "tag".into(),
                },
            },
            MetadataAccess::default(),
        )
        .unwrap();
    let tag_id = meta.tags[0].id.clone();
    s.store
        .metadata_apply(
            &s.session,
            &s.browser,
            &s.cursor,
            MetadataEdit {
                version: 1,
                revision: meta.revision,
                scope: Scope::Project,
                confirmed: true,
                action: MetaAction::Tag {
                    record_ids: vec![id_pair.clone()],
                    tag_ids: vec![tag_id],
                    remove: false,
                },
            },
            MetadataAccess {
                records: &[id_orig.clone(), id_pair.clone()],
                files: &[id_orig.clone(), id_pair.clone()],
                projects: &[],
            },
        )
        .unwrap();

    let v_ver = s.store.versions(&s.session, &s.browser, &s.cursor).unwrap();
    s.store
        .edit_versions(
            &s.session,
            &s.browser,
            &s.cursor,
            versions::Edit {
                operation_id: Uuid::new_v4().to_string(),
                version: 1,
                revision: v_ver.revision,
                action: versions::Action::Create {
                    name: "合同".into(),
                    members: vec![id_orig.clone(), id_pair],
                },
            },
        )
        .unwrap();

    let scope = s.store.project_scope(&s.session).unwrap();
    let tabs = [(&s.browser, s.cursor.as_str(), "主目录")];
    let org = scope.organization_current(&s.cursor, &tabs).unwrap();
    scope
        .organization_save(
            &s.cursor,
            &tabs,
            OrganizationEdit {
                version: 1,
                revision: org.revision,
                private_only: false,
                details: Details {
                    name: "快照项目-已更新".into(),
                    ..Default::default()
                },
                parent_id: None,
                roots: vec![],
            },
        )
        .unwrap();
    let org2 = scope.organization_current(&s.cursor, &tabs).unwrap();
    scope
        .create_canvas(&s.cursor, &tabs, &org2.owner_revision, "主画布")
        .unwrap();

    // 验证上述全部编辑完成后，快照依然完好无损且可核验。
    let view = s.read();
    assert_eq!(view.snapshots.len(), 1);
    assert_eq!(view.snapshots[0].id, cap.snapshot.id);
    assert!(
        s.store
            .verify_snapshot(&s.session, &s.browser, &s.cursor, &cap.snapshot.id)
            .unwrap()
            .verified
    );

    // 3. C02 文件重连：删除原件并新增替代文件，确认重连后 currentPath 反映新路径、path 保持捕获时冻结路径。
    fs::remove_file(s.root.path().join("草稿/原件.txt")).unwrap();
    fs::write(
        s.root.path().join("草稿/新定稿.txt"),
        b"updated file content",
    )
    .unwrap();
    s.scan();
    let missing_view = s.read();
    assert!(!missing_view.snapshots[0].available);
    assert_eq!(missing_view.snapshots[0].current_path, None);
    assert_eq!(
        missing_view.snapshots[0].path,
        vec!["草稿".to_owned(), "原件.txt".to_owned()]
    );

    let review = s
        .store
        .file_review(&s.session, &s.browser, &s.cursor)
        .unwrap();
    let target_id = review
        .items
        .iter()
        .find(|i| i.path.join("/") == "草稿/新定稿.txt")
        .unwrap()
        .id
        .clone();
    s.store
        .file_reconnect(
            &s.session,
            &s.browser,
            &s.cursor,
            &review.revision,
            &id_orig,
            &target_id,
        )
        .unwrap();
    s.scan();

    let reconnected = s.read();
    assert_eq!(reconnected.snapshots.len(), 1);
    assert_eq!(reconnected.snapshots[0].record_id, id_orig);
    assert!(reconnected.snapshots[0].available);
    assert_eq!(
        reconnected.snapshots[0].path,
        vec!["草稿".to_owned(), "原件.txt".to_owned()]
    );
    assert_eq!(
        reconnected.snapshots[0].current_path,
        Some(vec!["草稿".to_owned(), "新定稿.txt".to_owned()])
    );
    assert!(
        s.store
            .verify_snapshot(&s.session, &s.browser, &s.cursor, &cap.snapshot.id)
            .unwrap()
            .verified
    );
}

#[test]
fn off_thread_stage_and_verify_respect_send_static_and_cancellation() {
    let payload = b"off-thread streaming snapshot bytes".repeat(256);
    let mut s = Sample::new_with_files(&[("异步.bin", &payload)]);
    let v = s.read();
    let id = s.file_id("异步.bin");

    // 取消信号（active 返回 false）立即中止且不残留 .tmp-*
    let PreparedCapture::Stage(stager) = s
        .store
        .prepare_snapshot_capture(
            &s.session,
            &s.browser,
            &s.cursor,
            CaptureRequest {
                version: 1,
                operation_id: Uuid::new_v4().to_string(),
                revision: v.revision.clone(),
                record_id: id.clone(),
                note: None,
            },
        )
        .unwrap()
    else {
        panic!("expected stage");
    };
    let cancelled = std::thread::spawn(move || stager.run(&|| false))
        .join()
        .unwrap();
    assert_eq!(cancelled.err(), Some(IdentityChanged));
    assert!(!s.root.path().join(LOCAL).join(SNAPSHOTS_DIR).exists());

    // 正常跨线程执行 stage -> 主线程 commit -> 跨线程 verify
    let PreparedCapture::Stage(stager) = s
        .store
        .prepare_snapshot_capture(
            &s.session,
            &s.browser,
            &s.cursor,
            CaptureRequest {
                version: 1,
                operation_id: Uuid::new_v4().to_string(),
                revision: v.revision,
                record_id: id,
                note: Some("跨线程".into()),
            },
        )
        .unwrap()
    else {
        panic!("expected stage");
    };
    let staged = std::thread::spawn(move || stager.run(&|| true))
        .join()
        .unwrap()
        .unwrap();
    let committed = s
        .store
        .commit_snapshot_capture(&s.session, &s.browser, &s.cursor, staged)
        .unwrap();
    let verify_fn = s
        .store
        .prepare_snapshot_verify(&s.session, &s.browser, &s.cursor, &committed.snapshot.id)
        .unwrap();
    let verified = std::thread::spawn(move || verify_fn(&|| true))
        .join()
        .unwrap()
        .unwrap();
    assert!(verified.verified);

    let verify_cancel = s
        .store
        .prepare_snapshot_verify(&s.session, &s.browser, &s.cursor, &committed.snapshot.id)
        .unwrap();
    assert_eq!(
        std::thread::spawn(move || verify_cancel(&|| false))
            .join()
            .unwrap(),
        Err(IdentityChanged)
    );
}

#[test]
fn staged_blob_tampered_or_replaced_before_commit_or_replace_is_rejected() {
    let payload = b"staged blob tamper regression payload 123456";
    let mut corrupted = payload.to_vec();
    corrupted[0] ^= 0xff;
    assert_eq!(corrupted.len(), payload.len());

    // 1. stager.run() 后、commit 前对新建/未引用 blob 做同大小原位改写
    let mut s = Sample::new_with_files(&[("甲.txt", payload), ("乙.txt", payload)]);
    let v = s.read();
    let id_a = s.file_id("甲.txt");
    let PreparedCapture::Stage(stager) = s
        .store
        .prepare_snapshot_capture(
            &s.session,
            &s.browser,
            &s.cursor,
            CaptureRequest {
                version: 1,
                operation_id: Uuid::new_v4().to_string(),
                revision: v.revision.clone(),
                record_id: id_a.clone(),
                note: None,
            },
        )
        .unwrap()
    else {
        panic!("expected stage");
    };
    let staged = stager.run(&|| true).unwrap();
    let blob_path = s
        .root
        .path()
        .join(LOCAL)
        .join(SNAPSHOTS_DIR)
        .join(&staged.sha256);
    fs::write(&blob_path, &corrupted).unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    fs::File::options()
        .write(true)
        .open(&blob_path)
        .unwrap()
        .set_modified(later)
        .unwrap();
    assert_eq!(
        s.store
            .commit_snapshot_capture(&s.session, &s.browser, &s.cursor, staged),
        Err(StorageChanged)
    );
    assert!(s.read().snapshots.is_empty());

    // 2. stager.run() 后、commit 前将新建 blob 替换为不同 inode 的同大小损坏文件
    let v = s.read();
    let PreparedCapture::Stage(stager) = s
        .store
        .prepare_snapshot_capture(
            &s.session,
            &s.browser,
            &s.cursor,
            CaptureRequest {
                version: 1,
                operation_id: Uuid::new_v4().to_string(),
                revision: v.revision.clone(),
                record_id: id_a.clone(),
                note: None,
            },
        )
        .unwrap()
    else {
        panic!("expected stage");
    };
    let staged = stager.run(&|| true).unwrap();
    let blob_path = s
        .root
        .path()
        .join(LOCAL)
        .join(SNAPSHOTS_DIR)
        .join(&staged.sha256);
    fs::remove_file(&blob_path).unwrap();
    fs::write(&blob_path, &corrupted).unwrap();
    assert_eq!(
        s.store
            .commit_snapshot_capture(&s.session, &s.browser, &s.cursor, staged),
        Err(StorageChanged)
    );
    assert!(s.read().snapshots.is_empty());
    // 已被外部替换成不同 inode 的文件不会被误删，且后续捕获因内容损坏拒绝复用
    assert!(blob_path.exists());
    assert_eq!(s.capture("乙.txt", None), Err(InvalidProject));
    fs::remove_file(&blob_path).unwrap();

    // 3. before_replace 回调中（replace_database 之前）将新建 blob 替换为同大小损坏文件
    let v = s.read();
    let PreparedCapture::Stage(stager) = s
        .store
        .prepare_snapshot_capture(
            &s.session,
            &s.browser,
            &s.cursor,
            CaptureRequest {
                version: 1,
                operation_id: Uuid::new_v4().to_string(),
                revision: v.revision,
                record_id: id_a,
                note: None,
            },
        )
        .unwrap()
    else {
        panic!("expected stage");
    };
    let staged = stager.run(&|| true).unwrap();
    let hook_blob_path = s
        .root
        .path()
        .join(LOCAL)
        .join(SNAPSHOTS_DIR)
        .join(&staged.sha256);
    let corrupted_for_hook = corrupted.clone();
    assert_eq!(
        s.store.commit_snapshot_capture_with_hook(
            &s.session,
            &s.browser,
            &s.cursor,
            staged,
            move || {
                fs::remove_file(&hook_blob_path).unwrap();
                fs::write(&hook_blob_path, &corrupted_for_hook).unwrap();
                Ok(())
            },
        ),
        Err(StorageChanged)
    );
    assert!(s.read().snapshots.is_empty());
}

#[test]
fn failed_commit_cleanup_never_deletes_referenced_or_unreadable_project_blob() {
    let payload = b"protected blob cleanup safety regression payload";

    // 场景 A：另一并发提交已引用同一 sha256，本提交因修订过期失败但 created_new_blob==true，绝不删已引用 blob
    let mut s = Sample::new_with_files(&[("甲.txt", payload), ("乙.txt", payload)]);
    let v = s.read();
    let id_a = s.file_id("甲.txt");
    let id_b = s.file_id("乙.txt");
    let PreparedCapture::Stage(stager_a) = s
        .store
        .prepare_snapshot_capture(
            &s.session,
            &s.browser,
            &s.cursor,
            CaptureRequest {
                version: 1,
                operation_id: Uuid::new_v4().to_string(),
                revision: v.revision.clone(),
                record_id: id_a,
                note: None,
            },
        )
        .unwrap()
    else {
        panic!("expected stage a");
    };
    let PreparedCapture::Stage(stager_b) = s
        .store
        .prepare_snapshot_capture(
            &s.session,
            &s.browser,
            &s.cursor,
            CaptureRequest {
                version: 1,
                operation_id: Uuid::new_v4().to_string(),
                revision: v.revision,
                record_id: id_b,
                note: None,
            },
        )
        .unwrap()
    else {
        panic!("expected stage b");
    };
    let staged_a = stager_a.run(&|| true).unwrap();
    assert!(staged_a.created_new_blob);
    let staged_b = stager_b.run(&|| true).unwrap();
    assert!(staged_b.reused_blob);

    // 先提交 B，使 project.db 引用该 sha256
    let committed_b = s
        .store
        .commit_snapshot_capture(&s.session, &s.browser, &s.cursor, staged_b)
        .unwrap();
    // 再提交 A：修订过期失败，触发清理分支但必须保留已被 B 引用的 blob
    let sha = staged_a.sha256.clone();
    assert_eq!(
        s.store
            .commit_snapshot_capture(&s.session, &s.browser, &s.cursor, staged_a),
        Err(StorageChanged)
    );
    let blob_path = s.root.path().join(LOCAL).join(SNAPSHOTS_DIR).join(&sha);
    assert_eq!(fs::read(&blob_path).unwrap(), payload);
    assert!(
        s.store
            .verify_snapshot(&s.session, &s.browser, &s.cursor, &committed_b.snapshot.id)
            .unwrap()
            .verified
    );

    // 场景 B：project.json 暂时损坏导致 read_project 返回 Err，清理分支必须保守保留 blob
    let mut s2 = Sample::new_with_files(&[("丙.txt", payload)]);
    let v2 = s2.read();
    let id_c = s2.file_id("丙.txt");
    let PreparedCapture::Stage(stager_c) = s2
        .store
        .prepare_snapshot_capture(
            &s2.session,
            &s2.browser,
            &s2.cursor,
            CaptureRequest {
                version: 1,
                operation_id: Uuid::new_v4().to_string(),
                revision: v2.revision,
                record_id: id_c,
                note: None,
            },
        )
        .unwrap()
    else {
        panic!("expected stage c");
    };
    let staged_c = stager_c.run(&|| true).unwrap();
    assert!(staged_c.created_new_blob);
    let sha_c = staged_c.sha256.clone();
    let manifest_path = s2.root.path().join(LOCAL).join("project.json");
    let manifest_backup = fs::read(&manifest_path).unwrap();
    let manifest_for_hook = manifest_path.clone();
    assert_eq!(
        s2.store.commit_snapshot_capture_with_hook(
            &s2.session,
            &s2.browser,
            &s2.cursor,
            staged_c,
            move || {
                fs::write(&manifest_for_hook, b"{").unwrap();
                Err(StorageError)
            },
        ),
        Err(StorageError)
    );
    let blob_path_c = s2.root.path().join(LOCAL).join(SNAPSHOTS_DIR).join(&sha_c);
    assert!(blob_path_c.exists());
    assert_eq!(fs::read(&blob_path_c).unwrap(), payload);

    // 恢复 project.json 后，项目正常重开且后续捕获可复用该完好 blob
    fs::write(&manifest_path, &manifest_backup).unwrap();
    let mut s2 = s2.reopen();
    let recovered = s2.capture("丙.txt", None).unwrap();
    assert!(recovered.reused_blob);
    assert!(
        s2.store
            .verify_snapshot(&s2.session, &s2.browser, &s2.cursor, &recovered.snapshot.id)
            .unwrap()
            .verified
    );
}

#[test]
fn invalid_note_is_rejected_before_operation_id_replay_or_conflict() {
    let mut s = Sample::new_with_files(&[("文稿.txt", b"note validation")]);
    let v = s.read();
    let id = s.file_id("文稿.txt");
    let op_id = Uuid::new_v4().to_string();
    s.store
        .capture_snapshot(
            &s.session,
            &s.browser,
            &s.cursor,
            CaptureRequest {
                version: 1,
                operation_id: op_id.clone(),
                revision: v.revision.clone(),
                record_id: id.clone(),
                note: Some("正常备注".into()),
            },
        )
        .unwrap();

    for bad_note in ["含\n控制符".to_owned(), "树".repeat(121)] {
        assert_eq!(
            s.store.capture_snapshot(
                &s.session,
                &s.browser,
                &s.cursor,
                CaptureRequest {
                    version: 1,
                    operation_id: op_id.clone(),
                    revision: v.revision.clone(),
                    record_id: id.clone(),
                    note: Some(bad_note),
                },
            ),
            Err(InvalidMetadata)
        );
    }
}
