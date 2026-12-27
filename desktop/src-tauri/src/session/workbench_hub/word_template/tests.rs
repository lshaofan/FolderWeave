use super::*;
use crate::session::workbench_hub::tests::write_guard;
use serde_json::{from_value, json, Value};
use tempfile::tempdir;
#[test]
#[ignore = "使用指定的实际 DOCX 合成样本，另存至本轮临时目录"]
fn word_template_v1_guards_exact_bytes_window_revisions_and_replay() {
    let home = tempdir().unwrap();
    let dest = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let page = h
        .selected(s, h.begin(s).unwrap(), Some(dest.path()))
        .unwrap()
        .unwrap();
    let peer = h.window(&h.detach(s, &page.cursor, None).unwrap()).unwrap();
    let st = h
        .hub_project_create(
            s,
            HubProjectCreateInput {
                name: "样机资料".into(),
                code: "XD-28".into(),
                department: "甲 & 乙 <联合>".into(),
                notes: "内部报价绝不自动公开".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let id = &st.projects[0].id;
    let files = PathBuf::from(std::env::var_os("WEAVE_WORD").unwrap());
    let source = fs::read(files.join("情况说明.docx")).unwrap();
    let query = |state: &HubState, name: &str, mappings: Value, private: bool| {
        from_value(json!({"spaceId":state.space_id,"expectedRevision":state.revision,"projectId":id,"templateBase64":BASE64_STANDARD.encode(fs::read(files.join(name)).unwrap()),"mappings":mappings,"includeSensitive":private})).unwrap()
    };
    for name in ["宏标志.docx", "外部引用.docx"] {
        assert!(matches!(
            h.hub_word_template_preview(s, query(&st, name, json!({}), false)),
            Err(Error::Query {
                code: "UNSAFE_TEMPLATE"
            })
        ));
    }
    let prepare = |st: &HubState, mapping: Value, private: bool| {
        h.hub_word_template_preview(s, query(st, "情况说明.docx", mapping, private))
            .unwrap()
    };
    let old = prepare(&st, json!({"missing":"notes"}), false);
    assert!(!json!(&old).to_string().contains("内部报价"));
    assert!(old
        .fields
        .iter()
        .any(|f| f.key == "missing" && f.status == "sensitive" && f.value.is_none()));
    assert!(old
        .fields
        .iter()
        .any(|f| f.key == "project.client" && f.status == "unknown"));
    let new = h
        .hub_project_update(
            s,
            id,
            HubProjectUpdateInput {
                code: Some("XD-29".into()),
                ..Default::default()
            },
        )
        .unwrap();
    let op = write_guard(&new, "fill");
    let target = dest.path().join("导出.docx");
    assert!(h
        .hub_word_template_export_to(
            s,
            &Input {
                preview_id: old.preview_id
            },
            &op,
            &target
        )
        .is_err());
    let review = prepare(&new, json!({"project.client":"department"}), true);
    assert!(!json!(&review).to_string().contains("内部报价"));
    let field = |key: &str| review.fields.iter().find(|f| f.key == key).unwrap();
    assert_eq!(field("project.name").count, 4);
    assert_eq!(field("project.code").value.as_deref(), Some("XD-29"));
    assert_eq!(
        field("project.client").value.as_deref(),
        Some("甲 & 乙 <联合>")
    );
    let input = from_value(json!({"previewId":review.preview_id})).unwrap();
    assert!(peer
        .hub_word_template_export_to(s, &input, &op, &target)
        .is_err());
    assert!(!target.exists());
    let occupied = dest.path().join("不可覆盖.docx");
    fs::write(&occupied, b"kept").unwrap();
    assert!(matches!(
        h.hub_word_template_export_to(s, &input, &op, &occupied),
        Err(Error::Query {
            code: "TARGET_EXISTS"
        })
    ));
    let saved = h
        .hub_word_template_export_to(s, &input, &op, &target)
        .unwrap();
    assert_eq!(json!(saved), json!({"saved":true,"fileName":"导出.docx"}));
    let retry = dest.path().join("不能重发.docx");
    assert_eq!(
        h.hub_word_template_export_to(s, &input, &op, &retry)
            .unwrap(),
        saved
    );
    assert!(!retry.exists());
    assert_eq!(fs::read(occupied).unwrap(), b"kept");
    let rendered =
        weave_preview::office::isolated("docx", &fs::read(&target).unwrap(), || true, true)
            .unwrap();
    let visible = serde_json::to_string(&rendered).unwrap();
    for value in ["样机资料", "XD-29", "甲 & 乙 <联合>", "{{missing}}"] {
        assert!(visible.contains(value), "{value}");
    }
    assert!(!visible.contains("内部报价"));
    assert_eq!(fs::read(files.join("情况说明.docx")).unwrap(), source);
    assert_eq!(h.hub_state_read(s).unwrap().revision, new.revision);
    let ro = h
        .change(|store| store.set_mode(s, AccessMode::ReadOnly))
        .unwrap();
    let view = h
        .hub_word_template_preview(&ro.session, query(&new, "情况说明.docx", json!({}), false))
        .unwrap();
    assert!(h
        .hub_word_template_export_to(
            &ro.session,
            &Input {
                preview_id: view.preview_id
            },
            &op,
            &retry
        )
        .is_err());
    assert!(!retry.exists());
}

#[test]
fn blank_docx_must_have_a_current_explicit_preview_and_native_destination() {
    let home = tempdir().unwrap();
    let dest = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h
        .hub_project_create(
            s,
            HubProjectCreateInput {
                name: "项目".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let op = write_guard(&st, "template");
    let mut q = json!({"spaceId":st.space_id,"expectedRevision":st.revision,"projectId":st.projects[0].id,"templateBase64":BASE64_STANDARD.encode(weave_preview::blank::docx().unwrap())});
    let preview = |q: &Value| Input {
        preview_id: h
            .hub_word_template_preview(s, from_value(q.clone()).unwrap())
            .unwrap()
            .preview_id,
    };
    let old = preview(&q);
    let current = preview(&q);
    assert!(h.hub_word_template_check(s, &old, &op).is_err());
    for _ in 0..2 {
        assert!(h.hub_word_template_check(s, &current, &op).unwrap().is_ok());
        assert_eq!(fs::read_dir(dest.path()).unwrap().count(), 0);
    }
    assert!(h
        .hub_word_template_export_to(s, &current, &op, &dest.path().join("伪装.docm"))
        .is_err());
    assert_eq!(fs::read_dir(dest.path()).unwrap().count(), 0);
    let bytes = h
        .active(s)
        .unwrap()
        .window(&h.label)
        .unwrap()
        .word_template
        .issued
        .as_ref()
        .unwrap()
        .bytes
        .clone();
    let output = dest.path().join("新文档.docx");
    h.hub_word_template_export_to(s, &current, &op, &output)
        .unwrap();
    assert_eq!(fs::read(output).unwrap(), bytes);
    let other = preview(&q);
    assert!(matches!(
        h.hub_word_template_check(s, &other, &op),
        Err(Error::Query {
            code: "OPERATION_CONFLICT"
        })
    ));
    q["path"] = json!("任意路径");
    assert!(from_value::<Query>(q).is_err());
    assert!(from_value::<Input>(json!({"previewId":other.preview_id,"path":"bad"})).is_err());
}

#[test]
#[ignore = "另需指定含模板静态隐私、停用页眉页脚、文本框的隔离样本目录"]
fn private_word_template_parts_are_never_project_field_opt_in() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h
        .hub_project_create(
            s,
            HubProjectCreateInput {
                name: "项目".into(),
                code: "A-5".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let dir = PathBuf::from(std::env::var_os("WEAVE_PRIVATE_WORD").unwrap());
    let preview =
        |name: &str| {
            h.hub_word_template_preview(s, from_value(json!({
        "spaceId":st.space_id,"expectedRevision":st.revision,"projectId":st.projects[0].id,
        "templateBase64":BASE64_STANDARD.encode(fs::read(dir.join(name)).unwrap()),
        "includeSensitive":true
    })).unwrap())
        };
    for file in [
        "邮箱.docx",
        "路径.docx",
        "内部批注.docx",
        "隐藏首页.docx",
        "隐藏偶页.docx",
    ] {
        assert!(
            matches!(
                preview(file),
                Err(Error::Query {
                    code: "UNSAFE_TEMPLATE"
                })
            ),
            "{file}"
        );
    }
    let result = preview("嵌套段落.docx").unwrap();
    for k in ["name", "code", "unknown_after_frame"] {
        assert_eq!(result.fields.iter().find(|f| f.key == k).unwrap().count, 1);
    }
    assert_eq!(preview("元数据.docx").unwrap().fields.len(), 4);
}

#[test]
#[ignore = "使用真实含项目编号的合成模板"]
fn hidden_fields_need_opt_in_for_automatic_and_manual_mappings() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h
        .hub_project_create(
            s,
            HubProjectCreateInput {
                name: "项目".into(),
                code: "HIDDEN-123".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let mut prefs = st.prefs;
    prefs.field_labels.insert(
        "code".into(),
        HubFieldDisplay {
            label: "项目编号".into(),
            visibility: "hidden".into(),
        },
    );
    let st = h.hub_prefs_save(s, prefs).unwrap();
    let path = PathBuf::from(std::env::var_os("WEAVE_WORD").unwrap()).join("情况说明.docx");
    for opted in [false, true] {
        let result = h.hub_word_template_preview(s, from_value(json!({
            "spaceId":st.space_id, "expectedRevision":st.revision, "projectId":st.projects[0].id,
            "templateBase64":BASE64_STANDARD.encode(fs::read(&path).unwrap()),
            "mappings":{"missing":"code"}, "includeSensitive":opted
        })).unwrap()).unwrap();
        for key in ["project.code", "missing"] {
            let field = result.fields.iter().find(|f| f.key == key).unwrap();
            assert!(field.sensitive);
            assert_eq!(field.status, if opted { "filled" } else { "sensitive" });
            assert_eq!(field.value.as_deref(), opted.then_some("HIDDEN-123"));
        }
    }
}

#[test]
#[ignore = "需要组合邮箱与别名禁用页眉的隔离样本"]
fn assembled_addresses_are_not_covered_by_approval_for_another_field() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h
        .hub_project_create(
            s,
            HubProjectCreateInput {
                name: "项目".into(),
                code: "alice".into(),
                department: "alice@example.invalid".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let root = PathBuf::from(std::env::var_os("WEAVE_EXTRA_WORD").unwrap());
    let preview =
        |path: &Path| {
            h.hub_word_template_preview(s,from_value(json!({
        "spaceId":st.space_id,"projectId":st.projects[0].id,"expectedRevision":st.revision,
        "includeSensitive":true,"mappings":{"project.client":"department"},
        "templateBase64":BASE64_STANDARD.encode(fs::read(path).unwrap())
    })).unwrap())
        };
    for n in ["组合邮箱.docx", "别名首页.docx"] {
        assert!(
            matches!(
                preview(&root.join(n)),
                Err(Error::Query {
                    code: "UNSAFE_TEMPLATE"
                })
            ),
            "{n}"
        );
    }
    let sample = PathBuf::from(std::env::var_os("WEAVE_WORD").unwrap()).join("情况说明.docx");
    let result = preview(&sample).unwrap();
    assert!(result.fields.iter().any(|f| f.key == "project.client"
        && f.sensitive
        && f.value.as_deref() == Some("alice@example.invalid")));
}
