use std::fs;
use tempfile::tempdir;
use weave_app::browser::Browser;

#[test]
fn incomplete_first_save_is_not_browsable() {
    let root = tempdir().unwrap();
    let pending = root
        .path()
        .join(".folderweave-init-9084ab37-4788-421a-9dc1-79fd180d4c21");
    fs::create_dir(&pending).unwrap();
    fs::create_dir(root.path().join(".folderweave-init-notes")).unwrap();
    let (_, page) = Browser::open(root.path()).unwrap();
    assert_eq!(page.entries.len(), 1);
    assert_eq!(page.entries[0].name, ".folderweave-init-notes");
    assert!(Browser::open(&pending).is_err());
}
