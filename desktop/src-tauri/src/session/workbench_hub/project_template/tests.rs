use super::super::tests::write_guard;
use super::*;
use serde_json::{from_value, json, Value};
use tempfile::tempdir;
fn seed(h: &Desktop, s: &str) -> HubState {
    let mut st = h
        .hub_project_create(
            s,
            HubProjectCreateInput {
                name: "旧工程".into(),
                start_date: Some("2028-02-26".into()),
                due_date: Some("2028-03-08".into()),
                code: "PRIVATE-379".into(),
                department: "甲方敏感部门".into(),
                members: vec![HubMember {
                    id: "old-member".into(),
                    name: "李某".into(),
                    role: "participant".into(),
                    note: "私人".into(),
                }],
                ..Default::default()
            },
        )
        .unwrap();
    let p = st.projects[0].id.clone();
    st = h
        .hub_contact_upsert(
            s,
            from_value(
                json!({"name":"测试联系人","wechat":"personal-sentinel-34","phone":"020-88881234"}),
            )
            .unwrap(),
            write_guard(&st, "contact"),
        )
        .unwrap();
    let id = st.contacts[0].id.clone();
    st = h
        .project_update(
            s,
            &p,
            from_value(json!({"ownerContactId":id})).unwrap(),
            write_guard(&st, "owner"),
        )
        .unwrap();
    let mut previous = None;
    for (i, (title, start, due)) in [
        ("设计", "2028-02-26", "2028-02-29"),
        ("加工", "2028-02-29", "2028-03-03"),
        ("验收", "2028-03-03", "2028-03-03"),
    ]
    .into_iter()
    .enumerate()
    {
        st=h.hub_todo_upsert(s,from_value(json!({"projectId":p,"title":title,"kind":"task","assigneeContactId":id,"startDate":start,"dueDate":due})).unwrap(),write_guard(&st,&format!("task{i}"))).unwrap();
        let item = st
            .todos
            .iter()
            .find(|t| t.title == title)
            .unwrap()
            .id
            .clone();
        let changes = json!([{"kind":"todo","id":item,"milestone":i==2,"dependencies":previous.into_iter().collect::<Vec<String>>()}]);
        let plan = h
            .hub_schedule_preview(
                s,
                from_value(
                    json!({"spaceId":st.space_id,"expectedRevision":st.revision,"changes":changes}),
                )
                .unwrap(),
            )
            .unwrap();
        st = h
            .hub_schedule_apply(
                s,
                from_value(json!({"previewId":json!(plan)["previewId"],"changes":changes}))
                    .unwrap(),
                write_guard(&st, &format!("schedule{i}")),
            )
            .unwrap();
        previous = Some(item);
    }
    h.hub_project_canvas_meta_save(s,&p,from_value(json!({"freeCards":[{"id":"old-card","kind":"topic","title":"设计评审","x":162,"y":240,"content":"私人批注仅供内部"}]})).unwrap(),write_guard(&st,"canvas")).unwrap()
}
fn prepare(h: &Desktop, s: &str, st: &HubState, source: Value) -> Result<Value> {
    h.hub_project_template_prepare(
        s,
        from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision,"source":source}))
            .unwrap(),
    )
    .map(|v| json!(v))
}
fn extract(h: &Desktop, s: &str, st: &HubState) -> Value {
    prepare(
        h,
        s,
        st,
        json!({"kind":"project","projectId":st.projects[0].id,"name":"设计流程"}),
    )
    .unwrap()
}
fn review(h: &Desktop, s: &str, st: &HubState, template: &Value, name: &str) -> Value {
    let role = template["roles"][0]["id"].as_str().unwrap();
    json!(h.hub_project_template_preview(s,from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision,"templateId":template["templateId"],"name":name,"startDate":"2029-02-26","roleMappings":{(role):st.contacts[0].id}})).unwrap()).unwrap())
}
fn apply(h: &Desktop, s: &str, st: &HubState, v: &Value, key: &str) -> Result<HubState> {
    h.hub_project_template_apply(
        s,
        from_value(json!({"previewId":v["previewId"]})).unwrap(),
        write_guard(st, key),
    )
}
#[test]
fn new_project_shifts_leap_dates_remaps_every_id_and_replays_once() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = seed(&h, s);
    let before = fs::read(h.hub_state_path(&st.space_id)).unwrap();
    let t = extract(&h, s, &st);
    assert_eq!(t["tasks"].as_array().unwrap().len(), 3);
    assert_eq!(t["canvasTitles"], json!(["设计评审"]));
    assert_eq!(t["roles"].as_array().unwrap().len(), 2);
    let v = review(&h, s, &st, &t, "新工程");
    assert_eq!(v["dueDate"], "2029-03-09");
    assert_eq!(v["conflicts"], json!([]));
    assert_eq!(fs::read(h.hub_state_path(&st.space_id)).unwrap(), before);
    let done = apply(&h, s, &st, &v, "publish").unwrap();
    assert_eq!(done.revision, st.revision + 1);
    let id = done.related_project_id.as_deref().unwrap();
    let p = done.projects.iter().find(|p| p.id == id).unwrap();
    assert_ne!(p.id, st.projects[0].id);
    assert_eq!(p.details.owner(), Some(st.contacts[0].id.as_str()));
    assert!(p.folders.is_empty() && p.department.is_empty() && p.code.is_empty());
    let card = &p.canvas_meta.free_cards[0];
    assert_ne!(card.id, "old-card");
    assert!(card.content.is_empty());
    let tasks: Vec<_> = done
        .todos
        .iter()
        .filter(|t| t.project_id.as_deref() == Some(id))
        .collect();
    assert_eq!(tasks.len(), 3);
    let task = |title: &str| tasks.iter().find(|t| t.title == title).copied().unwrap();
    assert_eq!(task("设计").due_date.as_deref(), Some("2029-03-01"));
    assert_eq!(task("加工").dependencies, vec![task("设计").id.clone()]);
    assert_eq!(task("验收").dependencies, vec![task("加工").id.clone()]);
    assert!(task("验收").milestone);
    assert_eq!(
        task("验收").assignee_contact_id.as_deref(),
        p.details.owner()
    );
    assert!(tasks.iter().all(|t| st.todos.iter().all(|o| t.id != o.id)));
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let replay = apply(&h, s, &st, &v, "publish").unwrap();
    assert_eq!(replay.related_project_id.as_deref(), Some(id));
    assert_eq!(replay.projects.len(), 2);
    assert_eq!(replay.todos.len(), 6);
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn portable_templates_round_trip_and_never_copy_secrets_or_replace_files() {
    let home = tempdir().unwrap();
    let out = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = seed(&h, s);
    let t = extract(&h, s, &st);
    let path = out.path().join("复用.fwtemplate");
    let save = |t: &Value, key: &str, path: &Path| {
        h.hub_project_template_export_to(
            s,
            &from_value(json!({"templateId":t["templateId"]})).unwrap(),
            &write_guard(&st, key),
            path,
        )
    };
    save(&t, "export", &path).unwrap();
    let package = fs::read_to_string(&path).unwrap();
    for value in [
        "旧工程",
        "李某",
        "测试联系人",
        "私人",
        "旧址",
        "PRIVATE-379",
        "甲方敏感部门",
        "old-member",
        "old-card",
        &st.projects[0].id,
        &st.todos[0].id,
        &st.contacts[0].id,
        "2028-02-29",
    ] {
        assert!(!package.contains(value), "意外保留来源数据");
    }
    assert!(save(&t, "duplicate", &path).is_err());
    let p = prepare(&h, s, &st, json!({"kind":"package","text":package})).unwrap();
    assert_eq!(p["tasks"], t["tasks"]);
    let second = out.path().join("往返.fwtemplate");
    save(&p, "again", &second).unwrap();
    assert_eq!(fs::read_to_string(second).unwrap(), package);
    let plan = review(&h, s, &st, &p, "异地");
    let new = apply(&h, s, &st, &plan, "new").unwrap();
    assert_eq!(new.projects.len(), 2);
    assert!(save(&p, "late", &out.path().join("过期.fwtemplate")).is_err());
}

#[test]
fn only_verified_public_directories_are_summarized_and_rechecked() {
    let home = tempdir().unwrap();
    let dir = tempdir().unwrap();
    let root = dir.path().join("旧工程目录");
    for rel in [
        "公开/图纸",
        "公开/李某",
        "内部资料/图纸",
        ".私有",
        "报价",
        "公开/测试联系人",
        "公开/甲方敏感部门",
    ] {
        fs::create_dir_all(root.join(rel)).unwrap();
    }
    fs::write(root.join("公开/图纸/底图.txt"), "不能读取原件").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.path(), root.join("别名")).unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = seed(&h, s);
    let st = h
        .hub_project_link_folder_path(s, &st.projects[0].id, &root, None)
        .unwrap();
    let t = extract(&h, s, &st);
    let dirs = t["directories"].as_array().unwrap();
    assert!(dirs.contains(&json!("目录 1/公开/图纸")), "{t}");
    assert!(!t["rules"].as_array().unwrap().is_empty());
    for raw in [
        "旧工程目录",
        "内部资料",
        ".私有",
        "报价",
        "别名",
        "底图",
        "不能读取原件",
        "李某",
        "测试联系人",
        "甲方敏感部门",
        root.to_str().unwrap(),
    ] {
        assert!(!t.to_string().contains(raw), "{raw}");
    }
    let v = review(&h, s, &st, &t, "新工程");
    fs::rename(&root, dir.path().join("原件")).unwrap();
    fs::create_dir(&root).unwrap();
    assert!(apply(&h, s, &st, &v, "replaced").is_err());
    assert_eq!(
        h.load_hub_state_raw(&st.space_id).unwrap().revision,
        st.revision
    );
}

#[test]
fn tampered_template_graph_and_private_fields_fail_before_any_write() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = seed(&h, s);
    extract(&h, s, &st);
    let loaded = h
        .active(s)
        .unwrap()
        .window(&h.label)
        .unwrap()
        .project_template
        .loaded
        .clone()
        .unwrap();
    let base = json!(loaded.package);
    let before = fs::read(h.hub_state_path(&st.space_id)).unwrap();
    for (key, value) in [
        ("/version", json!(2)),
        ("/workbench/version", json!(23)),
        ("/workbench/tasks/0/dependencies", json!(["foreign"])),
        ("/workbench/tasks/0/roleId", json!("foreign")),
        ("/workbench/tasks/0/weight", json!(10001)),
        (
            "/workbench/tasks/0/subtasks",
            json!(["/Users/Private/files"]),
        ),
        (
            "/workbench/tasks/0/id",
            base["workbench"]["tasks"][1]["id"].clone(),
        ),
        ("/workbench/tasks/0/startOffset", json!(10000)),
        ("/workbench/tasks/0/dependencies", json!(["task3"])),
        ("/canvasSkeleton/nodes/0/title", json!("请联络 a@b.com")),
        ("/directories", json!(["A/Docs", "A/docs"])),
        ("/directories", json!(["../原件"])),
    ] {
        let mut doc = base.clone();
        *doc.pointer_mut(key).unwrap() = value;
        let r = prepare(&h, s, &st, json!({"kind":"package","text":doc.to_string()}));
        assert!(r.is_err(), "{key}");
    }
    assert_eq!(fs::read(h.hub_state_path(&st.space_id)).unwrap(), before);
}

#[test]
fn legacy_e06_is_imported_with_disabled_rules_and_detached_structure() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let mut old: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/templates-work-v1.json"
    )))
    .unwrap();
    let doc = &mut old["templatePackage"];
    doc["ruleStructures"] = json!([{"id":"r1","name":"归类","conditionExpr":"nameContains(project.code)","actionKind":"addToCanvas","autoExecute":true}]);
    doc["defaultTodos"] = json!([{"title":"签收"}]);
    let t = prepare(&h, s, &st, json!({"kind":"package","text":doc.to_string()})).unwrap();
    let loaded = h
        .active(s)
        .unwrap()
        .window(&h.label)
        .unwrap()
        .project_template
        .loaded
        .clone()
        .unwrap();
    assert!(!loaded.package.base.rule_structures[0].auto_execute);
    let v=h.hub_project_template_preview(s,from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision,"templateId":t["templateId"],"name":"复用旧模板","startDate":"2029-02-26"})).unwrap()).unwrap();
    let out = apply(&h, s, &st, &json!(v), "import-old").unwrap();
    assert_eq!(out.todos[0].title, "签收");
    assert!(out.projects[0].folders.is_empty());
    assert_eq!(
        json!(out)["projects"][0]["templatePlan"]["directories"],
        doc["directories"]
    );
    assert_eq!(
        json!(out)["projects"][0]["templatePlan"]["rules"],
        json!(["归类"])
    );
}

#[test]
fn preview_requires_current_window_and_revision_and_a_distinct_project() {
    let home = tempdir().unwrap();
    let files = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let page = h
        .selected(s, h.begin(s).unwrap(), Some(files.path()))
        .unwrap()
        .unwrap();
    let label = h.detach(s, &page.cursor, None).unwrap();
    let peer = h.window(&label).unwrap();
    let st = seed(&h, s);
    for name in [
        "旧工程范本",
        "李某资料",
        "测试联系人资料",
        "甲方敏感部门",
        "/Users/test/Documents/其他",
        "PRIVATE-379模板",
        "personal-sentinel-34版本",
        "备份020-88881234副本",
    ] {
        assert!(prepare(
            &h,
            s,
            &st,
            json!({"kind":"project","projectId":st.projects[0].id,"name":name})
        )
        .is_err());
    }
    let t = extract(&h, s, &st);
    let v = review(&h, s, &st, &t, "新工程");
    assert!(apply(&peer, s, &st, &v, "another").is_err());
    let conflict = review(&h, s, &st, &t, "旧工程");
    assert_eq!(conflict["conflicts"], json!(["PROJECT_NAME_EXISTS"]));
    assert!(apply(&h, s, &st, &v, "out-of-order").is_err());
    assert!(apply(&h, s, &st, &conflict, "conflict").is_err());
    let v = review(&h, s, &st, &t, "新工程");
    let newer = peer
        .hub_project_create(
            s,
            HubProjectCreateInput {
                name: "别的项目".into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(apply(&h, s, &st, &v, "changed").is_err());
    assert!(apply(&h, s, &newer, &v, "changed").is_err());
    let t = extract(&h, s, &newer);
    let v = review(&h, s, &newer, &t, "新工程");
    let ro = h
        .change(|store| store.set_mode(s, AccessMode::ReadOnly))
        .unwrap();
    assert!(matches!(
        apply(&h, &ro.session, &newer, &v, "readonly"),
        Err(Error::Workspace(WorkspaceError::ReadOnly))
    ));
    assert!(h
        .hub_project_template_check(
            &ro.session,
            &from_value(json!({"templateId":t["templateId"]})).unwrap(),
            &write_guard(&newer, "readonly-export")
        )
        .is_err());
    assert_eq!(
        h.hub_state_read(&ro.session).unwrap().revision,
        newer.revision
    );
}

#[cfg(target_os = "macos")]
#[test]
fn failed_commit_leaves_no_new_project_or_references_and_retries_the_same_plan() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = seed(&h, s);
    let st = h
        .library_item_upsert(
            s,
            from_value(
                json!({"title":"施工规范","validity":"obsolete","projectIds":[st.projects[0].id]}),
            )
            .unwrap(),
            write_guard(&st, "reference"),
        )
        .unwrap();
    let st=h.hub_contact_assign(s,from_value(json!({"kind":"review","contactId":st.contacts[0].id,"role":"审核人","projectId":st.projects[0].id,"reviewTitle":"评审流程"})).unwrap(),write_guard(&st,"review")).unwrap();
    let t = extract(&h, s, &st);
    assert_eq!(t["reviews"], json!(["评审流程"]));
    assert_eq!(t["references"][0]["label"], "施工规范");
    assert!(t["fields"].as_array().unwrap().contains(&json!("项目编号")));
    let v=json!(h.hub_project_template_preview(s,from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision,"templateId":t["templateId"],"name":"新工程","startDate":"2029-02-26","referenceMappings":{"ref1":st.library_items[0].id}})).unwrap()).unwrap());
    assert!(v["warnings"]
        .as_array()
        .unwrap()
        .contains(&json!("REFERENCE_REVIEW_REQUIRED")));
    let path = h.hub_state_path(&st.space_id);
    let old = fs::read(&path).unwrap();
    let parent = path.parent().unwrap();
    let mode = fs::metadata(parent).unwrap().permissions();
    fs::set_permissions(parent, fs::Permissions::from_mode(0o500)).unwrap();
    let failed = apply(&h, s, &st, &v, "failed");
    fs::set_permissions(parent, mode).unwrap();
    assert!(matches!(
        failed,
        Err(Error::Workspace(WorkspaceError::StorageError))
    ));
    assert_eq!(fs::read(&path).unwrap(), old);
    let committed = apply(&h, s, &st, &v, "failed").unwrap();
    assert_eq!(committed.projects.len(), 2);
    assert_eq!(committed.library_items[0].project_ids.len(), 2);
    assert!(committed.library_items[0]
        .project_ids
        .contains(committed.related_project_id.as_ref().unwrap()));
    assert_eq!(committed.todos.len(), 6);
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn export_receipts_are_scoped_and_hidden_project_types_never_leave_home() {
    let home = tempdir().unwrap();
    let out = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = seed(&h, s);
    let st = h
        .project_update(
            s,
            &st.projects[0].id,
            from_value(json!({"projectType":"不得外带类型"})).unwrap(),
            write_guard(&st, "type"),
        )
        .unwrap();
    let mut prefs = st.prefs.clone();
    prefs.field_labels.insert(
        "projectType".into(),
        HubFieldDisplay {
            label: "业务分类".into(),
            visibility: "hidden".into(),
        },
    );
    let st = h.hub_prefs_save(s, prefs).unwrap();
    let t = extract(&h, s, &st);
    let input = from_value(json!({"templateId":t["templateId"]})).unwrap();
    let path = out.path().join("私人名称.fwtemplate");
    let g = write_guard(&st, "this-export");
    h.hub_project_template_export_to(s, &input, &g, &path)
        .unwrap();
    assert!(h
        .hub_project_template_check(s, &input, &g)
        .unwrap()
        .is_some());
    let b = h.change(|store| store.create(s, "第二个空间")).unwrap();
    let other = h.hub_state_read(&b.session).unwrap();
    assert!(h
        .hub_project_template_check(&b.session, &input, &write_guard(&other, "this-export"))
        .is_err());
    let raw = fs::read_to_string(path).unwrap();
    assert!(!raw.contains("不得外带类型") && !raw.contains("业务分类"));
}

mod reuse;

#[cfg(any(target_os = "macos", windows))]
#[test]
fn registered_reviews_are_scrubbed_in_template_bytes_and_remain_distinct_after_import() {
    let home = tempdir().unwrap();
    let out = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = seed(&h, s);
    let id = &st.projects[0].id;
    let st=h.hub_contact_upsert(s,from_value(json!({"name":"登记人员","phone":"01088886666","org":"北桥团队","title":"总经济师","customFields":{"专号":"甲档名册"}})).unwrap(),write_guard(&st,"staff")).unwrap();
    let contact = st.contacts.iter().find(|c| c.name == "登记人员").unwrap();
    let st=h.hub_contact_assign(s,from_value(json!({"kind":"project","projectId":id,"contactId":contact.id,"role":"驻点协调员甲"})).unwrap(),write_guard(&st,"assign")).unwrap();
    let st=h.hub_project_canvas_meta_save(s,id,from_value(json!({
        "freeCards":[{"id":"private","kind":"text","title":"柏舟反馈","content":"河岸三期","x":50,"y":60}],
        "nodeStyles":{"card:private":{"visibility":"private","note":"驳岸变动"}}
    })).unwrap(),write_guard(&st,"private-card")).unwrap();
    let private = [
        "会审 010-88886666",
        "北桥团队会审",
        "总经济师意见",
        "驻点协调员甲会审",
        "甲档名册审查",
        "柏舟反馈审查",
        "河岸三期审查",
        "驳岸变动审查",
    ];
    for (i, title) in private
        .into_iter()
        .chain(["初步设计会审", "初步设计会审"])
        .enumerate()
    {
        h.hub_annual_review_register(s,from_value(json!({"projectId":id,"title":title,"stage":"施工","submittedSnapshotId":"人工版号","scheduledDate":"2028-02-29"})).unwrap(),write_guard(&st,&format!("review-{i}"))).unwrap();
    }
    let visible = extract(&h, s, &st);
    assert!(visible["reviews"]
        .as_array()
        .unwrap()
        .contains(&json!("总经济师意见")));
    let mut prefs = st.prefs.clone();
    prefs.field_labels.insert(
        "members".into(),
        HubFieldDisplay {
            label: "参与人".into(),
            visibility: "hidden".into(),
        },
    );
    let st = h.hub_prefs_save(s, prefs).unwrap();
    let t = extract(&h, s, &st);
    let path = out.path().join("审查.fwtemplate");
    h.hub_project_template_export_to(
        s,
        &from_value(json!({"templateId":t["templateId"]})).unwrap(),
        &write_guard(&st, "save"),
        &path,
    )
    .unwrap();
    let text = fs::read_to_string(path).unwrap();
    for key in [
        "010-88886666",
        "北桥团队",
        "总经济师",
        "驻点协调员甲",
        "甲档名册",
        "柏舟反馈",
        "河岸三期",
        "驳岸变动",
        "人工版号",
    ] {
        assert!(!text.contains(key), "外发模板泄漏：{key}");
    }
    let expected: Vec<_> = std::iter::repeat_n("评审", private.len())
        .chain(["初步设计会审", "初步设计会审"])
        .collect();
    assert_eq!(t["reviews"], json!(expected));
    let reopened = prepare(&h, s, &st, json!({"kind":"package","text":text})).unwrap();
    assert_eq!(reopened["reviews"], t["reviews"]);
}
