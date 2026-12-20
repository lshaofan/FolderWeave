use super::*;
use std::fs;
use tempfile::tempdir;

fn open(h: &Desktop, s: &str, path: &Path) -> Page {
    h.selected(s, h.begin(s).unwrap(), Some(path))
        .unwrap()
        .unwrap()
}

#[test]
fn search_indexes_only_current_window_names_and_paths_by_default() {
    let app = tempdir().unwrap();
    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    fs::create_dir(a.path().join("资料")).unwrap();
    fs::write(a.path().join("资料/合同.txt"), "绝密合成数据").unwrap();
    fs::write(b.path().join("合同.md"), "绝密合成数据").unwrap();
    let h = Desktop::new(app.path().to_owned());
    let s = h.current().unwrap().session;
    let first = open(&h, &s, a.path());
    let child = h
        .window(&h.detach(&s, &first.cursor, None).unwrap())
        .unwrap();
    let other = open(&h, &s, b.path());
    let results = h.search_read(&s, "1", "合同").unwrap();
    assert_eq!(results.total, 2);
    assert_eq!(results.indexed, 3);
    assert!(results.bytes > 0);
    assert_eq!(results.hits[0].path, ["资料", "合同.txt"]);
    assert_eq!(h.search_read(&s, "2", "资料/合同").unwrap().total, 1);
    assert_eq!(h.search_read(&s, "3", "绝密").unwrap().total, 0);
    assert_eq!(child.search_read(&s, "4", "合同").unwrap().total, 1);
    h.close_tab(&s, Some(&other.cursor)).unwrap();
    assert_eq!(h.search_read(&s, "5", "合同").unwrap().total, 1);
}

fn control(h: &Desktop, s: &str, rev: &str, action: &str) -> Result<()> {
    h.search_control(
        s,
        serde_json::from_value(serde_json::json!({"revision":rev,"action":action})).unwrap(),
    )
}

#[test]
fn search_controls_are_versioned_per_window_and_clear_until_rebuilt() {
    let app = tempdir().unwrap();
    let a = tempdir().unwrap();
    fs::write(a.path().join("合同.txt"), "内容").unwrap();
    let h = Desktop::new(app.path().to_owned());
    let s = h.current().unwrap().session;
    let p = open(&h, &s, a.path());
    let child = h.window(&h.detach(&s, &p.cursor, None).unwrap()).unwrap();
    let first = h.search_read(&s, "1", "合同").unwrap();
    assert!(control(&child, &s, &first.revision, "pause").is_err());
    control(&h, &s, &first.revision, "pause").unwrap();
    assert!(control(&h, &s, &first.revision, "resume").is_err());
    let paused = h.search_read(&s, "2", "合同").unwrap();
    assert!(paused.paused);
    assert_eq!(paused.total, 0);
    control(&h, &s, &paused.revision, "resume").unwrap();
    let restored = h.search_read(&s, "3", "合同").unwrap();
    assert_eq!(restored.total, 1);
    control(&h, &s, &restored.revision, "clear").unwrap();
    let empty = h.search_read(&s, "4", "合同").unwrap();
    assert!(empty.cleared);
    assert_eq!((empty.bytes, empty.total, empty.indexed), (0, 0, 0));
    control(&h, &s, &empty.revision, "rebuild").unwrap();
    let new = h.search_read(&s, "5", "合同").unwrap();
    assert!(!new.cleared);
    assert_eq!(new.total, 1);
}

fn text_grant(
    h: &Desktop,
    s: &str,
    rev: &str,
    cursor: &str,
    scope: &str,
    types: &[&str],
) -> Result<()> {
    h.search_control(s,serde_json::from_value(serde_json::json!({"revision":rev,"action":"text","cursor":cursor,"scope":scope,"types":types})).unwrap())
}

#[test]
fn search_text_is_scoped_to_window_directory_identity_and_allowed_types() {
    let app = tempdir().unwrap();
    let dir = tempdir().unwrap();
    let child = dir.path().join("选定");
    fs::create_dir(&child).unwrap();
    fs::write(dir.path().join("外部.txt"), "合成暗号").unwrap();
    for ext in ["TXT", "md", "json", "docx"] {
        fs::write(child.join(format!("样本.{ext}")), "合成暗号").unwrap();
    }
    fs::write(child.join("二进制.txt"), "合成暗号\0").unwrap();
    fs::write(child.join(".gitignore"), "忽略.txt").unwrap();
    fs::write(child.join("忽略.txt"), "合成暗号").unwrap();
    fs::hard_link(dir.path().join("外部.txt"), child.join("硬链接.txt")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.path().join("外部.txt"), child.join("软链接.txt")).unwrap();
    let h = Desktop::new(app.path().to_owned());
    let s = h.current().unwrap().session;
    let root = open(&h, &s, dir.path());
    let entry = root.entries.iter().find(|e| e.name == "选定").unwrap();
    let p = h
        .navigate(&s, &root.cursor, "enter", Some(&entry.id))
        .unwrap();
    let other = h.window(&h.detach(&s, &p.cursor, None).unwrap()).unwrap();
    let first = h.search_read(&s, "1", "合成暗号").unwrap();
    assert_eq!(first.total, 0);
    assert!(text_grant(&h, &s, &first.revision, &root.cursor, "current", &["txt"]).is_err());
    assert!(text_grant(&h, &s, &first.revision, &p.cursor, "current", &["docx"]).is_err());
    text_grant(
        &h,
        &s,
        &first.revision,
        &p.cursor,
        "current",
        &["txt", "md"],
    )
    .unwrap();
    let view = h.search_read(&s, "2", "合成暗号").unwrap();
    assert_eq!(view.total, 2);
    assert_eq!(view.scopes[0].path, ["选定"]);
    assert!(view
        .hits
        .iter()
        .all(|hit| hit.source == "body" && hit.excerpt == "合成暗号"));
    assert_eq!(other.search_read(&s, "3", "合成暗号").unwrap().total, 0);
    text_grant(&h, &s, &view.revision, &p.cursor, "current", &[]).unwrap();
    let off = h.search_read(&s, "4", "合成暗号").unwrap();
    assert_eq!(off.total, 0);
    assert!(off.scopes.is_empty() && off.hits.is_empty());
    assert!(off.bytes < view.bytes);
    text_grant(&h, &s, &off.revision, &p.cursor, "current", &["txt"]).unwrap();
    let _ = h.navigate(&s, &p.cursor, "up", None).unwrap();
    fs::rename(&child, dir.path().join("旧目录")).unwrap();
    fs::create_dir(&child).unwrap();
    fs::write(child.join("替换.txt"), "合成暗号").unwrap();
    assert!(h.search_settings(&s).unwrap().scopes.is_empty());
    let changed = h.search_read(&s, "5", "合成暗号").unwrap();
    assert_eq!(changed.total, 0);
    assert!(changed.scopes.is_empty());
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn search_includes_project_tags_and_space_notes_only_on_bound_records() {
    use serde_json::json;
    use weave_app::metadata::Scope;
    let app = tempdir().unwrap();
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("稿件.txt"), "测试").unwrap();
    let h = Desktop::new(app.path().to_owned());
    let s = h.current().unwrap().session;
    let p = open(&h, &s, dir.path());
    let cursor = &p.cursor;
    h.project_save(&s, cursor, "合成项目", StorageHint::Project, false)
        .unwrap();
    let view = h.catalog(&s, cursor, None).unwrap().unwrap();
    let id = &view.records[0].id;
    let edit = |scope: Scope, action| {
        let current = h.metadata(&s, cursor, scope).unwrap().data.unwrap();
        let edit=serde_json::from_value(json!({"version":1,"revision":current.revision,"scope":scope,"confirmed":true,"action":action})).unwrap();
        h.apply_metadata(&s, cursor, &view.revision, edit)
            .unwrap()
            .data
            .unwrap()
    };
    let project = edit(
        Scope::Project,
        json!({"op":"createTag","name":"待签署","icon":"flag","color":"#445566","parentId":null}),
    );
    edit(
        Scope::Project,
        json!({"op":"tag","tagIds":[project.tags[0].id],"recordIds":[id],"remove":false}),
    );
    let space = edit(
        Scope::Space,
        json!({"op":"createField","name":"备注","kind":"multiline","options":[]}),
    );
    edit(
        Scope::Space,
        json!({"op":"assign","recordIds":[id],"values":{(space.fields[0].id.clone()):["合成内部备注"]}}),
    );
    let tag = h.search_read(&s, "1", "待签署").unwrap();
    assert_eq!(tag.total, 1);
    assert_eq!(tag.hits[0].source, "tag");
    let note = h.search_read(&s, "2", "合成内部备注").unwrap();
    assert_eq!(note.total, 1);
    assert_eq!(note.hits[0].source, "note");
    let multi = edit(
        Scope::Project,
        json!({"op":"createField","name":"審閱 組","kind":"multiSelect","options":["甲","乙=A"]}),
    );
    edit(
        Scope::Project,
        json!({"op":"assign","recordIds":[id],"values":{(multi.fields[0].id.clone()):["甲","乙=A"]}}),
    );
    let query = r#"attr:"审阅 组=甲" attr:"审阅 组=乙=a" tag:待签署 status:present attr:备注=合成内部备注 !ext:pdf"#;
    let saved = h
        .smart_apply(
            &s,
            serde_json::from_value(json!({
                "action":"create", "revision":"0","name":"待签署稿","query":query
            }))
            .unwrap(),
        )
        .unwrap();
    let saved_query = &saved.folders[0].query;
    let count = || h.search_read(&s, "attrs", saved_query).unwrap().total;
    assert_eq!(count(), 1);
    for (remove, expected) in [(true, 0), (false, 1)] {
        edit(
            Scope::Project,
            json!({"op":"tag","tagIds":[project.tags[0].id],"recordIds":[id],"remove":remove}),
        );
        assert_eq!(count(), expected);
    }
    assert_eq!(h.smart_current(&s).unwrap().revision, saved.revision);
    for negative in [
        r#"attr:"审阅 组=乙""#,
        r#"!attr:"审阅 组=乙=A""#,
        "attr:备注=甲",
        r#"regex:"審閱|乙=A""#,
    ] {
        assert_eq!(
            h.search_read(&s, "attrs", negative).unwrap().total,
            0,
            "{negative}"
        );
    }
    for invalid in ["attr:备注", "attr:=甲", "attr:备注=", r#"attr:" =甲""#] {
        assert!(
            matches!(
                h.search_read(&s, "bad", invalid),
                Err(Error::Query {
                    code: "INVALID_QUERY"
                })
            ),
            "{invalid}"
        );
    }
    let copy = tempdir().unwrap();
    let project = dir.path().join(".folderweave");
    fs::create_dir(copy.path().join(".folderweave")).unwrap();
    for name in ["project.json", "project.db"] {
        fs::copy(
            project.join(name),
            copy.path().join(".folderweave").join(name),
        )
        .unwrap();
    }
    fs::write(copy.path().join("稿件.txt"), "测试").unwrap();
    open(&h, &s, copy.path());
    assert_eq!(h.search_read(&s, "3", "待签署").unwrap().total, 1);
    assert_eq!(h.search_read(&s, "4", "合成内部备注").unwrap().total, 1);
    let next = h.change(|store| store.create(&s, "另一个空间")).unwrap();
    assert!(h.search_read(&s, "5", "合成内部备注").is_err());
    open(&h, &next.session, dir.path());
    assert_eq!(
        h.search_read(&next.session, "6", "合成内部备注")
            .unwrap()
            .total,
        0
    );
}

#[test]
fn search_settings_return_only_controls_even_while_paused_or_after_clear() {
    let app = tempdir().unwrap();
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("a.txt"), "仅正文").unwrap();
    let h = Desktop::new(app.path().to_owned());
    let s = h.current().unwrap().session;
    let p = open(&h, &s, dir.path());
    let view = h.search_settings(&s).unwrap();
    text_grant(&h, &s, &view.revision, &p.cursor, "root", &["txt"]).unwrap();
    let view = h.search_read(&s, "1", "仅正文").unwrap();
    assert_eq!(view.total, 1);
    for action in ["pause", "clear"] {
        let settings = h.search_settings(&s).unwrap();
        control(&h, &s, &settings.revision, action).unwrap();
        let settings = h.search_settings(&s).unwrap();
        assert_eq!(serde_json::to_value(&settings).unwrap()["version"], 1);
        assert_eq!(settings.scopes.len(), 1);
        assert!(settings.hits.is_empty());
        assert_eq!(
            (settings.bytes, settings.indexed, settings.total),
            (0, 0, 0)
        );
    }
    let settings = h.search_settings(&s).unwrap();
    text_grant(&h, &s, &settings.revision, &p.cursor, "root", &[]).unwrap();
    let settings = h.search_settings(&s).unwrap();
    control(&h, &s, &settings.revision, "rebuild").unwrap();
    assert_eq!(h.search_read(&s, "2", "仅正文").unwrap().total, 0);
}

#[test]
fn search_interrupt_and_revocation_reject_pending_query_then_refresh_current_content() {
    let app = tempdir().unwrap();
    let dir = tempdir().unwrap();
    let file = dir.path().join("原稿.txt");
    fs::write(&file, "正文甲").unwrap();
    let h = Desktop::new(app.path().to_owned());
    let s = h.current().unwrap().session;
    let p = open(&h, &s, dir.path());
    let rev = h.search_settings(&s).unwrap().revision;
    text_grant(&h, &s, &rev, &p.cursor, "root", &["txt"]).unwrap();
    let first = h.search_read(&s, "1", "正文甲").unwrap();
    assert_eq!(first.total, 1);
    let task = h.begin_search(&s, "2").unwrap();
    h.search_cancel(&s, "2").unwrap();
    assert!(task.run("正文甲", None).is_err());
    assert_eq!(h.search_read(&s, "3", "正文甲").unwrap().total, 1);
    fs::write(&file, "正文乙").unwrap();
    let fuzzy = h.search_read(&s, "4", "正文甲").unwrap();
    assert_eq!(fuzzy.total, 1);
    assert_eq!(fuzzy.hits[0].source, "body");
    assert_eq!(fuzzy.hits[0].excerpt, "正文乙");
    let exact = h.search_read(&s, "4-exact", r#""正文甲""#).unwrap();
    assert_eq!(exact.total, 0);
    assert!(exact.hits.is_empty());
    let current = h.search_read(&s, "5-exact", r#""正文乙""#).unwrap();
    assert_eq!(current.total, 1);
    assert_eq!(current.hits[0].excerpt, "正文乙");
    assert_eq!(h.search_read(&s, "5", "正文乙").unwrap().total, 1);
    let pending = h.begin_search(&s, "6").unwrap();
    text_grant(&h, &s, &first.revision, &p.cursor, "root", &[]).unwrap();
    assert!(pending.run("正文乙", None).is_err());
    let after = h.search_read(&s, "7", "正文乙").unwrap();
    assert_eq!(after.total, 0);
    assert!(after.hits.is_empty());
    for query in ["正文甲", r#""正文甲""#, r#""正文乙""#] {
        let revoked = h.search_read(&s, "8", query).unwrap();
        assert_eq!(revoked.total, 0);
        assert!(revoked.hits.is_empty() && revoked.scopes.is_empty());
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), "正文乙");
}

#[test]
fn search_late_match_excerpt_and_ignored_after_edit() {
    let app = tempdir().unwrap();
    let dir = tempdir().unwrap();
    let path = dir.path().join("正文.txt");
    fs::write(path, format!("{}合成尾词", "内容".repeat(200))).unwrap();
    let h = Desktop::new(app.path().to_owned());
    let s = h.current().unwrap().session;
    let p = open(&h, &s, dir.path());
    let rev = h.search_settings(&s).unwrap().revision;
    text_grant(&h, &s, &rev, &p.cursor, "root", &["txt"]).unwrap();
    let hit = h.search_read(&s, "a", "合成尾词").unwrap();
    assert!(hit.hits[0].excerpt.contains("合成尾词"));
    let same = h.search_read(&s, "b", "合成尾词").unwrap();
    assert_eq!(same.total, 1);
    fs::write(dir.path().join(".gitignore"), "正文.txt\n").unwrap();
    let hidden = h.search_read(&s, "c", "合成尾词").unwrap();
    assert_eq!(hidden.total, 0);
    assert!(hidden.hits.is_empty());
}

#[test]
fn search_ranked_across_roots_keeps_late_exact_match_and_reports_query_syntax() {
    let app = tempdir().unwrap();
    let first = tempdir().unwrap();
    let second = tempdir().unwrap();
    for i in 0..104 {
        fs::write(first.path().join(format!("方案甲-{i}.txt")), "").unwrap();
    }
    fs::write(second.path().join("方案甲.txt"), "").unwrap();
    let h = Desktop::new(app.path().to_owned());
    let s = h.current().unwrap().session;
    open(&h, &s, first.path());
    let target = open(&h, &s, second.path());
    let view = h.search_read(&s, "1", "方案甲 ext:txt").unwrap();
    assert_eq!(view.total, 105);
    assert_eq!(view.hits.len(), 100);
    assert_eq!(view.hits[0].tab_id, target.tab_id);
    let hit = serde_json::to_value(&view.hits[0]).unwrap();
    assert_eq!(hit["ranges"], serde_json::json!([[0, 3]]));
    assert!(hit.get("rank").is_none());
    let error = h.search_read(&s, "2", r#"regex:"[""#).unwrap_err();
    assert_eq!(
        serde_json::to_value(error).unwrap()["code"],
        "INVALID_REGEX"
    );
    let corrected = h.search_read(&s, "3", r#"regex:"方案甲\.txt$""#).unwrap();
    assert_eq!(corrected.total, 1);
}

#[test]
fn search_v1_uses_array_paths_character_ranges_and_redacted_errors() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../../../../tests/search-v1.json")).unwrap();
    let app = tempdir().unwrap();
    let dir = tempdir().unwrap();
    let root = dir.path().join("项目");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("合同.txt"), "内容").unwrap();
    let h = Desktop::new(app.path().to_owned());
    let s = h.current().unwrap().session;
    let p = open(&h, &s, &root);
    let mut edit = fixture["edit"].clone();
    edit["revision"] = h.search_settings(&s).unwrap().revision.into();
    edit["cursor"] = p.cursor.clone().into();
    h.search_control(&s, serde_json::from_value(edit).unwrap())
        .unwrap();
    let mut view = serde_json::to_value(h.search_read(&s, "1", "合同").unwrap()).unwrap();
    assert!(view["bytes"].as_u64().unwrap() > 0);
    view["revision"] = "revision".into();
    view["hits"][0]["tabId"] = "tab".into();
    view["hits"][0]["recordId"] = "record".into();
    view["scopes"][0]["tabId"] = "tab".into();
    assert_eq!(fixture["view"], view);
    for (raw, key) in [
        (r#"regex:"[""#, "invalidRegex"),
        ("size:>invalid", "invalidQuery"),
    ] {
        let err = h.search_read(&s, "2", raw).unwrap_err();
        assert_eq!(serde_json::to_value(err).unwrap(), fixture[key]);
    }
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn search_filters_live_project_name_and_status_without_creating_a_project_on_browse() {
    let app = tempdir().unwrap();
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("样本.txt"), "内容").unwrap();
    let h = Desktop::new(app.path().to_owned());
    let s = h.current().unwrap().session;
    let p = open(&h, &s, dir.path());
    assert_eq!(h.search_read(&s, "1", "status:present").unwrap().total, 1);
    assert_eq!(h.search_read(&s, "2", "project:原始主题").unwrap().total, 0);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    h.project_save(&s, &p.cursor, "原始主题", StorageHint::Project, false)
        .unwrap();
    assert_eq!(h.search_read(&s, "3", "project:原始主题").unwrap().total, 1);
    assert_eq!(
        h.search_read(&s, "4", "status:notStarted").unwrap().total,
        1
    );
    let owner = h.organization_current(&s, &p.cursor).unwrap();
    let edit=serde_json::from_value(serde_json::json!({
        "version":1,"revision":owner.revision,
        "details":{"name":"公开演示","kind":"","number":"","status":"inProgress","stage":null,"stages":[],"fields":[]},
        "parentId":null,"roots":[],"privateOnly":false
    })).unwrap();
    h.organization_save(&s, &p.cursor, edit, None).unwrap();
    assert_eq!(
        h.search_read(&s, "5", "status:notStarted").unwrap().total,
        0
    );
    assert_eq!(
        h.search_read(&s, "6", "project:公开演示 status:inProgress")
            .unwrap()
            .total,
        1
    );
}

#[test]
fn search_stale_window_refresh_never_restores_a_revoked_text_grant() {
    let app = tempdir().unwrap();
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("样本.txt"), "仅授权窗口可查").unwrap();
    let h = Desktop::new(app.path().to_owned());
    let s = h.current().unwrap().session;
    let root = open(&h, &s, dir.path());
    let child = h
        .window(&h.detach(&s, &root.cursor, None).unwrap())
        .unwrap();
    let page = child.initial(&s).unwrap().unwrap().page;
    let initial = child.search_settings(&s).unwrap();
    text_grant(
        &child,
        &s,
        &initial.revision,
        &page.cursor,
        "root",
        &["txt"],
    )
    .unwrap();
    let query = r#""仅授权窗口可查""#;
    let first = child.search_read(&s, "1", query).unwrap();
    assert_eq!(first.total, 1);
    let pending = child.begin_search(&s, "2").unwrap();
    // 另一窗口只改无关扩展名，确保后续零命中来自撤权而非规则过滤。
    let edit = serde_json::from_value(serde_json::json!({
        "version":1,"scope":"global","revision":h.ignore_current(&s,&root.cursor).unwrap().revision,
        "rules":[{"kind":"extension","value":"tmp"}],"followGit":true,"allowFile":false
    }))
    .unwrap();
    h.ignore_save(&s, &root.cursor, edit).unwrap();
    assert!(pending.run(query, None).is_err());
    assert!(child.search_settings(&s).unwrap().scopes.is_empty());
    let fresh = child.navigate(&s, &page.cursor, "refresh", None).unwrap();
    let visible = child.search_read(&s, "3", query).unwrap();
    assert_eq!(visible.indexed, 1);
    assert_eq!(visible.total, 0);
    assert!(visible.hits.is_empty() && visible.scopes.is_empty());
    assert!(child.search_settings(&s).unwrap().scopes.is_empty());
    assert!(text_grant(&child, &s, &first.revision, &fresh.cursor, "root", &["txt"]).is_err());
    text_grant(
        &child,
        &s,
        &visible.revision,
        &fresh.cursor,
        "root",
        &["txt"],
    )
    .unwrap();
    assert_eq!(child.search_read(&s, "4", query).unwrap().total, 1);
}

fn workspace_pause(h: &Desktop, s: &str, revision: &str, paused: bool) -> Result<()> {
    let edit = serde_json::from_value(serde_json::json!({
        "action":"workspace","revision":revision,"paused":paused
    }))
    .unwrap();
    h.search_control(s, edit)
}

#[test]
fn search_workspace_pause_revokes_every_window_and_cannot_be_bypassed() {
    let app = tempdir().unwrap();
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("资料.txt"), "空间授权正文").unwrap();
    let host = Desktop::new(app.path().to_owned());
    let s = host.current().unwrap().session;
    let root = open(&host, &s, dir.path());
    let detach = || {
        host.window(&host.detach(&s, &root.cursor, None).unwrap())
            .unwrap()
    };
    let child = detach();
    let page = child.initial(&s).unwrap().unwrap().page;
    let phrase = r#""空间授权正文""#;
    for (window, cursor) in [(&host, &root.cursor), (&child, &page.cursor)] {
        let initial = window.search_settings(&s).unwrap();
        text_grant(window, &s, &initial.revision, cursor, "root", &["txt"]).unwrap();
        assert_eq!(window.search_read(&s, "1", phrase).unwrap().total, 1);
    }
    let before = child.search_settings(&s).unwrap();
    let pending = child.begin_search(&s, "2").unwrap();
    workspace_pause(&host, &s, &host.search_settings(&s).unwrap().revision, true).unwrap();
    assert!(pending.run(phrase, None).is_err());
    assert!(workspace_pause(&child, &s, &before.revision, false).is_err());
    let late = detach();
    for window in [&host, &child, &late] {
        let hidden = window.search_read(&s, "3", "资料").unwrap();
        assert_eq!(
            serde_json::to_value(&hidden).unwrap()["workspacePaused"],
            true
        );
        assert_eq!((hidden.total, hidden.indexed, hidden.bytes), (0, 0, 0));
        assert!(hidden.hits.is_empty() && hidden.scopes.is_empty());
        assert!(control(window, &s, &hidden.revision, "rebuild").is_err());
    }
    let stopped = child.search_settings(&s).unwrap();
    assert!(text_grant(
        &child,
        &s,
        &stopped.revision,
        &page.cursor,
        "root",
        &["txt"]
    )
    .is_err());
    workspace_pause(&child, &s, &stopped.revision, false).unwrap();
    for window in [&host, &child, &late] {
        assert_eq!(window.search_read(&s, "4", "资料").unwrap().total, 1);
        let off = window.search_read(&s, "5", phrase).unwrap();
        assert!(off.scopes.is_empty());
        assert_eq!(off.total, 0);
    }
    let settings = child.search_settings(&s).unwrap();
    control(&child, &s, &settings.revision, "pause").unwrap();
    for paused in [true, false] {
        let settings = host.search_settings(&s).unwrap();
        workspace_pause(&host, &s, &settings.revision, paused).unwrap();
    }
    assert!(child.search_read(&s, "6", "资料").unwrap().paused);
    assert_eq!(host.search_read(&s, "7", "资料").unwrap().total, 1);
    workspace_pause(&host, &s, &host.search_settings(&s).unwrap().revision, true).unwrap();
    let next = host.change(|store| store.create(&s, "隔离空间")).unwrap();
    open(&host, &next.session, dir.path());
    let current = host.search_read(&next.session, "8", "资料").unwrap();
    assert_eq!(current.total, 1);
    assert_eq!(
        serde_json::to_value(current).unwrap()["workspacePaused"],
        false
    );
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn smart_attr_escapes_field_delimiters_and_preserves_paths_and_quotes() {
    use serde_json::json;
    use weave_app::metadata::Scope;
    let app = tempdir().unwrap();
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("稿件.txt"), "测试").unwrap();
    let h = Desktop::new(app.path().to_owned());
    let s = h.current().unwrap().session;
    let p = open(&h, &s, dir.path());
    let cursor = &p.cursor;
    h.project_save(&s, cursor, "合成项目", StorageHint::Project, false)
        .unwrap();
    let view = h.catalog(&s, cursor, None).unwrap().unwrap();
    let id = &view.records[0].id;
    let edit = |action| {
        let current = h
            .metadata(&s, cursor, Scope::Project)
            .unwrap()
            .data
            .unwrap();
        let edit=serde_json::from_value(json!({"version":1,"revision":current.revision,"scope":"project","confirmed":true,"action":action})).unwrap();
        h.apply_metadata(&s, cursor, &view.revision, edit)
            .unwrap()
            .data
            .unwrap()
    };
    let def = edit(
        json!({"op":"createField","name":"成本=预算","kind":"singleSelect","options":["已核对","待审"]}),
    );
    let field = &def.fields[0].id;
    edit(json!({"op":"assign","recordIds":[id],"values":{(field):["已核对"]}}));
    let count = |query| h.search_read(&s, "q", query).unwrap().total;
    assert_eq!(count(r#"attr:"成本\=预算=已核对""#), 1);
    assert_eq!(count(r#"attr:"成本\\=预算=已核对""#), 1);
    assert_eq!(count(r#"attr:成本=预算=已核对"#), 0);
    let def = edit(json!({"op":"createField","name":"路径\\","kind":"text","options":[]}));
    let field = &def.fields.iter().find(|f| f.name == "路径\\").unwrap().id;
    edit(json!({"op":"assign","recordIds":[id],"values":{(field):["C:\\文档\\\"说明\"=甲"]}}));
    assert_eq!(count(r#"attr:"路径\\\\=C:\\文档\\\"说明\"=甲""#), 1);
    let def = edit(json!({"op":"createField","name":"已核对","kind":"boolean","options":[]}));
    let field = &def.fields.iter().find(|f| f.name == "已核对").unwrap().id;
    for (value, expected) in [("true", 1), ("false", 0)] {
        edit(json!({"op":"assign","recordIds":[id],"values":{(field):[value]}}));
        assert_eq!(
            count("attr:已核对=是 attr:已核对=Yes attr:已核对=true"),
            expected
        );
        assert_eq!(
            count("attr:已核对=否 attr:已核对=No attr:已核对=false"),
            1 - expected
        );
        assert_eq!(count("regex:^Yes$"), 0);
    }
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn smart_project_tags_refresh_across_windows_without_restoring_other_grants() {
    use serde_json::json;
    use weave_app::metadata::Scope;
    let app = tempdir().unwrap();
    let dir = tempdir().unwrap();
    let path = dir.path().join("项目");
    fs::create_dir(&path).unwrap();
    for name in ["甲.txt", "乙.txt"] {
        fs::write(path.join(name), "仅获准后可查的合成正文").unwrap();
    }
    let writer = Desktop::new(app.path().to_owned());
    let s = writer.current().unwrap().session;
    let p = open(&writer, &s, &path);
    let c = &p.cursor;
    writer
        .project_save(&s, c, "已授权项目", StorageHint::Project, false)
        .unwrap();
    let view = writer.catalog(&s, c, None).unwrap().unwrap();
    let edit = |c: &str, action| {
        let catalog = writer.catalog(&s, c, None).unwrap().unwrap();
        let current = writer
            .metadata(&s, c, Scope::Project)
            .unwrap()
            .data
            .unwrap();
        let edit = serde_json::from_value(json!({
            "version":1, "revision":current.revision,"scope":"project","confirmed":true,"action":action
        })).unwrap();
        writer
            .apply_metadata(&s, c, &catalog.revision, edit)
            .unwrap()
            .data
            .unwrap()
    };
    let tags = edit(
        c,
        json!({"op":"createTag","name":"签署","icon":"flag","color":"#445566","parentId":null}),
    );
    let tag = |c: &str, i: usize, remove| {
        edit(
            c,
            json!({"op":"tag","tagIds":[tags.tags[0].id],"recordIds":[view.records[i].id],"remove":remove}),
        );
    };
    tag(c, 0, false);
    let reader = writer.window(&writer.detach(&s, c, None).unwrap()).unwrap();
    let page = reader.initial(&s).unwrap().unwrap().page;
    let settings = reader.search_settings(&s).unwrap();
    text_grant(
        &reader,
        &s,
        &settings.revision,
        &page.cursor,
        "root",
        &["txt"],
    )
    .unwrap();
    let saved = reader
        .smart_apply(
            &s,
            serde_json::from_value(json!({
                "action":"create","revision":"0","name":"已签署","query":"tag:签署"
            }))
            .unwrap(),
        )
        .unwrap();
    let query = &saved.folders[0].query;
    let count = || reader.search_read(&s, "counts", query).unwrap().total;
    let text = || {
        reader
            .search_read(&s, "text", "仅获准后可查的合成正文")
            .unwrap()
            .total
    };
    assert_eq!(count(), 1);
    assert_eq!(text(), 2);
    let pending = reader.begin_search(&s, "before").unwrap();
    tag(c, 1, false);
    assert!(pending.run(query, None).is_err());
    assert_eq!(count(), 2);
    assert_eq!(text(), 0);
    let revoked = reader.search_settings(&s).unwrap();
    assert!(revoked.scopes.is_empty());
    assert!(text_grant(
        &reader,
        &s,
        &revoked.revision,
        &page.cursor,
        "root",
        &["txt"]
    )
    .is_err());
    assert!(reader.metadata(&s, &page.cursor, Scope::Project).is_err());
    tag(c, 0, true);
    assert_eq!(count(), 1);

    // 忽略规则使窗口过期，之后再改项目标签也不能恢复这个根。
    let rules = serde_json::from_value(json!({
        "version":1,"scope":"global","revision":writer.ignore_current(&s,c).unwrap().revision,
        "rules":[{"kind":"extension","value":"tmp"}],"followGit":true,"allowFile":false
    }))
    .unwrap();
    let fresh = writer.ignore_save(&s, c, rules).unwrap();
    assert_eq!(count(), 0);
    let c = &fresh.cursor;
    tag(c, 0, false);
    assert_eq!(count(), 0);
    reader.navigate(&s, &page.cursor, "refresh", None).unwrap();
    assert_eq!(text(), 0);
    assert_eq!(count(), 2);
    tag(c, 0, true);
    assert_eq!(count(), 1);
    fs::rename(&path, dir.path().join("离线")).unwrap();
    assert!(reader.search_read(&s, "lost", query).is_err());
}
