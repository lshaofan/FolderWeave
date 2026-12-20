use super::*;
use serde_json::{json, Value};
use tempfile::tempdir;
use weave_app::overview::{Overview, OverviewMode};

fn open(host: &Desktop, s: &str, path: &Path) -> String {
    host.selected(s, host.begin(s).unwrap(), Some(path))
        .unwrap()
        .unwrap()
        .cursor
        .clone()
}

fn update(
    host: &Desktop,
    s: &str,
    cursor: &str,
    view: &Overview,
    mut edit: Value,
) -> Result<Overview> {
    edit["revision"] = json!(view.revision);
    edit["version"] = json!(1);
    host.overview_update(s, cursor, serde_json::from_value(edit).unwrap())
}

#[test]
fn overview_preferences_survive_restart_without_initializing_a_project() {
    let app = tempdir().unwrap();
    let first = tempdir().unwrap();
    let other = tempdir().unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let cursor = open(&host, &s, first.path());
    let initial = host.overview_current(&s, &cursor).unwrap();
    assert_eq!(initial.default_view, OverviewMode::MindMap);
    assert_eq!(initial.remembered, None);
    assert!(!initial.can_create);
    let future = serde_json::from_value(json!({
        "version":2,"revision":initial.revision,"kind":"select","view":"list"
    }))
    .unwrap();
    assert!(matches!(
        host.overview_update(&s, &cursor, future),
        Err(Error::Project(ProjectError::NewerFormat))
    ));
    let selected = update(
        &host,
        &s,
        &cursor,
        &initial,
        json!({"kind":"select","view":"tree"}),
    )
    .unwrap();
    assert_eq!(selected.remembered, Some(OverviewMode::Tree));
    assert!(update(&host, &s, &cursor, &initial, json!({"kind":"reset"})).is_err());
    let changed = update(
        &host,
        &s,
        &cursor,
        &selected,
        json!({"kind":"default","view":"timeline"}),
    )
    .unwrap();
    assert_eq!(changed.remembered, Some(OverviewMode::Tree));
    let second = open(&host, &s, other.path());
    let inherited = host.overview_current(&s, &second).unwrap();
    assert_eq!(inherited.default_view, OverviewMode::Timeline);
    assert_eq!(inherited.remembered, None);
    drop(host);
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let cursor = open(&host, &s, first.path());
    let restored = host.overview_current(&s, &cursor).unwrap();
    assert_eq!(restored.remembered, Some(OverviewMode::Tree));
    let reset = update(&host, &s, &cursor, &restored, json!({"kind":"reset"})).unwrap();
    assert_eq!(reset.remembered, None);
    assert_eq!(reset.default_view, OverviewMode::Timeline);
    let next = host
        .change(|store| store.create(&s, "另一空间"))
        .unwrap()
        .session;
    let cursor = open(&host, &next, first.path());
    assert_eq!(
        host.overview_current(&next, &cursor).unwrap().default_view,
        OverviewMode::MindMap
    );
    assert_eq!(first.path().read_dir().unwrap().count(), 0);
    assert_eq!(other.path().read_dir().unwrap().count(), 0);
}

#[test]
fn overview_canvases_have_independent_ids_and_survive_other_project_edits() {
    use weave_app::metadata::Scope;
    let app = tempdir().unwrap();
    let root = tempdir().unwrap();
    let path = root.path().join("草图.txt");
    std::fs::write(&path, "原件").unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let c = open(&host, &s, root.path());
    let empty = host.overview_current(&s, &c).unwrap();
    assert!(host
        .overview_create(&s, &c, &empty.revision, "草图", None)
        .is_err());
    assert!(!root.path().join(".folderweave").exists());
    let project = host
        .project_save(&s, &c, "主题", StorageHint::Project, false)
        .unwrap()
        .project
        .unwrap();
    let before = host.overview_current(&s, &c).unwrap();
    assert_eq!(before.project_id.as_ref(), Some(&project.id));
    assert!(before.can_create);
    let first = host
        .overview_create(&s, &c, &before.revision, " 草图 ", None)
        .unwrap();
    assert_eq!(first.canvases[0].name, "草图");
    assert!(host
        .overview_create(&s, &c, &before.revision, "重放", None)
        .is_err());
    let org = host.organization_current(&s, &c).unwrap();
    let edit = serde_json::from_value(json!({
        "version":1,"revision":org.revision,
        "details":{"name":"项目更名","kind":"","number":"","status":"notStarted","stage":null,"stages":[],"fields":[]},
        "parentId":null,"roots":[],"privateOnly":false
    })).unwrap();
    host.organization_save(&s, &c, edit, None).unwrap();
    let catalog = host.catalog(&s, &c, None).unwrap().unwrap();
    let meta = host.metadata(&s, &c, Scope::Project).unwrap().data.unwrap();
    let tag = serde_json::from_value(json!({"version":1,"scope":"project","revision":meta.revision,
        "confirmed":false,"action":{"op":"createTag","name":"已审","icon":"flag","color":"#445566","parentId":null}})).unwrap();
    host.apply_metadata(&s, &c, &catalog.revision, tag).unwrap();
    let now = host.overview_current(&s, &c).unwrap();
    assert_eq!(now.canvases, first.canvases);
    let second = host
        .overview_create(&s, &c, &now.revision, "草图", None)
        .unwrap();
    assert_eq!(second.canvases.len(), 2);
    assert_ne!(second.canvases[0].id, second.canvases[1].id);
    assert_eq!(second.canvases[0], first.canvases[0]);
    update(
        &host,
        &s,
        &c,
        &second,
        json!({"kind":"canvas","id":first.canvases[0].id}),
    )
    .unwrap();
    drop(host);
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let c = open(&host, &s, root.path());
    let reopened = host.overview_current(&s, &c).unwrap();
    assert_eq!(reopened.canvases, second.canvases);
    assert_eq!(reopened.canvas_id.as_ref(), Some(&first.canvases[0].id));
    assert_eq!(
        host.organization_current(&s, &c).unwrap().details.name,
        "项目更名"
    );
    assert_eq!(
        host.metadata(&s, &c, Scope::Project)
            .unwrap()
            .data
            .unwrap()
            .tags[0]
            .name,
        "已审"
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "原件");
}

#[test]
fn overview_private_canvas_is_guarded_by_session_mode_and_owning_tab() {
    use weave_app::workspace::AccessMode;
    let app = tempdir().unwrap();
    let root = tempdir().unwrap();
    std::fs::create_dir(root.path().join(".git")).unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let c = open(&host, &s, root.path());
    host.project_save(&s, &c, "开发资料", StorageHint::Private, false)
        .unwrap();
    let view = host.overview_current(&s, &c).unwrap();
    for name in ["", " ", "换\n行", &"字".repeat(81)] {
        assert!(matches!(
            host.overview_create(&s, &c, &view.revision, name, None),
            Err(Error::Project(ProjectError::InvalidName))
        ));
    }
    assert!(update(
        &host,
        &s,
        &c,
        &view,
        json!({"kind":"canvas","id":Uuid::new_v4()})
    )
    .is_err());
    assert!(host
        .overview_create(&s, &c, &view.revision, "伪造代次", Some("1"))
        .is_err());
    let child = host.window(&host.detach(&s, &c, None).unwrap()).unwrap();
    let other = child.initial(&s).unwrap().unwrap().page;
    assert!(child
        .overview_create(&s, &c, &view.revision, "跨窗", None)
        .is_err());
    let saved = host
        .overview_create(&s, &c, &view.revision, "计划", None)
        .unwrap();
    assert!(matches!(
        child.overview_current(&s, &other.cursor),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    host.close_tab(&s, Some(&c)).unwrap();
    assert!(host
        .overview_create(&s, &c, &saved.revision, "失效", None)
        .is_err());
    assert!(update(&host, &s, &c, &saved, json!({"kind":"reset"})).is_err());
    let ro = host
        .change(|store| store.set_mode(&s, AccessMode::ReadOnly))
        .unwrap()
        .session;
    let c = open(&host, &ro, root.path());
    assert!(host.overview_current(&s, &c).is_err());
    let now = host.overview_current(&ro, &c).unwrap();
    assert_eq!(now.canvases, saved.canvases);
    assert!(!now.can_create);
    assert!(matches!(
        host.overview_create(&ro, &c, &now.revision, "只读", None),
        Err(Error::Project(ProjectError::ReadOnly))
    ));
    let reset = update(&host, &ro, &c, &now, json!({"kind":"reset"})).unwrap();
    assert_eq!(reset.canvases, saved.canvases);
    assert_eq!(root.path().read_dir().unwrap().count(), 1);
    assert_eq!(root.path().join(".git").read_dir().unwrap().count(), 0);
}

#[test]
fn overview_duplicate_and_unsupported_projects_are_never_rewritten() {
    use std::fs;
    let app = tempdir().unwrap();
    let root = tempdir().unwrap();
    let copy = tempdir().unwrap();
    let host = Desktop::new(app.path().into());
    let s = host.current().unwrap().session;
    let c = open(&host, &s, root.path());
    host.project_save(&s, &c, "资料", StorageHint::Project, false)
        .unwrap();
    let before = host.overview_current(&s, &c).unwrap();
    let folder = root.path().join(".folderweave");
    let db = fs::read(folder.join("project.db")).unwrap();
    // 合法目录名即使无法生成可用的关联标签，也必须参与副本判断。
    let copy_path = copy.path().join("　");
    fs::create_dir(&copy_path).unwrap();
    let other = copy_path.join(".folderweave");
    fs::create_dir(&other).unwrap();
    for name in ["project.json", "project.db"] {
        fs::copy(folder.join(name), other.join(name)).unwrap();
    }
    let child = host.window(&host.detach(&s, &c, None).unwrap()).unwrap();
    let b = open(&child, &s, &copy_path);
    assert!(!host.overview_current(&s, &c).unwrap().can_create);
    assert!(!child.overview_current(&s, &b).unwrap().can_create);
    assert!(host
        .overview_create(&s, &c, &before.revision, "副本", None)
        .is_err());
    child.close_tab(&s, Some(&b)).unwrap();
    host.destroy_window(&child.label);
    let local = open(&host, &s, &copy_path);
    assert!(!host.overview_current(&s, &local).unwrap().can_create);
    assert!(!host.overview_current(&s, &c).unwrap().can_create);
    assert!(host
        .overview_create(&s, &c, &before.revision, "重复", None)
        .is_err());
    // 全局规则变动会使同窗副本变旧，但该目录仍然处于授权状态。
    let revision = host.ignore_current(&s, &c).unwrap().revision;
    let edit = serde_json::from_value(json!({
        "version":1,"scope":"global","revision":revision,
        "rules":[{"kind":"extension","value":"tmp"}],"followGit":true,"allowFile":false
    }))
    .unwrap();
    let c = host.ignore_save(&s, &c, edit).unwrap().cursor.clone();
    let guarded = host.overview_current(&s, &c).unwrap();
    assert!(!guarded.can_create);
    let org = host.organization_current(&s, &c).unwrap();
    assert!(!org.can_save);
    let edit = serde_json::from_value(json!({
        "version":1,"revision":org.revision,
        "details":{"name":"不能改名","kind":"","number":"","status":"notStarted","stage":null,"stages":[],"fields":[]},
        "parentId":null,"roots":[],"privateOnly":false
    })).unwrap();
    assert!(matches!(
        host.organization_save(&s, &c, edit, None),
        Err(Error::Project(ProjectError::ReadOnly))
    ));
    assert!(host
        .overview_create(&s, &c, &guarded.revision, "仍有副本", None)
        .is_err());
    host.close_tab(&s, Some(&local)).unwrap();
    assert!(host.overview_current(&s, &c).unwrap().can_create);
    for version in [0, 2] {
        let invalid = json!({"id":before.project_id,"formatVersion":version}).to_string();
        fs::write(folder.join("project.json"), &invalid).unwrap();
        assert!(host.overview_current(&s, &c).is_err());
        assert!(host
            .overview_create(&s, &c, &before.revision, "不支持", None)
            .is_err());
        assert_eq!(
            fs::read_to_string(folder.join("project.json")).unwrap(),
            invalid
        );
        assert_eq!(fs::read(folder.join("project.db")).unwrap(), db);
    }
    assert_eq!(fs::read(other.join("project.db")).unwrap(), db);
}
