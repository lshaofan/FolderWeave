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
    assert!(peer
        .rename_execute(s, &peer_page.cursor, &preview.token, true)
        .is_err());
    assert!(h.rename_execute(s, c, &preview.token, false).is_err());
    assert!(!f.root.path().join("终稿.txt").exists());
    let data = serde_json::to_value(&preview).unwrap();
    assert_eq!(data["executionSupported"], false);
    assert_eq!(data["impact"]["versionGroups"], 0);
    assert!(h.rename_execute(s, c, &preview.token, true).is_err());
    assert!(h.rename_history(s, c).unwrap().operations.is_empty());
    assert!(!f.root.path().join("终稿.txt").exists());
    assert_eq!(
        fs::read_to_string(f.root.path().join("方案-v1.txt")).unwrap(),
        "初稿"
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
    assert!(h.rename_execute(s, c, &plan.token, true).is_err());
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
