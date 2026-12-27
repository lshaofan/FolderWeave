use super::super::tests::write_guard;
use super::tests::{person, upsert};
use super::*;
use serde_json::{from_value, json};
use tempfile::tempdir;

#[test]
fn preview_is_private_and_confirmation_rejects_changed_rows_stale_views_and_foreign_ids() {
    let home = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let first = upsert(
        &host,
        s,
        &host.hub_state_read(s).unwrap(),
        &person("甲"),
        "create",
    )
    .unwrap();
    let input="id,name,org,phone,roles\r\nforeign,张工,甲,13700000000,审批\r\nforeign,张工,乙,13555555555,审批\r\nforeign, 张工 ,乙,111,其他";
    let preview = |state: &HubState, format: &str, text: &str| {
        host.hub_contacts_import_preview(s,from_value(json!({
        "spaceId":state.space_id,"expectedRevision":state.revision,"format":format,"text":text
    })).unwrap())
    };
    let confirm = |state: &HubState, format: &str, text: &str, id: &str, op: &str| {
        host.hub_contacts_import(
            s,
            from_value(json!({
                "format":format,"text":text,"previewId":id
            }))
            .unwrap(),
            write_guard(state, op),
        )
    };
    assert!(preview(&first, "csv", "name,org\n\"unfinished").is_err());
    assert!(preview(&first, "vcard", "BEGIN:VCARD\nFN:missing-end").is_err());
    let previewed = preview(&first, "csv", input).unwrap();
    assert_eq!((previewed.added, previewed.duplicates), (1, 2));
    assert!(
        previewed.rows[0].duplicate && !previewed.rows[1].duplicate && previewed.rows[2].duplicate
    );
    assert!(!serde_json::to_string(&previewed)
        .unwrap()
        .contains("13555555555"));
    assert_eq!(host.hub_state_read(s).unwrap().revision, first.revision);
    assert!(confirm(&first, "csv", input, "bad", "confirm").is_err());
    assert!(confirm(
        &first,
        "csv",
        &input.replace("13555555555", "222"),
        &previewed.preview_id,
        "confirm"
    )
    .is_err());
    let saved = confirm(&first, "csv", input, &previewed.preview_id, "confirm").unwrap();
    assert_eq!(
        confirm(&first, "csv", input, &previewed.preview_id, "confirm")
            .unwrap()
            .revision,
        saved.revision
    );
    assert_eq!(saved.contacts.len(), 2);
    assert!(saved.contacts.iter().all(|c| c.id != "foreign"));
    assert!(saved.contact_assignments.is_empty());
    assert!(confirm(&saved, "csv", input, &previewed.preview_id, "replay-again").is_err());
    let input="BEGIN:VCARD\r\nVERSION:3.0\r\nUID:foreign\r\nFN:张工\r\nORG:乙\r\nEND:VCARD\r\nBEGIN:VCARD\r\nFN:李工\r\nTEL:13222222222\r\nEND:VCARD\r\n";
    let vcf = preview(&saved, "vcard", input).unwrap();
    assert_eq!((vcf.added, vcf.duplicates), (1, 1));
    let imported = confirm(&saved, "vcard", input, &vcf.preview_id, "vcard").unwrap();
    assert_eq!(imported.contacts.len(), 3);
    assert!(imported
        .contact_book
        .get(&imported.contacts[1].id)
        .unwrap()
        .roles
        .is_empty());
    assert!(!serde_json::to_string(&imported.activities)
        .unwrap()
        .contains("张工"));
}

#[test]
#[cfg(any(windows, target_os = "macos"))]
fn contact_file_export_is_default_private_explicitly_revealed_new_only_and_space_checked() {
    let home = tempdir().unwrap();
    let out = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let initial = host.hub_state_read(s).unwrap();
    let saved = upsert(&host, s, &initial, &person("甲单位"), "create").unwrap();
    let mut formula = person("乙单位");
    formula["name"] = json!("=1+1");
    let current = upsert(&host, s, &saved, &formula, "unsafe").unwrap();
    let export = |session: &str, state: &HubState, format: &str, filename: &str, private: bool| {
        let mut q =
            json!({"spaceId":state.space_id,"expectedRevision":state.revision,"format":format});
        if private {
            q["includePrivate"] = json!(true);
        }
        let preview = host.hub_contacts_export_preview(session, from_value(q.clone()).unwrap())?;
        q["previewId"] = json!(preview.preview_id);
        let path = out.path().join(filename);
        let result = host.hub_contacts_export_to(session, from_value(q).unwrap(), &path);
        if result.is_ok() {
            assert_eq!(fs::read_to_string(path).unwrap(), preview.text);
        }
        result
    };
    assert!(export(s, &saved, "csv", "stale.csv", true).is_err());
    assert!(export(s, &current, "csv", "wrong.vcf", true).is_err());
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 0);
    for (format, file) in [("csv", "目录.csv"), ("vcard", "目录.vcf")] {
        let reply = export(s, &current, format, file, false).unwrap();
        assert_eq!(reply.count, 2);
        let raw = fs::read_to_string(out.path().join(file)).unwrap();
        assert!(raw.contains("张工"));
        if format == "csv" {
            assert!(raw.contains("'=1+1"));
        }
        for secret in [
            "13800001234",
            "private@example.invalid",
            "secret-id",
            "secret-value",
            current.contacts[0].id.as_str(),
        ] {
            assert!(!raw.contains(secret));
        }
        assert!(export(s, &current, format, file, true).is_err());
        assert_eq!(fs::read_to_string(out.path().join(file)).unwrap(), raw);
        let explicit = format!("完整{file}");
        export(s, &current, format, &explicit, true).unwrap();
        let raw = fs::read_to_string(out.path().join(explicit)).unwrap();
        assert!(raw.contains("13800001234") && raw.contains("secret-value"));
    }
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 4);
    let other = host.change(|store| store.create(s, "新空间")).unwrap();
    assert!(export(&other.session, &current, "csv", "foreign.csv", true).is_err());
    assert!(export(s, &current, "csv", "old.csv", true).is_err());
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 4);
}

#[test]
#[cfg(target_os = "macos")]
fn import_publication_failure_is_atomic_and_the_same_confirmation_can_be_retried() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let initial = upsert(
        &host,
        s,
        &host.hub_state_read(s).unwrap(),
        &person("甲"),
        "add",
    )
    .unwrap();
    let text = "name,org,phone\n安工,甲,13100001000\n李工,乙,13100002000";
    let preview=host.hub_contacts_import_preview(s,from_value(json!({"format":"csv","text":text,"spaceId":initial.space_id,"expectedRevision":initial.revision})).unwrap()).unwrap();
    let commit = || {
        host.hub_contacts_import(
            s,
            from_value(json!({"previewId":preview.preview_id,"text":text,"format":"csv"})).unwrap(),
            write_guard(&initial, "retry"),
        )
    };
    let path = host.hub_state_path(&initial.space_id);
    let previous = fs::read(&path).unwrap();
    let parent = path.parent().unwrap();
    let permissions = parent.metadata().unwrap().permissions();
    fs::set_permissions(parent, fs::Permissions::from_mode(0o500)).unwrap();
    let failed = commit();
    fs::set_permissions(parent, permissions).unwrap();
    assert!(matches!(
        failed,
        Err(Error::Workspace(WorkspaceError::StorageError))
    ));
    assert_eq!(fs::read(&path).unwrap(), previous);
    let retried = commit().unwrap();
    assert_eq!(retried.contacts.len(), 3);
    assert_eq!(retried.activities.len(), initial.activities.len() + 1);
    assert_eq!(retried, commit().unwrap());
}

#[test]
fn export_preview_binds_options_window_revision_and_redacts_public_fields() {
    let home = tempdir().unwrap();
    let out = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let page = host
        .selected(s, host.begin(s).unwrap(), Some(out.path()))
        .unwrap()
        .unwrap();
    let peer = host
        .window(&host.detach(s, &page.cursor, None).unwrap())
        .unwrap();
    let data = json!({"name":"张工 +86 (138) 0000-1234", "org":"备注 contact@example.net", "title":"路径 /Users/demo/file", "group":"C:\\Secret\\case", "phone":"13800001234"});
    let state = upsert(&host, s, &host.hub_state_read(s).unwrap(), &data, "create").unwrap();
    for format in ["csv", "vcard"] {
        let mut q =
            json!({"spaceId":state.space_id,"expectedRevision":state.revision,"format":format});
        let preview = host
            .hub_contacts_export_preview(s, from_value(q.clone()).unwrap())
            .unwrap();
        for secret in ["(138)", "contact@", "example.net", "/Users", "Secret"] {
            assert!(!preview.text.contains(secret), "{secret}");
        }
        let dest = out
            .path()
            .join(if format == "csv" { "a.csv" } else { "a.vcf" });
        q["previewId"] = json!(preview.preview_id);
        assert!(peer
            .hub_contacts_export_to(s, from_value(q.clone()).unwrap(), &dest)
            .is_err());
        q["includePrivate"] = json!(true);
        assert!(host
            .hub_contacts_export_to(s, from_value(q.clone()).unwrap(), &dest)
            .is_err());
        assert!(!dest.exists());
        q["includePrivate"] = json!(false);
        host.hub_contacts_export_to(s, from_value(q).unwrap(), &dest)
            .unwrap();
        assert_eq!(fs::read_to_string(dest).unwrap(), preview.text);
    }
}

#[test]
fn export_rejects_git_child_protected_app_and_linked_ancestors() {
    let home = tempdir().unwrap();
    let out = tempdir().unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let state = upsert(
        &host,
        s,
        &host.hub_state_read(s).unwrap(),
        &person("甲"),
        "create",
    )
    .unwrap();
    let mut query = json!({"spaceId":state.space_id,"expectedRevision":state.revision,"format":"csv","includePrivate":true});
    query["previewId"] = json!(
        host.hub_contacts_export_preview(s, from_value(query.clone()).unwrap())
            .unwrap()
            .preview_id
    );
    let write = |dir: &Path| {
        host.hub_contacts_export_to(
            s,
            from_value(query.clone()).unwrap(),
            &dir.join("private.csv"),
        )
    };
    fs::create_dir_all(out.path().join("repo/.git")).unwrap();
    for dir in [
        home.path().join("private"),
        out.path().join(".folderweave/x"),
        out.path().join("repo/inner"),
    ] {
        fs::create_dir_all(&dir).unwrap();
        assert!(write(&dir).is_err());
        assert!(fs::read_dir(dir).unwrap().next().is_none());
    }
    #[cfg(unix)]
    {
        fs::create_dir_all(out.path().join("real/sub")).unwrap();
        std::os::unix::fs::symlink(out.path().join("real"), out.path().join("alias")).unwrap();
        assert!(write(&out.path().join("alias/sub")).is_err());
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "仅在独立挂载的测试小卷执行"]
fn contact_export_tiny_volume() {
    use std::io::Write;
    use std::os::unix::fs::MetadataExt;
    let volume = PathBuf::from(std::env::var_os("WEAVE_TEST_TINY_VOLUME").expect("缺少隔离测试卷"))
        .canonicalize()
        .unwrap();
    let parent = volume.parent().unwrap();
    assert_eq!(volume.file_name().unwrap(), "volume");
    assert_eq!(
        parent.parent().unwrap(),
        std::env::temp_dir().canonicalize().unwrap()
    );
    assert!(parent
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("fw-contacts."));
    assert_ne!(
        volume.metadata().unwrap().dev(),
        parent.metadata().unwrap().dev()
    );
    let home = tempdir().unwrap();
    let out = tempfile::tempdir_in(&volume).unwrap();
    let host = Desktop::new(home.path().into());
    let s = &host.current().unwrap().session;
    let state = upsert(
        &host,
        s,
        &host.hub_state_read(s).unwrap(),
        &person("甲"),
        "create",
    )
    .unwrap();
    let mut query = json!({"spaceId":state.space_id,"expectedRevision":state.revision,"format":"csv","includePrivate":true});
    let preview = host
        .hub_contacts_export_preview(s, from_value(query.clone()).unwrap())
        .unwrap();
    query["previewId"] = json!(preview.preview_id);
    let dest = out.path().join("contacts.csv");
    let save = || host.hub_contacts_export_to(s, from_value(query.clone()).unwrap(), &dest);
    let mut filler = tempfile::tempfile_in(&volume).unwrap();
    let block = [0x5a_u8; 4096];
    let failure = (0..10240)
        .find_map(|_| filler.write_all(&block).err())
        .expect("40MiB 上限内未触发满盘");
    assert_eq!(failure.raw_os_error(), Some(28));
    let denied = save();
    drop(filler);
    assert!(denied.is_err());
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 0);
    save().unwrap();
    assert_eq!(fs::read_to_string(dest).unwrap(), preview.text);
}
