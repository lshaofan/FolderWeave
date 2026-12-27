use super::*;

fn cached(h: &Desktop, s: &str) -> Value {
    json!(
        h.active(s)
            .unwrap()
            .window(&h.label)
            .unwrap()
            .project_template
            .loaded
            .as_ref()
            .unwrap()
            .package
    )
}
fn import(h: &Desktop, s: &str, st: &HubState, p: &Value) -> Result<Value> {
    prepare(h, s, st, json!({"kind":"package","text":p.to_string()}))
}
fn again(h: &Desktop, s: &str, st: &HubState, id: &str) -> Value {
    prepare(
        h,
        s,
        st,
        json!({"kind":"project","projectId":id,"name":"复用模板"}),
    )
    .unwrap()
}
fn map(h: &Desktop, s: &str, st: &HubState, t: &Value, roles: Value, refs: Value) -> Value {
    json!(h.hub_project_template_preview(s,from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision,"templateId":t["templateId"],"name":"复用一次","startDate":"2029-02-26","roleMappings":roles,"referenceMappings":refs})).unwrap()).unwrap())
}

#[test]
fn review_exposes_owner_type_and_all_editable_values_and_forged_labels_fail() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = seed(&h, s);
    let t = extract(&h, s, &st);
    let mut p = cached(&h, s);
    p["workbench"]["projectType"] = json!("工艺设计");
    p["fieldDefinitions"][0]["options"] = json!(["重点区域"]);
    p["workbench"]["tasks"][0]["subtasks"] = json!(["逐项检查"]);
    let summary = import(&h, s, &st, &p).unwrap();
    assert_eq!(summary["projectType"], "工艺设计");
    assert_eq!(summary["ownerRole"], t["roles"][0]["id"]);
    assert!(summary["additionalTexts"]
        .as_array()
        .unwrap()
        .contains(&json!("重点区域")));
    assert_eq!(summary["tasks"][0]["subtasks"], json!(["逐项检查"]));
    for (key, value) in [
        ("/workbench/ownerRole", t["roles"][1]["id"].clone()),
        ("/workbench/ownerRole", Value::Null),
        ("/workbench/roles/1/label", json!("负责人")),
        ("/workbench/tasks/0/subtasks", json!(["甲方敏感部门"])),
        (
            "/workbench/references",
            json!([{"id":"r","label":"额外引用"}]),
        ),
    ] {
        let mut doc = p.clone();
        *doc.pointer_mut(key).unwrap() = value;
        assert!(import(&h, s, &st, &doc).is_err(), "{key}");
    }
}

#[test]
fn generated_project_keeps_unmapped_slot_and_never_exports_mapped_contact() {
    let home = tempdir().unwrap();
    let out = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = seed(&h, s);
    let t = extract(&h, s, &st);
    let plan = review(&h, s, &st, &t, "另一个项目");
    let done = apply(&h, s, &st, &plan, "mapped").unwrap();
    let pid = done.related_project_id.as_ref().unwrap();
    let new = again(&h, s, &done, pid);
    assert_eq!(new["roles"], t["roles"]);
    assert_eq!(new["tasks"], t["tasks"]);
    h.hub_package_export_to(s, out.path(), &HubPackageExportOptions::default())
        .unwrap();
    let folder = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let raw = fs::read_to_string(folder.join("data.json")).unwrap();
    assert!(!raw.contains("测试联系人") && !raw.contains(&st.contacts[0].id));
    assert!(
        !raw.contains("templateBindings") && !json!(done).to_string().contains("templateBindings")
    );
}

#[test]
fn same_contact_same_role_is_a_preview_conflict_but_different_roles_survive() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = seed(&h, s);
    let cid = &st.contacts[0].id;
    extract(&h, s, &st);
    let mut p = cached(&h, s);
    p["workbench"]["roles"] = json!([{"id":"role1","label":"负责人"},{"id":"role2","label":"机电校核"},{"id":"role3","label":"机电校核"}]);
    let t = import(&h, s, &st, &p).unwrap();
    let conflict = map(&h, s, &st, &t, json!({"role2":cid,"role3":cid}), json!({}));
    assert_eq!(conflict["conflicts"], json!(["DUPLICATE_ASSIGNMENT"]));
    assert!(apply(&h, s, &st, &conflict, "bad").is_err());
    let plan = map(&h, s, &st, &t, json!({"role1":cid,"role2":cid}), json!({}));
    let done = apply(&h, s, &st, &plan, "good").unwrap();
    let pid = done.related_project_id.as_ref().unwrap();
    let next = again(&h, s, &done, pid);
    assert_eq!(next["roles"], t["roles"]);
    assert_eq!(
        done.contact_assignments
            .iter()
            .filter(|v| v.project_id == *pid)
            .count(),
        2
    );
}

#[test]
fn old_package_and_distinct_duplicate_review_titles_survive_reextraction() {
    use weave_app::work::{calendar::CalendarSettings, review::ReviewSession};
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = seed(&h, s);
    let mut a = ReviewSession::new("同名校核", "审查", "snapshot").unwrap();
    a.project_id = Some(st.projects[0].id.clone());
    let mut b = a.clone();
    b.id = id();
    let doc = json!({"version":1,"workItems":[],"manualProgressPercent":0,"lifecycleStatus":"inProgress","calendarSettings":CalendarSettings::default(),"reviewSessions":[a,b]});
    atomic_write_json(
        &home
            .path()
            .join("suite-state")
            .join(format!("{}-work-suite.json", st.space_id)),
        &doc,
    )
    .unwrap();
    let t = extract(&h, s, &st);
    assert_eq!(t["reviews"], json!(["同名校核", "同名校核"]));
    let mut p = cached(&h, s);
    p.as_object_mut().unwrap().remove("workbench");
    p["directories"] = json!(["标准目录", "标准目录/二级"]);
    p["preservedPlaceholders"]
        .as_array_mut()
        .unwrap()
        .push(json!({"kind":"library","label":"材料图册","reason":"另行关联"}));
    let t = import(&h, s, &st, &p).unwrap();
    let plan = map(&h, s, &st, &t, json!({}), json!({}));
    let done = apply(&h, s, &st, &plan, "again").unwrap();
    let next = again(&h, s, &done, done.related_project_id.as_ref().unwrap());
    for field in [
        "directories",
        "references",
        "reviews",
        "fields",
        "rules",
        "stages",
    ] {
        assert_eq!(next[field], t[field], "{field}");
    }
}

#[test]
fn relabeled_references_keep_one_placeholder_and_assignment_changes_do_not_resurrect() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = seed(&h, s);
    let st = h
        .library_item_upsert(
            s,
            from_value(json!({"title":"本地异名规范"})).unwrap(),
            write_guard(&st, "std"),
        )
        .unwrap();
    extract(&h, s, &st);
    let mut p = cached(&h, s);
    p["preservedPlaceholders"] = json!([{"kind":"library","label":"甲规范","reason":"待核对"},{"kind":"library","label":"乙规范","reason":"待核对"}]);
    p["workbench"]["references"] =
        json!([{"id":"ref1","label":"甲规范"},{"id":"ref2","label":"乙规范"}]);
    p["workbench"]["roles"][1]["label"] = json!("审图师");
    p["workbench"]["tasks"][0]["roleId"] = json!("role2");
    let t = import(&h, s, &st, &p).unwrap();
    let v = map(
        &h,
        s,
        &st,
        &t,
        json!({"role2":st.contacts[0].id}),
        json!({"ref2":st.library_items[0].id}),
    );
    let state = apply(&h, s, &st, &v, "assigned").unwrap();
    let pid = state.related_project_id.unwrap();
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let current = again(&h, s, &st, &pid);
    for field in ["roles", "tasks", "references"] {
        assert_eq!(current[field], t[field], "{field}");
    }
    let assignment = st
        .contact_assignments
        .iter()
        .find(|a| a.project_id == pid)
        .unwrap();
    let unassigned = h
        .hub_contact_unassign(s, &assignment.id, write_guard(&st, "unassign"))
        .unwrap();
    let released = again(&h, s, &unassigned, &pid);
    assert_ne!(released["tasks"][0]["roleId"], "role2");
    let removed = h
        .library_item_upsert(
            s,
            from_value(json!({"id":st.library_items[0].id,"projectIds":[]})).unwrap(),
            write_guard(&unassigned, "unlink"),
        )
        .unwrap();
    let next = h
        .library_item_upsert(
            s,
            from_value(json!({"title":"新的资料","projectIds":[pid]})).unwrap(),
            write_guard(&removed, "other"),
        )
        .unwrap();
    let fresh = again(&h, s, &next, &pid);
    assert_eq!(fresh["references"].as_array().unwrap().len(), 3);
    assert_eq!(fresh["references"][2]["label"], "新的资料");
}

#[test]
fn manual_assignment_retains_distinct_custom_roles_and_private_subtasks_are_scrubbed() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = seed(&h, s);
    let st=h.hub_contact_assign(s,from_value(json!({"kind":"project","contactId":st.contacts[0].id,"role":"材料采购","projectId":st.projects[0].id})).unwrap(),write_guard(&st,"custom")).unwrap();
    let st=h.hub_todo_upsert(s,from_value(json!({"id":st.todos[0].id,"subtasks":[{"title":"测试联系人复核"},{"title":"联系020-88881234"},{"title":"客户预算"},{"title":"公开子项"}]})).unwrap(),write_guard(&st,"children")).unwrap();
    let t = extract(&h, s, &st);
    assert_eq!(t["roles"][2]["label"], "材料采购");
    assert_eq!(
        t["tasks"][0]["subtasks"],
        json!(["子项", "子项", "子项", "公开子项"])
    );
    let mut doc = cached(&h, s);
    doc["workbench"]["tasks"][0]["subtasks"] = json!(["测试联系人复核"]);
    assert!(import(&h, s, &st, &doc).is_err());
}

#[test]
fn hidden_parent_segment_is_one_distinct_directory_for_all_children() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = seed(&h, s);
    extract(&h, s, &st);
    let mut doc = cached(&h, s);
    doc["directories"] = json!(["01", "01/设计", "01/交付", "子目录 1", "子目录 1/公开"]);
    let t = import(&h, s, &st, &doc).unwrap();
    let v=json!(h.hub_project_template_preview(s,from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision,"templateId":t["templateId"],"name":"测试项目","code":"01","startDate":"2029-02-26"})).unwrap()).unwrap());
    let done = apply(&h, s, &st, &v, "copy").unwrap();
    let next = again(&h, s, &done, done.related_project_id.as_ref().unwrap());
    let dirs = next["directories"].as_array().unwrap();
    assert_eq!(dirs.len(), 5);
    let first = dirs[0].as_str().unwrap();
    assert_ne!(first, "01");
    assert_ne!(first, "子目录 1");
    assert_eq!(dirs[1], format!("{first}/设计"));
    assert_eq!(dirs[2], format!("{first}/交付"));
    assert_eq!(dirs[3], "子目录 1");
}

#[test]
fn schema_roundtrip_respects_new_hidden_preferences_and_retains_disabled_rules() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = seed(&h, s);
    let mut prefs = st.prefs.clone();
    prefs.field_labels.insert(
        "projectType".into(),
        HubFieldDisplay {
            label: "分类代称".into(),
            visibility: "visible".into(),
        },
    );
    let st = h.hub_prefs_save(s, prefs.clone()).unwrap();
    let t = extract(&h, s, &st);
    let original = cached(&h, s);
    let v = review(&h, s, &st, &t, "示范甲");
    let done = apply(&h, s, &st, &v, "schema").unwrap();
    let pid = done.related_project_id.as_ref().unwrap();
    again(&h, s, &done, pid);
    let p = cached(&h, s);
    for key in ["fieldDefinitions", "ruleStructures"] {
        assert_eq!(p[key], original[key], "{key}");
    }
    prefs
        .field_labels
        .get_mut("projectType")
        .unwrap()
        .visibility = "hidden".into();
    prefs.field_labels.get_mut("projectType").unwrap().label = "换名后的隐藏分类".into();
    let st = h.hub_prefs_save(s, prefs).unwrap();
    let new = again(&h, s, &st, pid);
    assert!(!new.to_string().contains("分类代称"));
    assert!(!cached(&h, s).to_string().contains("分类代称"));
    assert!(!json!(st.projects).to_string().contains("分类代称"));
    let out = tempdir().unwrap();
    h.hub_package_export_to(s, out.path(), &Default::default())
        .unwrap();
    let folder = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(!fs::read_to_string(folder.join("data.json"))
        .unwrap()
        .contains("分类代称"));
    let raw = h.load_hub_state_raw(&st.space_id).unwrap();
    assert!(json!(raw.projects).to_string().contains("分类代称"));
}

enum ReturnedPlan {
    Complete,
    Missing,
    VisibleSubset,
    SubsetThenShow,
    EmptyThenShow,
    FullThenHide,
    ClearedSchema,
    Deleted,
}

#[test]
fn newer_package_preserves_only_local_live_slot_bindings() {
    merge_returned_plan(ReturnedPlan::Complete);
}

#[test]
fn old_client_missing_plan_keeps_structure_only_in_the_same_project_generation() {
    merge_returned_plan(ReturnedPlan::Missing);
}

#[test]
fn returning_a_visible_subset_keeps_local_schema_private_and_public_fields_usable() {
    merge_returned_plan(ReturnedPlan::VisibleSubset);
}

#[test]
fn returning_visible_subset_after_unhiding_restores_the_complete_local_schema() {
    merge_returned_plan(ReturnedPlan::SubsetThenShow);
}

#[test]
fn empty_projection_after_unhiding_is_not_an_explicit_schema_deletion() {
    merge_returned_plan(ReturnedPlan::EmptyThenShow);
}

#[test]
fn hiding_after_export_keeps_returned_fields_out_of_the_visible_project() {
    merge_returned_plan(ReturnedPlan::FullThenHide);
}

#[test]
fn explicitly_removed_fields_and_rules_stay_removed() {
    merge_returned_plan(ReturnedPlan::ClearedSchema);
}

#[test]
fn explicit_removal_does_not_revive_the_local_plan() {
    merge_returned_plan(ReturnedPlan::Deleted);
}

fn merge_returned_plan(returned: ReturnedPlan) {
    let home = tempdir().unwrap();
    let out = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = seed(&h, s);
    let st = h
        .library_item_upsert(
            s,
            from_value(json!({"title":"本机独有标题"})).unwrap(),
            write_guard(&st, "ref"),
        )
        .unwrap();
    extract(&h, s, &st);
    let mut p = cached(&h, s);
    p["directories"] = json!(["启动", "启动/图纸"]);
    p["preservedPlaceholders"] = json!([
        {"kind":"library","label":"公共占位","reason":"关联"},
        {"kind":"library","label":"未绑资料","reason":"关联"},
        {"kind":"review","label":"校核占位","reason":"审查"}
    ]);
    p["workbench"]["references"] = json!([
        {"id":"ref1","label":"公共占位"}, {"id":"ref2","label":"未绑资料"}
    ]);
    let t = import(&h, s, &st, &p).unwrap();
    let v = map(
        &h,
        s,
        &st,
        &t,
        json!({"role2":st.contacts[0].id}),
        json!({"ref1":st.library_items[0].id}),
    );
    let st = apply(&h, s, &st, &v, "created").unwrap();
    let pid = st.related_project_id.clone().unwrap();
    let original_prefs = st.prefs.clone();
    let mut hidden = original_prefs.clone();
    let mut keys = vec!["projectType", "department"];
    if matches!(returned, ReturnedPlan::EmptyThenShow) {
        keys.extend(["name", "code", "startDate", "dueDate", "members", "notes"]);
    }
    for key in keys {
        hidden.field_labels.insert(
            key.into(),
            HubFieldDisplay {
                label: format!("隐藏{key}"),
                visibility: "hidden".into(),
            },
        );
    }
    let st = match returned {
        ReturnedPlan::VisibleSubset
        | ReturnedPlan::SubsetThenShow
        | ReturnedPlan::EmptyThenShow => h.hub_prefs_save(s, hidden.clone()).unwrap(),
        _ => st,
    };
    h.hub_package_export_to(s, out.path(), &Default::default())
        .unwrap();
    let st = match returned {
        ReturnedPlan::SubsetThenShow | ReturnedPlan::EmptyThenShow => {
            h.hub_prefs_save(s, original_prefs).unwrap()
        }
        ReturnedPlan::FullThenHide => h.hub_prefs_save(s, hidden).unwrap(),
        _ => st,
    };
    let visible = again(&h, s, &st, &pid);
    let schema = cached(&h, s);
    let dir = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let device = tempdir().unwrap();
    let relay = tempdir().unwrap();
    let dir = if matches!(returned, ReturnedPlan::SubsetThenShow) {
        // 另一台设备只有公开投影，重导出时也不能声称持有完整结构。
        let other = Desktop::new(device.path().into());
        let session = &other.current().unwrap().session;
        let imported = other.hub_package_import_from(session, &dir, None).unwrap();
        let project = imported
            .state
            .projects
            .iter()
            .find(|p| p.id == pid)
            .unwrap();
        assert!(project.details.template_bindings.is_none());
        assert!(!json!(project.details.template_plan)
            .to_string()
            .contains("项目类型"));
        other
            .hub_package_export_to(session, relay.path(), &Default::default())
            .unwrap();
        fs::read_dir(relay.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path()
    } else {
        dir
    };
    let manifest = dir.join("folderweave-package.json");
    let path = dir.join("data.json");
    let mut doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let row = doc["projects"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|v| v["id"] == pid)
        .unwrap();
    row["updatedAt"] = json!(row["updatedAt"].as_u64().unwrap() + 1000);
    row["name"] = json!("他处改名");
    row["templateBindings"] = json!({"assignments":{"forged":0}});
    match returned {
        ReturnedPlan::Complete | ReturnedPlan::FullThenHide => {
            assert_eq!(row["templatePlanSchemaComplete"], true);
        }
        ReturnedPlan::Missing => {
            row.as_object_mut()
                .unwrap()
                .remove("templatePlanSchemaComplete");
            assert!(row
                .as_object_mut()
                .unwrap()
                .remove("templatePlan")
                .is_some());
        }
        ReturnedPlan::EmptyThenShow => {
            assert_eq!(row["templatePlanSchemaComplete"], false);
            assert_eq!(row["templatePlan"]["fields"], json!([]));
            assert_eq!(row["templatePlan"]["rules"], json!([]));
            row.as_object_mut()
                .unwrap()
                .remove("templatePlanSchemaComplete");
        }
        ReturnedPlan::VisibleSubset | ReturnedPlan::SubsetThenShow => {
            assert_eq!(row["templatePlanSchemaComplete"], false);
            let fields = row["templatePlan"]["fields"].as_array().unwrap();
            assert!(fields.contains(&json!("项目编号")));
            assert!(!fields.contains(&json!("项目类型")));
            assert!(t["fields"].as_array().unwrap().contains(&json!("项目类型")));
            let rules = row["templatePlan"]["rules"].as_array().unwrap();
            assert!(!rules.is_empty());
            assert!(rules.len() < t["rules"].as_array().unwrap().len());
        }
        ReturnedPlan::ClearedSchema => {
            assert_eq!(row["templatePlanSchemaComplete"], true);
            row["templatePlan"]["fields"] = json!([]);
            row["templatePlan"]["rules"] = json!([]);
        }
        ReturnedPlan::Deleted => row["templatePlan"] = Value::Null,
    }
    let merge = |doc: &Value| {
        let data = serde_json::to_vec(doc).unwrap();
        fs::write(&path, &data).unwrap();
        let mut meta: HubPackageManifest =
            serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
        meta.data_sha256 = weave_app::sha256_hex(&data);
        fs::write(&manifest, serde_json::to_vec(&meta).unwrap()).unwrap();
        h.hub_package_import_from(s, &dir, None)
    };
    if matches!(returned, ReturnedPlan::Missing) {
        let mut other = doc.clone();
        let row = other["projects"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|v| v["id"] == pid)
            .unwrap();
        row["createdAt"] = json!(row["createdAt"].as_u64().unwrap() + 1);
        let before = fs::read(h.hub_state_path(&st.space_id)).unwrap();
        assert!(merge(&other).is_err());
        assert_eq!(fs::read(h.hub_state_path(&st.space_id)).unwrap(), before);
    }
    let newer = merge(&doc).unwrap().state;
    assert!(newer
        .projects
        .iter()
        .any(|p| p.id == pid && p.name == "他处改名"));
    let raw = h.load_hub_state_raw(&st.space_id).unwrap();
    assert!(!json!(raw).to_string().contains("forged"));
    let local = raw.projects.iter().find(|p| p.id == pid).unwrap();
    if matches!(returned, ReturnedPlan::Deleted) {
        assert!(local.details.template_plan.is_none());
        assert!(local.details.template_bindings.is_none());
        return;
    }
    let next = again(&h, s, &newer, &pid);
    if matches!(returned, ReturnedPlan::ClearedSchema) {
        assert_eq!(next["fields"], json!([]));
        assert_eq!(next["rules"], json!([]));
        assert_eq!(next["references"], visible["references"]);
        return;
    }
    for key in [
        "references",
        "roles",
        "tasks",
        "directories",
        "reviews",
        "fields",
        "rules",
    ] {
        assert_eq!(next[key], visible[key], "{key}");
    }
    for key in ["fieldDefinitions", "ruleStructures"] {
        assert_eq!(cached(&h, s)[key], schema[key], "{key}");
    }
    if matches!(
        returned,
        ReturnedPlan::VisibleSubset | ReturnedPlan::FullThenHide
    ) {
        let plan = local.details.template_plan.as_ref().unwrap();
        assert!(plan.fields.contains(&"项目类型".to_owned()));
        assert_eq!(json!(plan.rules), t["rules"]);
        assert!(!next["fields"]
            .as_array()
            .unwrap()
            .contains(&json!("项目类型")));
        let out = tempdir().unwrap();
        h.hub_package_export_to(s, out.path(), &Default::default())
            .unwrap();
        let folder = fs::read_dir(out.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let exported = fs::read_to_string(folder.join("data.json")).unwrap();
        assert!(!exported.contains("项目类型"));
        assert!(!exported.contains("按对接部门归类"));
    }
}

#[test]
fn review_covers_custom_keys_and_rejects_known_private_identifiers() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = seed(&h, s);
    extract(&h, s, &st);
    let mut doc = cached(&h, s);
    doc["fieldDefinitions"][0]["key"] = json!("wxTeam7788");
    let new = import(&h, s, &st, &doc).unwrap();
    assert!(new["additionalTexts"]
        .as_array()
        .unwrap()
        .contains(&json!("wxTeam7788")));
    let v = review(&h, s, &st, &new, "新建项目");
    let done = apply(&h, s, &st, &v, "assign").unwrap();
    let st = h
        .hub_contact_upsert(
            s,
            from_value(json!({"name":"示例审核员","wechat":"wxTeam7788"})).unwrap(),
            write_guard(&done, "new-person"),
        )
        .unwrap();
    assert!(import(&h, s, &st, &doc).is_err());
    assert!(prepare(
        &h,
        s,
        &st,
        json!({"kind":"project","projectId":done.related_project_id,"name":"另存范本"})
    )
    .is_err());
    doc["fieldDefinitions"][0]["key"] = json!("code");
    for field in [
        "/ruleStructures/0/id",
        "/canvasSkeleton/nodes/0/id",
        "/workbench/roles/1/id",
    ] {
        let mut edited = doc.clone();
        *edited.pointer_mut(field).unwrap() = json!("wxTeam7788");
        assert!(import(&h, s, &st, &edited).is_err(), "{field}");
    }
}

#[test]
fn fixed_role_label_is_not_mistaken_for_a_person_in_round_trip() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = seed(&h, s);
    let st = h
        .hub_contact_upsert(
            s,
            from_value(json!({"name":"负责人"})).unwrap(),
            write_guard(&st, "fixed"),
        )
        .unwrap();
    let t = extract(&h, s, &st);
    let mut p = cached(&h, s);
    let parsed = import(&h, s, &st, &p).unwrap();
    assert_eq!(parsed["roles"], t["roles"]);
    let v = review(&h, s, &st, &parsed, "示例复用");
    let done = apply(&h, s, &st, &v, "use").unwrap();
    let new = again(&h, s, &done, done.related_project_id.as_ref().unwrap());
    assert_eq!(new["roles"], t["roles"]);
    p["workbench"]["tasks"][0]["subtasks"] = json!(["负责人"]);
    assert!(import(&h, s, &done, &p).is_err());
}
