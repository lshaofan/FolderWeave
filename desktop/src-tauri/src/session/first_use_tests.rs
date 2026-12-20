//! 通过实际宿主重新授权。所有写入和故障布置都局限于本轮 TempDir。
use super::{space::RootSelection, *};
use std::{fs, process::Command};
use tempfile::tempdir;
use weave_app::{organization::OrganizationEdit, workspace::AccessMode};

fn pick(host: &Desktop, session: &str, path: &Path) -> String {
    host.selected(session, host.begin(session).unwrap(), Some(path))
        .unwrap()
        .unwrap()
        .cursor
        .clone()
}

fn image(directory: &Path) -> [Vec<u8>; 2] {
    ["project.json", "project.db"].map(|name| fs::read(directory.join(name)).unwrap())
}

fn layout() -> Layout {
    serde_json::from_str(include_str!("../../../../tests/layout-v1.json")).unwrap()
}

fn edit(revision: String, name: &str) -> OrganizationEdit {
    OrganizationEdit {
        version: 1,
        revision,
        details: weave_app::organization::Details {
            name: name.into(),
            number: "A17".into(),
            ..Default::default()
        },
        parent_id: None,
        roots: vec![],
        private_only: false,
    }
}

#[test]
fn previous_topic_only_project_can_be_restored_after_organization_edit() {
    let data = tempdir().unwrap();
    let root = data.path().join("项目");
    fs::create_dir(&root).unwrap();
    let original = root.join("原件.txt");
    fs::write(&original, "原件").unwrap();
    let modified = original.metadata().unwrap().modified().unwrap();
    let published = root.join(".folderweave");
    let host = Desktop::new(data.path().join("app"));
    let s = host.current().unwrap().session;
    let c = pick(&host, &s, &root);
    let saved = host
        .project_save(&s, &c, "原主题", StorageHint::Project, false)
        .unwrap()
        .project
        .unwrap();
    let original_image = image(&published);
    let backup = data.path().join("升级前副本");
    fs::create_dir(&backup).unwrap();
    for name in ["project.json", "project.db"] {
        fs::copy(published.join(name), backup.join(name)).unwrap();
    }
    assert_eq!(image(&backup), original_image);
    let view = host.organization_current(&s, &c).unwrap();
    assert_eq!(view.details.name, "原主题");
    let updated = host
        .organization_save(&s, &c, edit(view.revision, "变更后"), None)
        .unwrap();
    assert_eq!(updated.details.number, "A17");
    drop(host);

    let upgraded = image(&published);
    assert_ne!(upgraded, original_image);
    let host = Desktop::new(data.path().join("app"));
    let s = host.current().unwrap().session;
    let c = pick(&host, &s, &root);
    assert_eq!(
        host.organization_current(&s, &c).unwrap().details.name,
        "变更后"
    );
    drop(host);

    // 在同一个合成根内移开现库，绝不覆盖它。仅提供旧副本时才允许显式恢复。
    let retained = data.path().join("保留现库");
    fs::rename(&published, &retained).unwrap();
    let host = Desktop::new(data.path().join("app"));
    let s = host.current().unwrap().session;
    let c = pick(&host, &s, &root);
    assert!(matches!(
        host.migration_preview(&s, &c),
        Err(Error::Project(ProjectError::NoRecovery))
    ));
    let staged = root.join(format!(".folderweave-init-{}", Uuid::new_v4()));
    fs::create_dir(&staged).unwrap();
    for name in ["project.json", "project.db"] {
        fs::copy(backup.join(name), staged.join(name)).unwrap();
    }
    let stale = host.migration_preview(&s, &c).unwrap();
    drop(host);

    // 模拟暂存完成、发布确认前退出。旧的确认凭据不得跨重启复用。
    let host = Desktop::new(data.path().join("app"));
    let s = host.current().unwrap().session;
    let c = pick(&host, &s, &root);
    assert!(matches!(
        host.migration_apply(&s, &c, &stale.token),
        Err(Error::Project(ProjectError::StorageChanged))
    ));
    assert_eq!(image(&staged), original_image);
    let preview = host.migration_preview(&s, &c).unwrap();
    assert!(preview.recovery);
    assert_eq!(preview.project, saved);
    assert!(!published.exists());
    let restored = host.migration_apply(&s, &c, &preview.token).unwrap();
    assert_eq!(restored.project, Some(saved));
    let restored = host.organization_current(&s, &c).unwrap();
    assert_eq!(restored.details.name, "原主题");
    assert!(restored.details.number.is_empty());
    assert_eq!(image(&published), original_image);
    assert_eq!(image(&retained), upgraded);
    assert_eq!(image(&backup), original_image);
    assert_eq!(fs::read_to_string(&original).unwrap(), "原件");
    assert_eq!(original.metadata().unwrap().modified().unwrap(), modified);
}

fn evidence(root: &Path) -> Vec<(PathBuf, std::time::SystemTime, Vec<u8>)> {
    let meta = root.symlink_metadata().unwrap();
    assert!(meta.is_file() || meta.is_dir());
    let bytes = if meta.is_file() {
        fs::read(root).unwrap()
    } else {
        vec![]
    };
    let mut result = vec![(root.to_owned(), meta.modified().unwrap(), bytes)];
    if meta.is_dir() {
        for child in root.read_dir().unwrap() {
            result.extend(evidence(&child.unwrap().path()));
        }
    }
    result.sort();
    result
}

const REOPEN: &str = "FOLDERWEAVE_A17_REOPEN";

fn check_reopened(expected: &str) {
    let [old, project, private]: [String; 3] = serde_json::from_str(expected).unwrap();
    let dir = std::env::current_dir().unwrap();
    assert_eq!(
        dir.parent().unwrap().canonicalize().unwrap(),
        std::env::temp_dir().canonicalize().unwrap()
    );
    assert!(dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("folderweave-a17-"));
    assert!(dir.join("app/workspaces.db").is_file());
    let host = Desktop::new(dir.join("app"));
    let current = host.current().unwrap();
    assert_eq!(current.mode, AccessMode::ReadOnly);
    assert!(matches!(
        host.begin(&old),
        Err(Error::Workspace(WorkspaceError::StaleSession))
    ));
    let s = current.session;
    for (name, expected_id, storage) in [
        ("新建", project, StorageHint::Project),
        ("代码", private, StorageHint::Private),
    ] {
        let c = pick(&host, &s, &dir.join(name));
        let read = host.project_current(&s, &c).unwrap();
        assert_eq!(read.storage, storage);
        assert_eq!(read.project.unwrap().id, expected_id);
        let view = host.organization_current(&s, &c).unwrap();
        assert!(!view.can_save);
        assert_eq!(view.details.name, name);
    }
    let doc = host
        .open_space(&s, host.begin(&s).unwrap(), Some(&dir.join("双根.fwspace")))
        .unwrap()
        .unwrap();
    assert_eq!(doc.roots.len(), 2);
    assert_eq!(doc.roots[0].linked_to.as_ref(), Some(&doc.roots[1].id));
    assert!(doc.roots.iter().all(|r| r.page.is_some()));
    let c = &doc.roots[0].page.as_ref().unwrap().cursor;
    assert_eq!(host.layout_current(&s, c).unwrap().layout, Some(layout()));
    assert!(host.project_current(&s, c).unwrap().project.is_none());
}

#[test]
fn first_save_and_rootless_workspace_survive_a_new_host_process() {
    // 子进程仅重开本测试启动者生成的资料，不接受还原目录或编辑请求。
    if let Ok(expected) = std::env::var(REOPEN) {
        check_reopened(&expected);
        println!("A17_REOPEN_OK");
        return;
    }

    let data = tempfile::Builder::new()
        .prefix("folderweave-a17-")
        .tempdir()
        .unwrap();
    // .fwspace 的授权含原始绝对路径。与子进程 current_dir 一样使用 macOS 的物理路径。
    let root = data.path();
    #[cfg(target_os = "macos")]
    let root = root.canonicalize().unwrap();
    for name in ["新建", "代码", "甲", "乙"] {
        fs::create_dir(root.join(name)).unwrap();
        fs::write(root.join(name).join("原件.txt"), name).unwrap();
    }
    let code = root.join("代码");
    fs::create_dir(code.join(".git")).unwrap();
    fs::write(code.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::write(code.join(".gitignore"), "output/\n").unwrap();
    let protected = [
        code,
        root.join("甲"),
        root.join("乙"),
        root.join("新建/原件.txt"),
    ];
    let before = protected.each_ref().map(|path| evidence(path));
    let host = Desktop::new(root.join("app"));
    let s = host.current().unwrap().session;

    let ticket = host.begin(&s).unwrap();
    assert!(host.selected(&s, ticket.clone(), None).unwrap().is_none());
    assert!(matches!(
        host.selected(&s, ticket, Some(&root.join("甲"))),
        Err(Error::Workspace(WorkspaceError::StaleSession))
    ));
    let c = pick(&host, &s, &root.join("新建"));
    let empty = host.organization_current(&s, &c).unwrap();
    assert!(empty.project_id.is_none());
    assert!(!root.join("新建/.folderweave").exists());
    let created = host
        .organization_save(&s, &c, edit(empty.revision, "新建"), None)
        .unwrap();
    let c = pick(&host, &s, &root.join("代码"));
    let git = host.project_current(&s, &c).unwrap();
    assert_eq!(git.storage, StorageHint::Private);
    let private = host
        .project_save(&s, &c, "代码", git.storage, false)
        .unwrap()
        .project
        .unwrap();
    let a = pick(&host, &s, &root.join("甲"));
    let b = pick(&host, &s, &root.join("乙"));
    host.layout_save(&s, &a, 0, &layout()).unwrap();
    host.save_space(
        &s,
        host.begin(&s).unwrap(),
        Some(&root.join("双根.fwspace")),
        vec![
            RootSelection {
                cursor: a,
                linked_to: Some(1),
            },
            RootSelection {
                cursor: b,
                linked_to: None,
            },
        ],
    )
    .unwrap()
    .unwrap();
    let readonly = host
        .change(|store| store.set_mode(&s, AccessMode::ReadOnly))
        .unwrap()
        .session;
    let c = pick(&host, &readonly, &root.join("甲"));
    assert!(matches!(
        host.project_save(&readonly, &c, "越权", StorageHint::Project, false),
        Err(Error::Project(ProjectError::ReadOnly))
    ));
    drop(host);
    let project_before = evidence(&root.join("新建"));
    let private_before = evidence(&root.join("app/spaces"));
    let test = std::thread::current();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test.name().unwrap(), "--nocapture"])
        .current_dir(root.as_os_str())
        .env(
            REOPEN,
            serde_json::to_string(&[readonly, created.project_id.unwrap(), private.id]).unwrap(),
        )
        .output()
        .unwrap();
    assert!(child.status.success(), "{child:?}");
    assert!(
        String::from_utf8_lossy(&child.stdout).contains("A17_REOPEN_OK"),
        "{child:?}"
    );
    assert_eq!(project_before, evidence(&root.join("新建")));
    assert_eq!(private_before, evidence(&root.join("app/spaces")));
    assert_eq!(before, protected.each_ref().map(|path| evidence(path)));
}

#[cfg(target_os = "macos")]
#[test]
fn denied_selection_does_not_grant_access_or_reuse_its_picker_ticket() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempdir().unwrap();
    let root = temp.path().join("受限");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("资料.txt"), "仅限本轮").unwrap();
    let before = evidence(&root);
    let host = Desktop::new(temp.path().join("app"));
    let s = host.current().unwrap().session;
    let ticket = host.begin(&s).unwrap();
    let saved = root.metadata().unwrap().permissions();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o000)).unwrap();
    let denied = host.selected(&s, ticket.clone(), Some(&root));
    fs::set_permissions(&root, saved).unwrap();
    assert!(
        matches!(denied, Err(Error::Folder(BrowseError::AccessDenied))),
        "{denied:?}"
    );
    assert!(matches!(
        host.selected(&s, ticket, Some(&root)),
        Err(Error::Workspace(WorkspaceError::StaleSession))
    ));
    let cursor = pick(&host, &s, &root);
    assert!(host.project_current(&s, &cursor).unwrap().project.is_none());
    assert_eq!(before, evidence(&root));
    assert!(!temp.path().join("app/spaces").exists());
}
