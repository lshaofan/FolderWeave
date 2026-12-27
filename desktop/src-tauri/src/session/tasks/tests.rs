use super::*;
use std::{fs, sync::mpsc, time::Duration};
use tempfile::tempdir;

fn open(host: &Desktop, session: &str, path: &Path) -> Page {
    host.selected(session, host.begin(session).unwrap(), Some(path))
        .unwrap()
        .unwrap()
}

fn snapshot(host: &Desktop, session: &str, cursor: &str) -> ScanTask {
    host.tasks_list(session, Some(cursor))
        .unwrap()
        .tasks
        .pop()
        .unwrap()
}

fn control(
    host: &Desktop,
    session: &str,
    cursor: &str,
    task: &ScanTask,
    action: Action,
) -> Result<ScanTask> {
    host.tasks_control(session, cursor, &task.id, &task.revision, action)
}

#[test]
fn catalog_scan_can_pause_resume_cancel_and_retry_in_its_own_window() {
    let data = tempdir().unwrap();
    let root = tempdir().unwrap();
    for file in ["合同.txt", "样例.txt", "附件.txt"] {
        fs::write(root.path().join(file), file).unwrap();
    }
    let host = Desktop::new(data.path().into());
    let session = host.current().unwrap().session;
    let scheduler = host.active(&session).unwrap().tasks.clone();
    let project = open(&host, &session, root.path());
    let cursor = &project.cursor;
    let foreign = host
        .window(&host.detach(&session, cursor, None).unwrap())
        .unwrap();
    let foreign_page = foreign.initial(&session).unwrap().unwrap().page;
    assert_eq!(
        host.tasks_list(&session, None).unwrap().mode,
        Mode::Balanced
    );
    host.tasks_set_mode(&session, Some(cursor), Mode::Economy)
        .unwrap();

    // 先占住唯一槽位，让对真实根发出的控制在任何机器上都能稳定复现。
    let held = scheduler.enqueue(Priority::Normal).unwrap();
    held.ready().unwrap();
    let (signal, changed) = mpsc::channel();
    let queued = host
        .tasks_start(&session, cursor, move || {
            let _ = signal.send(());
        })
        .unwrap();
    assert_eq!(queued.status, Status::Queued);
    assert!(foreign.tasks_list(&session, Some(cursor)).is_err());
    assert!(control(
        &foreign,
        &session,
        &foreign_page.cursor,
        &queued,
        Action::Cancel
    )
    .is_err());
    assert!(foreign
        .tasks_list(&session, Some(&foreign_page.cursor))
        .unwrap()
        .tasks
        .is_empty());
    assert_eq!(foreign.tasks_exit(&session, None, true).unwrap().active, 0);
    assert_eq!(host.tasks_exit(&session, None, false).unwrap().active, 1);

    let paused = control(&host, &session, cursor, &queued, Action::Pause).unwrap();
    assert_eq!(paused.status, Status::Paused);
    assert!(matches!(
        control(&host, &session, cursor, &queued, Action::Cancel),
        Err(Error::Workspace(WorkspaceError::StaleRevision))
    ));
    let resumed = control(&host, &session, cursor, &paused, Action::Resume).unwrap();
    assert_eq!(resumed.status, Status::Queued);
    let priority = control(&host, &session, cursor, &resumed, Action::Raise).unwrap();
    assert_eq!(priority.priority, Priority::High);
    let cancelled = control(&host, &session, cursor, &priority, Action::Cancel).unwrap();
    assert_eq!(cancelled.status, Status::Cancelled);
    let retry = control(&host, &session, cursor, &cancelled, Action::Retry).unwrap();
    assert_ne!(retry.id, cancelled.id);
    assert_eq!(retry.priority, Priority::High);
    assert!(control(&host, &session, cursor, &cancelled, Action::Cancel).is_err());
    // 离开目录视图只结束自动观察，用户手动重试仍可由返回的目录视图加入。
    host.cancel_catalog(&session, cursor).unwrap();
    assert_eq!(snapshot(&host, &session, cursor).status, Status::Queued);

    held.finish(Err(CatalogError::Cancelled.into()));
    changed.recv_timeout(Duration::from_secs(5)).unwrap();
    let completed = snapshot(&host, &session, cursor);
    assert_eq!(completed.id, retry.id);
    assert_eq!(completed.status, Status::Completed);
    assert_eq!(completed.remaining, Some(0));
    assert_eq!(completed.scanned, 3);
    assert!(completed.files_per_second > 0.0);
    let wire = serde_json::to_value(host.tasks_list(&session, Some(cursor)).unwrap()).unwrap();
    assert_eq!(wire["version"], 1);
    assert_eq!(wire["tasks"][0]["status"], "completed");
    assert_eq!(wire["tasks"][0]["version"], 1);
    assert_eq!(wire["tasks"][0]["remaining"], 0);
    assert_eq!(wire["tasks"][0]["error"], serde_json::Value::Null);
    assert!(wire["tasks"][0]["filesPerSecond"].as_f64().unwrap() > 0.0);
    let catalog = host
        .observe_catalog(&session, cursor, None, || {})
        .unwrap()
        .unwrap();
    assert_eq!(catalog.revision, "1");
    assert_eq!(catalog.records.len(), 3);
    assert_eq!(root.path().read_dir().unwrap().count(), 3);
    assert!(!host.has_active_tasks(&host.label));
}

#[test]
fn overview_recovers_after_a_failed_scan_once_the_depth_problem_is_fixed() {
    let data = tempdir().unwrap();
    let root = tempdir().unwrap();
    let host = Desktop::new(data.path().into());
    let session = host.current().unwrap().session;
    fs::write(root.path().join("原件"), b"original").unwrap();
    let page = open(&host, &session, root.path());
    let cursor = &page.cursor;
    let original = host.catalog(&session, cursor, None).unwrap().unwrap();
    let deep = root.path().join("过深");
    let mut path = deep.clone();
    for _ in 0..129 {
        path.push("a");
    }
    fs::create_dir_all(&path).unwrap();
    let failed = host.tasks_start(&session, cursor, || {}).unwrap();
    let waiter = host
        .active(&session)
        .unwrap()
        .tab(&host.label, cursor)
        .unwrap()
        .scan_tasks
        .job
        .as_ref()
        .unwrap()
        .waiter();
    let error = waiter.wait().unwrap_err();
    assert!(matches!(error, Error::Catalog(CatalogError::CatalogLimit)));
    let failed_status = snapshot(&host, &session, cursor);
    assert_eq!(failed_status.id, failed.id);
    assert_eq!(failed_status.status, Status::Failed);
    assert_eq!(failed_status.error.as_deref(), Some("CATALOG_LIMIT"));
    fs::remove_dir_all(deep).unwrap();
    fs::write(root.path().join("新附件"), b"second").unwrap();
    let current = host
        .observe_catalog(&session, cursor, None, || {})
        .unwrap()
        .unwrap();
    assert_ne!(snapshot(&host, &session, cursor).id, failed.id);
    assert_eq!(current.revision, "2");
    assert_eq!(current.records.len(), 2);
    assert!(current
        .records
        .iter()
        .any(|entry| entry.id == original.records[0].id));
    assert_eq!(fs::read(root.path().join("原件")).unwrap(), b"original");
}

#[test]
fn returning_to_overview_after_cancelling_starts_a_fresh_catalog() {
    let data = tempdir().unwrap();
    let root = tempdir().unwrap();
    fs::write(root.path().join("原件"), b"original").unwrap();
    let host = Desktop::new(data.path().into());
    let session = host.current().unwrap().session;
    let scheduler = host.active(&session).unwrap().tasks.clone();
    host.tasks_set_mode(&session, None, Mode::Economy).unwrap();
    let page = open(&host, &session, root.path());
    let cursor = &page.cursor;
    let held = scheduler.enqueue(Priority::Normal).unwrap();
    held.ready().unwrap();
    let started = host.tasks_start(&session, cursor, || {}).unwrap();
    let cancelled = control(&host, &session, cursor, &started, Action::Cancel).unwrap();
    assert_eq!(cancelled.status, Status::Cancelled);
    held.finish(Err(CatalogError::Cancelled.into()));
    host.cancel_catalog(&session, cursor).unwrap();
    let catalog = host
        .observe_catalog(&session, cursor, None, || {})
        .unwrap()
        .unwrap();
    assert_eq!(catalog.records[0].path, ["原件"]);
    assert_ne!(snapshot(&host, &session, cursor).id, started.id);
}

#[test]
fn confirmed_exit_or_page_refresh_cancels_only_the_owned_scan() {
    let data = tempdir().unwrap();
    let root = tempdir().unwrap();
    let host = Desktop::new(data.path().into());
    let session = host.current().unwrap().session;
    let scheduler = host.active(&session).unwrap().tasks.clone();
    host.tasks_set_mode(&session, None, Mode::Economy).unwrap();
    let page = open(&host, &session, root.path());
    let foreign = host
        .window(&host.detach(&session, &page.cursor, None).unwrap())
        .unwrap();
    let foreign_page = foreign.initial(&session).unwrap().unwrap().page;
    let held = scheduler.enqueue(Priority::Normal).unwrap();
    held.ready().unwrap();
    let own = host.tasks_start(&session, &page.cursor, || {}).unwrap();
    let other = foreign
        .tasks_start(&session, &foreign_page.cursor, || {})
        .unwrap();
    assert_eq!(host.tasks_exit(&session, None, true).unwrap().active, 1);
    assert_eq!(
        snapshot(&host, &session, &page.cursor).status,
        Status::Cancelled
    );
    assert_eq!(
        snapshot(&foreign, &session, &foreign_page.cursor).id,
        other.id
    );
    assert!(foreign.has_active_tasks(&foreign.label));
    let retry = control(
        &host,
        &session,
        &page.cursor,
        &snapshot(&host, &session, &page.cursor),
        Action::Retry,
    )
    .unwrap();
    assert_ne!(retry.id, own.id);
    let next = host
        .navigate(&session, &page.cursor, "refresh", None)
        .unwrap();
    assert_ne!(next.cursor, page.cursor);
    assert!(host.tasks_list(&session, Some(&page.cursor)).is_err());
    assert!(host
        .tasks_list(&session, Some(&next.cursor))
        .unwrap()
        .tasks
        .is_empty());
    assert!(!host.has_active_tasks(&host.label));
    assert_eq!(foreign.tasks_exit(&session, None, true).unwrap().active, 1);
    held.finish(Err(CatalogError::Cancelled.into()));
}

#[test]
fn resource_downgrades_cap_slots_and_queued_scans_start_in_priority_order() {
    let scheduler = Scheduler::default();
    scheduler.mode(Mode::Performance);
    assert_eq!(scheduler.snapshot(None).concurrency, 4);
    scheduler.observe_resources(Some(true), Some(false));
    let limited = scheduler.snapshot(None);
    assert_eq!(limited.mode, Mode::Performance);
    assert_eq!(limited.effective_mode, Mode::Economy);
    assert_eq!(limited.concurrency, 1);
    assert!(limited.low_battery);
    scheduler.observe_resources(Some(false), Some(true));
    let limited = scheduler.snapshot(None);
    assert!(limited.low_disk);
    assert!(!limited.low_battery);
    assert_eq!(limited.concurrency, 1);
    let held = scheduler.enqueue(Priority::Normal).unwrap();
    held.ready().unwrap();
    let low = scheduler.enqueue(Priority::Low).unwrap();
    let high = scheduler.enqueue(Priority::High).unwrap();
    let (reports, ready) = mpsc::channel();
    let low_worker = {
        let low = low.clone();
        let reports = reports.clone();
        std::thread::spawn(move || {
            low.ready().unwrap();
            reports.send(Priority::Low).unwrap();
            low.finish(Err(CatalogError::Cancelled.into()));
        })
    };
    let (release, released) = mpsc::channel();
    let high_worker = std::thread::spawn(move || {
        high.ready().unwrap();
        reports.send(Priority::High).unwrap();
        released.recv_timeout(Duration::from_secs(5)).unwrap();
        high.finish(Err(CatalogError::Cancelled.into()));
    });
    held.finish(Err(CatalogError::Cancelled.into()));
    assert_eq!(
        ready.recv_timeout(Duration::from_secs(5)).unwrap(),
        Priority::High
    );
    assert_eq!(low.view().status, Status::Queued);
    release.send(()).unwrap();
    assert_eq!(
        ready.recv_timeout(Duration::from_secs(5)).unwrap(),
        Priority::Low
    );
    low_worker.join().unwrap();
    high_worker.join().unwrap();
    scheduler.observe_resources(Some(false), Some(false));
    assert_eq!(scheduler.snapshot(None).concurrency, 4);
}

#[test]
fn a_paused_running_scan_releases_its_slot_and_resumes_the_same_work() {
    use weave_app::browser::catalog::ScanProgress;

    let scheduler = Scheduler::default();
    scheduler.mode(Mode::Economy);
    let running = scheduler.enqueue(Priority::Normal).unwrap();
    running.ready().unwrap();
    let before = running.view();
    assert_eq!(before.status, Status::Running);
    let paused = running
        .control(&before.id, &before.revision, Action::Pause)
        .unwrap();
    let worker = {
        let running = running.clone();
        std::thread::spawn(move || {
            running
                .checkpoint(ScanProgress {
                    scanned: 1,
                    remaining: Some(0),
                })
                .unwrap();
            running.finish(Ok(Arc::new(CatalogView {
                revision: "1".into(),
                records: vec![],
            })));
        })
    };
    let contender = scheduler.enqueue(Priority::Normal).unwrap();
    let (signal, acquired) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let other = std::thread::spawn(move || {
        contender.ready().unwrap();
        signal.send(()).unwrap();
        released.recv_timeout(Duration::from_secs(5)).unwrap();
        contender.finish(Err(CatalogError::Cancelled.into()));
    });
    acquired.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(running.view().status, Status::Paused);
    let resumed = running
        .control(&paused.id, &paused.revision, Action::Resume)
        .unwrap();
    assert_eq!(resumed.status, Status::Queued);
    assert_eq!(resumed.id, before.id);
    release.send(()).unwrap();
    worker.join().unwrap();
    other.join().unwrap();
    assert_eq!(running.view().status, Status::Completed);
    assert_eq!(running.view().scanned, 1);
}

#[test]
fn v1_wire_fixture_drives_actions_and_matches_real_snapshots() {
    use serde_json::Value;
    let fixture: Value =
        serde_json::from_str(include_str!("../../../../../tests/tasks-v1.json")).unwrap();
    for command in fixture["commands"].as_object().unwrap().values() {
        assert!(crate::require_v1(command["version"].as_u64().unwrap() as u32).is_ok());
    }
    assert!(crate::require_v1(2).is_err());
    let scheduler = Scheduler::default();
    let mode = serde_json::from_value(fixture["commands"]["setMode"]["mode"].clone()).unwrap();
    scheduler.mode(mode);
    let job = scheduler.enqueue(Priority::Normal).unwrap();
    let mut snapshot = serde_json::to_value(scheduler.snapshot(Some(&job))).unwrap();
    let item = job.view();
    let sample = &fixture["snapshot"];
    assert_eq!(snapshot["tasks"][0]["id"], item.id);
    assert_eq!(snapshot["tasks"][0]["revision"], item.revision);
    assert_eq!(snapshot["revision"], item.revision);
    snapshot["revision"] = sample["revision"].clone();
    snapshot["tasks"][0]["id"] = sample["tasks"][0]["id"].clone();
    snapshot["tasks"][0]["revision"] = sample["tasks"][0]["revision"].clone();
    assert_eq!(snapshot, *sample);

    let request = &fixture["commands"]["control"];
    let action: Action = serde_json::from_value(request["action"].clone()).unwrap();
    let mut progress =
        serde_json::to_value(job.event(request["cursor"].as_str().unwrap())).unwrap();
    assert_eq!(progress["id"], item.id);
    assert_eq!(progress["revision"], item.revision);
    assert_eq!(progress["sequence"], item.revision);
    for field in ["id", "revision", "sequence"] {
        progress[field] = fixture["progress"][field].clone();
    }
    assert_eq!(progress, fixture["progress"]);
    let paused = job.control(&item.id, &item.revision, action).unwrap();
    assert_eq!(paused.status, Status::Paused);
    assert_eq!(
        serde_json::to_value(Exit {
            version: 1,
            active: 1
        })
        .unwrap(),
        fixture["exit"]
    );
    let waiter = job.waiter();
    job.cancel_user();
    assert_eq!(
        serde_json::to_value(waiter.wait().unwrap_err()).unwrap(),
        fixture["userCancellation"]
    );
}

#[test]
fn progress_signals_are_scoped_and_allow_a_snapshot_from_the_callback() {
    let data = tempdir().unwrap();
    let root = tempdir().unwrap();
    fs::write(root.path().join("条目.txt"), b"synthetic").unwrap();
    let host = Desktop::new(data.path().into());
    let session = host.current().unwrap().session;
    let page = open(&host, &session, root.path());
    let cursor = &page.cursor;
    let foreign = host
        .window(&host.detach(&session, cursor, None).unwrap())
        .unwrap();
    let foreign_page = foreign.initial(&session).unwrap().unwrap().page;
    let (reports, updates) = mpsc::channel();
    let (other_reports, other_updates) = mpsc::channel();
    foreign
        .watch_task_progress(&session, &foreign_page.cursor, move |event| {
            let _ = other_reports.send(event);
        })
        .unwrap();
    let subscriber = host.clone();
    let subscribed_session = session.clone();
    host.watch_task_progress(&session, cursor, move |event| {
        let view = subscriber
            .tasks_list(&subscribed_session, Some(&event.cursor))
            .unwrap();
        let _ = reports.send((event, view));
    })
    .unwrap();
    let catalog = host
        .observe_catalog(&session, cursor, None, || {})
        .unwrap()
        .unwrap();
    assert_eq!(catalog.records.len(), 1);
    let (running, running_view) = updates.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(running.version, 1);
    assert_eq!(running.cursor, *cursor);
    assert_eq!(running.id, running_view.tasks[0].id);
    assert_eq!(running_view.tasks[0].status, Status::Running);
    // 扫描超过上报间隔时可有多次 Running，所有中间通知共用同一完成期限。
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut sequence = running.sequence.parse::<u64>().unwrap();
    let completed_view = loop {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .expect("等待扫描完成事件超时");
        let (event, view) = updates.recv_timeout(remaining).unwrap();
        assert_eq!(event.version, 1);
        assert_eq!(event.cursor, *cursor);
        assert_eq!(event.id, running.id);
        assert_eq!(view.tasks[0].id, running.id);
        let next = event.sequence.parse::<u64>().unwrap();
        assert!(next > sequence);
        sequence = next;
        match view.tasks[0].status {
            Status::Running => continue,
            Status::Completed => break view,
            other => panic!("扫描进度状态异常：{other:?}"),
        }
    };
    assert_eq!(completed_view.tasks[0].scanned, 1);
    assert!(other_updates.try_recv().is_err());
    host.close_tab(&session, Some(cursor)).unwrap();
}

#[test]
fn a_pending_copy_cannot_start_catalog_tasks_and_read_only_copy_can_observe() {
    use weave_app::first_save::IdentityAction;
    let data = tempdir().unwrap();
    let original = tempdir().unwrap();
    let copy = tempdir().unwrap();
    let host = Desktop::new(data.path().into());
    let session = host.current().unwrap().session;
    let source = open(&host, &session, original.path());
    host.project_save(
        &session,
        &source.cursor,
        "合成项目",
        StorageHint::Project,
        false,
    )
    .unwrap();
    fs::create_dir(copy.path().join(".folderweave")).unwrap();
    for name in ["project.json", "project.db"] {
        let relative = Path::new(".folderweave").join(name);
        fs::copy(original.path().join(&relative), copy.path().join(&relative)).unwrap();
    }
    fs::write(copy.path().join("临时.txt"), b"synthetic").unwrap();
    let pending = open(&host, &session, copy.path());
    assert!(matches!(
        host.observe_catalog(&session, &pending.cursor, None, || {}),
        Err(Error::Project(ProjectError::ReadOnly))
    ));
    assert!(host.tasks_start(&session, &pending.cursor, || {}).is_err());
    let plan = host.identity_preview(&session, &pending.cursor).unwrap();
    let read_only = host
        .identity_apply(
            &session,
            &pending.cursor,
            &plan.token,
            IdentityAction::ReadOnly,
        )
        .unwrap();
    assert!(host
        .tasks_start(&session, &read_only.cursor, || {})
        .is_err());
    let catalog = host
        .observe_catalog(&session, &read_only.cursor, None, || {})
        .unwrap()
        .unwrap();
    assert_eq!(catalog.records[0].path, ["临时.txt"]);
    let completed = snapshot(&host, &session, &read_only.cursor);
    assert!(matches!(
        control(
            &host,
            &session,
            &read_only.cursor,
            &completed,
            Action::Retry
        ),
        Err(Error::Project(ProjectError::ReadOnly))
    ));
}
