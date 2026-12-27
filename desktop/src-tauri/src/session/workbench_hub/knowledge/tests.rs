use super::tests::write_guard;
use super::*;
use serde_json::{from_value, json, Value};
use tempfile::tempdir;

#[test]
fn missing_knowledge_id_never_creates_a_page() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    assert!(matches!(
        h.hub_knowledge_upsert(
            s,
            from_value(json!({"id":"gone","content":"旧窗口"})).unwrap()
        ),
        Err(Error::Query { code: "NOT_FOUND" })
    ));
    assert!(h.hub_state_read(s).unwrap().knowledge_pages.is_empty());
}

#[test]
fn nested_knowledge_pages_cannot_form_a_cycle() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let a = h
        .hub_knowledge_upsert(s, from_value(json!({"title":"合同"})).unwrap())
        .unwrap();
    let id = &a.knowledge_pages[0].id;
    let b = h
        .hub_knowledge_upsert(
            s,
            from_value(json!({"title":"合同","parentId":id})).unwrap(),
        )
        .unwrap();
    let input = from_value(json!({"id":id,"parentId":b.knowledge_pages[1].id})).unwrap();
    assert!(h.hub_knowledge_upsert(s, input).is_err());
    assert_eq!(h.hub_state_read(s).unwrap().revision, b.revision);
}

// 兼容早期 Rust 用例；注册的四个 IPC 均要求调用方提供 guard。
impl Desktop {
    fn knowledge_test_guard(&self, s: &str) -> Result<HubWriteGuard> {
        Ok(write_guard(
            &self.hub_state_read(s)?,
            &Uuid::new_v4().to_string(),
        ))
    }
    pub(super) fn hub_knowledge_upsert(
        &self,
        s: &str,
        input: HubKnowledgeUpsertInput,
    ) -> Result<HubState> {
        self.knowledge_upsert(s, input, self.knowledge_test_guard(s)?)
    }
    pub(super) fn hub_knowledge_trash(&self, s: &str, id: &str, restore: bool) -> Result<HubState> {
        self.knowledge_trash(s, id, restore, self.knowledge_test_guard(s)?)
    }
    pub(super) fn hub_knowledge_delete(&self, s: &str, id: &str) -> Result<HubState> {
        self.knowledge_delete(s, id, self.knowledge_test_guard(s)?)
    }
    pub(super) fn hub_knowledge_restore_version(
        &self,
        s: &str,
        id: &str,
        v: &str,
    ) -> Result<HubState> {
        self.knowledge_restore_version(s, id, v, self.knowledge_test_guard(s)?)
    }
}

fn write(h: &Desktop, s: &str, state: &HubState, op: &str, body: Value) -> Result<HubState> {
    h.knowledge_upsert(s, from_value(body).unwrap(), write_guard(state, op))
}
#[test]
fn knowledge_guards_stable_references_history_and_old_windows() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let create = json!({"title":"规范","content":"正文"});
    let a = write(&h, s, &st, "create", create.clone()).unwrap();
    let id = a.knowledge_page_id.as_ref().unwrap();
    assert_eq!(write(&h, s, &st, "create", create).unwrap(), a);
    assert!(matches!(
        write(&h, s, &st, "create", json!({"title":"冒用"})),
        Err(Error::Query {
            code: "OPERATION_CONFLICT"
        })
    ));
    let b = write(&h, s, &a, "other", json!({"title":"规范"})).unwrap();
    let table = json!({"id":"nested","type":"table","rows":[["表头"],["精确内容"]]});
    let body = json!({"title":"笔记","blocks":[{"id":"t","type":"toggle","text":"折叠","children":[table]}],"references":[{"blockId":"nested","kind":"page","targetId":id}],"saveVersion":true,"versionLabel":"核对稿"});
    let c = write(&h, s, &b, "reference", body).unwrap();
    let refid = c.knowledge_page_id.as_ref().unwrap();
    let out = json!(c);
    assert_eq!(out["knowledgePageId"], *refid);
    assert_eq!(out["knowledgePages"][0]["backlinkIds"], json!([refid]));
    assert!(c.knowledge_pages[1].backlink_ids.is_empty());
    assert_eq!(c.knowledge_pages[2].content, "折叠\n表头\n精确内容");
    assert_eq!(c.knowledge_pages[2].versions[0].label, "核对稿");
    let d=write(&h,s,&c,"change",json!({"id":refid,"title":"接续","blocks":[{"id":"u","type":"paragraph","text":"修改"}],"references":[]})).unwrap();
    assert!(matches!(
        write(&h, s, &c, "old", json!({"id":refid,"title":"覆盖"})),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    let v = &d.knowledge_pages[2].versions[0].id;
    let e = h
        .knowledge_restore_version(s, refid, v, write_guard(&d, "restore"))
        .unwrap();
    assert_eq!(
        h.knowledge_restore_version(s, refid, v, write_guard(&d, "restore"))
            .unwrap(),
        e
    );
    assert_eq!(e.knowledge_pages[2].title, "笔记");
    assert_eq!(
        e.knowledge_pages[2].versions.last().unwrap().content,
        "修改"
    );
    let trashed = h
        .knowledge_trash(s, id, false, write_guard(&e, "trash"))
        .unwrap();
    let gone = h
        .knowledge_delete(s, id, write_guard(&trashed, "delete"))
        .unwrap();
    assert_eq!(gone.knowledge_pages[1].references[0].available, Some(false));
    assert!(matches!(
        write(&h, s, &gone, "old-id", json!({"id":id,"title":"冒用"})),
        Err(Error::Query { code: "NOT_FOUND" })
    ));
    let ro = h
        .change(|store| store.set_mode(s, AccessMode::ReadOnly))
        .unwrap();
    assert!(write(&h, &ro.session, &gone, "forbidden", json!({"title":"只读"})).is_err());
    assert_eq!(
        h.hub_state_read(&ro.session).unwrap().revision,
        gone.revision
    );
}

const PIXEL: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
fn with_assets() -> Value {
    json!({"title":"图文","blocks":[{"type":"toggle","id":"nested","children":[
        {"type":"image","id":"image","attachmentMime":"image/png","attachmentName":"截图.png"},
        {"type":"attachment","id":"file","attachmentMime":"text/plain","attachmentName":"规范.txt"}
    ]}],"uploads":[{"blockId":"image","dataBase64":PIXEL},{"blockId":"file","dataBase64":"aGVsbG8="}]})
}
#[test]
fn knowledge_uploads_are_private_bounded_and_page_bound() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let state = h.hub_state_read(s).unwrap();
    for (field, wrong) in [
        ("attachmentName", "../x"),
        ("attachmentPath", "https://bad"),
        ("attachmentMime", "text/html"),
    ] {
        let mut bad = with_assets();
        bad["blocks"][0]["children"][0][field] = json!(wrong);
        assert!(write(&h, s, &state, "bad", bad).is_err());
    }
    let mut bad = with_assets();
    bad["uploads"][0]["dataBase64"] = json!("aGVsbG8=");
    assert!(write(&h, s, &state, "bad", bad).is_err());
    let state = write(&h, s, &state, "upload", with_assets()).unwrap();
    assert!(!json!(state).to_string().contains(PIXEL));
    let blocks = &state.knowledge_pages[0].blocks;
    assert!(blocks[0].children[1].attachment_path.is_some());
    assert!(write(
        &h,
        s,
        &state,
        "foreign",
        json!({"title":"另一页","blocks":blocks})
    )
    .is_err());
}
#[test]
fn knowledge_delete_requires_trash_and_clear_discards_legacy_content() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h
        .hub_knowledge_upsert(
            s,
            from_value(json!({"title":"旧页面","content":"不可残留"})).unwrap(),
        )
        .unwrap();
    let id = &st.knowledge_pages[0].id;
    assert!(h
        .knowledge_delete(s, id, write_guard(&st, "direct"))
        .is_err());
    let cleared = write(&h, s, &st, "clear", json!({"id":id,"blocks":[]})).unwrap();
    assert_eq!(cleared.knowledge_pages[0].content, "");
    assert_eq!(cleared.knowledge_pages[0].versions[0].content, "不可残留");
    assert!(write(
        &h,
        s,
        &cleared,
        "cover",
        json!({"id":id,"cover":"url(https://remote)"})
    )
    .is_err());
    assert!(write(
        &h,
        s,
        &cleared,
        "long",
        json!({"content":"a".repeat(2*1024*1024+1)})
    )
    .is_err());
}
#[test]
fn legacy_knowledge_cycle_is_local_to_the_broken_branch() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let mut st = h
        .hub_knowledge_upsert(s, from_value(json!({"title":"旧页面"})).unwrap())
        .unwrap();
    st.knowledge_pages[0].parent_id = Some(st.knowledge_pages[0].id.clone());
    h.persist_hub_state(&mut st).unwrap();
    let valid = write(&h, s, &st, "create", json!({"title":"正常页"})).unwrap();
    assert!(write(
        &h,
        s,
        &valid,
        "cycle",
        json!({"title":"新子页","parentId":st.knowledge_pages[0].id})
    )
    .is_err());
    write(
        &h,
        s,
        &valid,
        "fix",
        json!({"id":st.knowledge_pages[0].id,"parentId":null}),
    )
    .unwrap();
}

fn fetch(
    h: &Desktop,
    s: &str,
    st: &HubState,
    page: &str,
    block: &str,
    version: Option<&str>,
) -> Result<Value> {
    fn key<'a>(blocks: &'a [knowledge::Block], id: &str) -> Option<&'a str> {
        blocks.iter().find_map(|b| {
            if b.id == id {
                b.attachment_path.as_deref()
            } else {
                key(&b.children, id)
            }
        })
    }
    let path = st
        .knowledge_pages
        .iter()
        .find(|p| p.id == page)
        .and_then(|p| match version {
            None => key(&p.blocks, block),
            Some(v) => p
                .versions
                .iter()
                .find(|r| r.id == v)
                .and_then(|r| key(&r.blocks, block)),
        })
        .unwrap_or_default();
    h.knowledge_attachment(s,from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision,"pageId":page,"blockId":block,"versionId":version,"expectedAttachmentPath":path})).unwrap()).map(|v|json!(v))
}
#[test]
fn knowledge_media_survive_history_restart_but_not_revocation_or_foreign_lookups() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let a = write(&h, s, &h.hub_state_read(s).unwrap(), "media", with_assets()).unwrap();
    let id = a.knowledge_page_id.as_ref().unwrap();
    assert_eq!(
        fetch(&h, s, &a, id, "file", None).unwrap()["dataBase64"],
        "aGVsbG8="
    );
    let b = write(&h, s, &a, "clear", json!({"id":id,"blocks":[]})).unwrap();
    let vid = &b.knowledge_pages[0].versions[0].id;
    assert!(fetch(&h, s, &b, id, "file", None).is_err());
    assert!(fetch(&h, s, &a, id, "file", None).is_err());
    assert_eq!(
        fetch(&h, s, &b, id, "image", Some(vid)).unwrap()["dataBase64"],
        PIXEL
    );
    assert!(write(
        &h,
        s,
        &b,
        "fake",
        json!({"id":id,"blocks":a.knowledge_pages[0].blocks})
    )
    .is_err());
    let c = h
        .knowledge_restore_version(s, id, vid, write_guard(&b, "back"))
        .unwrap();
    let d = h
        .knowledge_trash(s, id, false, write_guard(&c, "trash"))
        .unwrap();
    assert!(fetch(&h, s, &d, id, "file", None).is_err());
    assert!(fetch(&h, s, &d, id, "file", Some(vid)).is_err());
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let e = h
        .knowledge_trash(s, id, true, write_guard(&d, "return"))
        .unwrap();
    assert_eq!(
        fetch(&h, s, &e, id, "image", None).unwrap()["dataBase64"],
        PIXEL
    );
    let other = h.change(|store| store.create(s, "空白")).unwrap();
    assert!(fetch(&h, &other.session, &e, id, "file", None).is_err());
    let other_page = h
        .hub_knowledge_upsert(&other.session, from_value(json!({"title":"图文"})).unwrap())
        .unwrap();
    assert!(fetch(&h, &other.session, &other_page, id, "file", None).is_err());
}

#[test]
fn exchange_never_sweeps_private_knowledge_directory_or_recycles_old_assets() {
    let (home, out, other) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = write(&h, s, &h.hub_state_read(s).unwrap(), "add", with_assets()).unwrap();
    let dir = home
        .path()
        .join("hub-knowledge")
        .join(sanitize_space_id(&st.space_id));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("孤件.txt"), "不可打包").unwrap();
    let result = h
        .hub_package_export_to(s, out.path(), &Default::default())
        .unwrap();
    let pkg = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(!pkg.join("knowledge-attachments/孤件.txt").exists());
    assert_eq!(result.bundled_files, 2);
    let other = Desktop::new(other.path().into());
    let other_s = &other.current().unwrap().session;
    let imported = other
        .hub_package_import_from(other_s, &pkg, None)
        .unwrap()
        .state;
    let id = &st.knowledge_pages[0].id;
    assert_eq!(
        fetch(&other, other_s, &imported, id, "image", None).unwrap()["dataBase64"],
        PIXEL
    );
    let cleared = write(&h, s, &st, "empty", json!({"id":id,"blocks":[]})).unwrap();
    let original = fs::read(pkg.join("data.json")).unwrap();
    assert!(h
        .hub_package_export_to(s, &pkg, &Default::default())
        .is_err());
    let clean = tempdir().unwrap();
    let result = h
        .hub_package_export_to(s, clean.path(), &Default::default())
        .unwrap();
    assert_eq!(fs::read(pkg.join("data.json")).unwrap(), original);
    let pkg = fs::read_dir(clean.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(result.bundled_files, 0);
    assert!(!fs::read_to_string(pkg.join("data.json"))
        .unwrap()
        .contains(PIXEL));
    let gone = h
        .knowledge_trash(s, id, false, write_guard(&cleared, "trash"))
        .unwrap();
    let opt = HubPackageExportOptions {
        include_knowledge_history: true,
        ..Default::default()
    };
    let result = h.hub_package_export_to(s, clean.path(), &opt).unwrap();
    assert_eq!(result.bundled_files, 0);
    assert_eq!(result.counts.knowledge_pages, 0);
    assert!(gone.knowledge_pages[0].trashed_at.is_some());
}

#[test]
fn drafts_survive_conflicts_and_restarts_without_cross_window_overwrites_or_backups() {
    let (home, dir) = (tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let tab = h
        .selected(s, h.begin(s).unwrap(), Some(dir.path()))
        .unwrap()
        .unwrap();
    let peer = h.window(&h.detach(s, &tab.cursor, None).unwrap()).unwrap();
    let st = h
        .hub_knowledge_upsert(
            s,
            from_value(json!({"title":"文档","content":"正文"})).unwrap(),
        )
        .unwrap();
    let id = &st.knowledge_pages[0].id;
    let d1 = Uuid::new_v4().to_string();
    let d2 = Uuid::new_v4().to_string();
    let query = || from_value(json!({"spaceId":st.space_id,"pageId":id})).unwrap();
    let clear =
        |n| from_value(json!({"spaceId":st.space_id,"pageId":id,"draftId":d1,"seq":n})).unwrap();
    let save = |draft: &str, n, t: &str| {
        let mut input = with_assets();
        input["id"] = json!(id);
        input["title"] = json!(t);
        from_value(json!({"spaceId":st.space_id,"pageId":id,"baseRevision":st.revision,"draftId":draft,"seq":n,"input":input})).unwrap()
    };
    let latest = write(&h, s, &st, "primary", json!({"id":id,"content":"已保存"})).unwrap();
    assert!(write(&peer, s, &st, "stale", json!({"id":id,"content":"冲突"})).is_err());
    let result = peer
        .knowledge_draft_save(s, save(&d1, 1, "私有草稿"))
        .unwrap();
    assert_eq!(json!(result), json!({"draftId":d1,"seq":1}));
    peer.knowledge_draft_save(s, save(&d1, 1, "私有草稿"))
        .unwrap();
    assert!(peer.knowledge_draft_save(s, save(&d1, 1, "异参")).is_err());
    assert!(h.knowledge_draft_save(s, save(&d1, 2, "跨窗口")).is_err());
    peer.knowledge_draft_save(s, save(&d1, 2, "后续")).unwrap();
    assert!(peer.knowledge_draft_save(s, save(&d1, 1, "迟到")).is_err());
    assert!(h.knowledge_draft_clear(s, clear(1)).is_err());
    h.knowledge_draft_save(s, save(&d2, 2, "另一份")).unwrap();
    assert_eq!(h.hub_state_read(s).unwrap().revision, latest.revision);
    assert!(h.hub_state_read(s).unwrap().backups.is_empty());
    assert!(!fs::read_to_string(h.hub_state_path(&st.space_id))
        .unwrap()
        .contains("另一份"));
    drop(peer);
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let rows = json!(h.knowledge_draft_read(s, query()).unwrap());
    let drafts = rows["drafts"].as_array().unwrap();
    assert_eq!(drafts.len(), 2);
    let draft = drafts.iter().find(|r| r["draftId"] == d1).unwrap();
    assert_eq!(draft["input"]["title"], "后续");
    assert_eq!(draft["input"]["uploads"][0]["dataBase64"], PIXEL);
    let saved = write(&h, s, &latest, "chosen", draft["input"].clone()).unwrap();
    assert_eq!(
        fetch(&h, s, &saved, id, "file", None).unwrap()["dataBase64"],
        "aGVsbG8="
    );
    assert!(h.knowledge_draft_clear(s, clear(2)).unwrap());
    assert_eq!(
        json!(h.knowledge_draft_read(s, query()).unwrap())["drafts"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let trashed = h
        .knowledge_trash(s, id, false, write_guard(&saved, "trash"))
        .unwrap();
    assert!(h.knowledge_draft_read(s, query()).is_err());
    let restored = h
        .knowledge_trash(s, id, true, write_guard(&trashed, "restore"))
        .unwrap();
    assert_eq!(
        json!(h.knowledge_draft_read(s, query()).unwrap())["drafts"][0]["draftId"],
        d2
    );
    let ro = h
        .change(|store| store.set_mode(s, AccessMode::ReadOnly))
        .unwrap();
    assert!(h
        .knowledge_draft_save(&ro.session, save(&d2, 3, "只读"))
        .is_err());
    assert_eq!(
        h.hub_state_read(&ro.session).unwrap().revision,
        restored.revision
    );
    let other = h
        .change(|store| store.create(&ro.session, "另一空间"))
        .unwrap();
    assert!(h.knowledge_draft_read(&other.session, query()).is_err());
}

#[test]
fn legacy_plain_text_draft_retains_text_and_does_not_mutate_newer_page() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h
        .hub_knowledge_upsert(
            s,
            from_value(json!({"title":"旧页","content":"已保存"})).unwrap(),
        )
        .unwrap();
    let id = &st.knowledge_pages[0].id;
    let d = Uuid::new_v4().to_string();
    let newer = write(
        &h,
        s,
        &st,
        "latest",
        json!({"id":id,"content":"其他窗口新正文"}),
    )
    .unwrap();
    h.knowledge_draft_save(s,from_value(json!({"spaceId":st.space_id,"pageId":id,"draftId":d,"seq":1,"baseRevision":st.revision,"input":{"id":id,"content":"保留待核对"}})).unwrap()).unwrap();
    let drafts = json!(h
        .knowledge_draft_read(
            s,
            from_value(json!({"spaceId":st.space_id,"pageId":id})).unwrap()
        )
        .unwrap());
    assert_eq!(
        h.hub_state_read(s).unwrap().knowledge_pages[0].content,
        "其他窗口新正文"
    );
    let recovered = write(
        &h,
        s,
        &newer,
        "recover",
        drafts["drafts"][0]["input"].clone(),
    )
    .unwrap();
    assert_eq!(recovered.knowledge_pages[0].content, "保留待核对");
    assert_eq!(
        recovered.knowledge_pages[0]
            .versions
            .last()
            .unwrap()
            .content,
        "其他窗口新正文"
    );
}

#[test]
fn same_name_contact_and_library_references_do_not_rebind_by_name() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let mut st = h.hub_state_read(s).unwrap();
    for org in ["甲", "乙"] {
        h.hub_contact_upsert(
            s,
            from_value(json!({"name":"王工","org":org})).unwrap(),
            write_guard(&st, if org == "甲" { "one" } else { "two" }),
        )
        .unwrap();
        st = h
            .hub_library_item_upsert(
                s,
                from_value(json!({"title":"同名规范","sourceOrg":org})).unwrap(),
            )
            .unwrap();
    }
    let person = &st.contacts[0].id;
    let item = &st.library_items[0].id;
    let created=write(&h,s,&st,"refs",json!({"title":"同名核对","blocks":[{"type":"paragraph","id":"x","text":"现场"}],"references":[{"kind":"contact","targetId":person,"blockId":"x"},{"kind":"library","targetId":item,"blockId":"x"}]})).unwrap();
    assert!(created.knowledge_pages[0]
        .references
        .iter()
        .all(|r| r.available == Some(true)));
    let after = h
        .hub_contact_delete(s, person, write_guard(&created, "gone"))
        .unwrap();
    assert_eq!(
        after.knowledge_pages[0].references[0].available,
        Some(false)
    );
    let after = h.hub_library_item_delete(s, item).unwrap();
    let p = &after.knowledge_pages[0];
    assert!(p.references.iter().all(|r| r.available == Some(false)));
    let saved = write(
        &h,
        s,
        &after,
        "keep",
        json!({"id":p.id,"references":p.references,"title":"修改"}),
    )
    .unwrap();
    assert_eq!(saved.knowledge_pages[0].references, p.references);
    assert!(write(
        &h,
        s,
        &saved,
        "forged",
        json!({"title":"新文档","blocks":p.blocks,"references":p.references})
    )
    .is_err());
}

#[test]
fn knowledge_invalid_bundle_and_backup_cannot_reuse_an_asset_key_or_publish_partial_pages() {
    let (home, out) = (tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = write(&h, s, &h.hub_state_read(s).unwrap(), "add", with_assets()).unwrap();
    let id = &st.knowledge_pages[0].id;
    let snap = h.hub_backup_create(s, None).unwrap();
    let dir = h.hub_backups_dir(&st.space_id);
    let backup = dir.join(&snap.filename);
    let bytes = fs::read(&backup).unwrap();
    let mut raw: Value = serde_json::from_slice(&bytes).unwrap();
    raw["state"]["knowledgePages"][0]["id"] = json!("wrong-page");
    atomic_write_json(&backup, &raw).unwrap();
    assert!(h.hub_backup_restore(s, &snap.id).is_err());
    fs::write(&backup, &bytes).unwrap();
    let restored = h.hub_backup_restore(s, &snap.id).unwrap();
    assert_eq!(
        fetch(&h, s, &restored, id, "file", None).unwrap()["dataBase64"],
        "aGVsbG8="
    );
    h.hub_package_export_to(s, out.path(), &Default::default())
        .unwrap();
    let pkg = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let manifest = pkg.join("folderweave-package.json");
    let data = pkg.join("data.json");
    let mut doc: Value = serde_json::from_slice(&fs::read(&data).unwrap()).unwrap();
    let path = h.hub_state_path(&st.space_id);
    let before = fs::read(&path).unwrap();
    doc["knowledgePages"][0]["blocks"][0]["children"][0]["attachmentPath"] =
        json!(st.knowledge_pages[0].blocks[0].children[0].attachment_path);
    let new = serde_json::to_vec(&doc).unwrap();
    fs::write(&data, &new).unwrap();
    let mut header: HubPackageManifest =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    header.data_sha256 = weave_app::sha256_hex(&new);
    atomic_write_json(&manifest, &header).unwrap();
    assert!(h.hub_package_import_from(s, &pkg, None).is_err());
    assert_eq!(before, fs::read(path).unwrap());
}

#[test]
fn project_folder_exchange_never_collects_drafts_or_backup_bytes() {
    let (area, out) = (tempdir().unwrap(), tempdir().unwrap());
    let base = area.path().join("private");
    fs::create_dir(&base).unwrap();
    let h = Desktop::new(base.clone());
    let s = &h.current().unwrap().session;
    let project = h
        .hub_project_create(s, from_value(json!({"name":"授权"})).unwrap())
        .unwrap();
    let project_id = &project.projects[0].id;
    h.hub_project_link_folder_path(s, project_id, area.path(), None)
        .unwrap();
    let st = h
        .hub_knowledge_upsert(s, from_value(json!({"title":"文档"})).unwrap())
        .unwrap();
    let page = &st.knowledge_pages[0].id;
    h.knowledge_draft_save(s,from_value(json!({"spaceId":st.space_id,"pageId":page,"draftId":Uuid::new_v4(),"seq":1,"baseRevision":st.revision,"input":{"id":page,"content":"不能外传"}})).unwrap()).unwrap();
    h.hub_backup_create(s, None).unwrap();
    fs::write(area.path().join("允许.txt"), "公开").unwrap();
    let options = HubPackageExportOptions {
        include_project_folders: true,
        ..Default::default()
    };
    let result = h.hub_package_export_to(s, out.path(), &options).unwrap();
    assert_eq!(result.bundled_project_files, 1);
}

#[test]
fn a_missing_snapshot_asset_cannot_replace_a_usable_current_page() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = write(&h, s, &h.hub_state_read(s).unwrap(), "first", with_assets()).unwrap();
    let page = &st.knowledge_pages[0];
    let now = write(
        &h,
        s,
        &st,
        "remove",
        json!({"id":page.id,"blocks":[{"id":"b","type":"paragraph","text":"当前内容"}]}),
    )
    .unwrap();
    let attachment = page.blocks[0].children[1].attachment_path.as_ref().unwrap();
    fs::remove_file(
        home.path()
            .join(weave_app::graph::private_image::IMAGE_DIR)
            .join(attachment),
    )
    .unwrap();
    let version = &now.knowledge_pages[0].versions[0].id;
    assert!(h
        .knowledge_restore_version(s, &page.id, version, write_guard(&now, "broken"))
        .is_err());
    assert_eq!(
        h.hub_state_read(s).unwrap().knowledge_pages,
        now.knowledge_pages
    );
}

#[test]
fn valid_incoming_tree_cannot_form_a_cycle_after_merging_older_parent_ids() {
    let (home, out) = (tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h
        .hub_knowledge_upsert(s, from_value(json!({"title":"父"})).unwrap())
        .unwrap();
    let st = h
        .hub_knowledge_upsert(
            s,
            from_value(json!({"title":"子","parentId":st.knowledge_pages[0].id})).unwrap(),
        )
        .unwrap();
    h.hub_package_export_to(s, out.path(), &Default::default())
        .unwrap();
    let pkg = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let manifest = pkg.join("folderweave-package.json");
    let data = pkg.join("data.json");
    let mut doc: Value = serde_json::from_slice(&fs::read(&data).unwrap()).unwrap();
    doc["knowledgePages"][0]["parentId"] = json!(st.knowledge_pages[1].id);
    doc["knowledgePages"][0]["updatedAt"] = json!(st.knowledge_pages[0].updated_at + 1);
    doc["knowledgePages"][1]["parentId"] = Value::Null;
    let new = serde_json::to_vec(&doc).unwrap();
    fs::write(&data, &new).unwrap();
    let mut header: HubPackageManifest =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    header.data_sha256 = weave_app::sha256_hex(&new);
    atomic_write_json(&manifest, &header).unwrap();
    assert!(h.hub_package_import_from(s, &pkg, None).is_err());
    assert_eq!(
        h.hub_state_read(s).unwrap().knowledge_pages,
        st.knowledge_pages
    );
}

#[test]
fn deletion_rejects_late_drafts_even_if_the_same_page_is_restored_or_imported() {
    for import in [false, true] {
        let (home, out) = (tempdir().unwrap(), tempdir().unwrap());
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let st = write(
            &h,
            s,
            &h.hub_state_read(s).unwrap(),
            "first",
            json!({"title":"文档"}),
        )
        .unwrap();
        let id = &st.knowledge_pages[0].id;
        let snap = h.hub_backup_create(s, None).unwrap();
        h.hub_package_export_to(s, out.path(), &Default::default())
            .unwrap();
        let trash = h
            .knowledge_trash(
                s,
                id,
                false,
                write_guard(&h.hub_state_read(s).unwrap(), "trash"),
            )
            .unwrap();
        h.knowledge_delete(s, id, write_guard(&trash, "delete"))
            .unwrap();
        let live = if import {
            let pkg = fs::read_dir(out.path())
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path();
            h.hub_package_import_from(s, &pkg, None).unwrap().state
        } else {
            h.hub_backup_restore(s, &snap.id).unwrap()
        };
        assert_eq!(&live.knowledge_pages[0].id, id);
        let save = |revision| {
            h.knowledge_draft_save(s,from_value(json!({"spaceId":st.space_id,"pageId":id,"baseRevision":revision,"draftId":Uuid::new_v4(),"seq":1,"input":{"id":id,"content":"文字"}})).unwrap())
        };
        assert!(save(st.revision).is_err());
        save(live.revision).unwrap();
        let result = json!(h
            .knowledge_draft_read(
                s,
                from_value(json!({"spaceId":st.space_id,"pageId":id})).unwrap()
            )
            .unwrap());
        assert_eq!(result["drafts"].as_array().unwrap().len(), 1);
    }
}

#[test]
fn conflict_draft_materializes_only_matching_historical_blocks_and_keeps_orphan_text() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = write(&h, s, &h.hub_state_read(s).unwrap(), "first", with_assets()).unwrap();
    let p = &st.knowledge_pages[0];
    let mut blocks = json!(p.blocks);
    blocks
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"note","type":"paragraph","text":"未保存的说明"}));
    write(&h, s, &st, "changed", json!({"id":p.id,"blocks":[]})).unwrap();
    let save = |blocks: Value| {
        h.knowledge_draft_save(s,from_value(json!({"spaceId":st.space_id,"pageId":p.id,"baseRevision":st.revision,"draftId":Uuid::new_v4(),"seq":1,"input":{"id":p.id,"blocks":blocks}})).unwrap())
    };
    save(blocks.clone()).unwrap();
    blocks[0]["children"][1]["id"] = json!("other-block");
    save(blocks).unwrap();
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let saved = json!(h
        .knowledge_draft_read(
            s,
            from_value(json!({"spaceId":st.space_id,"pageId":p.id})).unwrap()
        )
        .unwrap());
    let rows = saved["drafts"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for row in rows {
        let input = &row["input"];
        assert_eq!(input["blocks"][1]["text"], "未保存的说明");
        assert_eq!(input["uploads"][0]["dataBase64"], PIXEL);
        let file = &input["blocks"][0]["children"][1];
        assert!(file["attachmentPath"].is_null());
        if file["id"] == "file" {
            assert_eq!(input["uploads"][1]["dataBase64"], "aGVsbG8=");
        } else {
            assert_eq!(input["uploads"].as_array().unwrap().len(), 1);
            assert!(file["text"].as_str().unwrap().contains("附件失联"));
        }
    }
}

#[test]
fn page_asset_budget_includes_retained_blocks_and_fits_one_draft() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let block = |i| json!({"id":format!("b{i}"),"type":"attachment","attachmentName":"文件.txt"});
    let upload = |i| json!({"blockId":format!("b{i}"),"dataBase64":"Zg=="});
    let st=write(&h,s,&h.hub_state_read(s).unwrap(),"first",json!({"title":"文档","blocks":(0..100).map(block).collect::<Vec<_>>(),"uploads":(0..100).map(upload).collect::<Vec<_>>()})).unwrap();
    let page = &st.knowledge_pages[0];
    let mut blocks = json!(page.blocks);
    blocks.as_array_mut().unwrap().push(block(100));
    let result = write(
        &h,
        s,
        &st,
        "overflow",
        json!({"id":page.id,"blocks":blocks,"uploads":[upload(100)]}),
    );
    assert!(matches!(
        result,
        Err(Error::Query {
            code: "KNOWLEDGE_LIMIT"
        })
    ));
    assert_eq!(h.hub_state_read(s).unwrap().revision, st.revision);
    h.knowledge_draft_save(s,from_value(json!({"spaceId":st.space_id,"pageId":page.id,"baseRevision":st.revision,"draftId":Uuid::new_v4(),"seq":1,"input":{"id":page.id,"title":"修改文字","blocks":page.blocks}})).unwrap()).unwrap();
}

#[test]
fn backup_and_public_history_allow_same_bytes_with_different_verified_types() {
    let (home, out, other) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = write(&h, s, &h.hub_state_read(s).unwrap(), "first", with_assets()).unwrap();
    let id = &st.knowledge_pages[0].id;
    let mut patch = with_assets();
    patch["id"] = json!(id);
    patch["blocks"][0]["children"][1]["attachmentMime"] = json!("application/octet-stream");
    patch["blocks"][0]["children"][0]["type"] = json!("attachment");
    let st = write(&h, s, &st, "changed", patch).unwrap();
    let v = &st.knowledge_pages[0].versions[0].id;
    let snap = h.hub_backup_create(s, None).unwrap();
    let recovered = h.hub_backup_restore(s, &snap.id).unwrap();
    assert_eq!(
        fetch(&h, s, &recovered, id, "file", Some(v)).unwrap()["mime"],
        "text/plain"
    );
    assert_eq!(
        fetch(&h, s, &recovered, id, "file", None).unwrap()["mime"],
        "application/octet-stream"
    );
    h.hub_package_export_to(
        s,
        out.path(),
        &HubPackageExportOptions {
            include_knowledge_history: true,
            ..Default::default()
        },
    )
    .unwrap();
    let pkg = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let other = Desktop::new(other.path().into());
    let s = &other.current().unwrap().session;
    let imported = other.hub_package_import_from(s, &pkg, None).unwrap().state;
    assert_eq!(
        fetch(&other, s, &imported, id, "file", Some(v)).unwrap()["mime"],
        "text/plain"
    );
    assert_eq!(
        fetch(&other, s, &imported, id, "image", Some(v)).unwrap()["dataBase64"],
        PIXEL
    );
}

#[test]
fn private_backups_keep_independent_deduplicated_objects_not_inline_payloads() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = write(&h, s, &h.hub_state_read(s).unwrap(), "first", with_assets()).unwrap();
    let p = &st.knowledge_pages[0];
    let dir = h.hub_backups_dir(&st.space_id);
    let snap = h.hub_backup_create(s, None).unwrap();
    let second = h.hub_backup_create(s, None).unwrap();
    assert!(!fs::read_to_string(dir.join(&snap.filename))
        .unwrap()
        .contains(PIXEL));
    assert_eq!(fs::read_dir(dir.join("knowledge")).unwrap().count(), 2);
    for b in &p.blocks[0].children {
        fs::remove_file(
            home.path()
                .join(weave_app::graph::private_image::IMAGE_DIR)
                .join(b.attachment_path.as_ref().unwrap()),
        )
        .unwrap();
    }
    let restored = h.hub_backup_restore(s, &second.id).unwrap();
    assert_eq!(
        fetch(&h, s, &restored, &p.id, "image", None).unwrap()["dataBase64"],
        PIXEL
    );
}

#[test]
fn legacy_cycle_and_long_plain_title_history_round_trip_in_valid_snapshots() {
    for cycle in [false, true] {
        let (home, out, other) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
        let h = Desktop::new(home.path().into());
        let s = &h.current().unwrap().session;
        let st = write(
            &h,
            s,
            &h.hub_state_read(s).unwrap(),
            "first",
            json!({"title":"旧页面","content":"旧正文"}),
        )
        .unwrap();
        let id = &st.knowledge_pages[0].id;
        let path = h.hub_state_path(&st.space_id);
        let mut raw: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let p = raw["knowledgePages"][0].as_object_mut().unwrap();
        p.remove("blocks");
        p.remove("references");
        if cycle {
            p.insert("parentId".into(), json!(id));
        } else {
            p.insert("title".into(), json!("旧".repeat(513)));
        }
        atomic_write_json(&path, &raw).unwrap();
        if !cycle {
            write(&h, s, &st, "short", json!({"id":id,"title":"短标题"})).unwrap();
        }
        let snap = h.hub_backup_create(s, None).unwrap();
        let restored = h.hub_backup_restore(s, &snap.id).unwrap();
        let page = &restored.knowledge_pages[0];
        assert!(page.parent_id.is_none());
        assert_eq!(page.content, "旧正文");
        if !cycle {
            assert_eq!(page.versions[0].title, Some("旧".repeat(513)));
        }
        h.hub_package_export_to(
            s,
            out.path(),
            &HubPackageExportOptions {
                include_knowledge_history: true,
                ..Default::default()
            },
        )
        .unwrap();
        let pkg = fs::read_dir(out.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let other = Desktop::new(other.path().into());
        let other_s = &other.current().unwrap().session;
        let imported = other
            .hub_package_import_from(other_s, &pkg, None)
            .unwrap()
            .state;
        assert_eq!(imported.knowledge_pages, restored.knowledge_pages);
    }
}

#[test]
fn restore_refuses_to_make_an_unusable_pre_restore_snapshot() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = write(
        &h,
        s,
        &h.hub_state_read(s).unwrap(),
        "first",
        json!({"title":"文字版"}),
    )
    .unwrap();
    let id = &st.knowledge_pages[0].id;
    let mut input = with_assets();
    input["id"] = json!(id);
    let st = write(&h, s, &st, "add", input).unwrap();
    let p = &st.knowledge_pages[0];
    let image = p.blocks[0].children[0].attachment_path.as_ref().unwrap();
    fs::remove_file(
        home.path()
            .join(weave_app::graph::private_image::IMAGE_DIR)
            .join(image),
    )
    .unwrap();
    let path = h.hub_state_path(&st.space_id);
    let before = fs::read(&path).unwrap();
    assert!(h
        .knowledge_restore_version(s, id, &p.versions[0].id, write_guard(&st, "restore"))
        .is_err());
    assert_eq!(fs::read(path).unwrap(), before);
}

#[test]
fn corrupt_working_attachment_is_preserved_but_backup_restores_the_original_bytes() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = write(&h, s, &h.hub_state_read(s).unwrap(), "first", with_assets()).unwrap();
    let p = &st.knowledge_pages[0];
    let snap = h.hub_backup_create(s, None).unwrap();
    let path = home
        .path()
        .join(weave_app::graph::private_image::IMAGE_DIR)
        .join(p.blocks[0].children[0].attachment_path.as_ref().unwrap());
    fs::write(&path, b"unknown bytes").unwrap();
    let restored = h.hub_backup_restore(s, &snap.id).unwrap();
    assert_eq!(
        fetch(&h, s, &restored, &p.id, "image", None).unwrap()["dataBase64"],
        PIXEL
    );
    assert_eq!(fs::read(path).unwrap(), b"unknown bytes");
}

#[test]
fn invalid_structured_body_cannot_publish_an_unreadable_snapshot() {
    let (home, out) = (tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let mut st = write(&h, s, &h.hub_state_read(s).unwrap(), "first", with_assets()).unwrap();
    st.knowledge_pages[0].content = "与块投影不一致".into();
    h.persist_hub_state(&mut st).unwrap();
    assert!(h.hub_backup_create(s, None).is_err());
    assert!(h
        .hub_package_export_to(s, out.path(), &Default::default())
        .is_err());
    assert!(h.hub_state_read(s).unwrap().backups.is_empty());
}

#[test]
fn legacy_inline_backup_is_readable_but_private_manifest_is_not_an_exchange_payload() {
    let (home, out) = (tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = write(&h, s, &h.hub_state_read(s).unwrap(), "first", with_assets()).unwrap();
    let id = &st.knowledge_pages[0].id;
    let snap = h.hub_backup_create(s, None).unwrap();
    let path = h.hub_backups_dir(&st.space_id).join(&snap.filename);
    let mut file: HubBackupFile = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    h.hub_package_export_to(s, out.path(), &Default::default())
        .unwrap();
    let pkg = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let manifest = pkg.join("folderweave-package.json");
    let data = pkg.join("data.json");
    let mut doc: HubPackageData = serde_json::from_slice(&fs::read(&data).unwrap()).unwrap();
    assert!(file
        .knowledge_attachments
        .values()
        .all(|v| v.starts_with("backup:")));
    std::mem::swap(
        &mut file.knowledge_attachments,
        &mut doc.knowledge_attachments,
    );
    atomic_write_json(&path, &file).unwrap();
    let recovered = h.hub_backup_restore(s, &snap.id).unwrap();
    assert_eq!(
        fetch(&h, s, &recovered, id, "image", None).unwrap()["dataBase64"],
        PIXEL
    );
    let raw = serde_json::to_vec(&doc).unwrap();
    let mut header: HubPackageManifest =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    header.data_sha256 = weave_app::sha256_hex(&raw);
    fs::write(data, raw).unwrap();
    atomic_write_json(&manifest, &header).unwrap();
    let before = fs::read(h.hub_state_path(&st.space_id)).unwrap();
    assert!(h.hub_package_import_from(s, &pkg, None).is_err());
    assert_eq!(fs::read(h.hub_state_path(&st.space_id)).unwrap(), before);
}

#[test]
fn four_full_base64_attachments_fill_one_snapshot_budget() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let mut st = h.hub_state_read(s).unwrap();
    let data = BASE64_STANDARD.encode(vec![7u8; 6 * 1024 * 1024]);
    for i in 0..=4 {
        let key = format!("a{i}");
        let mut input = if let Some(p) = st.knowledge_pages.first() {
            json!({"id":p.id,"blocks":p.blocks})
        } else {
            json!({"title":"容量边界","blocks":[]})
        };
        input["blocks"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type":"attachment","id":key,"attachmentName":"文件"}));
        input["uploads"] = json!([{"blockId":key,"dataBase64":if i==4 {"Zg=="}else{&data}}]);
        let saved = write(&h, s, &st, &key, input);
        if i == 4 {
            assert!(matches!(
                saved,
                Err(Error::Query {
                    code: "KNOWLEDGE_LIMIT"
                })
            ));
        } else {
            st = saved.unwrap();
        }
    }
    assert_eq!(h.hub_state_read(s).unwrap().revision, st.revision);
}

#[test]
fn private_attachment_keys_count_toward_the_persisted_structured_body_limit() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h.hub_state_read(s).unwrap();
    let mut body = with_assets();
    let blocks: Vec<knowledge::Block> = from_value(body["blocks"].clone()).unwrap();
    let baseline = serde_json::to_vec(&blocks).unwrap().len();
    body["blocks"][0]["text"] = json!("a".repeat(2 * 1024 * 1024 - baseline));
    let saved = write(&h, s, &st, "oversized", body);
    assert!(matches!(
        saved,
        Err(Error::Query {
            code: "KNOWLEDGE_LIMIT"
        })
    ));
    assert_eq!(h.hub_state_read(s).unwrap().revision, st.revision);
}

#[test]
fn draft_title_validation_uses_the_corrected_title_instead_of_legacy_page() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let mut st = write(
        &h,
        s,
        &h.hub_state_read(s).unwrap(),
        "first",
        json!({"title":"文档"}),
    )
    .unwrap();
    st.knowledge_pages[0].title = "旧".repeat(513);
    h.persist_hub_state(&mut st).unwrap();
    let id = &st.knowledge_pages[0].id;
    let query = |title: &str| {
        from_value(json!({"spaceId":st.space_id,"pageId":id,"draftId":Uuid::new_v4(),"seq":1,"baseRevision":st.revision,"input":{"title":title,"blocks":[{"id":"text","type":"paragraph","text":"未保存"}]}})).unwrap()
    };
    h.knowledge_draft_save(s, query("新标题")).unwrap();
    assert!(h.knowledge_draft_save(s, query(&"新".repeat(513))).is_err());
    let saved = json!(h
        .knowledge_draft_read(
            s,
            from_value(json!({"spaceId":st.space_id,"pageId":id})).unwrap()
        )
        .unwrap());
    assert_eq!(saved["drafts"][0]["input"]["title"], "新标题");
}

#[test]
fn attachment_query_requires_the_exact_snapshot_key_even_with_a_fresh_revision() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let first = write(&h, s, &h.hub_state_read(s).unwrap(), "first", with_assets()).unwrap();
    let p = &first.knowledge_pages[0];
    let mut next = with_assets();
    next["id"] = json!(p.id);
    next["uploads"][1]["dataBase64"] = json!("Yg==");
    let st = write(&h, s, &first, "replace", next).unwrap();
    let mut q = json!({"spaceId":st.space_id,"pageId":p.id,"blockId":"file","expectedRevision":st.revision});
    q["expectedAttachmentPath"] = json!(p.blocks[0].children[1].attachment_path);
    let read = |q: Value| h.knowledge_attachment(s, from_value(q).unwrap());
    assert!(matches!(
        read(q.clone()),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    q["versionId"] = json!(st.knowledge_pages[0].versions[0].id);
    assert_eq!(json!(read(q.clone()).unwrap())["dataBase64"], "aGVsbG8=");
    q.as_object_mut().unwrap().remove("expectedAttachmentPath");
    assert!(from_value::<knowledge::assets::Query>(q).is_err());
}

#[test]
fn two_editor_windows_can_each_recover_their_own_three_large_attachments() {
    let (home, dir) = (tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let tab = h
        .selected(s, h.begin(s).unwrap(), Some(dir.path()))
        .unwrap()
        .unwrap();
    let peer = h.window(&h.detach(s, &tab.cursor, None).unwrap()).unwrap();
    let st = write(
        &h,
        s,
        &h.hub_state_read(s).unwrap(),
        "first",
        json!({"title":"文档"}),
    )
    .unwrap();
    let p = &st.knowledge_pages[0];
    for (host, title) in [(&h, "窗口甲"), (&peer, "窗口乙")] {
        let blocks=(0..3).map(|i|json!({"type":"attachment","id":format!("f{i}"),"attachmentName":format!("文件{i}")})).collect::<Vec<_>>();
        let uploads=(0..3).map(|i|json!({"blockId":format!("f{i}"),"dataBase64":BASE64_STANDARD.encode(vec![i as u8;6*1024*1024])})).collect::<Vec<_>>();
        let q=from_value(json!({"spaceId":st.space_id,"pageId":p.id,"draftId":Uuid::new_v4(),"seq":1,"baseRevision":st.revision,"input":{"title":title,"blocks":blocks,"uploads":uploads}})).unwrap();
        host.knowledge_draft_save(s, q).unwrap();
    }
    drop(peer);
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let saved = json!(h
        .knowledge_draft_read(
            s,
            from_value(json!({"spaceId":st.space_id,"pageId":p.id})).unwrap()
        )
        .unwrap());
    let drafts = saved["drafts"].as_array().unwrap();
    assert_eq!(drafts.len(), 2);
    let mut titles = BTreeSet::new();
    for d in drafts {
        titles.insert(d["input"]["title"].as_str().unwrap());
        for i in 0..3 {
            let bytes = BASE64_STANDARD
                .decode(d["input"]["uploads"][i]["dataBase64"].as_str().unwrap())
                .unwrap();
            assert_eq!(bytes.len(), 6 * 1024 * 1024);
            assert!(bytes.iter().all(|&b| b == i as u8));
        }
    }
    assert_eq!(titles, BTreeSet::from(["窗口甲", "窗口乙"]));
}

#[test]
fn unfinished_titles_round_trip_as_drafts_without_weakening_publication_or_block_checks() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = write(
        &h,
        s,
        &h.hub_state_read(s).unwrap(),
        "first",
        json!({"title":"原题"}),
    )
    .unwrap();
    let p = &st.knowledge_pages[0];
    let input = |title: &str| json!({"id":p.id,"title":title,"blocks":[{"id":"text","type":"paragraph","text":"未完正文"}]});
    let save = |input: Value| {
        h.knowledge_draft_save(s,from_value(json!({"spaceId":st.space_id,"pageId":p.id,"draftId":Uuid::new_v4(),"seq":1,"baseRevision":st.revision,"input":input})).unwrap())
    };
    for title in ["同页其他草稿", "", "  "] {
        save(input(title)).unwrap();
    }
    let mut bad = input("");
    bad["blocks"][0]["id"] = json!("../invalid");
    assert!(save(bad).is_err());
    drop(h);
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let rows = json!(h
        .knowledge_draft_read(
            s,
            from_value(json!({"spaceId":st.space_id,"pageId":p.id})).unwrap()
        )
        .unwrap());
    let mut titles = BTreeSet::new();
    for d in rows["drafts"].as_array().unwrap() {
        let input = &d["input"];
        assert_eq!(input["blocks"][0]["text"], "未完正文");
        let title = input["title"].as_str().unwrap();
        titles.insert(title);
        if title.trim().is_empty() {
            assert!(write(&h, s, &st, "invalid", input.clone()).is_err());
        }
    }
    assert_eq!(titles, BTreeSet::from(["同页其他草稿", "", "  "]));
    assert_eq!(h.hub_state_read(s).unwrap().revision, st.revision);
}

#[test]
fn another_window_clearing_a_draft_requires_its_owner_to_use_a_fresh_sequence() {
    let (home, dir) = (tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let tab = h
        .selected(s, h.begin(s).unwrap(), Some(dir.path()))
        .unwrap()
        .unwrap();
    let peer = h.window(&h.detach(s, &tab.cursor, None).unwrap()).unwrap();
    let st = write(
        &h,
        s,
        &h.hub_state_read(s).unwrap(),
        "first",
        json!({"title":"原题"}),
    )
    .unwrap();
    let p = &st.knowledge_pages[0];
    let draft = Uuid::new_v4();
    let save = |host: &Desktop, seq| {
        host.knowledge_draft_save(s,from_value(json!({"spaceId":st.space_id,"pageId":p.id,"draftId":draft,"seq":seq,"baseRevision":st.revision,"input":{"title":"未提交","blocks":[{"id":"t","type":"paragraph","text":"窗口正文"}]}})).unwrap())
    };
    let clear = || {
        peer.knowledge_draft_clear(
            s,
            from_value(json!({"spaceId":st.space_id,"pageId":p.id,"draftId":draft,"seq":1}))
                .unwrap(),
        )
    };
    save(&h, 1).unwrap();
    assert!(clear().unwrap());
    assert!(matches!(
        save(&h, 1),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    assert!(save(&peer, 2).is_err());
    save(&h, 2).unwrap();
    assert!(clear().is_err());
    let rows = json!(peer
        .knowledge_draft_read(
            s,
            from_value(json!({"spaceId":st.space_id,"pageId":p.id})).unwrap()
        )
        .unwrap());
    assert_eq!(rows["drafts"][0]["seq"], 2);
    assert_eq!(rows["drafts"][0]["input"]["blocks"][0]["text"], "窗口正文");
}

#[test]
fn knowledge_merge_keeps_created_identity_of_pinned_pages() {
    let home = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h
        .hub_knowledge_upsert(s, from_value(json!({"title":"合同"})).unwrap())
        .unwrap();
    let mut incoming = st.knowledge_pages.clone();
    incoming[0].updated_at += 10;
    incoming[0].title = "新标题".into();
    assert!(st.check_knowledge_merge(&incoming).is_ok());
    incoming[0].created_at += 1;
    assert!(st.check_knowledge_merge(&incoming).is_err());
}

#[test]
fn package_and_restore_refuse_another_page_at_an_existing_pin() {
    let home = tempdir().unwrap();
    let out = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h
        .hub_project_create(s, from_value(json!({"name":"摘录"})).unwrap())
        .unwrap();
    let st = write(
        &h,
        s,
        &st,
        "kb",
        json!({"title":"本机资料","content":"原稿"}),
    )
    .unwrap();
    let page = &st.knowledge_pages[0];
    let st = h
        .hub_project_canvas_meta_save(
            s,
            &st.projects[0].id,
            from_value(
                json!({"freeCards":[{"kind":"knowledge","id":"pin","refKnowledgeId":page.id}]}),
            )
            .unwrap(),
            write_guard(&st, "pin"),
        )
        .unwrap();
    let path = h.hub_state_path(&st.space_id);
    let snapshot = h.hub_backup_create(s, None).unwrap();
    h.hub_package_export_to(s, out.path(), &Default::default())
        .unwrap();
    let before = fs::read(&path).unwrap();
    let pkg = fs::read_dir(out.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let manifest = pkg.join("folderweave-package.json");
    let data = pkg.join("data.json");
    let mutate = |doc: &mut Value| {
        doc["knowledgePages"][0]["createdAt"] = json!(page.created_at + 1);
        doc["knowledgePages"][0]["updatedAt"] = json!(page.updated_at + 1000);
        doc["knowledgePages"][0]["title"] = json!("同号异页");
    };
    let mut doc: Value = serde_json::from_slice(&fs::read(&data).unwrap()).unwrap();
    mutate(&mut doc);
    let payload = serde_json::to_vec(&doc).unwrap();
    fs::write(data, &payload).unwrap();
    let mut head: HubPackageManifest =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    head.data_sha256 = weave_app::sha256_hex(&payload);
    atomic_write_json(&manifest, &head).unwrap();
    assert!(matches!(
        h.hub_package_import_from(s, &pkg, None),
        Err(Error::Query {
            code: "CORRUPTED_PACKAGE"
        })
    ));
    assert_eq!(fs::read(&path).unwrap(), before);
    let backup = h.hub_backups_dir(&st.space_id).join(&snapshot.filename);
    let mut doc: Value = serde_json::from_slice(&fs::read(&backup).unwrap()).unwrap();
    mutate(&mut doc["state"]);
    atomic_write_json(&backup, &doc).unwrap();
    assert!(h.hub_backup_restore(s, &snapshot.id).is_err());
    assert_eq!(fs::read(path).unwrap(), before);
}

#[test]
fn ux_reading_copies_preserve_both_pages_and_never_overwrite() {
    use std::io::Read;
    let home = tempdir().unwrap();
    let out = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = h
        .hub_knowledge_upsert(
            s,
            from_value(json!({"title":"合同","content":"甲<&>"})).unwrap(),
        )
        .unwrap();
    let st = h
        .hub_knowledge_upsert(
            s,
            from_value(json!({"title":"合同","content":"乙","parentId":st.knowledge_pages[0].id}))
                .unwrap(),
        )
        .unwrap();
    let public = out.path().join("public.html");
    h.knowledge_reading_copy(
        s,
        from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision,
    "format":"html","pageIds":[st.knowledge_pages[0].id],"includeAttachments":false}))
        .unwrap(),
        &public,
    )
    .unwrap();
    let html = std::fs::read_to_string(public).unwrap();
    assert!(html.contains("甲&lt;&amp;&gt;") && !html.contains("乙"));
    for (format, ext) in [
        ("bundle", "zip"),
        ("html", "html"),
        ("docx", "docx"),
        ("pdf", "pdf"),
    ] {
        if ext == "pdf" && !cfg!(target_os = "macos") {
            continue;
        }
        let dest = out.path().join(format!("新目录.{ext}"));
        let input = || {
            from_value(
                json!({"spaceId":st.space_id,"expectedRevision":st.revision,"format":format,"pageIds":st.knowledge_pages.iter().map(|p| &p.id).collect::<Vec<_>>(),"includeAttachments":false}),
            )
            .unwrap()
        };
        h.knowledge_reading_copy(s, input(), &dest).unwrap();
        let bytes = std::fs::read(&dest).unwrap();
        assert!(h.knowledge_reading_copy(s, input(), &dest).is_err());
        assert_eq!(bytes, std::fs::read(&dest).unwrap());
        match ext {
            "zip" | "docx" => {
                let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
                let mut text = String::new();
                z.by_name(if ext == "docx" {
                    "word/document.xml"
                } else {
                    "pages/2.md"
                })
                .unwrap()
                .read_to_string(&mut text)
                .unwrap();
                assert!(text.contains("乙"));
                if ext == "zip" {
                    assert!(text.contains("](1.md)"));
                }
            }
            "html" => assert!(String::from_utf8(bytes)
                .unwrap()
                .contains("甲&lt;&amp;&gt;")),
            _ => assert!(bytes.starts_with(b"%PDF-")),
        }
    }
    assert_eq!(st.revision, h.hub_state_read(s).unwrap().revision);
}

#[test]
fn ux_export_reads_nested_attachment_bytes_without_private_paths() {
    use std::io::Read;
    let home = tempdir().unwrap();
    let out = tempdir().unwrap();
    let h = Desktop::new(home.path().into());
    let s = &h.current().unwrap().session;
    let st = write(
        &h,
        s,
        &h.hub_state_read(s).unwrap(),
        "assets",
        with_assets(),
    )
    .unwrap();
    let public = out.path().join("public.html");
    h.knowledge_reading_copy(
        s,
        from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision,
    "format":"html","pageIds":[st.knowledge_pages[0].id],"includeAttachments":false}))
        .unwrap(),
        &public,
    )
    .unwrap();
    let html = std::fs::read_to_string(public).unwrap();
    assert!(!html.contains("规范.txt") && !html.contains("截图.png"));
    let dest = out.path().join("bundle.zip");
    h.knowledge_reading_copy(
        s,
        from_value(json!({"spaceId":st.space_id,"expectedRevision":st.revision,"format":"bundle","pageIds":[st.knowledge_pages[0].id],"includeAttachments":true}))
            .unwrap(),
        &dest,
    )
    .unwrap();
    let mut z = zip::ZipArchive::new(std::fs::File::open(dest).unwrap()).unwrap();
    let mut text = String::new();
    z.by_name("pages/1.md")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    assert!(text.contains("../assets/1-2.bin"));
    assert!(!text.contains(
        st.knowledge_pages[0].blocks[0].children[1]
            .attachment_path
            .as_ref()
            .unwrap()
    ));
    text.clear();
    z.by_name("assets/1-2.bin")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    assert_eq!(text, "hello");
}

#[test]
fn ux08_full_knowledge_migration_reopens_same_named_pages_links_and_nested_history() {
    let (source, package, target) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    let h = Desktop::new(source.path().into());
    let s = &h.current().unwrap().session;
    let parent = write(
        &h,
        s,
        &h.hub_state_read(s).unwrap(),
        "parent",
        json!({"title":"合同","content":"总目录"}),
    )
    .unwrap();
    let root = parent.knowledge_page_id.as_ref().unwrap();
    let sibling = write(
        &h,
        s,
        &parent,
        "sibling",
        json!({"title":"合同","parentId":root,"content":"附件说明"}),
    )
    .unwrap();
    let link = sibling.knowledge_page_id.as_ref().unwrap();
    let mut body = with_assets();
    body["title"] = json!("合同");
    body["parentId"] = json!(root);
    body["blocks"][0]["text"] = json!("初稿");
    body["references"] = json!([{"blockId":"nested","kind":"page","targetId":link}]);
    let draft = write(&h, s, &sibling, "draft", body.clone()).unwrap();
    let child = draft.knowledge_page_id.as_ref().unwrap();
    body["id"] = json!(child);
    body["blocks"][0]["text"] = json!("定稿");
    body["uploads"][1]["dataBase64"] = json!("d29ybGQ=");
    body["saveVersion"] = json!(true);
    body["versionLabel"] = json!("已核对");
    let expected = write(&h, s, &draft, "approved", body).unwrap();
    let page = expected
        .knowledge_pages
        .iter()
        .find(|p| p.id == *child)
        .unwrap();
    assert_eq!(page.versions.len(), 2);
    assert_eq!(page.references[0].target_id, *link);
    assert_eq!(page.references[0].available, Some(true));
    assert_eq!(page.parent_id.as_ref(), Some(root));
    let options = HubPackageExportOptions {
        include_knowledge_history: true,
        ..Default::default()
    };
    let result = h
        .hub_package_export_to(s, package.path(), &options)
        .unwrap();
    assert_eq!(result.counts.knowledge_pages, 3);
    let path = fs::read_dir(package.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    drop(h);
    drop(source);

    // 附件在目标空间重新落盘。逐页比对除私有存储键外的完整记录，并从新宿主读取各版本字节。
    let portable = |page: &HubKnowledgePage| {
        let mut p = page.clone();
        for blocks in
            std::iter::once(&mut p.blocks).chain(p.versions.iter_mut().map(|v| &mut v.blocks))
        {
            for block in blocks.iter_mut().flat_map(|b| &mut b.children) {
                block.attachment_path = None;
            }
        }
        p
    };
    let verify = |host: &Desktop, s: &str, actual: &HubState| {
        assert_ne!(actual.space_id, expected.space_id);
        assert_eq!(actual.knowledge_pages.len(), 3);
        for original in &expected.knowledge_pages {
            let restored = actual
                .knowledge_pages
                .iter()
                .find(|p| p.id == original.id)
                .unwrap();
            assert_eq!(portable(restored), portable(original));
        }
        let linked = actual
            .knowledge_pages
            .iter()
            .find(|p| p.id == *link)
            .unwrap();
        assert_eq!(linked.backlink_ids, std::slice::from_ref(child));
        for (version, bytes) in [
            (None, "d29ybGQ="),
            (Some(page.versions[0].id.as_str()), "aGVsbG8="),
            (Some(page.versions[1].id.as_str()), "d29ybGQ="),
        ] {
            assert_eq!(
                fetch(host, s, actual, child, "image", version).unwrap()["dataBase64"],
                PIXEL
            );
            assert_eq!(
                fetch(host, s, actual, child, "file", version).unwrap()["dataBase64"],
                bytes
            );
        }
    };
    let receiver = Desktop::new(target.path().into());
    let initial = receiver.current().unwrap();
    let blank = receiver
        .change(|store| store.create(&initial.session, "资料恢复"))
        .unwrap();
    assert!(receiver
        .hub_state_read(&blank.session)
        .unwrap()
        .knowledge_pages
        .is_empty());
    let imported = receiver
        .hub_package_import_from(&blank.session, &path, None)
        .unwrap();
    assert_eq!(imported.state.space_id, blank.active_id);
    verify(&receiver, &blank.session, &imported.state);
    drop(receiver);
    drop(package);

    let reopened = Desktop::new(target.path().into());
    let current = reopened.current().unwrap();
    assert_eq!(current.active_id, blank.active_id);
    let state = reopened.hub_state_read(&current.session).unwrap();
    verify(&reopened, &current.session, &state);
}
