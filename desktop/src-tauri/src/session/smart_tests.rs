use super::*;
use serde_json::{json, Value};
use tempfile::tempdir;
use weave_app::smart::Edit;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../../tests/smart-v1.json")).unwrap()
}

fn edit(v: &Value) -> Edit {
    serde_json::from_value(v.clone()).unwrap()
}

#[test]
fn smart_folder_contract_survives_restart_and_removal_keeps_originals() {
    let app = tempdir().unwrap();
    let dir = tempdir().unwrap();
    let file = dir.path().join("样稿.txt");
    std::fs::write(&file, "合成原件").unwrap();
    let before = std::fs::metadata(&file).unwrap().modified().unwrap();
    let host = Desktop::new(app.path().to_owned());
    let s = host.current().unwrap().session;
    host.selected(&s, host.begin(&s).unwrap(), Some(dir.path()))
        .unwrap();
    let mut contract = fixture();
    assert_eq!(
        serde_json::to_value(host.smart_current(&s).unwrap()).unwrap(),
        json!({"version":1,"revision":"0","canEdit":true,"folders":[]})
    );
    let saved = host.smart_apply(&s, edit(&contract["edit"])).unwrap();
    let id = &saved.folders[0].id;
    assert!(Uuid::parse_str(id).is_ok());
    contract["view"]["folders"][0]["id"] = json!(id);
    assert_eq!(serde_json::to_value(&saved).unwrap(), contract["view"]);
    drop(host);
    let host = Desktop::new(app.path().to_owned());
    let s = host.current().unwrap().session;
    assert_eq!(
        serde_json::to_value(host.smart_current(&s).unwrap()).unwrap(),
        contract["view"]
    );
    contract["update"]["id"] = json!(id);
    let changed = host.smart_apply(&s, edit(&contract["update"])).unwrap();
    assert_eq!(changed.folders[0].id, *id);
    assert_eq!(changed.folders[0].name, "待提交");
    assert_eq!(changed.folders[0].query, "tag:待提交 !attr:分组=乙");
    contract["remove"]["id"] = json!(id);
    let removed = host.smart_apply(&s, edit(&contract["remove"])).unwrap();
    assert_eq!(removed.revision, "3");
    assert!(removed.folders.is_empty());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "合成原件");
    assert_eq!(
        std::fs::metadata(&file).unwrap().modified().unwrap(),
        before
    );
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn smart_invalid_edits_do_not_change_saved_query_or_revision() {
    let app = tempdir().unwrap();
    let host = Desktop::new(app.path().to_owned());
    let s = host.current().unwrap().session;
    let contract = fixture();
    let saved = host.smart_apply(&s, edit(&contract["edit"])).unwrap();
    let id = &saved.folders[0].id;
    for (name, query, error) in [
        ("   ", "合同", "INVALID_NAME"),
        ("\t草稿", "合同", "INVALID_NAME"),
        (&"文".repeat(65), "合同", "INVALID_NAME"),
        ("草稿", "  ", "INVALID_QUERY"),
        ("草稿", "attr:缺值", "INVALID_QUERY"),
        ("草稿", "regex:[", "INVALID_REGEX"),
        ("草稿", &"文".repeat(1400), "INVALID_QUERY"),
    ] {
        let change =
            edit(&json!({"revision":"1","action":"update","id":id,"name":name,"query":query}));
        let rejection = host.smart_apply(&s, change).unwrap_err();
        assert_eq!(serde_json::to_value(rejection).unwrap()["code"], error);
    }
    assert_eq!(
        serde_json::to_value(host.smart_current(&s).unwrap()).unwrap(),
        serde_json::to_value(&saved).unwrap()
    );
    let mut create = json!({"revision":"1","action":"create","name":"  Café  ","query":"项目"});
    let second = host.smart_apply(&s, edit(&create)).unwrap();
    assert_eq!(second.folders[1].name, "Café");
    create["name"] = json!("CAFE\u{301}");
    create["revision"] = json!("2");
    assert!(matches!(
        host.smart_apply(&s, edit(&create)),
        Err(Error::Workspace(WorkspaceError::DuplicateName))
    ));
    let rename =
        edit(&json!({"revision":"2","action":"update","id":id,"name":"Café","query":"其他"}));
    assert!(matches!(
        host.smart_apply(&s, rename),
        Err(Error::Workspace(WorkspaceError::DuplicateName))
    ));
    create["scopes"] = json!([{"types":["txt"]}]);
    assert!(serde_json::from_value::<Edit>(create).is_err());
    assert_eq!(host.smart_current(&s).unwrap().revision, "2");
}

#[test]
fn smart_windows_share_expressions_but_not_grants_and_reject_stale_edits() {
    let app = tempdir().unwrap();
    let dir = tempdir().unwrap();
    std::fs::write(dir.path().join("稿.txt"), "合成暗号").unwrap();
    let host = Desktop::new(app.path().to_owned());
    let current = host.current().unwrap();
    let s = &current.session;
    let page = host
        .selected(s, host.begin(s).unwrap(), Some(dir.path()))
        .unwrap()
        .unwrap();
    let label = host.detach(s, &page.cursor, None).unwrap();
    let other = host.window(&label).unwrap();
    let mut create = fixture()["edit"].clone();
    create["query"] = json!("合成暗号 ext:txt");
    let grant = |types: &[&str]| {
        let settings = host.search_settings(s).unwrap();
        host.search_control(s, serde_json::from_value(json!({
            "action":"text","revision":settings.revision,"scope":"root","cursor":page.cursor,"types":types
        })).unwrap()).unwrap();
    };
    grant(&["txt"]);
    let saved = host.smart_apply(s, edit(&create)).unwrap();
    let id = &saved.folders[0].id;
    let stale = other.smart_apply(s, edit(&create)).unwrap_err();
    assert_eq!(serde_json::to_value(stale).unwrap(), fixture()["stale"]);
    let shared = other.smart_current(s).unwrap();
    assert_eq!(shared.folders[0].id, *id);
    let query = &shared.folders[0].query;
    assert_eq!(host.search_read(s, "granted", query).unwrap().total, 1);
    assert_eq!(other.search_read(s, "outside", query).unwrap().total, 0);
    grant(&[]);
    assert_eq!(host.search_read(s, "revoked", query).unwrap().total, 0);
    host.destroy_window(&label);
    assert!(other.smart_current(s).is_err());
    let remove = json!({"action":"remove","revision":"1","id":id});
    assert!(other.smart_apply(s, edit(&remove)).is_err());
    let second = host.change(|store| store.create(s, "空间乙")).unwrap();
    assert!(host.smart_current(s).is_err());
    assert!(host.smart_apply(s, edit(&remove)).is_err());
    assert!(host
        .smart_current(&second.session)
        .unwrap()
        .folders
        .is_empty());
    let another = host.smart_apply(&second.session, edit(&create)).unwrap();
    assert_ne!(another.folders[0].id, *id);
    assert!(matches!(
        host.smart_apply(&second.session, edit(&remove)),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    let back = host
        .change(|store| store.switch(&second.session, &current.active_id))
        .unwrap();
    let locked = host
        .change(|store| store.set_mode(&back.session, weave_app::workspace::AccessMode::ReadOnly))
        .unwrap();
    let read = host.smart_current(&locked.session).unwrap();
    assert!(!read.can_edit);
    assert_eq!(read.folders[0].id, *id);
    let err = host
        .smart_apply(&locked.session, edit(&remove))
        .unwrap_err();
    assert_eq!(serde_json::to_value(err).unwrap(), fixture()["readOnly"]);
    assert_eq!(host.smart_current(&locked.session).unwrap().revision, "1");
}
