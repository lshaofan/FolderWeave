use super::space::RootSelection;
use super::*;
use tempfile::tempdir;

#[test]
fn space_file_opens_without_project_and_reconnects_only_one_root() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let left = root.join("文档");
    let right = root.join("图片");
    for d in [&left, &right] {
        std::fs::create_dir(d).unwrap();
    }
    let file = root.join("工作.fwspace");
    let host = Desktop::new(root.join("app"));
    let s = host.current().unwrap().session;
    let pick = |p: &Path| {
        host.selected(&s, host.begin(&s).unwrap(), Some(p))
            .unwrap()
            .unwrap()
    };
    let a = pick(&left);
    let b = pick(&right);
    let layout: Layout =
        serde_json::from_str(include_str!("../../../../tests/layout-v1.json")).unwrap();
    host.layout_save(&s, &a.cursor, 0, &layout).unwrap();
    let selected = || {
        vec![
            RootSelection {
                cursor: a.cursor.clone(),
                linked_to: Some(1),
            },
            RootSelection {
                cursor: b.cursor.clone(),
                linked_to: None,
            },
        ]
    };
    let mut bad = selected();
    bad[0].cursor = "unknown".to_string();
    assert!(host
        .save_space(&s, host.begin(&s).unwrap(), Some(&file), bad)
        .is_err());
    assert!(!file.exists());
    let saved = host
        .save_space(&s, host.begin(&s).unwrap(), Some(&file), selected())
        .unwrap()
        .unwrap();
    assert_eq!(saved.roots[0].linked_to.as_ref(), Some(&saved.roots[1].id));
    assert!(host
        .save_space(&s, host.begin(&s).unwrap(), Some(&file), selected())
        .is_err());
    drop(host);
    let moved = root.join("图片2");
    std::fs::rename(&right, &moved).unwrap();
    let host = Desktop::new(root.join("app"));
    let s = host.current().unwrap().session;
    let opened = host
        .open_space(&s, host.begin(&s).unwrap(), Some(&file))
        .unwrap()
        .unwrap();
    assert_eq!(opened.roots.len(), 2);
    let page = opened.roots[0].page.as_ref().unwrap();
    assert_eq!(
        host.layout_current(&s, &page.cursor).unwrap().layout,
        Some(layout)
    );
    assert!(opened.roots[1].page.is_none());
    let remap = |path: &Path| {
        host.reconnect_space(
            &s,
            host.begin(&s).unwrap(),
            Some(path),
            &opened.id,
            &opened.roots[1].id,
        )
    };
    assert!(remap(&left).is_err());
    let connected = remap(&moved).unwrap().unwrap();
    assert_eq!(
        connected.roots[0].page.as_ref().unwrap().cursor,
        page.cursor
    );
    assert!(connected.roots[1].page.is_some());
    assert!(remap(&moved).is_err());
    drop(host);
    let host = Desktop::new(root.join("app"));
    let s = host.current().unwrap().session;
    let opened = host
        .open_space(&s, host.begin(&s).unwrap(), Some(&file))
        .unwrap()
        .unwrap();
    assert!(opened.roots.iter().all(|r| r.page.is_some()));
    for d in [&left, &moved] {
        assert!(d.read_dir().unwrap().next().is_none());
    }
}

#[test]
fn older_window_cannot_rebind_a_workspace_root_after_another_window_reconnects() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let file = root.join("待重连.fwspace");
    std::fs::write(
        &file,
        include_bytes!("../../../../tests/space-file-v1.json"),
    )
    .unwrap();
    let host = Desktop::new(root.join("app"));
    let s = host.current().unwrap().session;
    let other = tempdir().unwrap();
    let first = host
        .selected(&s, host.begin(&s).unwrap(), Some(other.path()))
        .unwrap()
        .unwrap();
    let child = host
        .window(&host.detach(&s, &first.cursor, None).unwrap())
        .unwrap();
    let left = tempdir().unwrap();
    let right = tempdir().unwrap();
    let open = |h: &Desktop| {
        h.open_space(&s, h.begin(&s).unwrap(), Some(&file))
            .unwrap()
            .unwrap()
    };
    let doc = open(&host);
    let second = open(&child);
    assert!(second.roots.iter().all(|r| r.page.is_none()));
    let remap = |h: &Desktop, i: usize, path: &Path| {
        h.reconnect_space(
            &s,
            h.begin(&s).unwrap(),
            Some(path),
            &doc.id,
            &doc.roots[i].id,
        )
    };
    let saved = remap(&host, 0, left.path()).unwrap().unwrap();
    assert!(matches!(
        remap(&child, 0, right.path()),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    assert!(remap(&host, 1, right.path()).is_ok());
    assert_eq!(
        open(&child).roots[0].page.as_ref().unwrap().layout_key,
        saved.roots[0].page.as_ref().unwrap().layout_key
    );
}
