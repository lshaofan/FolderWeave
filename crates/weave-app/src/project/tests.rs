use super::*;

#[test]
fn topic_is_trimmed_and_measured_in_unicode_scalars() {
    let topic = "🌳".repeat(80);
    assert_eq!(validate_topic(&format!("　{topic} ")), Ok(topic.as_str()));
    for text in ["  ", "文\n档", "\t稿件", &"树".repeat(81)] {
        assert_eq!(validate_topic(text), Err(ProjectError::InvalidTopic));
    }
}

const NAME: &str = ".folderweave";

fn fixture() -> (tempfile::TempDir, cap_std::fs::Dir) {
    let temp = tempfile::tempdir().unwrap();
    let root =
        cap_std::fs::Dir::open_ambient_dir(temp.path(), cap_std::ambient_authority()).unwrap();
    (temp, root)
}

#[test]
fn first_save_and_reopen_only_touch_management_data() {
    let (temp, root) = fixture();
    root.write("文稿", b"original").unwrap();
    let before = root.metadata("文稿").unwrap().modified().unwrap();
    assert_eq!(inspect(&root, NAME), Ok(None));
    assert_eq!(root.entries().unwrap().count(), 1);
    let saved = create(&root, NAME, " 首页 ", || Ok(())).unwrap();
    assert_eq!(saved.topic, "首页");
    assert_eq!(saved.format_version, 1);
    assert_eq!(root.entries().unwrap().count(), 2);
    drop(root);
    let reopened =
        cap_std::fs::Dir::open_ambient_dir(temp.path(), cap_std::ambient_authority()).unwrap();
    assert_eq!(inspect(&reopened, NAME), Ok(Some(saved)));
    assert_eq!(reopened.read("文稿").unwrap(), b"original");
    assert_eq!(
        reopened.metadata("文稿").unwrap().modified().unwrap(),
        before
    );
}

#[test]
fn refusal_at_publish_removes_only_our_staging_and_allows_retry() {
    let (_temp, root) = fixture();
    root.create_dir(".folderweave-init-old").unwrap();
    root.write(".folderweave-init-old/文稿", b"old").unwrap();
    assert_eq!(
        create(&root, NAME, "未发布", || {
            assert_eq!(inspect(&root, NAME), Ok(None));
            Err(ProjectError::StorageChanged)
        }),
        Err(ProjectError::StorageChanged)
    );
    assert_eq!(root.entries().unwrap().count(), 1);
    let saved = create(&root, NAME, "已重试", || Ok(())).unwrap();
    assert_eq!(inspect(&root, NAME), Ok(Some(saved)));
    assert_eq!(root.read(".folderweave-init-old/文稿").unwrap(), b"old");
}

#[test]
fn never_accept_linked_management_files() {
    let (temp, root) = fixture();
    create(&root, NAME, "标题", || Ok(())).unwrap();
    std::fs::hard_link(
        temp.path().join(NAME).join("project.db"),
        temp.path().join("原件"),
    )
    .unwrap();
    assert_eq!(inspect(&root, NAME), Err(ProjectError::InvalidProject));
    assert_eq!(
        create(&root, NAME, "重试", || Ok(())),
        Err(ProjectError::InvalidProject)
    );
}

#[test]
fn concurrent_publish_is_exclusive_and_preserves_an_empty_destination() {
    let (_temp, root) = fixture();
    let barrier = std::sync::Barrier::new(2);
    let save = |topic| {
        create(&root, NAME, topic, || {
            barrier.wait();
            Ok(())
        })
    };
    let (a, b) = std::thread::scope(|scope| {
        let a = scope.spawn(|| save("甲"));
        let b = save("乙");
        (a.join().unwrap(), b)
    });
    let winner = match (a, b) {
        (Ok(winner), Err(ProjectError::AlreadyExists))
        | (Err(ProjectError::AlreadyExists), Ok(winner)) => winner,
        other => panic!("应当恰好一个成功 {other:?}"),
    };
    assert_eq!(inspect(&root, NAME), Ok(Some(winner)));
    assert_eq!(root.entries().unwrap().count(), 1);
    let key = "a".repeat(64);
    let result = create(&root, &key, "新建", || {
        root.create_dir(&key)?;
        Ok(())
    });
    assert_eq!(result, Err(ProjectError::AlreadyExists));
    assert_eq!(root.open_dir(&key).unwrap().entries().unwrap().count(), 0);
}

#[test]
fn rejects_detached_sqlite_journals_without_replaying_or_touching_them() {
    let (_temp, root) = fixture();
    create(&root, NAME, "初稿", || Ok(())).unwrap();
    let store = root.open_dir(NAME).unwrap();
    for suffix in ["-wal", "-shm", "-journal"] {
        let file = format!("project.db{suffix}");
        store.write(&file, b"uncommitted").unwrap();
        assert_eq!(inspect(&root, NAME), Err(ProjectError::InvalidProject));
        assert_eq!(store.read(&file).unwrap(), b"uncommitted");
        store.remove_file(file).unwrap();
    }
}

#[test]
fn conflicts_and_unknown_versions_are_read_only() {
    let (temp, root) = fixture();
    let project = create(&root, NAME, "初稿", || Ok(())).unwrap();
    assert_eq!(
        create(&root, NAME, "二稿", || Ok(())),
        Err(ProjectError::AlreadyExists)
    );
    let store = root.open_dir(NAME).unwrap();
    let manifest = store.read("project.json").unwrap();
    let image = store.read("project.db").unwrap();
    let expect_refusal = |error| {
        let before = (
            store.read("project.json").unwrap(),
            store.read("project.db").unwrap(),
        );
        assert_eq!(inspect(&root, NAME), Err(error));
        assert_eq!(create(&root, NAME, "重试", || Ok(())), Err(error));
        assert_eq!(
            (
                store.read("project.json").unwrap(),
                store.read("project.db").unwrap()
            ),
            before
        );
        assert_eq!(store.entries().unwrap().count(), 2);
    };
    let next = serde_json::json!({"formatVersion": 2,"id":project.id});
    store.write("project.json", next.to_string()).unwrap();
    expect_refusal(ProjectError::NewerFormat);
    store
        .write("project.json", br#"{"formatVersion":3}"#)
        .unwrap();
    expect_refusal(ProjectError::NewerFormat);
    store.write("project.json", b"{").unwrap();
    expect_refusal(ProjectError::InvalidProject);
    store.write("project.json", manifest).unwrap();
    let database = temp.path().join(NAME).join("project.db");
    rusqlite::Connection::open(&database)
        .unwrap()
        .execute_batch("PRAGMA user_version = 2")
        .unwrap();
    expect_refusal(ProjectError::NewerFormat);
    store.write("project.db", &image).unwrap();
    rusqlite::Connection::open(&database)
        .unwrap()
        .execute("UPDATE project SET id='unexpected'", [])
        .unwrap();
    expect_refusal(ProjectError::InvalidProject);
    store.write("project.db", b"broken").unwrap();
    expect_refusal(ProjectError::InvalidProject);
    let mut padded = image;
    padded.push(0);
    store.write("project.db", padded).unwrap();
    expect_refusal(ProjectError::InvalidProject);
}

#[test]
fn interrupted_commit_is_invisible_and_a_new_attempt_gets_its_own_identity() {
    let (_temp, root) = fixture();
    let interrupted = std::panic::catch_unwind(|| {
        let _ = create(&root, NAME, "中断的主题", || {
            panic!("模拟在发布前中断")
        });
    });
    assert!(interrupted.is_err());
    assert_eq!(inspect(&root, NAME), Ok(None));
    let residue = root.entries().unwrap().next().unwrap().unwrap().file_name();
    assert_eq!(
        inspect(&root, residue.to_str().unwrap()),
        Err(ProjectError::InvalidProject)
    );
    let saved = create(&root, NAME, "重试后保存", || Ok(())).unwrap();
    assert_eq!(saved.topic, "重试后保存");
    assert_eq!(inspect(&root, NAME), Ok(Some(saved)));
}

#[cfg(unix)]
#[test]
fn substituted_staging_directory_is_neither_published_nor_removed() {
    let (_temp, root) = fixture();
    let result = create(&root, NAME, "未保存", || {
        let staging = root.entries()?.next().unwrap()?.file_name();
        root.rename(&staging, &root, "原暂存")?;
        root.create_dir(&staging)?;
        root.open_dir(&staging)?.write("project.db", b"unrelated")?;
        Ok(())
    });
    assert_eq!(result, Err(ProjectError::StorageChanged));
    assert_eq!(inspect(&root, NAME), Ok(None));
    assert_eq!(root.entries().unwrap().count(), 2);
    for entry in root.entries().unwrap() {
        let name = entry.unwrap().file_name();
        if name != "原暂存" {
            assert_eq!(
                root.open_dir(name).unwrap().read("project.db").unwrap(),
                b"unrelated"
            );
        }
    }
}

#[cfg(unix)]
#[test]
fn symlinked_stores_and_metadata_are_rejected() {
    let (temp, root) = fixture();
    let key = "f".repeat(64);
    create(&root, &key, "私有", || Ok(())).unwrap();
    let target = temp.path().join(&key);
    std::os::unix::fs::symlink(&target, temp.path().join(NAME)).unwrap();
    assert_eq!(inspect(&root, NAME), Err(ProjectError::InvalidProject));
    assert_eq!(
        create(&root, NAME, "覆写", || Ok(())),
        Err(ProjectError::InvalidProject)
    );
    let store = root.open_dir(&key).unwrap();
    store.rename("project.db", &root, "原件").unwrap();
    let original = root.read("原件").unwrap();
    std::os::unix::fs::symlink(temp.path().join("原件"), target.join("project.db")).unwrap();
    assert_eq!(inspect(&root, &key), Err(ProjectError::InvalidProject));
    assert_eq!(root.read("原件").unwrap(), original);
}

#[test]
fn external_additions_to_staging_block_publication_and_are_preserved() {
    let (_temp, root) = fixture();
    let result = create(&root, NAME, "未保存", || {
        let staging = root.entries()?.next().unwrap()?.file_name();
        root.write(std::path::Path::new(&staging).join("原件"), b"unrelated")?;
        Ok(())
    });
    assert_eq!(result, Err(ProjectError::StorageChanged));
    assert_eq!(inspect(&root, NAME), Ok(None));
    let staging = root.entries().unwrap().next().unwrap().unwrap().file_name();
    assert_eq!(
        root.open_dir(staging).unwrap().read("原件").unwrap(),
        b"unrelated"
    );
}

#[test]
fn publish_recheck_preserves_root_and_identity_error_codes() {
    use crate::browser::BrowseError;
    let (_temp, root) = fixture();
    for (error, code) in [
        (
            ProjectError::Root(BrowseError::AccessDenied),
            "ACCESS_DENIED",
        ),
        (
            ProjectError::Root(BrowseError::VolumeOffline),
            "VOLUME_OFFLINE",
        ),
        (ProjectError::Root(BrowseError::StalePage), "STALE_PAGE"),
        (ProjectError::IdentityChanged, "IDENTITY_CHANGED"),
    ] {
        let result = create(&root, NAME, "未发布", || Err(error)).unwrap_err();
        assert_eq!(
            serde_json::to_value(result).unwrap(),
            serde_json::json!({"code":code})
        );
        assert_eq!(root.entries().unwrap().count(), 0);
    }
}

#[test]
fn graph_v1_reopens_and_survives_project_rewrite_without_entering_overview() {
    let (temp, root) = fixture();
    let project = create(&root, NAME, "资料", || Ok(())).unwrap();
    let path = temp.path().join(NAME).join("project.db");
    let canvas = Uuid::new_v4().to_string();
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch("CREATE TABLE canvases_v1 (id TEXT, name TEXT)")
        .unwrap();
    db.execute("INSERT INTO canvases_v1 VALUES (?1,'草图')", [&canvas])
        .unwrap();
    drop(db);
    assert_eq!(inspect(&root, NAME), Ok(Some(project.clone())));
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch("CREATE TABLE graphs_v1 (canvas TEXT, data TEXT)")
        .unwrap();
    let graph = serde_json::json!({"nodes":[{"id":Uuid::new_v4().to_string(),"kind":"note","label":"私有便笺"}],"edges":[]});
    db.execute(
        "INSERT INTO graphs_v1 VALUES (?1,?2)",
        [&canvas, &graph.to_string()],
    )
    .unwrap();
    drop(db);
    let saved = read_project(&root, NAME).unwrap().unwrap();
    assert_eq!(
        serde_json::json!(saved.canvases),
        serde_json::json!([{"id":canvas,"name":"草图"}])
    );
    let bytes = database::encode(&project, None, None, &saved.canvases, None, CanvasLimit).unwrap();
    assert!(bytes
        .windows("私有便笺".len())
        .any(|b| b == "私有便笺".as_bytes()));
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute("INSERT INTO graphs_v1 SELECT * FROM graphs_v1", [])
        .unwrap();
    drop(db);
    assert_eq!(inspect(&root, NAME), Err(InvalidProject));
}

#[test]
fn graph_capture_orphans_duplicates_and_oversized_management_data_block_writes() {
    let (temp, root) = fixture();
    let project = create(&root, NAME, "标题", || Ok(())).unwrap();
    let path = temp.path().join(NAME).join(DATABASE);
    let mut drawing = crate::graph::Drawing::default();
    let edit = serde_json::from_value(
        serde_json::json!({"op":"capture","format":"text","content":"x".repeat(65536)}),
    )
    .unwrap();
    drawing.apply(edit, None).unwrap();
    let canvas = crate::overview::Canvas {
        id: Uuid::new_v4().to_string(),
        name: "图".into(),
        drawing,
    };
    let baseline = database::encode(&project, None, None, &[canvas], None, CanvasLimit).unwrap();
    assert!(baseline.len() > DATABASE_LIMIT);
    std::fs::write(&path, &baseline).unwrap();
    assert_eq!(inspect(&root, NAME), Ok(Some(project)));
    for damage in [
        "DELETE FROM graph_captures_v1",
        "UPDATE graph_captures_v1 SET node='orphan'",
        "INSERT INTO graph_captures_v1 SELECT * FROM graph_captures_v1",
        "UPDATE graph_captures_v1 SET content=zeroblob(65537)",
        "CREATE TABLE future_v2 (data BLOB)",
        "UPDATE graphs_v1 SET data = data || printf('%70000s', '')",
    ] {
        std::fs::write(&path, &baseline).unwrap();
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(damage)
            .unwrap();
        let before = std::fs::read(&path).unwrap();
        assert_eq!(inspect(&root, NAME), Err(InvalidProject), "{damage}");
        assert_eq!(
            create(&root, NAME, "新项目", || Ok(())),
            Err(InvalidProject),
            "{damage}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }
}

#[test]
fn graph_capture_total_budget_refuses_one_more_attachment_without_replacing_the_project() {
    let (temp, root) = fixture();
    let project = create(&root, NAME, "容量", || Ok(())).unwrap();
    let mut drawing = crate::graph::Drawing::default();
    let edit = serde_json::from_value(
        serde_json::json!({"op":"capture","format":"text","content":"x\n".repeat(32768)}),
    )
    .unwrap();
    drawing.apply(edit, None).unwrap();
    let sample = drawing.nodes.remove(0);
    let mut canvas = crate::overview::Canvas {
        id: Uuid::new_v4().to_string(),
        name: "图".into(),
        drawing,
    };
    let mut previous = None;
    // 只增加单项合法的 64 KiB 附件，使总库越过 16 MiB，图结构始终在 64 KiB 内。
    for count in 1..=256 {
        let mut node = sample.clone();
        node.id = Uuid::new_v4().to_string();
        canvas.drawing.nodes.push(node);
        if count < 248 {
            continue;
        }
        match database::encode(
            &project,
            None,
            None,
            std::slice::from_ref(&canvas),
            None,
            CanvasLimit,
        ) {
            Ok(bytes) => {
                assert!(bytes.len() <= 16 * 1024 * 1024);
                previous = Some(bytes);
            }
            Err(CanvasLimit) => {
                let before = previous.expect("应允许接近 16 MiB 的附件库");
                assert!(before.len() >= 16 * 1024 * 1024 - 80 * 1024);
                let path = temp.path().join(NAME).join(DATABASE);
                std::fs::write(&path, &before).unwrap();
                assert_eq!(inspect(&root, NAME), Ok(Some(project.clone())));
                let home = tempfile::tempdir().unwrap();
                let mut store = crate::workspace::WorkspaceStore::open(home.path()).unwrap();
                let session = store.current().unwrap().session;
                let scope = store.project_scope(&session).unwrap();
                let (browser, page) = crate::browser::Browser::open(temp.path()).unwrap();
                let cursor = page.cursor.as_str();
                let tabs = [(&browser, cursor, "容量")];
                let graph = scope.graph_page(cursor, &tabs, &canvas.id).unwrap();
                let revision = graph.render(&[]).0.revision;
                let extra=serde_json::from_value(serde_json::json!({"op":"capture","format":"text","content":"x\n".repeat(32768)})).unwrap();
                assert_eq!(
                    graph.save(&scope, &tabs, cursor, &revision, extra, None),
                    Err(CanvasLimit)
                );
                assert_eq!(std::fs::read(&path).unwrap(), before);
                return;
            }
            Err(error) => panic!("意外的项目错误 {error:?}"),
        }
    }
    panic!("总库必须有 16 MiB 上限");
}

#[test]
fn snapshots_directory_validates_entries_and_tolerates_unreferenced_valid_files() {
    let (temp, root) = fixture();
    let project = create(&root, NAME, "快照底层", || Ok(())).unwrap();
    let store_dir = root.open_dir(NAME).unwrap();

    // 旧项目无 snapshots/ 目录照常读取
    assert_eq!(inspect(&root, NAME), Ok(Some(project.clone())));

    // 创建 snapshots/ 并放入未引用合法 64-hex 普通文件和 .tmp-<uuid> 普通文件：容忍但不计入历史
    let snap_path = temp.path().join(NAME).join(SNAPSHOTS_DIR);
    std::fs::create_dir(&snap_path).unwrap();
    let valid_hex = "a".repeat(64);
    let valid_tmp = format!(".tmp-{}", Uuid::new_v4());
    std::fs::write(snap_path.join(&valid_hex), b"orphan-blob").unwrap();
    std::fs::write(snap_path.join(&valid_tmp), b"partial-tmp").unwrap();
    let decoded = read_project(&root, NAME).unwrap().unwrap();
    assert!(decoded.snapshots.is_none());

    // 未知文件名被拒绝
    std::fs::write(snap_path.join("notes.txt"), b"bad").unwrap();
    assert_eq!(inspect(&root, NAME), Err(InvalidProject));
    std::fs::remove_file(snap_path.join("notes.txt")).unwrap();
    assert_eq!(inspect(&root, NAME), Ok(Some(project.clone())));

    // 非法 .tmp- 名称被拒绝
    std::fs::write(snap_path.join(".tmp-not-a-uuid"), b"bad").unwrap();
    assert_eq!(inspect(&root, NAME), Err(InvalidProject));
    std::fs::remove_file(snap_path.join(".tmp-not-a-uuid")).unwrap();

    // 子目录被拒绝
    let sub_hex = "b".repeat(64);
    std::fs::create_dir(snap_path.join(&sub_hex)).unwrap();
    assert_eq!(inspect(&root, NAME), Err(InvalidProject));
    std::fs::remove_dir(snap_path.join(&sub_hex)).unwrap();

    // 硬链接（nlink != 1）被拒绝
    std::fs::hard_link(snap_path.join(&valid_hex), temp.path().join("外链")).unwrap();
    assert_eq!(inspect(&root, NAME), Err(InvalidProject));
    std::fs::remove_file(temp.path().join("外链")).unwrap();
    assert_eq!(inspect(&root, NAME), Ok(Some(project.clone())));

    // 符号链接被拒绝
    #[cfg(unix)]
    {
        let link_hex = "c".repeat(64);
        std::os::unix::fs::symlink(snap_path.join(&valid_hex), snap_path.join(&link_hex)).unwrap();
        assert_eq!(inspect(&root, NAME), Err(InvalidProject));
        std::fs::remove_file(snap_path.join(&link_hex)).unwrap();
    }
    assert_eq!(inspect(&root, NAME), Ok(Some(project)));
    drop(store_dir);
}

#[test]
fn snapshots_table_rejects_newer_version_inconsistent_sizes_and_missing_blobs() {
    let (temp, root) = fixture();
    create(&root, NAME, "快照表校验", || Ok(())).unwrap();
    let db_path = temp.path().join(NAME).join(DATABASE);
    let baseline = std::fs::read(&db_path).unwrap();

    // version: 2 返回 NewerFormat
    rusqlite::Connection::open(&db_path)
        .unwrap()
        .execute_batch(
            "CREATE TABLE snapshots_v1 (data TEXT); \
             INSERT INTO snapshots_v1 VALUES ('{\"version\":2,\"records\":[]}');",
        )
        .unwrap();
    assert_eq!(inspect(&root, NAME), Err(NewerFormat));

    // 空 records 返回 InvalidProject
    std::fs::write(&db_path, &baseline).unwrap();
    rusqlite::Connection::open(&db_path)
        .unwrap()
        .execute_batch(
            "CREATE TABLE snapshots_v1 (data TEXT); \
             INSERT INTO snapshots_v1 VALUES ('{\"version\":1,\"records\":[]}');",
        )
        .unwrap();
    assert_eq!(inspect(&root, NAME), Err(InvalidProject));

    // 无 metadata 绑定或 manual 且 protected=false 返回 InvalidProject
    let rec_id = Uuid::new_v4().to_string();
    let snap_id = Uuid::new_v4().to_string();
    let sha = "d".repeat(64);
    let bad = serde_json::json!({
        "version": 1,
        "records": [{
            "id": snap_id,
            "recordId": rec_id,
            "path": ["a.txt"],
            "sha256": sha,
            "size": 4,
            "capturedAtMs": 1767225600000u64,
            "trigger": "manual",
            "protected": false
        }]
    });
    std::fs::write(&db_path, &baseline).unwrap();
    rusqlite::Connection::open(&db_path)
        .unwrap()
        .execute_batch(&format!(
            "CREATE TABLE snapshots_v1 (data TEXT); \
             INSERT INTO snapshots_v1 VALUES ('{}');",
            bad
        ))
        .unwrap();
    assert_eq!(inspect(&root, NAME), Err(InvalidProject));
}
