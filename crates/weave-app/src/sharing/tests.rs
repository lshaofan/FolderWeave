use super::*;
use crate::workspace::WorkspaceStore;
use std::{fs, path::Path};

#[test]
#[cfg(target_os = "macos")]
fn inaccessible_write_capability_is_explicit_and_checks_leave_no_files() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let (browser, page) = Browser::open(tmp.path()).unwrap();
    let mut client = Sharing::default();
    let before = fs::metadata(tmp.path()).unwrap().modified().unwrap();
    for (mode, state) in [
        (0o700, SharingState::Local),
        (0o500, SharingState::Unverified),
    ] {
        fs::set_permissions(tmp.path(), fs::Permissions::from_mode(mode)).unwrap();
        let view = client.status(&browser, &page.cursor).unwrap();
        assert_eq!(view.state, state);
        assert_eq!(view.editor, None);
        assert_eq!(view.generation, None);
        assert_eq!(
            client.acquire(&browser, &page.cursor, "甲").unwrap_err(),
            ReadOnly
        );
        let result: Result<()> = client.with_write(&browser, &page.cursor, Some("伪造"), || {
            panic!("未经验证不应进入写入步骤")
        });
        assert_eq!(result, Err(ReadOnly));
    }
    fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(
        before,
        fs::metadata(tmp.path()).unwrap().modified().unwrap()
    );
    assert_eq!(tmp.path().read_dir().unwrap().count(), 0);
}

struct Fixture {
    tmp: tempfile::TempDir,
}
impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("project")).unwrap();
        fs::write(tmp.path().join("project/original"), "资料").unwrap();
        fs::write(tmp.path().join("outside"), "对照").unwrap();
        for name in ["lease", "owner"] {
            fs::File::create(tmp.path().join(name)).unwrap();
        }
        Self { tmp }
    }
    fn path(&self) -> &Path {
        self.tmp.path()
    }
}
fn session(path: &Path) -> (Browser, Sharing, ProjectScope) {
    let (browser, _) = Browser::open(&path.join("project")).unwrap();
    let app = tempfile::tempdir_in(path).unwrap().keep();
    let mut store = WorkspaceStore::open(&app).unwrap();
    let id = store.current().unwrap().session;
    let scope = store.project_scope(&id).unwrap();
    let sharing = Sharing {
        medium: Some(LocalMedium {
            key: browser.root_key().unwrap(),
            lease: fs::File::open(path.join("lease")).unwrap(),
            owner: fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(path.join("owner"))
                .unwrap(),
        }),
        ..Sharing::default()
    };
    (browser, sharing, scope)
}

#[test]
fn another_client_is_read_only_even_with_the_editors_generation() {
    let volume = Fixture::new();
    let (a, mut first, _) = session(volume.path());
    let (b, mut second, scope) = session(volume.path());
    let editing = first.acquire(&a, a.cursor(), "甲").unwrap();
    assert_eq!(editing.state, SharingState::Editing);
    let busy = second.acquire(&b, b.cursor(), "乙").unwrap();
    assert_eq!(busy.state, SharingState::Busy);
    assert_eq!(busy.editor.as_deref(), Some("甲"));
    assert_eq!(busy.generation, None);
    assert_eq!(second.ensure_local(&b), Err(ProjectError::ReadOnly));
    for generation in [None, editing.generation.as_deref()] {
        assert_eq!(
            second
                .save(
                    &scope,
                    &b,
                    b.cursor(),
                    "拒绝",
                    StorageHint::Project,
                    false,
                    generation
                )
                .unwrap_err(),
            ProjectError::ReadOnly
        );
    }
    assert!(!volume.path().join("project/.folderweave").exists());
    drop(first);
    let next = second.acquire(&b, b.cursor(), "乙").unwrap();
    assert_eq!(next.state, SharingState::Editing);
    assert_ne!(next.generation, editing.generation);
}

#[test]
fn stale_plan_and_lost_volume_never_resume_on_the_next_connection() {
    let volume = Fixture::new();
    let (a, mut client, scope) = session(volume.path());
    let old = client
        .acquire(&a, a.cursor(), "甲")
        .unwrap()
        .generation
        .unwrap();
    client.release(&a, a.cursor(), &old).unwrap();
    let current = client
        .acquire(&a, a.cursor(), "甲")
        .unwrap()
        .generation
        .unwrap();
    assert_ne!(current, old);
    assert_eq!(
        client.release(&a, a.cursor(), &old).unwrap_err(),
        ProjectError::ReadOnly
    );
    assert_eq!(
        client
            .save(
                &scope,
                &a,
                a.cursor(),
                "过期",
                StorageHint::Project,
                false,
                Some(&old)
            )
            .unwrap_err(),
        ProjectError::ReadOnly
    );
    let path = volume.path().join("project");
    let offline = volume.path().join("offline");
    fs::rename(&path, &offline).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(client.status(&a, a.cursor()).is_err());
    assert!(path.read_dir().unwrap().next().is_none());
    fs::remove_dir(&path).unwrap();
    fs::rename(&offline, &path).unwrap();
    assert_eq!(
        client
            .save(
                &scope,
                &a,
                a.cursor(),
                "旧写权",
                StorageHint::Project,
                false,
                Some(&current)
            )
            .unwrap_err(),
        ProjectError::ReadOnly
    );
    let new = client
        .acquire(&a, a.cursor(), "甲")
        .unwrap()
        .generation
        .unwrap();
    assert_ne!(new, current);
    assert!(!path.join(".folderweave").exists());
}

fn rename_project(
    scope: &ProjectScope,
    browser: &Browser,
    client: &mut Sharing,
    generation: &str,
    name: &str,
) -> Result<()> {
    let cursor = browser.cursor();
    let tabs = [(browser, cursor, "模拟项目")];
    let mut edit: serde_json::Value =
        serde_json::from_str(include_str!("../../../../tests/organization-v1.json")).unwrap();
    let current = scope.organization_current(cursor, &tabs)?;
    edit["revision"] = current.revision.into();
    edit["details"]["name"] = name.into();
    client.with_write(browser, cursor, Some(generation), || {
        scope
            .organization_save(cursor, &tabs, serde_json::from_value(edit).unwrap())
            .map(|_| ())
    })
}

#[test]
fn separate_process_read_only_then_recovers_after_process_exit() {
    use std::process::Command;
    const TASK: &str = "WEAVE_ISOLATED_SHARING_TEST";
    if let Some(phase) = std::env::var_os(TASK) {
        let path = std::env::current_dir().unwrap();
        assert_eq!(
            path.parent().unwrap(),
            std::env::temp_dir().canonicalize().unwrap()
        );
        assert_eq!(fs::read(path.join("outside")).unwrap(), "对照".as_bytes());
        let (b, mut other, scope) = session(&path);
        let tabs = [(&b, b.cursor(), "模拟项目")];
        let view = scope.organization_current(b.cursor(), &tabs).unwrap();
        assert_eq!(view.details.name, "首存");
        let result = other.acquire(&b, b.cursor(), "乙").unwrap();
        if phase == "reader" {
            assert_eq!(result.state, SharingState::Busy);
            assert_eq!(result.editor.as_deref(), Some("甲"));
            assert_eq!(
                rename_project(&scope, &b, &mut other, "伪造", "禁止"),
                Err(ReadOnly)
            );
        } else {
            assert_eq!(phase, "writer");
            assert_eq!(result.state, SharingState::Editing);
            rename_project(
                &scope,
                &b,
                &mut other,
                result.generation.as_deref().unwrap(),
                "乙保存",
            )
            .unwrap();
            // 跳过 Rust 析构。下一进程不能继承写权，必须重新读项目并重新获权。
            std::process::exit(0);
        }
        return;
    }
    let volume = Fixture::new();
    let run = |phase: &str| {
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "sharing::tests::separate_process_read_only_then_recovers_after_process_exit",
            ])
            .env(TASK, phase)
            .current_dir(volume.path())
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{} {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
    };
    let (a, mut client, scope) = session(volume.path());
    let old = client
        .acquire(&a, a.cursor(), "甲")
        .unwrap()
        .generation
        .unwrap();
    client
        .save(
            &scope,
            &a,
            a.cursor(),
            "首存",
            StorageHint::Project,
            false,
            Some(&old),
        )
        .unwrap();
    let before = snapshot(volume.path());
    run("reader");
    assert_eq!(snapshot(volume.path()), before);
    assert_eq!(
        client.release(&a, a.cursor(), &old).unwrap().state,
        SharingState::Available
    );
    run("writer");
    let tabs = [(&a, a.cursor(), "模拟项目")];
    assert_eq!(
        scope
            .organization_current(a.cursor(), &tabs)
            .unwrap()
            .details
            .name,
        "乙保存"
    );
    let next = client
        .acquire(&a, a.cursor(), "甲")
        .unwrap()
        .generation
        .unwrap();
    assert_ne!(old, next);
    let before = snapshot(volume.path());
    assert_eq!(
        rename_project(&scope, &a, &mut client, &old, "过期"),
        Err(ReadOnly)
    );
    assert_eq!(snapshot(volume.path()), before);
    rename_project(&scope, &a, &mut client, &next, "重连后保存").unwrap();
    assert_eq!(
        scope
            .organization_current(a.cursor(), &tabs)
            .unwrap()
            .details
            .name,
        "重连后保存"
    );
    assert_eq!(
        fs::read(volume.path().join("project/original")).unwrap(),
        "资料".as_bytes()
    );
    assert_eq!(
        fs::read(volume.path().join("outside")).unwrap(),
        "对照".as_bytes()
    );
}

fn snapshot(root: &Path) -> Vec<(std::path::PathBuf, std::time::SystemTime, Vec<u8>)> {
    let mut paths = vec![root.join("outside"), root.join("project/original")];
    for entry in fs::read_dir(root.join("project/.folderweave")).unwrap() {
        paths.push(entry.unwrap().path());
    }
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            let bytes = fs::read(&path).unwrap();
            let modified = fs::metadata(&path).unwrap().modified().unwrap();
            (path, modified, bytes)
        })
        .collect()
}

#[test]
fn unexpected_baseline_change_rejects_writes_until_reacquisition() {
    let volume = Fixture::new();
    let (a, mut client, scope) = session(volume.path());
    let old = client
        .acquire(&a, a.cursor(), "甲")
        .unwrap()
        .generation
        .unwrap();
    // 其他软件不会遵守本机测试协调器，模拟它直接在原位置建档。
    scope
        .save(&a, a.cursor(), "外部修改", StorageHint::Project, false)
        .unwrap();
    let before = snapshot(volume.path());
    assert_eq!(
        rename_project(&scope, &a, &mut client, &old, "过期"),
        Err(StorageChanged)
    );
    assert_eq!(snapshot(volume.path()), before);
    assert_eq!(
        client.status(&a, a.cursor()).unwrap().state,
        SharingState::Available
    );
}

#[test]
fn desktop_sharing_contract_matches_the_rust_states() {
    use serde_json::json;
    let expected: serde_json::Value =
        serde_json::from_str(include_str!("../../../../tests/sharing-v1.json")).unwrap();
    let other = SharingView {
        state: Busy,
        editor: Some("小织".into()),
        generation: None,
    };
    let editing = SharingView {
        state: Editing,
        editor: Some("小织".into()),
        generation: Some("06af4631-f7b0-460d-9273-154199b02506".into()),
    };
    assert_eq!(
        expected,
        json!({
            "local": SharingView::idle(Local), "unverified": SharingView::idle(Unverified),
            "available": SharingView::idle(Available), "busy": other, "editing": editing
        })
    );
}

#[test]
fn simultaneous_applicants_see_the_same_editor() {
    use std::sync::Barrier;
    let volume = Fixture::new();
    let (a, mut first, _) = session(volume.path());
    let (b, mut second, _) = session(volume.path());
    let barrier = Barrier::new(2);
    std::thread::scope(|scope| {
        let request = |client: &mut Sharing, browser: &Browser, editor: &str| {
            barrier.wait();
            client.acquire(browser, browser.cursor(), editor)
        };
        let left_client = &mut first;
        let left = scope.spawn(move || request(left_client, &a, "甲"));
        let right = request(&mut second, &b, "乙");
        let left = left.join().unwrap().unwrap();
        let right = right.unwrap();
        assert_eq!(left.editor, right.editor);
        assert!(matches!(
            (left.state, right.state),
            (Editing, Busy) | (Busy, Editing)
        ));
    });
}

#[test]
fn changed_owner_blocks_publish_and_cannot_be_released_by_old_generation() {
    let volume = Fixture::new();
    let (a, mut client, scope) = session(volume.path());
    for release in [true, false] {
        let generation = client
            .acquire(&a, a.cursor(), "甲")
            .unwrap()
            .generation
            .unwrap();
        let marker = volume.path().join("owner");
        let other = serde_json::to_vec(&serde_json::json!({"editor": "乙", "generation": "newer"}))
            .unwrap();
        fs::write(&marker, &other).unwrap();
        if release {
            assert_eq!(
                client.release(&a, a.cursor(), &generation).unwrap_err(),
                ReadOnly
            );
        } else {
            assert_eq!(
                client
                    .save(
                        &scope,
                        &a,
                        a.cursor(),
                        "过期",
                        StorageHint::Project,
                        false,
                        Some(&generation)
                    )
                    .unwrap_err(),
                ReadOnly
            );
        }
        assert_eq!(fs::read(marker).unwrap(), other);
        assert!(!volume.path().join("project/.folderweave").exists());
    }
}
