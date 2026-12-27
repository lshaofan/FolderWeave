//! 任务控制只接受窗口持有的标签游标，工作线程只返回当前扫描代次的结果。
mod resources;
mod scheduler;
#[cfg(all(test, any(target_os = "macos", windows)))]
mod tests;

use super::*;
use scheduler::{Job, Outcome};
use serde::Deserialize;
use std::time::{Duration, Instant};
use weave_app::browser::catalog::{CatalogError, CatalogView};

pub(super) use scheduler::Scheduler;
pub(super) type Signal = Arc<dyn Fn() + Send + Sync>;
type ProgressSignal = Arc<dyn Fn(ProgressEvent) + Send + Sync>;
const PROGRESS_EVENT_INTERVAL: Duration = Duration::from_millis(150);

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Economy,
    #[default]
    Balanced,
    Performance,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
enum Priority {
    Low,
    #[default]
    Normal,
    High,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Status {
    Queued,
    Running,
    Paused,
    Completed,
    Failed,
    Cancelled,
}

impl Status {
    fn active(self) -> bool {
        matches!(self, Self::Queued | Self::Running | Self::Paused)
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Pause,
    Resume,
    Cancel,
    Retry,
    Raise,
    Lower,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanTask {
    version: u32,
    id: String,
    revision: String,
    status: Status,
    priority: Priority,
    scanned: usize,
    remaining: Option<usize>,
    files_per_second: f64,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    version: u32,
    revision: String,
    mode: Mode,
    effective_mode: Mode,
    low_battery: bool,
    low_disk: bool,
    concurrency: usize,
    tasks: Vec<ScanTask>,
}

impl Snapshot {
    pub(super) fn effective_mode_name(&self) -> &'static str {
        match self.effective_mode {
            Mode::Economy => "eco",
            Mode::Balanced => "balanced",
            Mode::Performance => "performance",
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Exit {
    version: u32,
    active: usize,
}

#[derive(Debug, Serialize)]
pub struct ProgressEvent {
    version: u32,
    cursor: String,
    id: String,
    revision: String,
    sequence: String,
}

#[derive(Default)]
pub(super) struct TabTasks {
    job: Option<Arc<Job>>,
    signal: Option<Signal>,
    progress_signal: Option<ProgressSignal>,
    manual: bool,
}

impl TabTasks {
    pub(super) fn invalidate(&mut self) {
        if let Some(job) = self.job.take() {
            job.cancel();
        }
        self.manual = false;
    }

    pub(super) fn detach_observer(&mut self) -> bool {
        if !self.manual {
            self.invalidate();
        }
        self.active()
    }

    fn active(&self) -> bool {
        self.job.as_ref().is_some_and(|job| job.active())
    }
}

impl Drop for TabTasks {
    fn drop(&mut self) {
        self.invalidate();
    }
}

fn invalid_action() -> Error {
    Error::Query {
        code: "INVALID_TASK_ACTION",
    }
}

struct Pending {
    job: Arc<Job>,
    epoch: Uuid,
    signal: Option<Signal>,
}

impl Desktop {
    pub fn watch_task_progress(
        &self,
        session: &str,
        cursor: &str,
        emit: impl Fn(ProgressEvent) + Send + Sync + 'static,
    ) -> Result<()> {
        let mut inner = self.active(session)?;
        inner.tab(&self.label, cursor)?.scan_tasks.progress_signal = Some(Arc::new(emit));
        Ok(())
    }

    fn send_task_progress(&self, session: &str, cursor: &str, job: &Arc<Job>) {
        let notification = self.active(session).ok().and_then(|mut inner| {
            let task = &inner.tab(&self.label, cursor).ok()?.scan_tasks;
            let emit = task.progress_signal.as_ref()?;
            task.job
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, job))
                .then(|| (emit.clone(), job.event(cursor)))
        });
        if let Some((emit, event)) = notification {
            emit(event);
        }
    }

    fn inspect_tasks<T>(
        &self,
        session: &str,
        cursor: Option<&str>,
        inspect: impl FnOnce(&mut Inner, Option<&str>) -> Result<T>,
    ) -> Result<T> {
        if let Some(cursor) = cursor {
            self.with_tab(session, cursor, true, |inner, _, _| {
                inspect(inner, Some(cursor))
            })
        } else {
            inspect(&mut *self.active(session)?, None)
        }
    }

    pub fn tasks_list(&self, session: &str, cursor: Option<&str>) -> Result<Snapshot> {
        let scheduler = self.active(session)?.tasks.clone();
        scheduler.sample_resources(&self.root);
        self.inspect_tasks(session, cursor, |inner, cursor| {
            let job = cursor
                .map(|cursor| inner.tab(&self.label, cursor))
                .transpose()?
                .and_then(|tab| tab.scan_tasks.job.clone());
            Ok(inner.tasks.snapshot(job.as_deref()))
        })
    }

    pub fn tasks_set_mode(
        &self,
        session: &str,
        cursor: Option<&str>,
        mode: Mode,
    ) -> Result<Snapshot> {
        let scheduler = self.active(session)?.tasks.clone();
        scheduler.sample_resources(&self.root);
        self.inspect_tasks(session, cursor, |inner, cursor| {
            let job = cursor
                .map(|cursor| inner.tab(&self.label, cursor))
                .transpose()?
                .and_then(|tab| tab.scan_tasks.job.clone());
            inner.tasks.mode(mode);
            Ok(inner.tasks.snapshot(job.as_deref()))
        })
    }

    fn enqueue_scan(&self, inner: &mut Inner, cursor: &str, priority: Priority) -> Result<Pending> {
        let scheduler = inner.tasks.clone();
        let tab = inner.tab(&self.label, cursor)?;
        let job = scheduler.enqueue(priority)?;
        tab.scan_tasks.invalidate();
        tab.scan_tasks.job = Some(job.clone());
        Ok(Pending {
            job,
            epoch: tab.rule_epoch,
            signal: tab.scan_tasks.signal.clone(),
        })
    }

    pub fn tasks_start(
        &self,
        session: &str,
        cursor: &str,
        signal: impl Fn() + Send + Sync + 'static,
    ) -> Result<ScanTask> {
        let (job, pending) = self.with_tab(session, cursor, true, |inner, _, page| {
            page.require_bound()?;
            let tab = inner.tab(&self.label, cursor)?;
            tab.scan_tasks.signal = Some(Arc::new(signal));
            if let Some(job) = &tab.scan_tasks.job {
                if job.active() {
                    tab.scan_tasks.manual = true;
                    return Ok((job.clone(), None));
                }
            }
            let pending = self.enqueue_scan(inner, cursor, Priority::Normal)?;
            inner.tab(&self.label, cursor)?.scan_tasks.manual = true;
            Ok((pending.job.clone(), Some(pending)))
        })?;
        if let Some(pending) = pending {
            self.launch_scan(session, cursor, pending, true);
        }
        Ok(job.view())
    }

    pub fn tasks_control(
        &self,
        session: &str,
        cursor: &str,
        id: &str,
        revision: &str,
        action: Action,
    ) -> Result<ScanTask> {
        let (task, pending) = self.with_tab(session, cursor, true, |inner, _, page| {
            if matches!(action, Action::Retry) {
                page.require_bound()?;
            }
            let tab = inner.tab(&self.label, cursor)?;
            let job = tab
                .scan_tasks
                .job
                .clone()
                .ok_or(WorkspaceError::StaleRevision)?;
            let view = job.control(id, revision, action)?;
            tab.scan_tasks.manual = true;
            if matches!(action, Action::Cancel) {
                tab.catalog.cancel();
                tab.catalog_revision = None;
            }
            if matches!(action, Action::Retry) {
                let pending = self.enqueue_scan(inner, cursor, view.priority)?;
                inner.tab(&self.label, cursor)?.scan_tasks.manual = true;
                return Ok((pending.job.view(), Some(pending)));
            }
            Ok((view, None))
        })?;
        if let Some(pending) = pending {
            self.launch_scan(session, cursor, pending, true);
        }
        Ok(task)
    }

    pub fn has_active_tasks(&self, label: &str) -> bool {
        self.lock().is_ok_and(|inner| {
            inner
                .windows
                .get(label)
                .is_some_and(|window| window.tabs.iter().any(|tab| tab.scan_tasks.active()))
        })
    }

    pub fn tasks_exit(&self, session: &str, cursor: Option<&str>, confirmed: bool) -> Result<Exit> {
        self.inspect_tasks(session, cursor, |inner, _| {
            let window = inner.window(&self.label)?;
            let mut active = 0;
            for tab in &mut window.tabs {
                if let Some(job) = tab.scan_tasks.job.as_ref().filter(|job| job.active()) {
                    active += 1;
                    if confirmed {
                        job.cancel_user();
                        tab.catalog.cancel();
                        tab.catalog_revision = None;
                    }
                }
            }
            Ok(Exit { version: 1, active })
        })
    }

    pub fn stop_tasks(&self) {
        if let Ok(mut inner) = self.lock() {
            inner.tasks.shutdown();
            for tab in inner
                .windows
                .values_mut()
                .flat_map(|window| &mut window.tabs)
            {
                tab.catalog.cancel();
            }
        }
    }

    pub(super) fn scheduled_catalog(
        &self,
        session: &str,
        cursor: &str,
        known: Option<&str>,
        observer: bool,
        signal: Option<Signal>,
    ) -> Result<Option<CatalogView>> {
        let pending = self.with_tab(session, cursor, true, |inner, _, page| {
            if page.identity == Some(super::identity::CopyState::Pending) {
                return Err(ProjectError::ReadOnly.into());
            }
            let (tab, store) = inner.catalog_parts(&self.label, cursor)?;
            if let Some(signal) = signal {
                tab.scan_tasks.signal = Some(signal);
            }
            if observer
                && known.is_some()
                && known == tab.catalog_revision.as_deref()
                && !tab.catalog.dirty()
            {
                return Ok(None);
            }
            if let Some(job) = &tab.scan_tasks.job {
                if let Some(waiter) = job.join(observer, !tab.catalog.dirty()) {
                    return Ok(Some((waiter, None)));
                }
            }
            // 取用应用当前空间目录，且保留原始目录读权限的验证。
            store.validate(session)?;
            let pending = self.enqueue_scan(inner, cursor, Priority::Normal)?;
            Ok(Some((pending.job.waiter(), Some(pending))))
        })?;
        let Some((waiter, pending)) = pending else {
            return Ok(None);
        };
        if let Some(pending) = pending {
            self.launch_scan(session, cursor, pending, false);
        }
        let view = waiter.wait()?;
        self.with_tab(session, cursor, true, |inner, browser, _| {
            let (tab, store) = inner.catalog_parts(&self.label, cursor)?;
            if !tab
                .scan_tasks
                .job
                .as_ref()
                .is_some_and(|job| waiter.is(job))
                || tab.catalog_revision.as_deref() != Some(&view.revision)
            {
                return Err(WorkspaceError::StaleRevision.into());
            }
            store.validate_catalog_revision(session, &browser.root_key()?, &view.revision)?;
            Ok(())
        })?;
        Ok(Some((*view).clone()))
    }

    fn launch_scan(&self, session: &str, cursor: &str, pending: Pending, notify: bool) {
        let host = self.clone();
        let session = session.to_owned();
        let cursor = cursor.to_owned();
        let backup = pending.job.clone();
        let fallback_session = session.clone();
        let fallback_cursor = cursor.clone();
        if std::thread::Builder::new()
            .name("folderweave-catalog".into())
            .spawn(move || {
                let job = pending.job.clone();
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    host.run_scheduled_scan(&session, &cursor, &pending)
                }))
                .unwrap_or_else(|_| Err(WorkspaceError::StorageError.into()));
                let installed = result.is_ok();
                job.finish(result);
                host.send_task_progress(&session, &cursor, &job);
                if notify && installed {
                    if let Some(signal) = &pending.signal {
                        signal();
                    }
                }
            })
            .is_err()
        {
            backup.finish(Err(WorkspaceError::StorageError.into()));
            self.send_task_progress(&fallback_session, &fallback_cursor, &backup);
        }
    }

    fn run_scheduled_scan(&self, session: &str, cursor: &str, pending: &Pending) -> Outcome {
        use weave_app::browser::catalog::ScanProgress;

        let Pending { job, epoch, signal } = pending;
        job.sample_resources(&self.root);
        let mut last_notice = None;
        for attempt in 0..3 {
            job.checkpoint(ScanProgress::default())?;
            if last_notice.is_none() {
                self.send_task_progress(session, cursor, job);
                last_notice = Some(Instant::now());
            }
            let mut scan = self.with_tab(session, cursor, true, |inner, browser, _| {
                let (tab, store) = inner.catalog_parts(&self.label, cursor)?;
                if tab.rule_epoch != *epoch {
                    return Err(WorkspaceError::StaleRevision.into());
                }
                job.check_active()?;
                Ok(tab.catalog.begin(browser, store, session)?)
            })?;
            job.sample_disk(scan.low_disk());
            if let Some(signal) = signal.clone() {
                scan.on_change(move || signal());
            }
            let mut checked = Instant::now();
            let mut scanned = Some(scan.run_with(|progress| {
                if checked.elapsed() >= Duration::from_secs(3) {
                    job.sample_resources(&self.root);
                    checked = Instant::now();
                }
                let Ok(changed) = job.checkpoint(progress) else {
                    return false;
                };
                if changed
                    && last_notice.is_some_and(|time| time.elapsed() >= PROGRESS_EVENT_INTERVAL)
                {
                    self.send_task_progress(session, cursor, job);
                    last_notice = Some(Instant::now());
                }
                true
            })?);
            loop {
                job.ready()?;
                let result = self.with_tab(session, cursor, true, |inner, browser, _| {
                    let (tab, store) = inner.catalog_parts(&self.label, cursor)?;
                    if tab.rule_epoch != *epoch {
                        return Err(WorkspaceError::StaleRevision.into());
                    }
                    if !job.can_commit()? {
                        return Ok(None);
                    }
                    let view =
                        match tab
                            .catalog
                            .commit(scanned.take().unwrap(), browser, store, session)
                        {
                            // 同根的另一个授权页可以先发布。重新取本根基线，绝不复用过期候选。
                            Err(CatalogError::Workspace(WorkspaceError::StaleRevision)) => {
                                return Err(CatalogError::RescanRequired.into());
                            }
                            result => result?,
                        };
                    tab.catalog_revision = Some(view.revision.clone());
                    let view = Arc::new(view);
                    // 将发布与完成状态放在同一个会话锁下，取消只能发生在其之前或之后。
                    job.finish(Ok(view.clone()));
                    Ok(Some(view))
                });
                match result {
                    Ok(None) => continue,
                    Ok(Some(view)) => return Ok(view),
                    Err(Error::Catalog(CatalogError::RescanRequired)) if attempt < 2 => break,
                    Err(error) => return Err(error),
                }
            }
        }
        Err(CatalogError::RescanRequired.into())
    }
}

// 工作台预览共享目录扫描的并发、排队和节能调度。结果只交给窗口，不能安装为标签目录。
pub(super) struct PreviewTask(Arc<Job>);
pub(super) struct PreviewStop(std::sync::Weak<Job>);

impl Scheduler {
    pub(super) fn preview_task(&self) -> Result<(PreviewTask, PreviewStop)> {
        let job = self.enqueue(Priority::Low)?;
        let stop = PreviewStop(Arc::downgrade(&job));
        Ok((PreviewTask(job), stop))
    }
}

impl PreviewTask {
    pub(super) fn ready(&self, path: &Path) -> Result<()> {
        self.0.sample_resources(path);
        self.0.ready()
    }
    pub(super) fn checkpoint(&self, scanned: usize) -> Result<bool> {
        self.0
            .checkpoint(weave_app::browser::catalog::ScanProgress {
                scanned,
                remaining: None,
            })
    }
}

impl Drop for PreviewStop {
    fn drop(&mut self) {
        if let Some(job) = self.0.upgrade() {
            job.cancel();
        }
    }
}
