use super::*;
use serde_json::{json, Value};
use std::fs;
use tempfile::{tempdir, TempDir};
use weave_app::metadata::Scope;

struct Example {
    _home: TempDir,
    dir: TempDir,
    host: Desktop,
    s: String,
    p: Page,
}

impl Example {
    fn new() -> Self {
        let home = tempdir().unwrap();
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("合同.txt"), "初稿").unwrap();
        fs::write(dir.path().join("参照.txt"), "初稿").unwrap();
        let host = Desktop::new(home.path().into());
        let s = host.current().unwrap().session;
        let p = host
            .selected(&s, host.begin(&s).unwrap(), Some(dir.path()))
            .unwrap()
            .unwrap();
        host.project_save(&s, &p.cursor, "资料", StorageHint::Project, false)
            .unwrap();
        Self {
            _home: home,
            dir,
            host,
            s,
            p,
        }
    }

    fn review(&self) -> Value {
        serde_json::to_value(self.host.file_review(&self.s, &self.p.cursor).unwrap()).unwrap()
    }
    fn tag(&self, id: &str) {
        let h = &self.host;
        let s = &self.s;
        let c = &self.p.cursor;
        let first = h.catalog(s, c, None).unwrap().unwrap();
        let update = |revision: &str, action: Value| {
            h.apply_metadata(s,c,&first.revision,
          serde_json::from_value(json!({"version":1,"scope":"project","revision":revision,"confirmed":false,"action":action})).unwrap()).unwrap().data.unwrap()
        };
        let current = h.metadata(s, c, Scope::Project).unwrap().data.unwrap();
        let t = update(
            &current.revision,
            json!({"op":"createTag","name":"已签署","icon":"flag","color":"#445566","parentId":null}),
        );
        update(
            &t.revision,
            json!({"op":"tag","recordIds":[id],"tagIds":[t.tags[0].id],"remove":false}),
        );
    }
}
fn item<'a>(view: &'a Value, name: &str, available: bool) -> &'a str {
    view["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["path"] == json!([name]) && e["available"] == available)
        .unwrap()["id"]
        .as_str()
        .unwrap()
}

#[test]
fn file_review_requires_a_current_local_tab_and_comparison_preserves_both_ids() {
    let f = Example::new();
    let h = &f.host;
    let s = &f.s;
    let c = &f.p.cursor;
    let child = h.window(&h.detach(s, c, None).unwrap()).unwrap();
    assert!(child.file_review(s, c).is_err());
    let v = f.review();
    let source = item(&v, "合同.txt", true);
    let target = item(&v, "参照.txt", true);
    assert_ne!(source, target);
    let rev = v["revision"].as_str().unwrap();
    let fixture: Value =
        serde_json::from_str(include_str!("../../../../tests/file-review-v1.json")).unwrap();
    assert_eq!(v["version"], fixture["view"]["version"]);
    let equal = h.file_compare(s, c, rev, source, target).unwrap();
    assert_eq!(serde_json::to_value(equal).unwrap(), fixture["comparison"]);
    assert!(h.file_reconnect(s, c, rev, source, target).is_err());
    assert!(h.file_compare(s, c, rev, source, "../参照.txt").is_err());
    assert_eq!(f.review()["items"], v["items"]);
    fs::rename(f.dir.path().join("参照.txt"), f.dir.path().join("另存.txt")).unwrap();
    assert!(h.file_compare(s, c, rev, source, target).is_err());
    let changed = f.review();
    assert_eq!(item(&changed, "另存.txt", true), target);
    assert!(changed["history"]
        .as_array()
        .unwrap()
        .iter()
        .any(|record| record["kind"] == "renamed"
            && record["from"] == json!(["参照.txt"])
            && record["to"] == json!(["另存.txt"])));
    h.close_tab(s, Some(c)).unwrap();
    assert!(h.file_review(s, c).is_err());
}

#[test]
fn file_reconnect_requires_confirmation_and_rejects_stale_or_foreign_choices() {
    let f = Example::new();
    let h = &f.host;
    let s = &f.s;
    let c = &f.p.cursor;
    let old = f.review();
    let source = item(&old, "合同.txt", true);
    f.tag(source);
    let parked = tempdir().unwrap();
    let name = f.dir.path().join("合同.txt");
    fs::rename(&name, parked.path().join("保留原件")).unwrap();
    fs::write(&name, "另存").unwrap();
    let v = f.review();
    let target = item(&v, "合同.txt", true);
    assert_ne!(source, target);
    assert_eq!(source, item(&v, "合同.txt", false));
    let rev = v["revision"].as_str().unwrap();
    let assignments = || {
        serde_json::to_value(h.metadata(s, c, Scope::Project).unwrap().data.unwrap()).unwrap()
            ["assignments"]
            .clone()
    };
    assert!(!assignments()
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["recordId"] == target));
    let other = h.window(&h.detach(s, c, None).unwrap()).unwrap();
    let q = other.initial(s).unwrap().unwrap().page;
    let second = other.file_review(s, &q.cursor).unwrap();
    assert!(other.file_reconnect(s, c, rev, source, target).is_err());
    assert!(h.file_reconnect(s, c, "old", source, target).is_err());
    h.file_reconnect(s, c, rev, source, target).unwrap();
    assert!(other
        .file_reconnect(s, &q.cursor, &second.revision, source, target)
        .is_err());
    assert!(h.file_reconnect(s, c, rev, source, target).is_err());
    let now = f.review();
    let current = item(&now, "合同.txt", true);
    assert!(assignments()
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["recordId"] == current));
    assert!(now["history"]
        .as_array()
        .unwrap()
        .iter()
        .any(|record| record["kind"] == "reconnected"));
    assert_eq!(fs::read_to_string(&name).unwrap(), "另存");
    assert_eq!(
        fs::read_to_string(parked.path().join("保留原件")).unwrap(),
        "初稿"
    );
}

#[test]
fn review_receipts_do_not_move_between_authorized_windows_or_copies() {
    use weave_app::first_save::IdentityAction;
    let f = Example::new();
    let h = &f.host;
    let s = &f.s;
    let c = &f.p.cursor;
    let other = h.window(&h.detach(s, c, None).unwrap()).unwrap();
    let q = other.initial(s).unwrap().unwrap().page;
    let v = f.review();
    let source = item(&v, "合同.txt", true);
    let target = item(&v, "参照.txt", true);
    let rev = v["revision"].as_str().unwrap();
    let own = other.file_review(s, &q.cursor).unwrap();
    assert_ne!(own.revision, rev);
    assert!(other
        .file_compare(s, &q.cursor, rev, source, target)
        .is_err());
    other
        .file_compare(s, &q.cursor, &own.revision, source, target)
        .unwrap();

    let copied = tempdir().unwrap();
    fs::create_dir(copied.path().join(".folderweave")).unwrap();
    for file in [
        ".folderweave/project.db",
        ".folderweave/project.json",
        "合同.txt",
        "参照.txt",
    ] {
        fs::copy(f.dir.path().join(file), copied.path().join(file)).unwrap();
    }
    let pending = h
        .selected(s, h.begin(s).unwrap(), Some(copied.path()))
        .unwrap()
        .unwrap();
    assert!(h.file_review(s, &pending.cursor).is_err());
    let plan = h.identity_preview(s, &pending.cursor).unwrap();
    let readonly = h
        .identity_apply(s, &pending.cursor, &plan.token, IdentityAction::ReadOnly)
        .unwrap();
    assert!(h.file_review(s, &readonly.cursor).is_err());
    assert!(h
        .file_compare(s, &readonly.cursor, rev, source, target)
        .is_err());
    assert!(h
        .file_reconnect(s, &readonly.cursor, rev, source, target)
        .is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn review_reconnects_a_fork_only_after_confirmation_and_keeps_the_parent_untouched() {
    let f = Example::new();
    let h = &f.host;
    let s = &f.s;
    let c = &f.p.cursor;
    let original = f.review();
    let old_id = item(&original, "合同.txt", true);
    f.tag(old_id);
    let db = f.dir.path().join(".folderweave/project.db");
    let image = fs::read(&db).unwrap();
    let duplicate = tempdir().unwrap();
    fs::create_dir(duplicate.path().join(".folderweave")).unwrap();
    for file in [
        ".folderweave/project.db",
        ".folderweave/project.json",
        "合同.txt",
        "参照.txt",
    ] {
        fs::copy(f.dir.path().join(file), duplicate.path().join(file)).unwrap();
    }
    let pending = h
        .selected(s, h.begin(s).unwrap(), Some(duplicate.path()))
        .unwrap()
        .unwrap();
    let preview = h.identity_preview(s, &pending.cursor).unwrap();
    let fork = h
        .identity_apply(
            s,
            &pending.cursor,
            &preview.token,
            weave_app::first_save::IdentityAction::Fork,
        )
        .unwrap();
    let view = h.file_review(s, &fork.cursor).unwrap();
    let disconnected = view
        .items
        .iter()
        .find(|r| r.id == old_id && r.state == "disconnected")
        .unwrap();
    let replacement = view
        .items
        .iter()
        .find(|r| r.path == ["合同.txt"] && r.available)
        .unwrap();
    assert_ne!(old_id, replacement.id);
    h.file_reconnect(
        s,
        &fork.cursor,
        &view.revision,
        &disconnected.id,
        &replacement.id,
    )
    .unwrap();
    let fresh = serde_json::to_value(h.file_review(s, &fork.cursor).unwrap()).unwrap();
    assert_eq!(item(&fresh, "合同.txt", true), old_id);
    assert_eq!(fs::read(&db).unwrap(), image);
    assert_eq!(item(&f.review(), "合同.txt", true), old_id);
    assert_eq!(
        h.metadata(s, c, Scope::Project).unwrap().data.unwrap().tags[0].count,
        1
    );
    h.close_tab(s, Some(&fork.cursor)).unwrap();
    let p = h
        .selected(s, h.begin(s).unwrap(), Some(duplicate.path()))
        .unwrap()
        .unwrap();
    assert_eq!(
        h.metadata(s, &p.cursor, Scope::Project)
            .unwrap()
            .data
            .unwrap()
            .tags[0]
            .count,
        1
    );
    let reopened = serde_json::to_value(h.file_review(s, &p.cursor).unwrap()).unwrap();
    assert_eq!(item(&reopened, "合同.txt", true), old_id);
}

#[test]
fn review_comparison_releases_windows_during_read_and_rejects_a_closed_tab() {
    let f = Example::new();
    let h = &f.host;
    let s = &f.s;
    let c = &f.p.cursor;
    let other = h.window(&h.detach(s, c, None).unwrap()).unwrap();
    let v = f.review();
    let a = item(&v, "合同.txt", true);
    let b = item(&v, "参照.txt", true);
    let result = h.compare_with(s, c, v["revision"].as_str().unwrap(), a, b, || {
        assert!(h.inner.try_lock().is_ok(), "比较原件时仍持有全局会话锁");
        other.tasks_list(s, None).unwrap();
        h.close_tab(s, Some(c)).unwrap();
    });
    assert!(result.is_err());
}

fn resize_fixture(path: &std::path::Path, size: u64) {
    let resize = || {
        fs::OpenOptions::new()
            .write(true)
            .open(path)
            .unwrap()
            .set_len(size)
            .unwrap()
    };
    #[cfg(target_os = "macos")]
    weave_app::browser::catalog::test_fs_events::after_write(path, resize);
    #[cfg(not(target_os = "macos"))]
    resize();
}

#[test]
fn review_comparison_stops_before_open_and_during_block_reads() {
    for stop in [1, 7] {
        let f = Example::new();
        let h = &f.host;
        let s = &f.s;
        let c = &f.p.cursor;
        // 首次检查就撤权时，不能打开原件再报长度超限。
        let size = if stop == 1 {
            64 * 1024 * 1024 + 1
        } else {
            128 * 1024
        };
        for name in ["合同.txt", "参照.txt"] {
            resize_fixture(&f.dir.path().join(name), size);
        }
        let v = f.review();
        let checks = std::cell::Cell::new(0);
        let result = h.compare_with(
            s,
            c,
            v["revision"].as_str().unwrap(),
            item(&v, "合同.txt", true),
            item(&v, "参照.txt", true),
            || {
                assert!(h.inner.try_lock().is_ok());
                checks.set(checks.get() + 1);
                if checks.get() == stop {
                    h.close_tab(s, Some(c)).unwrap();
                }
            },
        );
        assert_eq!(checks.get(), stop);
        assert!(matches!(
            result,
            Err(Error::Project(ProjectError::IdentityChanged))
        ));
    }
}

#[test]
fn review_comparison_checks_new_parent_evidence_after_directory_replacement() {
    let f = Example::new();
    let parked = tempdir().unwrap();
    let dir = f.dir.path().join("目录");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("旧稿"), "旧").unwrap();
    f.review();
    fs::rename(&dir, parked.path().join("原目录")).unwrap();
    fs::create_dir(&dir).unwrap();
    for name in ["甲", "乙"] {
        fs::write(dir.join(name), "新").unwrap();
    }
    let v = f.review();
    let id = |name: &str| {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["path"] == json!(["目录", name]) && r["available"] == true)
            .unwrap()["id"]
            .as_str()
            .unwrap()
    };
    let result = f
        .host
        .file_compare(
            &f.s,
            &f.p.cursor,
            v["revision"].as_str().unwrap(),
            id("甲"),
            id("乙"),
        )
        .unwrap();
    assert_eq!(serde_json::to_value(result).unwrap()["sameContent"], true);
}

#[test]
fn review_conflicting_space_values_report_a_distinct_error_without_private_details() {
    let error = Error::from(ProjectError::ReconnectConflict);
    assert_eq!(
        serde_json::to_value(error).unwrap(),
        json!({"code":"RECONNECT_CONFLICT"})
    );
}

#[test]
fn review_rescans_a_late_notification_before_consuming_the_action_once() {
    let f = Example::new();
    let c = &f.p.cursor;
    let scans = std::cell::Cell::new(0);
    let actions = std::cell::Cell::new(0);
    let view = f
        .host
        .review_snapshot_after_scan(
            &f.s,
            c,
            || {
                scans.set(scans.get() + 1);
                if scans.get() == 1 {
                    fs::write(f.dir.path().join("迟到.txt"), "合成").unwrap();
                    let mut inner = f.host.lock().unwrap();
                    assert!(inner
                        .tab(&f.host.label, c)
                        .unwrap()
                        .catalog
                        .wait_for_change(std::time::Duration::from_secs(5)));
                }
            },
            |inner, browser, _| {
                actions.set(actions.get() + 1);
                Ok(inner.store()?.file_review(&f.s, browser, c)?)
            },
        )
        .unwrap();
    assert!(scans.get() >= 2);
    assert_eq!(actions.get(), 1);
    assert!(view.items.iter().any(|r| r.path == ["迟到.txt"]));
}

#[test]
fn review_comparison_stops_at_a_new_clean_catalog_revision() {
    let f = Example::new();
    let h = &f.host;
    let s = &f.s;
    let c = &f.p.cursor;
    for name in ["合同.txt", "参照.txt"] {
        resize_fixture(&f.dir.path().join(name), 128 * 1024);
    }
    let v = f.review();
    let checks = std::cell::Cell::new(0);
    let result = h.compare_with(
        s,
        c,
        v["revision"].as_str().unwrap(),
        item(&v, "合同.txt", true),
        item(&v, "参照.txt", true),
        || {
            checks.set(checks.get() + 1);
            if checks.get() == 7 {
                let before = h
                    .lock()
                    .unwrap()
                    .tab(&h.label, c)
                    .unwrap()
                    .catalog_revision
                    .clone();
                fs::write(f.dir.path().join("新文件"), "改变目录修订").unwrap();
                assert!(h
                    .lock()
                    .unwrap()
                    .tab(&h.label, c)
                    .unwrap()
                    .catalog
                    .wait_for_change(std::time::Duration::from_secs(5)));
                f.review();
                let mut inner = h.lock().unwrap();
                let tab = inner.tab(&h.label, c).unwrap();
                assert_ne!(before, tab.catalog_revision);
                assert!(!tab.catalog.dirty());
            }
        },
    );
    assert!(result.is_err());
    assert_eq!(checks.get(), 7);
}

#[test]
fn review_space_conflict_drops_stale_fields_without_blocking_other_search_roots() {
    let f = Example::new();
    let initial = f.review();
    let source = item(&initial, "合同.txt", true);
    f.tag(source);
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().to_owned());
    let s = &h.current().unwrap().session;
    let open = |path: &Path| {
        h.selected(s, h.begin(s).unwrap(), Some(path))
            .unwrap()
            .unwrap()
    };
    let c = &open(f.dir.path()).cursor;
    let alt = tempdir().unwrap();
    fs::write(alt.path().join("其他目录证明.txt"), "合成").unwrap();
    open(alt.path());
    let catalog = h.catalog(s, c, None).unwrap().unwrap();
    let edit = |action: Value| {
        let revision = h
            .metadata(s, c, Scope::Space)
            .unwrap()
            .data
            .unwrap()
            .revision;
        h.apply_metadata(s,c,&catalog.revision,serde_json::from_value(json!({"version":1,"scope":"space","confirmed":true,"revision":revision,"action":action})).unwrap()).unwrap().data.unwrap()
    };
    let field = edit(json!({"op":"createField","name":"备注","kind":"multiline","options":[]}))
        .fields[0]
        .id
        .clone();
    for record in &catalog.records {
        edit(
            json!({"op":"assign","recordIds":[&record.id],"values":{(&field):[format!("原有备注{}", record.path[0])]}}),
        );
    }
    assert_eq!(h.search_read(s, "1", "原有备注").unwrap().total, 2);
    let parked = tempdir().unwrap();
    fs::rename(f.dir.path().join("合同.txt"), parked.path().join("原件")).unwrap();
    let next = f.review();
    f.host
        .file_reconnect(
            &f.s,
            &f.p.cursor,
            next["revision"].as_str().unwrap(),
            source,
            item(&next, "参照.txt", true),
        )
        .unwrap();
    h.file_review(s, c).unwrap();
    assert!(matches!(
        h.metadata(s, c, Scope::Space),
        Err(Error::Project(ProjectError::ReconnectConflict))
    ));
    assert_eq!(h.search_read(s, "2", "其他目录证明").unwrap().total, 1);
    assert_eq!(h.search_read(s, "3", "原有备注").unwrap().total, 0);
    assert_eq!(h.search_read(s, "4", "已签署").unwrap().total, 1);
    assert_eq!(h.search_read(s, "5", "参照.txt").unwrap().total, 1);
}

#[test]
fn review_comparison_checks_shared_revision_when_another_window_publishes_first() {
    let f = Example::new();
    let h = &f.host;
    let s = &f.s;
    let c = &f.p.cursor;
    let other = h.window(&h.detach(s, c, None).unwrap()).unwrap();
    let second = other.initial(s).unwrap().unwrap().page.cursor.clone();
    let v = f.review();
    let checks = std::cell::Cell::new(0);
    let result = h.compare_with(
        s,
        c,
        v["revision"].as_str().unwrap(),
        item(&v, "合同.txt", true),
        item(&v, "参照.txt", true),
        || {
            checks.set(checks.get() + 1);
            if checks.get() == 5 {
                fs::write(f.dir.path().join("其他窗口发布"), "修改").unwrap();
                assert!(h
                    .lock()
                    .unwrap()
                    .tab(&h.label, c)
                    .unwrap()
                    .catalog
                    .wait_for_change(std::time::Duration::from_secs(5)));
                other.file_review(s, &second).unwrap();
                let mut inner = h.lock().unwrap();
                // 借用同根新监听模拟发起方尚未收到系统通知，保留发起方自己的旧修订。
                let peer = inner.tab(&other.label, &second).unwrap();
                let watcher = std::mem::take(&mut peer.catalog);
                let latest = peer.catalog_revision.clone();
                let own = inner.tab(&h.label, c).unwrap();
                assert_ne!(own.catalog_revision, latest);
                assert!(!watcher.dirty());
                own.catalog = watcher;
            }
        },
    );
    assert!(result.is_err());
    assert_eq!(checks.get(), 5);
}
