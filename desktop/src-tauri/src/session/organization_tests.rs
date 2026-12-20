use super::*;
use tempfile::tempdir;
use weave_app::organization::OrganizationEdit;

fn open(host: &Desktop, s: &str, path: &Path) -> Page {
    host.selected(s, host.begin(s).unwrap(), Some(path))
        .unwrap()
        .unwrap()
}

fn edit(revision: &str, root: &str) -> OrganizationEdit {
    serde_json::from_value(serde_json::json!({
        "version":1,"revision":revision,
        "details":{"name":"工作记录","kind":"","number":"","status":"notStarted","stage":null,"stages":[],"fields":[]},
        "parentId":null,"roots":[{"id":null,"cursor":root}],"privateOnly":false
    })).unwrap()
}

#[test]
fn organization_uses_only_live_roots_from_the_calling_window() {
    let app = tempdir().unwrap();
    let primary = tempdir().unwrap();
    let other = tempdir().unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let p = open(&host, &s, primary.path());
    let external = open(&host, &s, other.path());
    let child = host
        .window(&host.detach(&s, &p.cursor, None).unwrap())
        .unwrap();
    let q = child.initial(&s).unwrap().unwrap().page;
    let read = child.organization_current(&s, &q.cursor).unwrap();
    assert!(child
        .organization_save(&s, &q.cursor, edit(&read.revision, &external.cursor), None)
        .is_err());
    assert!(primary.path().read_dir().unwrap().next().is_none());
    let read = host.organization_current(&s, &p.cursor).unwrap();
    let saved = host
        .organization_save(&s, &p.cursor, edit(&read.revision, &external.cursor), None)
        .unwrap();
    assert!(saved.project_id.is_some());
    assert_ne!(read.revision, saved.revision);
    assert_eq!(saved.details.name, "工作记录");
    assert!(matches!(
        child.organization_current(&s, &q.cursor),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    assert!(other.path().read_dir().unwrap().next().is_none());
    drop(child);
    drop(host);
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let p = open(&host, &s, primary.path());
    let reopened = host.organization_current(&s, &p.cursor).unwrap();
    assert_eq!(reopened.project_id, saved.project_id);
    assert_eq!(reopened.roots.len(), 1);
}

#[test]
fn sharing_controls_are_scoped_to_the_owning_window() {
    let app = tempdir().unwrap();
    let root = tempdir().unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let p = open(&host, &s, root.path());
    let child = host
        .window(&host.detach(&s, &p.cursor, None).unwrap())
        .unwrap();
    assert!(child.sharing_status(&s, &p.cursor).is_err());
    assert!(child.sharing_acquire(&s, &p.cursor, "测试").is_err());
    assert!(child.sharing_release(&s, &p.cursor, "1").is_err());
    let local = host.sharing_status(&s, &p.cursor).unwrap();
    assert_eq!(serde_json::to_value(local).unwrap()["state"], "local");
    assert!(root.path().read_dir().unwrap().next().is_none());
}

#[test]
fn project_copies_across_windows_cannot_be_edited_or_used_as_ambiguous_parents() {
    let app = tempdir().unwrap();
    let original = tempdir().unwrap();
    let copied = tempdir().unwrap();
    let other = tempdir().unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let a = open(&host, &s, original.path());
    let project = host
        .project_save(&s, &a.cursor, "原件", StorageHint::Project, false)
        .unwrap()
        .project
        .unwrap();
    let path = copied.path().join(".folderweave");
    std::fs::create_dir(&path).unwrap();
    for file in ["project.json", "project.db"] {
        std::fs::copy(
            original.path().join(".folderweave").join(file),
            path.join(file),
        )
        .unwrap();
    }
    let b = open(&host, &s, other.path());
    let label = host.detach(&s, &b.cursor, None).unwrap();
    let child = host.window(&label).unwrap();
    let copy = open(&child, &s, copied.path());
    let other_cursor = child.initial(&s).unwrap().unwrap().page.cursor.clone();
    let read = child.organization_current(&s, &copy.cursor).unwrap();
    assert!(!read.can_save);
    assert_eq!(read.choices.len(), 1);
    assert!(!host.organization_current(&s, &a.cursor).unwrap().can_save);
    assert!(child
        .organization_save(&s, &copy.cursor, edit(&read.revision, &other_cursor), None)
        .is_err());
    let read = host.organization_current(&s, &b.cursor).unwrap();
    let mut request = edit(&read.revision, &a.cursor);
    request.parent_id = Some(project.id);
    assert!(host
        .organization_save(&s, &b.cursor, request, None)
        .is_err());
    assert!(other.path().read_dir().unwrap().next().is_none());
    host.destroy_window(&label);
    assert!(host.organization_current(&s, &a.cursor).unwrap().can_save);
}
