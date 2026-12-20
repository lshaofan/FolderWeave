use super::*;
use crate::browser::catalog::{Catalog, CatalogError, CatalogView};
use std::fs;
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
    fn new() -> Self {
        Self::new_in(tempdir().unwrap(), tempdir().unwrap())
    }

    fn new_in(home: TempDir, root: TempDir) -> Self {
        let (browser, page) = Browser::open(root.path()).unwrap();
        let mut store = WorkspaceStore::open(home.path()).unwrap();
        let session = store.current().unwrap().session;
        store
            .project_scope(&session)
            .unwrap()
            .save(&browser, &page.cursor, "项目", StorageHint::Project, false)
            .unwrap();
        fs::create_dir(root.path().join("资料")).unwrap();
        fs::write(root.path().join("资料/草稿.txt"), "原件").unwrap();
        Self {
            root,
            home,
            browser,
            session,
            cursor: page.cursor,
            store,
        }
    }

    fn scan(&mut self) -> CatalogView {
        let mut catalog = Catalog::default();
        for attempt in 0..3 {
            let run = catalog
                .begin(&self.browser, &mut self.store, &self.session)
                .unwrap()
                .run()
                .unwrap();
            match catalog.commit(run, &self.browser, &mut self.store, &self.session) {
                Err(CatalogError::RescanRequired) if attempt < 2 => continue,
                result => return result.unwrap(),
            }
        }
        unreachable!()
    }

    fn select(&mut self, name: &str) -> String {
        self.scan()
            .records
            .into_iter()
            .find(|r| r.path.join("/") == name && r.state == "present")
            .unwrap()
            .id
    }

    fn mode(&mut self, mode: AccessMode) {
        self.session = self.store.set_mode(&self.session, mode).unwrap().session;
    }

    fn preview(&mut self, id: &str, name: &str) -> Result<Preview> {
        self.store
            .rename_preview(&self.session, &self.browser, &self.cursor, id, name)
    }
}

#[test]
fn preview_needs_live_management_and_never_changes_originals() {
    let mut sample = Sample::new();
    let id = sample.select("资料/草稿.txt");
    assert!(matches!(sample.preview(&id, "合同.txt"), Err(ReadOnly)));
    sample.mode(AccessMode::Manage);
    let plan = sample.preview(&id, "合同.txt").unwrap();
    assert_eq!(plan.from, ["资料", "草稿.txt"]);
    assert_eq!(plan.to, ["资料", "合同.txt"]);
    assert!(!plan.case_only && plan.undo_of.is_none());
    assert!(!plan.token.contains("合同"));
    assert!(sample.preview("资料/草稿.txt", "合同.txt").is_err());
    for name in [
        "../越界",
        "子/越界",
        ".git",
        ".gitignore",
        ".folderweave",
        "",
        "草稿.txt",
        "CON.txt",
        "X.",
        "a:b",
    ] {
        assert!(sample.preview(&id, name).is_err(), "错误接受 {name}");
    }
    assert_eq!(
        fs::read_to_string(sample.root.path().join("资料/草稿.txt")).unwrap(),
        "原件"
    );
    assert!(!sample.root.path().join("资料/合同.txt").exists());
}

impl Sample {
    fn execute(&mut self, token: &str) -> Result<Operation> {
        self.store
            .rename_execute(&self.session, &self.browser, &self.cursor, token)
    }
    fn history(&mut self) -> History {
        self.store
            .rename_history(&self.session, &self.browser, &self.cursor)
            .unwrap()
    }
    fn reopen(mut self) -> Self {
        drop(self.store);
        self.store = WorkspaceStore::open(self.home.path()).unwrap();
        let (browser, page) = Browser::open(self.root.path()).unwrap();
        self.browser = browser;
        self.cursor = page.cursor;
        self.session = self.store.current().unwrap().session;
        self.mode(AccessMode::Manage);
        self
    }
}

#[test]
fn confirmed_rename_keeps_identity_and_a_durable_single_result_for_replays() {
    let mut sample = Sample::new();
    sample.mode(AccessMode::Manage);
    let file = sample.select("资料/草稿.txt");
    let before = fs::metadata(sample.root.path().join("资料/草稿.txt")).unwrap();
    let plan = sample.preview(&file, "合同.txt").unwrap();
    assert!(sample.execute("伪造令牌").is_err());
    let op = sample.execute(&plan.token).unwrap();
    assert_eq!(op.state, "completed");
    assert!(op.can_undo);
    assert_eq!(op.id, sample.execute(&plan.token).unwrap().id);
    let mut sample = sample.reopen();
    assert_eq!(sample.select("资料/合同.txt"), file);
    assert_eq!(op.id, sample.execute(&plan.token).unwrap().id);
    let history = sample.history();
    assert!(history.can_rename);
    assert_eq!(history.operations.len(), 1);
    assert_eq!(history.operations[0].id, op.id);
    assert!(!sample.root.path().join("资料/草稿.txt").exists());
    let after = sample.root.path().join("资料/合同.txt");
    assert_eq!(fs::read_to_string(&after).unwrap(), "原件");
    assert_eq!(
        before.modified().unwrap(),
        fs::metadata(after).unwrap().modified().unwrap()
    );
}

impl Sample {
    fn undo(&mut self, id: &str) -> Result<Preview> {
        self.store
            .rename_undo_preview(&self.session, &self.browser, &self.cursor, id)
    }
}

#[test]
fn reopened_undo_requires_the_original_identity_and_records_the_inverse_only_once() {
    let mut sample = Sample::new();
    sample.mode(AccessMode::Manage);
    let file = sample.select("资料/草稿.txt");
    let plan = sample.preview(&file, "合同.txt").unwrap();
    let op = sample.execute(&plan.token).unwrap();
    let mut sample = sample.reopen();
    assert_eq!(sample.select("资料/合同.txt"), file);
    let old = sample.root.path().join("资料/草稿.txt");
    fs::write(&old, "外部抢占").unwrap();
    assert!(matches!(sample.undo(&op.id), Err(AlreadyExists)));
    assert_eq!(fs::read_to_string(&old).unwrap(), "外部抢占");
    fs::rename(&old, sample.home.path().join("另存")).unwrap();
    let reverse = sample.undo(&op.id).unwrap();
    assert_eq!(reverse.undo_of.as_ref(), Some(&op.id));
    assert_eq!(reverse.from, plan.to);
    assert_eq!(reverse.to, plan.from);
    let inverse = sample.execute(&reverse.token).unwrap();
    assert_eq!(inverse.undo_of.as_ref(), Some(&op.id));
    assert!(!inverse.can_undo);
    assert_eq!(sample.select("资料/草稿.txt"), file);
    assert_eq!(sample.execute(&reverse.token).unwrap().id, inverse.id);
    assert!(sample.undo(&op.id).is_err());
    let history = sample.history();
    assert_eq!(history.operations.len(), 2);
    assert!(history.operations.iter().all(|item| !item.can_undo));
    assert_eq!(fs::read_to_string(&old).unwrap(), "原件");
}

#[test]
fn case_only_rename_has_a_unique_recovery_name_and_checks_directory_spelling() {
    let mut sample = Sample::new();
    sample.mode(AccessMode::Manage);
    let file = sample.select("资料/草稿.txt");
    let preview = sample.preview(&file, "草稿.TXT").unwrap();
    assert!(preview.case_only);
    let op = sample.execute(&preview.token).unwrap();
    let middle = op.intermediate.unwrap();
    assert!(!sample.root.path().join("资料").join(&middle).exists());
    let mut sample = sample.reopen();
    assert_eq!(sample.select("资料/草稿.TXT"), file);
    let preview = sample.undo(&op.id).unwrap();
    assert!(preview.case_only);
    let reverse = sample.execute(&preview.token).unwrap();
    assert_ne!(reverse.intermediate.unwrap(), middle);
    assert_eq!(sample.select("资料/草稿.txt"), file);
    assert_eq!(
        fs::read_dir(sample.root.path().join("资料"))
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn interrupted_case_rename_can_only_restore_the_registered_intermediate_after_restart() {
    let mut sample = Sample::new();
    sample.mode(AccessMode::Manage);
    let file = sample.select("资料/草稿.txt");
    let preview = sample.preview(&file, "草稿.TXT").unwrap();
    fault::arm("after-first", |_| Err(StorageChanged));
    assert!(sample.execute(&preview.token).is_err());
    let mut sample = sample.reopen();
    sample.scan();
    let first = sample.history().operations.remove(0);
    assert_eq!(first.state, "intermediate");
    assert!(first.can_undo);
    let middle = first.intermediate.unwrap();
    let folder = sample.root.path().join("资料");
    assert_eq!(fs::read_to_string(folder.join(&middle)).unwrap(), "原件");
    let preview = sample.undo(&first.id).unwrap();
    assert_eq!(preview.from, ["资料", &middle]);
    assert_eq!(preview.to, ["资料", "草稿.txt"]);
    let reverse = sample.execute(&preview.token).unwrap();
    assert_eq!(reverse.undo_of.as_ref(), Some(&first.id));
    assert_eq!(sample.select("资料/草稿.txt"), file);
    assert!(!folder.join(&middle).exists());
    let history = sample.history();
    assert_eq!(history.operations.len(), 2);
    assert!(history.operations.iter().all(|item| !item.can_undo));
}

// 子进程在目录项正式落盘、结果事务尚未提交时直接退出，不运行 Drop。
// 即使误设环境变量也只在新建的合成目录里写入。
#[test]
fn real_process_exit_recovers_a_completed_rename_without_repeating_the_move() {
    const CHILD: &str = "WEAVE_RENAME_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let mut sample = Sample::new_in(
            tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap(),
            tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap(),
        );
        sample.mode(AccessMode::Manage);
        let file = sample.select("资料/草稿.txt");
        let plan = sample.preview(&file, "合同.txt").unwrap();
        let info = (&sample.home.path(), &sample.root.path(), &plan.token);
        println!("rename-fixture={}", serde_json::to_string(&info).unwrap());
        fault::arm("after-final", |_| std::process::exit(86));
        sample.execute(&plan.token).unwrap();
        panic!("未触发退出");
    }
    let folder = tempdir().unwrap();
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .current_dir(folder.path())
        .args(["--exact", "first_save::rename::tests::real_process_exit_recovers_a_completed_rename_without_repeating_the_move", "--nocapture"])
        .env(CHILD, "1").output().unwrap();
    assert_eq!(result.status.code(), Some(86), "{result:?}");
    let output = String::from_utf8(result.stdout).unwrap();
    let line = output
        .lines()
        .find_map(|line| line.split_once("rename-fixture=").map(|(_, v)| v))
        .unwrap();
    let (home, root, token): (std::path::PathBuf, std::path::PathBuf, String) =
        serde_json::from_str(line).unwrap();
    let root = folder.path().join(root);
    let mut store = WorkspaceStore::open(&folder.path().join(home)).unwrap();
    let session = store.current().unwrap().session;
    let (browser, page) = Browser::open(&root).unwrap();
    let history = store
        .rename_history(&session, &browser, &page.cursor)
        .unwrap();
    assert_eq!(history.operations[0].state, "completed");
    assert_eq!(history.operations[0].id, token);
    assert_eq!(
        store
            .rename_execute(&session, &browser, &page.cursor, &token)
            .unwrap()
            .state,
        "completed"
    );
    assert_eq!(
        fs::read_to_string(root.join("资料/合同.txt")).unwrap(),
        "原件"
    );
    assert!(!root.join("资料/草稿.txt").exists());
}

#[test]
fn after_confirmation_conflicting_target_and_replaced_write_lock_stop_the_move() {
    for change in ["target", "lock", "git"] {
        let mut sample = Sample::new();
        sample.mode(AccessMode::Manage);
        let file = sample.select("资料/草稿.txt");
        let preview = sample.preview(&file, "终稿.txt").unwrap();
        fault::arm("before-first", move |access| {
            match change {
                "target" => access.root.dir.write("资料/终稿.txt", "外部抢占")?,
                "lock" => {
                    let dir = access
                        .owner
                        .private_parent(&access.root, false)?
                        .for_write()?;
                    dir.rename("migration.lock", &dir, "old.lock")?;
                    dir.write("migration.lock", [])?;
                }
                _ => access.root.dir.create_dir("资料/.GiT")?,
            }
            Ok(())
        });
        assert!(sample.execute(&preview.token).is_err());
        let folder = sample.root.path().join("资料");
        assert_eq!(fs::read_to_string(folder.join("草稿.txt")).unwrap(), "原件");
        if change == "target" {
            assert_eq!(
                fs::read_to_string(folder.join("终稿.txt")).unwrap(),
                "外部抢占"
            );
            assert_eq!(sample.history().operations[0].state, "conflict");
        } else {
            assert!(!folder.join("终稿.txt").exists());
        }
    }
}

#[test]
fn a_parent_moved_after_hashing_cannot_redirect_the_confirmed_action() {
    let mut sample = Sample::new();
    sample.mode(AccessMode::Manage);
    let file = sample.select("资料/草稿.txt");
    let preview = sample.preview(&file, "终稿.txt").unwrap();
    let outside = tempdir().unwrap();
    let moved = outside.path().join("迁出");
    let destination = moved.clone();
    fault::arm("before-move", move |access| {
        fs::rename(access.root.path.join("资料"), &destination)?;
        std::os::unix::fs::symlink(destination, access.root.path.join("资料"))?;
        Ok(())
    });
    assert!(sample.execute(&preview.token).is_err());
    assert_eq!(fs::read_to_string(moved.join("草稿.txt")).unwrap(), "原件");
    assert!(!moved.join("终稿.txt").exists());
}

#[test]
fn a_replaced_item_an_old_grant_and_a_frozen_or_private_root_never_allow_rename() {
    let mut sample = Sample::new();
    sample.mode(AccessMode::Manage);
    let file = sample.select("资料/草稿.txt");
    let path = sample.root.path().join("资料/草稿.txt");
    let preview = sample.preview(&file, "资料.txt").unwrap();
    sample.mode(AccessMode::ReadOnly);
    assert!(!sample.history().can_rename);
    sample.mode(AccessMode::Manage);
    assert!(sample.execute(&preview.token).is_err());
    let preview = sample.preview(&file, "资料.txt").unwrap();
    let handle = fs::File::open(&path).unwrap();
    handle.try_lock().unwrap();
    assert!(sample.execute(&preview.token).is_err());
    drop(handle);
    let preview = sample.preview(&file, "资料.txt").unwrap();
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    fs::write(&path, "替代").unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    assert!(sample.execute(&preview.token).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "替代");
    let preview = sample.preview(&file, "资料.txt").unwrap();
    fs::rename(&path, sample.home.path().join("旧件")).unwrap();
    fs::write(&path, "替代").unwrap();
    assert!(sample.execute(&preview.token).is_err());
    assert!(!sample.root.path().join("资料/资料.txt").exists());

    let mut sample = Sample::new();
    sample.mode(AccessMode::Manage);
    let file = sample.select("资料/草稿.txt");
    let owner = sample.store.project_scope(&sample.session).unwrap();
    let cursor = sample.cursor.as_str();
    let tabs = [(&sample.browser, cursor, "")];
    let current = owner.organization_current(cursor, &tabs).unwrap();
    let mut details = current.details;
    details.status = crate::organization::Status::Archived;
    owner
        .organization_save(
            cursor,
            &tabs,
            crate::organization::OrganizationEdit {
                version: 1,
                revision: current.revision,
                details,
                parent_id: None,
                roots: vec![],
                private_only: false,
            },
        )
        .unwrap();
    assert!(!sample.history().can_rename);
    assert!(matches!(sample.preview(&file, "资料.txt"), Err(ReadOnly)));

    let home = tempdir().unwrap();
    let nested = tempfile::tempdir_in(home.path()).unwrap();
    let mut private = Sample::new_in(home, nested);
    private.mode(AccessMode::Manage);
    let file = private.select("资料/草稿.txt");
    assert!(!private.history().can_rename);
    assert!(matches!(private.preview(&file, "资料.txt"), Err(ReadOnly)));
}

#[test]
fn do_not_follow_links_or_write_after_ancestor_case_change_or_an_untracked_nested_project() {
    let mut sample = Sample::new();
    sample.mode(AccessMode::Manage);
    let file = sample.select("资料/草稿.txt");
    let folder = sample.root.path().join("资料");
    let source = folder.join("草稿.txt");
    let linked = sample.home.path().join("外部");
    fs::write(&linked, "外部").unwrap();
    std::os::unix::fs::symlink(&linked, folder.join("链接")).unwrap();
    assert!(matches!(sample.preview(&file, "链接"), Err(AlreadyExists)));
    let old = sample.home.path().join("保存");
    fs::hard_link(&source, &old).unwrap();
    assert!(sample.preview(&file, "定稿").is_err());
    fs::remove_file(&old).unwrap();
    fs::create_dir(folder.join(".FolderWeave")).unwrap();
    assert!(matches!(sample.preview(&file, "定稿"), Err(ReadOnly)));
    assert_eq!(fs::read_to_string(&linked).unwrap(), "外部");

    let mut sample = Sample::new();
    sample.mode(AccessMode::Manage);
    let folder = sample.root.path().join("Item");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("draft"), "初稿").unwrap();
    let id = sample.select("Item/draft");
    let preview = sample.preview(&id, "final").unwrap();
    let changed = sample.root.path().join("ITEM");
    fs::rename(&folder, &changed).unwrap();
    assert!(sample.execute(&preview.token).is_err());
    assert_eq!(fs::read_to_string(changed.join("draft")).unwrap(), "初稿");
}

#[test]
fn interrupted_inverse_is_linked_before_the_first_history_response() {
    let mut sample = Sample::new();
    sample.mode(AccessMode::Manage);
    let file = sample.select("资料/草稿.txt");
    let preview = sample.preview(&file, "合同.txt").unwrap();
    let original = sample.execute(&preview.token).unwrap();
    sample.scan();
    let reverse = sample.undo(&original.id).unwrap();
    fault::arm("after-final", |_| Err(StorageChanged));
    assert!(sample.execute(&reverse.token).is_err());
    let mut sample = sample.reopen();
    assert_eq!(sample.select("资料/草稿.txt"), file);
    let history = sample.history();
    assert_eq!(history.operations.len(), 2);
    assert_eq!(history.operations[0].undo_of.as_ref(), Some(&original.id));
    assert!(history
        .operations
        .iter()
        .all(|item| item.state == "completed" && !item.can_undo));
}

#[test]
fn missing_item_reserves_its_catalog_position_even_when_the_destination_is_empty() {
    let mut sample = Sample::new();
    sample.mode(AccessMode::Manage);
    let folder = sample.root.path().join("资料");
    let source = sample.select("资料/草稿.txt");
    let stale = sample.preview(&source, "旧名.txt").unwrap();
    fs::write(folder.join("旧名.txt"), "旧件").unwrap();
    let missing = sample.select("资料/旧名.txt");
    fs::rename(folder.join("旧名.txt"), sample.home.path().join("旧件")).unwrap();
    let rows = sample.scan();
    assert!(rows
        .records
        .iter()
        .any(|r| r.id == missing && r.state == "missing"));
    assert!(sample.execute(&stale.token).is_err());
    for name in ["旧名.txt", "旧名.TXT"] {
        assert!(matches!(
            sample.preview(&source, name),
            Err(IdentityChanged)
        ));
    }
    assert_eq!(sample.select("资料/草稿.txt"), source);
    assert!(!folder.join("旧名.txt").exists());
    assert_eq!(fs::read_to_string(folder.join("草稿.txt")).unwrap(), "原件");
}

#[test]
fn host_read_only_history_neither_recovers_nor_recreates_private_locks() {
    let mut sample = Sample::new();
    sample.mode(AccessMode::Manage);
    let file = sample.select("资料/草稿.txt");
    let preview = sample.preview(&file, "合同.txt").unwrap();
    fault::arm("after-final", |_| Err(StorageChanged));
    assert!(sample.execute(&preview.token).is_err());
    let mut sample = sample.reopen();
    let owner = sample.store.project_scope(&sample.session).unwrap();
    let root = sample.browser.project_root(&sample.cursor).unwrap();
    let private = owner
        .private_parent(&root, false)
        .unwrap()
        .for_write()
        .unwrap();
    private
        .rename("migration.lock", &private, "retained.lock")
        .unwrap();
    let changes = sample.store.db.total_changes();
    let result = sample
        .store
        .rename_history_checked(&sample.session, &sample.browser, &sample.cursor, false)
        .unwrap();
    assert_eq!(result.operations[0].state, "pending");
    assert!(!result.can_rename && !result.operations[0].can_undo);
    assert_eq!(sample.store.db.total_changes(), changes);
    assert!(!private.exists("migration.lock"));
    let recovered = sample.history();
    assert_eq!(recovered.operations[0].state, "completed");
    assert!(recovered.operations[0].can_undo);
}

#[test]
fn temporary_conflict_cannot_consume_recovery_for_a_registered_middle() {
    let mut sample = Sample::new();
    sample.mode(AccessMode::Manage);
    let id = sample.select("资料/草稿.txt");
    let preview = sample.preview(&id, "草稿.TXT").unwrap();
    fault::arm("after-first", |_| Err(StorageChanged));
    assert!(sample.execute(&preview.token).is_err());
    let mut sample = sample.reopen();
    let folder = sample.root.path().join("资料");
    fs::write(folder.join("草稿.txt"), "临时占位").unwrap();
    sample.scan();
    let pending = sample.history().operations.remove(0);
    assert_eq!(pending.state, "conflict");
    assert!(sample.undo(&pending.id).is_err());
    let middle = folder.join(pending.intermediate.as_ref().unwrap());
    assert_eq!(fs::read_to_string(&middle).unwrap(), "原件");
    let moved = sample.home.path().join("占位移走");
    fs::rename(folder.join("草稿.txt"), &moved).unwrap();
    sample.scan();
    let pending = sample.history().operations.remove(0);
    assert_eq!(pending.state, "intermediate");
    assert!(pending.can_undo);
    let preview = sample.undo(&pending.id).unwrap();
    sample.execute(&preview.token).unwrap();
    assert_eq!(sample.select("资料/草稿.txt"), id);
    assert!(!middle.exists());
    assert_eq!(fs::read_to_string(folder.join("草稿.txt")).unwrap(), "原件");
    assert_eq!(fs::read_to_string(moved).unwrap(), "临时占位");
}

#[test]
fn later_cross_space_binding_preserves_the_original_spaces_undo_only() {
    use crate::first_save::versions::{Action, Edit};
    let mut sample = Sample::new();
    sample.mode(AccessMode::Manage);
    let alpha = sample.store.current().unwrap().active_id;
    let id = sample.select("资料/草稿.txt");
    let preview = sample.preview(&id, "合同.txt").unwrap();
    let original = sample.execute(&preview.token).unwrap();
    assert_eq!(sample.select("资料/合同.txt"), id);
    sample.session = sample.store.create(&sample.session, "乙").unwrap().session;
    sample.mode(AccessMode::Manage);
    fs::write(sample.root.path().join("资料/配套.txt"), "配套").unwrap();
    let shared = sample.select("资料/合同.txt");
    assert_ne!(id, shared);
    assert!(sample.history().operations.is_empty());
    assert!(sample.undo(&original.id).is_err());
    let v = sample
        .store
        .versions(&sample.session, &sample.browser, &sample.cursor)
        .unwrap();
    sample
        .store
        .edit_versions(
            &sample.session,
            &sample.browser,
            &sample.cursor,
            Edit {
                version: 1,
                operation_id: Uuid::new_v4().to_string(),
                revision: v.revision,
                action: Action::Create {
                    name: "版本".into(),
                    members: v.files.into_iter().map(|f| f.id).collect(),
                },
            },
        )
        .unwrap();
    sample.session = sample
        .store
        .switch(&sample.session, &alpha)
        .unwrap()
        .session;
    assert_eq!(sample.select("资料/合同.txt"), shared);
    let reverse = sample.undo(&original.id).unwrap();
    assert_eq!(reverse.record_id, shared);
    sample.execute(&reverse.token).unwrap();
    assert_eq!(sample.select("资料/草稿.txt"), shared);
}

#[test]
fn pending_middle_cannot_be_pushed_off_the_history_by_later_completed_operations() {
    let mut sample = Sample::new();
    sample.mode(AccessMode::Manage);
    let id = sample.select("资料/草稿.txt");
    let preview = sample.preview(&id, "草稿.TXT").unwrap();
    fault::arm("after-first", |_| Err(StorageChanged));
    assert!(sample.execute(&preview.token).is_err());
    fs::write(sample.root.path().join("资料/其他"), "其他").unwrap();
    let other = sample.select("资料/其他");
    let recent = sample.preview(&other, "其他文件").unwrap();
    sample.execute(&recent.token).unwrap();
    // 合成历史库，避免无意义重做数百次磁盘写入。每条完成记录使用不同操作号。
    let tx = sample.store.db.transaction().unwrap();
    for _ in 0..512 {
        let id = Uuid::new_v4().to_string();
        tx.execute(
            "INSERT INTO rename_operations_v1 SELECT ?1,space_id,root_key,project_id,
            json_set(plan, '$.id', ?1),state,started,NULL FROM rename_operations_v1 WHERE id=?2",
            [&id, &recent.token],
        )
        .unwrap();
    }
    tx.commit().unwrap();
    let history = sample.history();
    let pending = history
        .operations
        .iter()
        .find(|v| v.id == preview.token)
        .unwrap();
    assert!(pending.can_undo);
    assert!(sample.undo(&pending.id).is_ok());
}

#[test]
fn a_new_name_cannot_turn_the_parent_into_a_repository_administration_directory() {
    let mut sample = Sample::new();
    sample.mode(AccessMode::Manage);
    let folder = sample.root.path().join("资料");
    for name in ["objects", "refs"] {
        fs::create_dir(folder.join(name)).unwrap();
    }
    let id = sample.select("资料/草稿.txt");
    for name in ["HEAD", "hEad"] {
        assert!(sample.preview(&id, name).is_err());
    }
    assert_eq!(fs::read_to_string(folder.join("草稿.txt")).unwrap(), "原件");
}

#[test]
fn a_parent_or_source_switched_after_the_last_directory_check_is_rejected() {
    for change in ["parent", "source"] {
        let mut sample = Sample::new();
        sample.mode(AccessMode::Manage);
        let id = sample.select("资料/草稿.txt");
        let preview = sample.preview(&id, "合同.txt").unwrap();
        let outside = tempdir().unwrap();
        let moved = outside.path().join("迁出");
        let destination = moved.clone();
        fault::arm("after-commit-check", move |access| {
            let folder = access.root.path.join("资料");
            if change == "parent" {
                fs::rename(&folder, &destination)?;
                std::os::unix::fs::symlink(destination, folder)?;
            } else {
                fs::rename(folder.join("草稿.txt"), &destination)?;
                fs::write(folder.join("草稿.txt"), "替换")?;
            }
            Ok(())
        });
        assert!(sample.execute(&preview.token).is_err());
        assert!(!sample.root.path().join("资料/合同.txt").exists());
        let (retained, untouched) = if change == "parent" {
            (moved.join("草稿.txt"), "原件")
        } else {
            assert_eq!(fs::read_to_string(moved).unwrap(), "原件");
            (sample.root.path().join("资料/草稿.txt"), "替换")
        };
        assert_eq!(fs::read_to_string(retained).unwrap(), untouched);
    }
}
