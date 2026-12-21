use super::*;
use std::{fs, path::PathBuf};
use tempfile::{tempdir, TempDir};

struct Fixture {
    _home: TempDir,
    root: TempDir,
    browser: Browser,
    cursor: String,
    scope: ProjectScope,
}

impl Fixture {
    fn new() -> Self {
        let home = tempdir().unwrap();
        let root = tempdir().unwrap();
        let mut store = WorkspaceStore::open(home.path()).unwrap();
        let session = store.current().unwrap().session;
        let scope = store.project_scope(&session).unwrap();
        let (browser, page) = Browser::open(root.path()).unwrap();
        Fixture {
            _home: home,
            root,
            browser,
            cursor: page.cursor,
            scope,
        }
    }

    fn private(&self) -> PathBuf {
        let root = self.browser.project_root(&self.cursor).unwrap();
        self._home
            .path()
            .join("spaces")
            .join(&self.scope.space)
            .join("projects")
            .join(root.location)
            .join(root.key)
    }

    fn preview(&self) -> Result<MigrationPreview> {
        self.scope.migration_preview(&self.browser, &self.cursor)
    }
    fn apply(&self, token: &str) -> Result<ProjectView> {
        self.scope
            .migration_apply(&self.browser, &self.cursor, token)
    }
    fn save(&self) -> Project {
        self.scope
            .save(
                &self.browser,
                &self.cursor,
                "设计",
                StorageHint::Project,
                false,
            )
            .unwrap()
            .project
            .unwrap()
    }
}

#[test]
fn migration_round_trip_preserves_exact_image_and_rejects_old_preview() {
    let f = Fixture::new();
    let saved = f.save();
    let local = f.root.path().join(LOCAL);
    let bytes = fs::read(local.join("project.db")).unwrap();
    let preview = f.preview().unwrap();
    assert_eq!(preview.target, StorageHint::Private);
    assert!(!f.private().parent().unwrap().exists());
    assert_eq!(
        f.apply(&preview.token).unwrap().project.as_ref(),
        Some(&saved)
    );
    assert!(!local.exists());
    assert_eq!(fs::read(f.private().join("project.db")).unwrap(), bytes);
    let back = f.preview().unwrap();
    assert_eq!(back.target, StorageHint::Project);
    assert_eq!(f.apply(&back.token).unwrap().project.as_ref(), Some(&saved));
    assert_eq!(fs::read(local.join("project.db")).unwrap(), bytes);
    assert!(!f.private().exists());
    assert_eq!(
        f.apply(&preview.token).unwrap_err(),
        ProjectError::StorageChanged
    );
}

#[test]
fn migration_reopens_an_interrupted_initial_save_only_after_confirmation() {
    let f = Fixture::new();
    let root = f.browser.project_root(&f.cursor).unwrap();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = project::create(&root.dir, LOCAL, "中断", || panic!("模拟首存发布前中断"));
    }));
    let plan = f.preview().unwrap();
    assert!(plan.recovery);
    assert_eq!(plan.source, StorageHint::Project);
    assert_eq!(plan.target, StorageHint::Project);
    assert!(!f.root.path().join(LOCAL).exists());
    assert_eq!(f.apply(&plan.token).unwrap().project.unwrap().topic, "中断");
}

#[test]
fn migration_interrupted_after_copy_offers_a_verified_rollback() {
    let f = Fixture::new();
    let original = f.save();
    let preview = f.preview().unwrap();
    let result = f
        .scope
        .apply_checked(&f.browser, &f.cursor, &preview.token, || {
            Err(ProjectError::StorageError)
        });
    assert_eq!(result.unwrap_err(), ProjectError::StorageError);
    assert!(f.root.path().join(LOCAL).exists() && f.private().exists());
    let (browser, page) = Browser::open(f.root.path()).unwrap();
    let rollback = f.scope.migration_preview(&browser, &page.cursor).unwrap();
    assert!(rollback.recovery);
    assert_eq!(rollback.target, StorageHint::Project);
    let view = f
        .scope
        .migration_apply(&browser, &page.cursor, &rollback.token)
        .unwrap();
    assert_eq!(view.storage, StorageHint::Project);
    assert_eq!(view.project, Some(original));
    assert!(!f.private().exists());
}

#[test]
fn migration_cannot_switch_to_a_replaced_private_parent() {
    let f = Fixture::new();
    f.save();
    let path = f.private().parent().unwrap().to_owned();
    fs::create_dir_all(&path).unwrap();
    let preview = f.preview().unwrap();
    fs::rename(&path, path.with_extension("old")).unwrap();
    fs::create_dir(&path).unwrap();
    assert_eq!(
        f.apply(&preview.token).unwrap_err(),
        ProjectError::StorageChanged
    );
    assert_eq!(fs::read_dir(path).unwrap().count(), 0);
    assert!(f.root.path().join(LOCAL).exists());
}

#[test]
fn migration_never_writes_git_or_originals_and_keeps_exact_recovery_copy() {
    let f = Fixture::new();
    let root = f.root.path();
    git_fixture(root);
    for name in [".gitignore", ".folderweaveignore", "原件"] {
        fs::write(root.join(name), "原始内容").unwrap();
    }
    let project = f
        .scope
        .save(&f.browser, &f.cursor, "设计", StorageHint::Private, false)
        .unwrap()
        .project
        .unwrap();
    let preview = f.preview().unwrap();
    assert!(preview.git);
    let private = f.private();
    let db = fs::read(private.join("project.db")).unwrap();
    f.apply(&preview.token).unwrap();
    let recovery = fs::read_dir(private.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(".folderweave-recovery-")
        })
        .unwrap();
    assert_eq!(fs::read(recovery.join("project.db")).unwrap(), db);
    let recovered = crate::project::image::Image::read(
        &Dir::open_ambient_dir(&recovery, cap_std::ambient_authority()).unwrap(),
    )
    .unwrap();
    assert_eq!(recovered.project, project);
    f.apply(&f.preview().unwrap().token).unwrap();
    assert_eq!(
        fs::read_to_string(root.join(".git/HEAD")).unwrap(),
        "ref: refs/heads/main\n"
    );
    assert_eq!(fs::read_dir(root.join(".git")).unwrap().count(), 4);
    for name in [".gitignore", ".folderweaveignore", "原件"] {
        assert_eq!(fs::read_to_string(root.join(name)).unwrap(), "原始内容");
    }
}

#[test]
fn migration_rejects_changed_bytes_permissions_unknown_files_and_newer_formats() {
    let mut f = Fixture::new();
    f.save();
    let local = f.root.path().join(LOCAL);
    let manifest = local.join("project.json");
    let token = f.preview().unwrap().token;
    let original = fs::read(&manifest).unwrap();
    f.scope.mode = AccessMode::ReadOnly;
    assert_eq!(f.apply(&token).unwrap_err(), ProjectError::ReadOnly);
    f.scope.mode = AccessMode::Organize;
    let permissions = fs::metadata(&manifest).unwrap().permissions();
    let mut readonly = permissions.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&manifest, readonly).unwrap();
    assert_eq!(f.apply(&token).unwrap_err(), ProjectError::ReadOnly);
    fs::set_permissions(&manifest, permissions).unwrap();
    fs::write(&manifest, [original.as_slice(), b" "].concat()).unwrap();
    assert_eq!(f.apply(&token).unwrap_err(), ProjectError::StorageChanged);
    fs::write(&manifest, br#"{"formatVersion":2}"#).unwrap();
    assert_eq!(f.apply(&token).unwrap_err(), ProjectError::NewerFormat);
    fs::write(&manifest, original).unwrap();
    fs::write(local.join("文稿"), "不属于项目").unwrap();
    assert_eq!(f.preview().unwrap_err(), ProjectError::InvalidProject);
    assert_eq!(
        fs::read_to_string(local.join("文稿")).unwrap(),
        "不属于项目"
    );
    assert!(!f.private().exists());
}

#[cfg(unix)]
#[test]
fn migration_does_not_follow_links_to_pending_or_source_data() {
    let f = Fixture::new();
    let other = tempdir().unwrap();
    let pending = f
        .root
        .path()
        .join(format!(".folderweave-init-{}", Uuid::new_v4()));
    std::os::unix::fs::symlink(other.path(), &pending).unwrap();
    assert_eq!(f.preview().unwrap_err(), ProjectError::InvalidProject);
    f.save();
    let source = f.root.path().join(LOCAL);
    fs::rename(source.join("project.db"), other.path().join("db")).unwrap();
    std::os::unix::fs::symlink(other.path().join("db"), source.join("project.db")).unwrap();
    let original = fs::read(other.path().join("db")).unwrap();
    assert_eq!(f.preview().unwrap_err(), ProjectError::InvalidProject);
    assert_eq!(fs::read(other.path().join("db")).unwrap(), original);
}

#[test]
fn migration_stops_on_unproven_duplicate_even_with_identical_bytes() {
    let f = Fixture::new();
    f.save();
    let preview = f.preview().unwrap();
    let private = f.private();
    fs::create_dir_all(&private).unwrap();
    for name in ["project.json", "project.db"] {
        fs::copy(f.root.path().join(LOCAL).join(name), private.join(name)).unwrap();
    }
    assert_eq!(
        f.apply(&preview.token).unwrap_err(),
        ProjectError::StorageChanged
    );
    assert_eq!(f.preview().unwrap_err(), ProjectError::StorageChanged);
    assert_eq!(fs::read_dir(&private).unwrap().count(), 2);
}

#[test]
fn migration_rejects_foreign_session_cursor_and_roots_and_concurrent_replay() {
    let mut f = Fixture::new();
    f.save();
    let token = f.preview().unwrap().token;
    let (other, page) = Browser::open(f.root.path()).unwrap();
    assert_eq!(
        f.scope
            .migration_apply(&other, &page.cursor, &token)
            .unwrap_err(),
        ProjectError::StorageChanged
    );
    let saved = std::mem::replace(&mut f.scope.session, Uuid::new_v4().to_string());
    assert_eq!(f.apply(&token).unwrap_err(), ProjectError::StorageChanged);
    f.scope.session = saved;
    let other_token = f
        .scope
        .migration_preview(&other, &page.cursor)
        .unwrap()
        .token;
    let barrier = std::sync::Barrier::new(2);
    let scope = &f.scope;
    let (a, b) = std::thread::scope(|s| {
        let barrier_ref = &barrier;
        let worker = s.spawn(move || {
            barrier_ref.wait();
            scope.migration_apply(&other, &page.cursor, &other_token)
        });
        barrier.wait();
        let a = f.apply(&token);
        (a, worker.join().unwrap())
    });
    assert_ne!(a.is_ok(), b.is_ok());
    assert!(!f.root.path().join(LOCAL).exists());
    assert!(f.private().exists());
}

#[test]
fn migration_rechecks_disk_space_after_preview_before_touching_destination() {
    let f = Fixture::new();
    f.save();
    let preview = f.preview().unwrap();
    assert!(preview.required_bytes > 0 && preview.available_bytes >= preview.required_bytes);
    let before = fs::read(f.root.path().join(LOCAL).join("project.db")).unwrap();
    space::LIMIT.set(preview.required_bytes - 1);
    let result = f.apply(&preview.token);
    space::LIMIT.set(u64::MAX);
    assert_eq!(result.unwrap_err(), ProjectError::InsufficientSpace);
    assert_eq!(
        fs::read(f.root.path().join(LOCAL).join("project.db")).unwrap(),
        before
    );
    assert!(!f.private().parent().unwrap().exists());
}

#[test]
fn migration_preview_matches_desktop_v1() {
    let preview = MigrationPreview {
        token: "0123456789abcdef".repeat(4),
        source: StorageHint::Private,
        target: StorageHint::Project,
        project: Project {
            id: "12345678-1234-4234-a234-123456789abc".into(),
            topic: "设计".into(),
            format_version: 1,
        },
        required_bytes: 81920,
        available_bytes: 1048576,
        git: true,
        recovery: false,
    };
    let expected: serde_json::Value =
        serde_json::from_str(include_str!("../../../../tests/migration-v1.json")).unwrap();
    assert_eq!(serde_json::to_value(preview).unwrap(), expected);
}

#[test]
fn migration_does_not_reuse_a_preview_after_a_file_generation_changes() {
    let f = Fixture::new();
    f.save();
    let token = f.preview().unwrap().token;
    let path = f.root.path().join(LOCAL).join("project.db");
    let file = fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(60))
        .unwrap();
    drop(file);
    assert_eq!(f.apply(&token).unwrap_err(), ProjectError::StorageChanged);
    assert!(!f.private().exists());
}

#[test]
fn migration_refuses_bare_and_unverified_git_roots() {
    for kind in [
        "bare",
        "admin",
        "pointer",
        "broken",
        "head-only",
        "bare-config",
    ] {
        let f = Fixture::new();
        let root = f.root.path();
        match kind {
            "bare" => {
                fs::create_dir(root.join("refs")).unwrap();
                fs::create_dir(root.join("objects")).unwrap();
                fs::write(root.join("config"), "[core]\nbare=true\n").unwrap();
                fs::write(root.join("HEAD"), "ref: refs/heads/main\n").unwrap();
            }
            "admin" => {
                fs::write(root.join("commondir"), "../..").unwrap();
                fs::write(root.join("gitdir"), "other/.git").unwrap();
                fs::write(root.join("HEAD"), "ref: refs/heads/main\n").unwrap();
            }
            "pointer" => fs::write(root.join(".git"), "gitdir: ../outside").unwrap(),
            "broken" => fs::create_dir(root.join(".git")).unwrap(),
            "head-only" => {
                fs::create_dir(root.join(".git")).unwrap();
                fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
            }
            _ => {
                git_fixture(root);
                fs::write(root.join(".git/config"), "[core]\nbare=true\n").unwrap();
            }
        }
        let (browser, page) = Browser::open(root).unwrap();
        f.scope
            .save(&browser, &page.cursor, "私有", StorageHint::Private, false)
            .unwrap();
        assert_eq!(
            f.scope
                .migration_preview(&browser, &page.cursor)
                .unwrap_err(),
            ProjectError::ReadOnly,
            "{kind}"
        );
        assert!(f.private().exists());
        assert!(!root.join(LOCAL).exists());
    }
}

fn git_fixture(root: &std::path::Path) {
    fs::create_dir_all(root.join(".git/refs/heads")).unwrap();
    fs::create_dir_all(root.join(".git/objects")).unwrap();
    fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::write(
        root.join(".git/config"),
        "[core]\nrepositoryformatversion = 0\nbare = false\n",
    )
    .unwrap();
}

#[test]
fn migration_rechecks_git_root_after_preview() {
    let f = Fixture::new();
    git_fixture(f.root.path());
    f.scope
        .save(&f.browser, &f.cursor, "私有", StorageHint::Private, false)
        .unwrap();
    let token = f.preview().unwrap().token;
    fs::write(f.root.path().join(".git/HEAD"), "损坏").unwrap();
    assert_eq!(f.apply(&token).unwrap_err(), ProjectError::ReadOnly);
    assert!(!f.root.path().join(LOCAL).exists());
}

fn interrupt_private(f: &Fixture) {
    let root = f.browser.project_root(&f.cursor).unwrap();
    let parent = f
        .scope
        .private_parent(&root, true)
        .unwrap()
        .for_write()
        .unwrap();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = project::create(&parent, &root.key, "私有草稿", || {
            panic!("模拟首存中断")
        });
    }));
    assert!(result.is_err());
}

#[test]
fn migration_refuses_legacy_unbound_private_recovery() {
    let f = Fixture::new();
    f.scope
        .save(&f.browser, &f.cursor, "旧私有", StorageHint::Project, true)
        .unwrap();
    let pending = f
        .private()
        .with_file_name(format!(".folderweave-init-{}", Uuid::new_v4()));
    fs::rename(f.private(), &pending).unwrap();
    assert_eq!(f.preview().unwrap_err(), ProjectError::IdentityChanged);
    assert!(pending.join("project.db").exists());
    assert!(!f.private().exists());
}

#[cfg(target_os = "macos")]
#[test]
fn migration_private_recovery_refuses_the_same_location_after_identity_rolls_back() {
    let f = Fixture::new();
    interrupt_private(&f);
    let preview = f.preview().unwrap();
    let original = f.browser.project_root(&f.cursor).unwrap();
    fs::File::open(f.root.path())
        .unwrap()
        .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(86400))
        .unwrap();
    let (browser, page) = Browser::open(f.root.path()).unwrap();
    let next = browser.project_root(&page.cursor).unwrap();
    assert_eq!(original.location, next.location);
    assert_ne!(original.key, next.key);
    assert_eq!(
        f.scope
            .migration_preview(&browser, &page.cursor)
            .unwrap_err(),
        ProjectError::IdentityChanged
    );
    assert!(f
        .scope
        .migration_apply(&browser, &page.cursor, &preview.token)
        .is_err());
    assert!(!f.private().exists());
}

#[test]
fn migration_private_recovery_preserves_the_expected_identity_on_reopen() {
    let f = Fixture::new();
    interrupt_private(&f);
    let (browser, page) = Browser::open(f.root.path()).unwrap();
    let plan = f.scope.migration_preview(&browser, &page.cursor).unwrap();
    assert_eq!(plan.target, StorageHint::Private);
    assert!(plan.recovery);
    assert_eq!(
        f.scope
            .migration_apply(&browser, &page.cursor, &plan.token)
            .unwrap()
            .project
            .unwrap()
            .topic,
        "私有草稿"
    );
    assert!(!f.root.path().join(LOCAL).exists());
}

#[test]
fn graph_capture_migration_interruption_reopens_original_after_verified_rollback() {
    use serde_json::json;
    let f = Fixture::new();
    let project = f.save();
    let cursor = f.cursor.as_str();
    let tabs = [(&f.browser, cursor, "设计")];
    let owner = f.scope.organization_current(cursor, &tabs).unwrap();
    f.scope
        .create_canvas(cursor, &tabs, &owner.owner_revision, "图")
        .unwrap();
    let id = f
        .scope
        .snapshot(cursor, &tabs)
        .unwrap()
        .canvases
        .remove(0)
        .id;
    let code = "x\n".repeat(32768);
    let png="iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    for (format, content) in [("code", code.as_str()), ("png", png)] {
        let page = f.scope.graph_page(cursor, &tabs, &id).unwrap();
        let revision = page.render(&[]).0.revision;
        let edit =
            serde_json::from_value(json!({"op":"capture","format":format,"content":content}))
                .unwrap();
        page.save(&f.scope, &tabs, cursor, &revision, edit, None)
            .unwrap();
    }
    let local = f.root.path().join(LOCAL).join("project.db");
    let before = fs::read(&local).unwrap();
    assert!(before.len() > 64 * 1024);
    let preview = f.preview().unwrap();
    let result = f
        .scope
        .apply_checked(&f.browser, cursor, &preview.token, || {
            Err(ProjectError::StorageError)
        });
    assert_eq!(result.unwrap_err(), ProjectError::StorageError);
    assert_eq!(fs::read(f.private().join("project.db")).unwrap(), before);
    assert_eq!(fs::read(&local).unwrap(), before);
    let (browser, page) = Browser::open(f.root.path()).unwrap();
    let rollback = f.scope.migration_preview(&browser, &page.cursor).unwrap();
    assert!(rollback.recovery);
    let view = f
        .scope
        .migration_apply(&browser, &page.cursor, &rollback.token)
        .unwrap();
    assert_eq!(view.project, Some(project));
    assert_eq!(view.storage, StorageHint::Project);
    assert!(!f.private().exists());
    assert_eq!(fs::read(&local).unwrap(), before);
    let tabs = [(&browser, page.cursor.as_str(), "设计")];
    let graph = f
        .scope
        .graph_page(&page.cursor, &tabs, &id)
        .unwrap()
        .render(&[])
        .0;
    assert_eq!(json!(graph.nodes[0])["capture"]["content"], code);
    assert_eq!(json!(graph.nodes[1])["capture"]["content"], png);
}

#[test]
fn snapshot_project_migrates_round_trip_retains_recovery_and_enforces_space() {
    use crate::browser::catalog::{Catalog, CatalogError};
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let payload = vec![0x3Cu8; 300 * 1024]; // 300 KiB
    fs::write(root.path().join("方案.bin"), &payload).unwrap();
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let session = store.current().unwrap().session;
    let (browser, page) = Browser::open(root.path()).unwrap();
    let saved = store
        .project_scope(&session)
        .unwrap()
        .save(
            &browser,
            &page.cursor,
            "快照迁移",
            StorageHint::Project,
            false,
        )
        .unwrap()
        .project
        .unwrap();
    let mut catalog = Catalog::default();
    for attempt in 0..3 {
        let run = catalog
            .begin(&browser, &mut store, &session)
            .unwrap()
            .run()
            .unwrap();
        match catalog.commit(run, &browser, &mut store, &session) {
            Err(CatalogError::RescanRequired) if attempt < 2 => continue,
            result => {
                result.unwrap();
                break;
            }
        }
    }
    let view = store
        .snapshots_read(&session, &browser, &page.cursor)
        .unwrap();
    let cap = store
        .capture_snapshot(
            &session,
            &browser,
            &page.cursor,
            snapshots::CaptureRequest {
                version: 1,
                operation_id: Uuid::new_v4().to_string(),
                revision: view.revision,
                record_id: view.files[0].id.clone(),
                note: Some("迁移前快照".into()),
            },
        )
        .unwrap();

    let scope = store.project_scope(&session).unwrap();
    let preview = scope.migration_preview(&browser, &page.cursor).unwrap();
    assert_eq!(preview.target, StorageHint::Private);
    assert!(preview.required_bytes >= payload.len() as u64 + 65536);

    // 空间不足时拒绝迁移（不破坏原项目和快照）
    space::LIMIT.set(128 * 1024);
    let err = scope
        .migration_apply(&browser, &page.cursor, &preview.token)
        .unwrap_err();
    space::LIMIT.set(u64::MAX);
    assert_eq!(err, ProjectError::InsufficientSpace);
    assert!(root.path().join(LOCAL).exists());

    // 空间充足：本地 -> 私有迁移
    let moved = scope
        .migration_apply(&browser, &page.cursor, &preview.token)
        .unwrap();
    assert_eq!(moved.storage, StorageHint::Private);
    assert_eq!(moved.project.as_ref(), Some(&saved));
    assert!(!root.path().join(LOCAL).exists());
    // 恢复副本保留在原位置旁且包含快照正文
    let recovery = fs::read_dir(root.path())
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(".folderweave-recovery-")
        })
        .unwrap();
    assert_eq!(
        fs::read(
            recovery
                .join(project::SNAPSHOTS_DIR)
                .join(&cap.snapshot.sha256)
        )
        .unwrap(),
        payload
    );
    // 迁移到私有存储后快照可正常读取与核验
    assert!(
        store
            .verify_snapshot(&session, &browser, &page.cursor, &cap.snapshot.id)
            .unwrap()
            .verified
    );

    // 私有 -> 本地迁回
    let back = scope.migration_preview(&browser, &page.cursor).unwrap();
    assert_eq!(back.target, StorageHint::Project);
    let restored = scope
        .migration_apply(&browser, &page.cursor, &back.token)
        .unwrap();
    assert_eq!(restored.storage, StorageHint::Project);
    assert_eq!(restored.project.as_ref(), Some(&saved));
    assert_eq!(
        fs::read(
            root.path()
                .join(LOCAL)
                .join(project::SNAPSHOTS_DIR)
                .join(&cap.snapshot.sha256)
        )
        .unwrap(),
        payload
    );
    assert!(
        store
            .verify_snapshot(&session, &browser, &page.cursor, &cap.snapshot.id)
            .unwrap()
            .verified
    );
}
