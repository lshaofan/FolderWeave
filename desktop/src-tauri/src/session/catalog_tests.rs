use super::*;
use std::fs;
use tempfile::tempdir;

#[test]
fn authorized_catalog_keeps_the_record_when_a_file_is_renamed() {
    let app = tempdir().unwrap();
    let dir = tempdir().unwrap();
    let path = dir.path().join("合同.txt");
    fs::write(&path, "合成合同").unwrap();
    let h = Desktop::new(app.path().to_owned());
    let s = h.current().unwrap().session;
    let p = h
        .selected(&s, h.begin(&s).unwrap(), Some(dir.path()))
        .unwrap()
        .unwrap();
    let first = h.catalog(&s, &p.cursor, None).unwrap().unwrap();
    let id = &first.records[0].id;
    let child = h.window(&h.detach(&s, &p.cursor, None).unwrap()).unwrap();
    assert!(child.catalog(&s, &p.cursor, None).is_err());
    assert!(child.cancel_catalog(&s, &p.cursor).is_err());
    let next = dir.path().join("服务合同.txt");
    fs::rename(path, &next).unwrap();
    let second = h.catalog(&s, &p.cursor, None).unwrap().unwrap();
    assert_ne!(second.revision, first.revision);
    assert_eq!(
        second.records.iter().find(|e| &e.id == id).unwrap().path,
        ["服务合同.txt"]
    );
    assert_eq!(fs::read_to_string(next).unwrap(), "合成合同");
    assert_eq!(dir.path().read_dir().unwrap().count(), 1);
    h.cancel_catalog(&s, &p.cursor).unwrap();
    h.close_tab(&s, Some(&p.cursor)).unwrap();
    assert!(h.catalog(&s, &p.cursor, None).is_err());
}

#[test]
fn stale_catalog_cannot_transfer_a_tag_to_a_replacement_or_a_foreign_record() {
    use weave_app::metadata::{MetadataEdit, Scope};
    let app = tempdir().unwrap();
    let dir = tempdir().unwrap();
    let path = dir.path().join("原稿.txt");
    fs::write(&path, "初稿").unwrap();
    let h = Desktop::new(app.path().to_owned());
    let s = h.current().unwrap().session;
    let p = h
        .selected(&s, h.begin(&s).unwrap(), Some(dir.path()))
        .unwrap()
        .unwrap();
    let c = &p.cursor;
    assert!(h.metadata(&s, c, Scope::Project).unwrap().data.is_none());
    h.project_save(&s, c, "合同", StorageHint::Project, false)
        .unwrap();
    let first = h.catalog(&s, c, None).unwrap().unwrap();
    let current = h.metadata(&s, c, Scope::Project).unwrap().data.unwrap();
    let request = |revision: &str, action: serde_json::Value| -> MetadataEdit {
        serde_json::from_value(serde_json::json!({"version":1,"scope":"project","revision":revision,"confirmed":false,"action":action})).unwrap()
    };
    let tag = request(
        &current.revision,
        serde_json::json!({"op":"createTag","name":"签署","icon":"flag","color":"#445566","parentId":null}),
    );
    let saved = h
        .apply_metadata(&s, c, &first.revision, tag)
        .unwrap()
        .data
        .unwrap();
    let attach = |record: &str| {
        request(
            &saved.revision,
            serde_json::json!({"op":"tag","recordIds":[record],"tagIds":[saved.tags[0].id],"remove":false}),
        )
    };
    assert!(h
        .apply_metadata(&s, c, &first.revision, attach(&Uuid::new_v4().to_string()))
        .is_err());
    fs::rename(&path, dir.path().join("原件.txt")).unwrap();
    fs::write(&path, "外部替换").unwrap();
    assert!(h
        .apply_metadata(&s, c, &first.revision, attach(&first.records[0].id))
        .is_err());
    let now = h.metadata(&s, c, Scope::Project).unwrap().data.unwrap();
    assert_eq!(now.tags[0].count, 0);
    assert_eq!(fs::read_to_string(path).unwrap(), "外部替换");
}

#[test]
fn overview_thumbnails_require_current_visible_images_in_the_originating_tab() {
    let app = tempdir().unwrap();
    let root = tempdir().unwrap();
    let icon = include_bytes!("../../icons/32x32.png");
    for (name, bytes) in [
        ("样例.png", icon.as_slice()),
        ("改名.png", b"not an image".as_slice()),
    ] {
        let path = root.path().join(name);
        let write = || fs::write(&path, bytes).unwrap();
        #[cfg(target_os = "macos")]
        weave_app::browser::catalog::test_fs_events::after_create_write(&path, write);
        #[cfg(not(target_os = "macos"))]
        write();
    }
    let host = Desktop::new(app.path().to_owned());
    let s = host.current().unwrap().session;
    let page = host
        .selected(&s, host.begin(&s).unwrap(), Some(root.path()))
        .unwrap()
        .unwrap();
    let cursor = &page.cursor;
    let catalog = host.catalog(&s, cursor, None).unwrap().unwrap();
    let id = |name: &str| {
        catalog
            .records
            .iter()
            .find(|e| e.path[0] == name)
            .unwrap()
            .id
            .as_str()
    };
    assert!(host.thumbnail(&s, cursor, id("样例.png"), "0").is_err());
    assert!(host
        .thumbnail(&s, cursor, id("改名.png"), &catalog.revision)
        .unwrap()
        .is_none());
    assert!(host
        .thumbnail(&s, cursor, id("样例.png"), &catalog.revision)
        .unwrap()
        .unwrap()
        .starts_with("data:image/png;base64,"));
    host.cancel_catalog(&s, cursor).unwrap();
    assert!(host
        .thumbnail(&s, cursor, id("样例.png"), &catalog.revision)
        .is_err());
    assert_eq!(fs::read(root.path().join("样例.png")).unwrap(), icon);
}

#[test]
fn search_locates_the_page_containing_a_match_and_refuses_disappeared_files() {
    let app = tempdir().unwrap();
    let dir = tempdir().unwrap();
    for i in 0..108 {
        fs::write(dir.path().join(format!("file{i:03}.txt")), "data").unwrap();
    }
    let host = Desktop::new(app.path().to_owned());
    let s = host.current().unwrap().session;
    let first = host
        .selected(&s, host.begin(&s).unwrap(), Some(dir.path()))
        .unwrap()
        .unwrap();
    let name = (0..108)
        .map(|i| format!("file{i:03}.txt"))
        .find(|name| !first.entries.iter().any(|e| e.name == *name))
        .unwrap();
    let next = host.restore(&s, &first.cursor, &[], Some(&name)).unwrap();
    assert!(next.entries.iter().any(|e| e.name == name));
    fs::remove_file(dir.path().join(&name)).unwrap();
    assert!(host.restore(&s, &next.cursor, &[], Some(&name)).is_err());
}
