use super::*;
use crate::session::workbench_hub::tests::write_guard;
use serde_json::{from_value, json, Value};
use tempfile::tempdir;
use weave_app::work::{calendar::CalendarSettings, review::ReviewSession};

fn query(st: &HubState) -> Value {
    json!({"spaceId":st.space_id,"expectedRevision":st.revision,"year":2024,
    "projectIds":st.projects.iter().map(|p|&p.id).collect::<Vec<_>>(),"sheets":["projects","reviews","contacts"]})
}
fn preview(h: &Desktop, s: &str, q: &Value) -> Result<Value> {
    h.hub_annual_ledger_preview(s, from_value(q.clone()).unwrap())
        .map(|v| json!(v))
}
fn review(h: &Desktop, st: &HubState, id: &str, title: &str) {
    let mut r = json!(ReviewSession::new(title, "施工", "正文哨兵").unwrap());
    r["projectId"] = json!(id);
    r["scheduledAtMs"] = json!(1709208000000u64);
    r["comments"] = json!([{"id":"c","status":"pending","originalText":"意见哨兵","anchorRecordId":"entry","linkedTaskIds":[],"rounds":[]}]);
    let mut extra = r.clone();
    extra["id"] = json!("other");
    extra["scheduledAtMs"] = json!(null);
    atomic_write_json(&h.root.join("suite-state").join(format!("{}-work-suite.json",st.space_id)),&json!({"version":1,"workItems":[],"manualProgressPercent":0,"lifecycleStatus":"inProgress","calendarSettings":CalendarSettings::default(),"reviewSessions":[r,extra]})).unwrap();
}

#[test]
fn annual_ledger_scopes_real_projects_review_comments_and_anonymous_roles() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let create = |name: &str, start: &str, end: &str| {
        h.hub_project_create(
            s,
            from_value(json!({"name":name,"startDate":start,"dueDate":end,"notes":"备注哨兵"}))
                .unwrap(),
        )
        .unwrap()
    };
    let a = create("跨年", "2023-01-01", "2024-01-01").projects[0]
        .id
        .clone();
    let st = create("=1+3", "2024-12-31", "2025-01-01");
    let b = st.projects.iter().find(|p| p.id != a).unwrap().id.clone();
    let mut st = create("未入选", "2025-01-01", "2026-01-01");
    for (org, phone) in [("甲单位", "00001234"), ("乙单位", "00005678")] {
        st=h.hub_contact_upsert(s,from_value(json!({"name":"同名张工","org":org,"phone":phone,"customFields":{"说明":"私密哨兵"}})).unwrap(),write_guard(&st, &Uuid::new_v4().to_string())).unwrap();
    }
    let person = |org: &str| {
        st.contacts
            .iter()
            .find(|p| p.org.as_deref() == Some(org))
            .unwrap()
            .id
            .clone()
    };
    let (x, y) = (person("甲单位"), person("乙单位"));
    for (id, person, role) in [(&a, &x, "校核"), (&a, &y, "设计"), (&b, &x, "交付")] {
        st = h
            .hub_contact_assign(
                s,
                from_value(json!({"projectId":id,"contactId":person,"role":role,"kind":"project"}))
                    .unwrap(),
                write_guard(&st, &Uuid::new_v4().to_string()),
            )
            .unwrap();
    }
    review(&h, &st, &a, "首轮审查");
    let p = preview(&h, s, &query(&st)).unwrap();
    assert_eq!(p["year"], 2024);
    assert_eq!(p["projectCount"], 2);
    for (i, kind, count) in [(0, "projects", 2), (1, "reviews", 1), (2, "contacts", 3)] {
        let v = &p["sheets"][i];
        assert_eq!(v["kind"], kind);
        assert_eq!(v["count"], count);
        let rows = v["rows"].as_array().unwrap();
        assert_eq!(rows.len(), count);
        assert!(rows
            .iter()
            .all(|r| r.as_array().unwrap().len() == v["columns"].as_array().unwrap().len()));
    }
    let text = p.to_string();
    for allowed in [
        "=1+3",
        "跨年",
        "校核",
        "甲单位",
        "乙单位",
        "设计",
        "交付",
        "首轮审查",
        "未解决",
        "REVIEW_DATE_MISSING",
    ] {
        assert!(text.contains(allowed), "{text}");
    }
    for private in [
        &a,
        &b,
        &x,
        &y,
        "未入选",
        "同名张工",
        "哨兵",
        "00001234",
        "00005678",
    ] {
        assert!(!text.contains(private), "{text}");
    }
}

fn example(h: &Desktop, s: &str) -> HubState {
    h.hub_project_create(s,from_value(json!({"name":"=1+3","startDate":"2024-01-01","dueDate":"2024-12-31","department":"内部部门"})).unwrap()).unwrap()
}
fn issue(h: &Desktop, s: &str, q: &Value) -> (Value, Export) {
    let result = preview(h, s, q).unwrap();
    let input = from_value(json!({"previewId":result["previewId"]})).unwrap();
    (result, input)
}

#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
#[test]
fn annual_ledger_reopens_exact_preview_with_exclusive_publication_and_replay() {
    let home = tempdir().unwrap();
    let out = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = example(&h, s);
    review(&h, &st, &st.projects[0].id, "+1");
    let (p, input) = issue(&h, s, &query(&st));
    let g = write_guard(&st, "publish");
    let check = || h.hub_annual_ledger_check(s, &input, &g).unwrap();
    assert_eq!(check().unwrap(), ("年度台账-2024.xlsx".to_string(), "xlsx"));
    assert!(check().is_ok());
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 0);
    let existing = out.path().join("原表.xlsx");
    fs::write(&existing, b"keep").unwrap();
    let save = |name: &str| h.hub_annual_ledger_export_to(s, &input, &g, &out.path().join(name));
    assert!(matches!(
        save("原表.xlsx"),
        Err(Error::Query {
            code: "TARGET_EXISTS"
        })
    ));
    assert_eq!(fs::read(existing).unwrap(), b"keep");
    assert!(save("错.docx").is_err());
    let saved = save("报告.xlsx").unwrap();
    assert_eq!(check().unwrap_err(), saved);
    assert_eq!(save("副本.xlsx").unwrap(), saved);
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 2);
    let bytes = fs::read(out.path().join("报告.xlsx")).unwrap();
    let reopened = weave_preview::documents::extract_office_zip_preview("xlsx", &bytes).unwrap();
    assert_eq!(reopened.sheets.len(), 3);
    for (sheet, preview) in reopened.sheets.iter().zip(p["sheets"].as_array().unwrap()) {
        assert_eq!(sheet.name, preview["name"]);
        assert_eq!(json!(sheet.rows[0]), preview["columns"]);
        assert_eq!(json!(&sheet.rows[1..]), preview["rows"]);
    }
    let (_, second) = issue(&h, s, &query(&st));
    assert!(matches!(
        h.hub_annual_ledger_check(s, &second, &g),
        Err(Error::Query {
            code: "OPERATION_CONFLICT"
        })
    ));
}

#[test]
fn annual_ledger_checks_independent_reviews_and_revokes_old_or_foreign_tickets() {
    let home = tempdir().unwrap();
    let out = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let page = h
        .selected(s, h.begin(s).unwrap(), Some(out.path()))
        .unwrap()
        .unwrap();
    let peer = h.window(&h.detach(s, &page.cursor, None).unwrap()).unwrap();
    let st = example(&h, s);
    let id = &st.projects[0].id;
    review(&h, &st, id, "第一版");
    let g = write_guard(&st, "confirm");
    let q = query(&st);
    let (_, first) = issue(&h, s, &q);
    let (_, second) = issue(&h, s, &q);
    assert!(h.hub_annual_ledger_check(s, &first, &g).is_err());
    assert!(peer.hub_annual_ledger_check(s, &second, &g).is_err());
    assert!(h.hub_annual_ledger_check(s, &second, &g).unwrap().is_ok());
    review(&h, &st, id, "不同审查");
    let file = out.path().join("台账.xlsx");
    assert!(h
        .hub_annual_ledger_export_to(s, &second, &g, &file)
        .is_err());
    let mut projects = q.clone();
    projects["sheets"] = json!(["projects"]);
    let (one, third) = issue(&h, s, &projects);
    assert_eq!(one["sheets"].as_array().unwrap().len(), 1);
    review(&h, &st, id, "此表未启用");
    assert!(h.hub_annual_ledger_check(s, &third, &g).unwrap().is_ok());
    example(&peer, s);
    assert!(h.hub_annual_ledger_export_to(s, &third, &g, &file).is_err());
    assert!(preview(&h, s, &q).is_err());
    assert!(!file.exists());
}

fn hide(h: &Desktop, s: &str, st: &HubState, keys: &[&str]) -> HubState {
    let mut prefs = st.prefs.clone();
    for key in keys {
        prefs.field_labels.insert(
            (*key).into(),
            HubFieldDisplay {
                label: (*key).into(),
                visibility: "hidden".into(),
            },
        );
    }
    h.hub_prefs_save(s, prefs).unwrap()
}

#[test]
fn annual_ledger_redacts_private_aliases_and_honors_hidden_members() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = example(&h, s);
    let st=h.hub_contact_upsert(s,from_value(json!({"name":"方   琳","org":"方琳工作室","title":"站长","phone":"01088886666","customFields":{"编号":"青山园区"}})).unwrap(),write_guard(&st,"person")).unwrap();
    let st=h.hub_contact_assign(s,from_value(json!({"projectId":st.projects[0].id,"contactId":st.contacts[0].id,"role":"工程 010-88886666","kind":"project"})).unwrap(),write_guard(&st,"role")).unwrap();
    review(&h, &st, &st.projects[0].id, "青山园区送审");
    let st = hide(&h, s, &st, &["name", "startDate", "dueDate"]);
    let p = preview(&h, s, &query(&st)).unwrap();
    let text = p.to_string();
    for private in [
        "方琳",
        "青山园区",
        "88886666",
        "=1+3",
        "2024-01-01",
        "2024-12-31",
        "内部部门",
    ] {
        assert!(!text.contains(private), "{text}");
    }
    assert!(text.contains("站长") && text.contains("REDACTED"));
    let st = hide(&h, s, &st, &["members"]);
    let p = preview(&h, s, &query(&st)).unwrap();
    assert_eq!(p["sheets"][2]["count"], 1);
    assert!(!p.to_string().contains("站长"));
}

#[test]
fn annual_ledger_separates_same_name_projects_and_enforces_selection_and_mode() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    example(&h, s);
    let st = example(&h, s);
    let q = query(&st);
    let first = &st.projects[0].id;
    let last = &st.projects[1].id;
    review(&h, &st, first, "只属甲");
    let p = preview(&h, s, &q).unwrap();
    assert_eq!(p["sheets"][0]["count"], 2);
    assert_eq!(p["sheets"][1]["rows"][0][0], p["sheets"][0]["rows"][0][0]);
    assert_ne!(p["sheets"][0]["rows"][0][0], p["sheets"][0]["rows"][1][0]);
    let mut other = q.clone();
    other["projectIds"] = json!([last]);
    other["sheets"] = json!(["reviews"]);
    let other = preview(&h, s, &other).unwrap();
    assert_eq!(other["projectCount"], 1);
    assert_eq!(other["sheets"][0]["count"], 0);
    assert!(!other.to_string().contains("只属甲"));
    for (key, bad) in [
        ("spaceId", json!("foreign")),
        ("year", json!(1899)),
        ("year", json!(10000)),
        ("sheets", json!([])),
        ("sheets", json!(["contacts", "contacts"])),
        ("projectIds", json!([])),
        ("projectIds", json!([first, first])),
        ("projectIds", json!([first, "ghost"])),
    ] {
        let mut invalid = q.clone();
        invalid[key] = bad;
        assert!(preview(&h, s, &invalid).is_err(), "{invalid}");
    }
    let (_, ticket) = issue(&h, s, &q);
    let guard = write_guard(&st, "old");
    let ro = h
        .change(|store| store.set_mode(s, AccessMode::ReadOnly))
        .unwrap();
    assert!(h.hub_annual_ledger_check(s, &ticket, &guard).is_err());
    let (_, ticket) = issue(&h, &ro.session, &q);
    assert!(h
        .hub_annual_ledger_check(&ro.session, &ticket, &guard)
        .is_err());
}

fn register(h: &Desktop, s: &str, st: &HubState, op: &str, input: &Value) -> Result<Value> {
    h.hub_annual_review_register(s, from_value(input.clone()).unwrap(), write_guard(st, op))
        .map(|v| json!(v))
}
fn registration(st: &HubState) -> Value {
    json!({"projectId":st.projects[0].id,"title":"图纸评审","stage":"施工","scheduledDate":"2024-02-29","submittedSnapshotId":"手工送审 V3"})
}
#[test]
fn annual_ledger_registers_real_reviews_without_seed_data_and_replays_after_reopen() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = example(&h, s);
    let q = query(&st);
    let (empty, old) = issue(&h, s, &q);
    assert_eq!(empty["sheets"][1]["count"], 0);
    let mut request = registration(&st);
    let first = register(&h, s, &st, "first", &request).unwrap();
    assert!(first["commentId"].is_null());
    assert!(h
        .hub_annual_ledger_check(s, &old, &write_guard(&st, "export"))
        .is_err());
    request["initialComment"] = json!("校核标注");
    assert!(matches!(
        register(&h, s, &st, "first", &request),
        Err(Error::Query {
            code: "OPERATION_CONFLICT"
        })
    ));
    let second = register(&h, s, &st, "second", &request).unwrap();
    assert_ne!(first["reviewId"], second["reviewId"]);
    assert!(second["commentId"].is_string());
    let actual = h.saved_contact_reviews(&st.space_id).unwrap();
    assert_eq!(actual.len(), 2);
    assert_eq!(actual[0].submitted_snapshot_id, "手工送审 V3");
    assert_eq!(actual[0].project_id.as_ref().unwrap(), &st.projects[0].id);
    assert!(actual[0].comments.is_empty());
    assert_eq!(actual[1].comments[0].original_text, "校核标注");
    assert_eq!(actual[1].comments[0].status, CommentStatus::Pending);
    assert!(actual[1].comments[0].rounds.is_empty());
    let path = h
        .root
        .join("suite-state")
        .join(format!("{}-work-suite.json", st.space_id));
    let disk: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(disk["workItems"], json!([]));
    let p = preview(&h, s, &q).unwrap();
    assert_eq!(p["sheets"][1]["count"], 2);
    let rows = p["sheets"][1]["rows"].as_array().unwrap();
    assert_eq!(
        &rows[0].as_array().unwrap()[5..],
        &["2024-02-29", "0", "0", "0"]
    );
    assert_eq!(
        &rows[1].as_array().unwrap()[5..],
        &["2024-02-29", "1", "0", "1"]
    );
    assert!(!p.to_string().contains("校核标注"));
    assert!(!p.to_string().contains("手工送审"));
    let settings = h.work_calendar_settings_read(s).unwrap();
    h.work_calendar_settings_save(s, settings).unwrap();
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    assert_eq!(register(&h, s, &st, "second", &request).unwrap(), second);
    assert_eq!(h.saved_contact_reviews(&st.space_id).unwrap().len(), 2);
}
fn people(h: &Desktop, s: &str) -> HubState {
    example(h, s);
    let mut st = example(h, s);
    for (name, unit, title) in [
        ("施甲", "青岚院", "首席审图师"),
        ("施乙", "星洲院", "分院总工"),
        ("施丙", "星河所", "核算师"),
    ] {
        st = h
            .hub_contact_upsert(
                s,
                from_value(json!({"name":name,"org":unit,"title":title})).unwrap(),
                write_guard(&st, &Uuid::new_v4().to_string()),
            )
            .unwrap();
    }
    let id = &st.projects[0].id;
    let person = |unit: &str| {
        st.contacts
            .iter()
            .find(|a| a.org.as_deref() == Some(unit))
            .unwrap()
            .id
            .clone()
    };
    let st = h
        .hub_project_update(
            s,
            id,
            from_value(json!({"ownerContactId":person("青岚院")})).unwrap(),
        )
        .unwrap();
    h.hub_contact_assign(
        s,
        from_value(
            json!({"projectId":id,"contactId":person("星洲院"),"role":"负责人","kind":"project"}),
        )
        .unwrap(),
        write_guard(&st, "assign"),
    )
    .unwrap()
}

#[test]
fn annual_ledger_separates_owner_identity_from_a_label() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = people(&h, s);
    let p = preview(&h, s, &query(&st)).unwrap();
    let contacts = &p["sheets"][2];
    assert_eq!(contacts["columns"][6], "项目负责人");
    assert_eq!(contacts["count"], 2);
    let rows = contacts["rows"].as_array().unwrap();
    for (org, role, owner) in [("星洲院", "负责人", "否"), ("青岚院", "", "是")] {
        let row = rows.iter().find(|r| r[3] == org).unwrap();
        assert_eq!(row[5], role);
        assert_eq!(row[6], owner);
    }
    let st = hide(&h, s, &st, &["members"]);
    let p = preview(&h, s, &query(&st)).unwrap();
    for row in p["sheets"][2]["rows"].as_array().unwrap() {
        assert!(row.as_array().unwrap()[3..].iter().all(|v| v == "已隐去"));
    }
}

#[test]
fn annual_ledger_hidden_person_facts_stay_private_when_only_other_tables_are_requested() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = people(&h, s);
    let id = &st.projects[1].id;
    let st = h
        .hub_project_update(
            s,
            id,
            from_value(json!({"name":"青岚院文档","code":"星洲院编号","projectType":"星河所"}))
                .unwrap(),
        )
        .unwrap();
    let st = hide(&h, s, &st, &["members"]);
    let mut r = registration(&st);
    r["projectId"] = json!(id);
    r["title"] = json!("首席审图师与分院总工");
    r["stage"] = json!("负责人审查");
    register(&h, s, &st, "private", &r).unwrap();
    let mut q = query(&st);
    for sheets in [
        json!(["reviews"]),
        json!(["projects"]),
        json!(["projects", "contacts", "reviews"]),
    ] {
        q["sheets"] = sheets;
        let p = preview(&h, s, &q).unwrap();
        let text = p.to_string();
        for word in ["青岚院", "星洲院", "首席审图师", "分院总工", "负责人审查"]
        {
            assert!(!text.contains(word), "{text}");
        }
        if text.contains("项目类型") {
            assert!(text.contains("星河所"));
        }
    }
}

#[test]
fn annual_ledger_registration_rejects_bad_input_stale_project_and_wrong_space_without_writes() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = example(&h, s);
    let request = registration(&st);
    let invalid = |key: &str, value: Value| {
        let mut input = request.clone();
        input[key] = value;
        assert!(register(&h, s, &st, "retry", &input).is_err(), "{key}");
    };
    invalid("scheduledDate", json!("1969-12-31"));
    invalid("scheduledDate", json!("2023-02-29"));
    invalid("title", json!("   "));
    invalid("stage", json!("阶".repeat(129)));
    invalid("projectId", json!("missing"));
    invalid("submittedSnapshotId", json!("\t"));
    invalid("initialComment", json!("a".repeat(4097)));
    let mut foreign = write_guard(&st, "retry");
    foreign.space_id = "other-space".into();
    assert!(h
        .hub_annual_review_register(s, from_value(request.clone()).unwrap(), foreign)
        .is_err());
    assert!(register(&h, s, &st, "bad/op", &request).is_err());
    let updated = example(&h, s);
    assert!(matches!(
        register(&h, s, &st, "retry", &request),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    let ro = h
        .change(|store| store.set_mode(s, AccessMode::ReadOnly))
        .unwrap();
    assert!(register(&h, &ro.session, &updated, "retry", &request).is_err());
    assert!(h.saved_contact_reviews(&st.space_id).unwrap().is_empty());
    assert!(!home
        .path()
        .join("suite-state")
        .join(format!("{}-work-suite.json", st.space_id))
        .exists());
}

#[test]
fn annual_ledger_concurrent_registration_retains_existing_reviews_and_calendar_receipts() {
    let home = tempdir().unwrap();
    let folder = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = example(&h, s);
    review(&h, &st, &st.projects[0].id, "既有场次");
    let old = h.saved_contact_reviews(&st.space_id).unwrap();
    let page = h
        .selected(s, h.begin(s).unwrap(), Some(folder.path()))
        .unwrap()
        .unwrap();
    let peer = h.window(&h.detach(s, &page.cursor, None).unwrap()).unwrap();
    let mut a = registration(&st);
    a["initialComment"] = json!("复核");
    a["scheduledDate"] = json!("2024-01-01");
    let mut b = registration(&st);
    b["scheduledDate"] = json!("2024-12-31");
    let (one, two) = std::thread::scope(|scope| {
        let left = scope.spawn(|| register(&h, s, &st, "one", &a).unwrap());
        let right = scope.spawn(|| register(&peer, s, &st, "two", &b).unwrap());
        (left.join().unwrap(), right.join().unwrap())
    });
    let reviews = h.saved_contact_reviews(&st.space_id).unwrap();
    assert_eq!(reviews.len(), 4);
    assert_eq!(&reviews[..2], &old);
    let id = one["reviewId"].as_str().unwrap();
    let c = one["commentId"].as_str().unwrap();
    let session = h.work_review_session_read(s, "", Some(id)).unwrap();
    assert_eq!(session.comments[0].anchor_record_id, format!("review:{id}"));
    h.work_review_comment_transition(s, "", id, c, "inProgress", Some("整改"))
        .unwrap();
    assert_eq!(register(&peer, s, &st, "one", &a).unwrap(), one);
    assert_eq!(register(&h, s, &st, "two", &b).unwrap(), two);
    let p = preview(&h, s, &query(&st)).unwrap();
    let sheet = &p["sheets"][1];
    assert_eq!(sheet["count"], 3);
    assert_eq!(sheet["rows"][0][5], "2024-01-01");
    assert_eq!(sheet["rows"][2][5], "2024-12-31");
    assert_eq!(sheet["rows"][0][8], "1");
    assert_eq!(h.saved_contact_reviews(&st.space_id).unwrap().len(), 4);
}

#[test]
fn annual_ledger_reviews_extend_only_selected_projects_and_invalidate_prior_preview() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = people(&h, s);
    let mut q = query(&st);
    q["year"] = json!(2027);
    q["projectIds"] = json!([st.projects[0].id]);
    let (initial, ticket) = issue(&h, s, &q);
    assert_eq!(initial["projectCount"], 0);
    assert!(!initial.to_string().contains("REVIEW_EXTENDS_SCOPE"));
    let g = write_guard(&st, "export-before-register");
    let mut item = registration(&st);
    item["scheduledDate"] = json!("2027-01-01");
    item["projectId"] = json!(st.projects[1].id);
    item["title"] = json!("未勾选的审查");
    register(&h, s, &st, "unselected", &item).unwrap();
    assert!(h.hub_annual_ledger_check(s, &ticket, &g).unwrap().is_ok());
    item["projectId"] = json!(st.projects[0].id);
    item["title"] = json!("补充会审");
    register(&h, s, &st, "supplemental", &item).unwrap();
    assert!(h.hub_annual_ledger_check(s, &ticket, &g).is_err());
    let p = preview(&h, s, &q).unwrap();
    assert_eq!(p["projectCount"], 1);
    assert!(p.to_string().contains("REVIEW_EXTENDS_SCOPE"));
    assert!(!p.to_string().contains("PROJECTS_EXCLUDED"));
    assert!(!p.to_string().contains("未勾选的审查"));
    for (i, count) in [(0, 1), (1, 1), (2, 2)] {
        assert_eq!(p["sheets"][i]["count"], count);
        assert_eq!(p["sheets"][i]["rows"][0][0], "P001");
    }
    assert_eq!(p["sheets"][1]["rows"][0][5], "2027-01-01");
    q["sheets"] = json!(["reviews"]);
    let r = preview(&h, s, &q).unwrap();
    assert_eq!(r["sheets"][0], p["sheets"][1]);
    q["sheets"] = json!(["projects", "contacts"]);
    let omitted = preview(&h, s, &q).unwrap();
    assert_eq!(omitted["projectCount"], 0);
    assert_eq!(omitted["sheets"][1]["count"], 0);
    assert!(!omitted.to_string().contains("REVIEW_EXTENDS_SCOPE"));
    q["sheets"] = json!(["reviews", "projects"]);
    q["year"] = json!(2024);
    let original = preview(&h, s, &q).unwrap();
    assert_eq!(original["projectCount"], 1);
    assert_eq!(original["sheets"][1]["count"], 0);
    assert!(!original.to_string().contains("REVIEW_EXTENDS_SCOPE"));
}
