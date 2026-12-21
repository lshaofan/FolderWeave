use super::*;
use std::{
    cmp::Reverse,
    sync::Condvar,
    time::{Duration, Instant},
};
use weave_app::browser::catalog::ScanProgress;

pub(super) type Outcome = Result<Arc<CatalogView>>;
const MAX_WORKERS: usize = 32;
const RECENT_RESULTS: usize = 8;
const REPORT_INTERVAL: Duration = Duration::from_millis(75);

#[derive(Clone, Default)]
pub(in crate::session) struct Scheduler(Arc<Shared>);

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    jobs: HashMap<Uuid, Entry>,
    revision: u64,
    mode: Mode,
    low_battery: bool,
    low_disk: bool,
    low_disk_jobs: usize,
    slots: usize,
    last_sample: Option<Instant>,
    stopping: bool,
}

struct Entry {
    order: u64,
    revision: u64,
    priority: Priority,
    status: Status,
    slot: bool,
    worker: bool,
    low_disk: bool,
    waiters: usize,
    progress: ScanProgress,
    last_report: Instant,
    elapsed: Duration,
    started: Option<Instant>,
    outcome: Option<Outcome>,
}

pub(super) struct Job {
    id: Uuid,
    scheduler: Scheduler,
}

pub(super) struct Waiter(Arc<Job>);

fn cancelled() -> Error {
    CatalogError::Cancelled.into()
}

fn cancelled_by_user() -> Error {
    Error::Query {
        code: "TASK_CANCELLED",
    }
}

impl State {
    fn touch(&mut self) -> u64 {
        self.revision += 1;
        self.revision
    }

    fn disk_limited(&self) -> bool {
        self.low_disk || self.low_disk_jobs > 0
    }

    fn effective_mode(&self) -> Mode {
        if self.low_battery || self.disk_limited() {
            Mode::Economy
        } else {
            self.mode
        }
    }

    fn capacity(&self) -> usize {
        match self.effective_mode() {
            Mode::Economy => 1,
            Mode::Balanced => 2,
            Mode::Performance => 4,
        }
    }

    fn release(&mut self, id: Uuid) {
        let job = self.jobs.get_mut(&id).unwrap();
        if std::mem::replace(&mut job.slot, false) {
            self.slots -= 1;
        }
        if let Some(started) = job.started.take() {
            job.elapsed += started.elapsed();
        }
    }

    fn transition(&mut self, id: Uuid, status: Status) {
        let revision = self.touch();
        let job = self.jobs.get_mut(&id).unwrap();
        if job.low_disk && job.status.active() && !status.active() {
            self.low_disk_jobs -= 1;
        }
        job.status = status;
        job.revision = revision;
    }

    fn cancel(&mut self, id: Uuid, error: Error) {
        if self.jobs[&id].status.active() {
            self.transition(id, Status::Cancelled);
            self.jobs.get_mut(&id).unwrap().outcome = Some(Err(error));
        }
    }

    fn needs_slot(&self, id: Uuid) -> bool {
        let job = &self.jobs[&id];
        !job.slot && job.status == Status::Queued
    }

    fn top_queued(&self) -> Option<Uuid> {
        self.jobs
            .iter()
            .filter(|(_, job)| !job.slot && job.status == Status::Queued)
            .max_by_key(|(_, job)| (job.priority, Reverse(job.order)))
            .map(|(&id, _)| id)
    }

    fn should_yield(&self, id: Uuid) -> bool {
        let capacity = self.capacity();
        if self.slots <= capacity {
            return false;
        }
        let job = &self.jobs[&id];
        let rank = (job.priority, Reverse(job.order));
        self.jobs
            .values()
            .filter(|other| other.slot && (other.priority, Reverse(other.order)) > rank)
            .count()
            >= capacity
    }

    fn prune_results(&mut self) {
        let mut completed = self
            .jobs
            .iter()
            .filter(|(_, job)| job.waiters == 0 && matches!(job.outcome, Some(Ok(_))))
            .map(|(id, job)| (*id, job.revision))
            .collect::<Vec<_>>();
        if completed.len() > RECENT_RESULTS {
            completed.sort_unstable_by_key(|item| Reverse(item.1));
            for (id, _) in completed.into_iter().skip(RECENT_RESULTS) {
                self.jobs.get_mut(&id).unwrap().outcome = None;
            }
        }
    }
}

impl Entry {
    fn view(&self, id: Uuid) -> ScanTask {
        let error = self
            .outcome
            .as_ref()
            .and_then(|result| result.as_ref().err());
        let error = error
            .and_then(|error| serde_json::to_value(error).ok())
            .and_then(|value| value["code"].as_str().map(str::to_owned));
        let seconds = self.elapsed.as_secs_f64()
            + self
                .started
                .map_or(0.0, |start| start.elapsed().as_secs_f64());
        let speed = if matches!(self.status, Status::Running | Status::Completed) && seconds > 0.0 {
            self.progress.scanned as f64 / seconds
        } else {
            0.0
        };
        ScanTask {
            version: 1,
            id: id.to_string(),
            revision: self.revision.to_string(),
            status: self.status,
            priority: self.priority,
            scanned: self.progress.scanned,
            remaining: self.progress.remaining,
            files_per_second: speed,
            error,
        }
    }
}

impl Scheduler {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(|err| err.into_inner())
    }

    fn wake(&self) {
        self.0.changed.notify_all();
    }

    fn wait<'a>(&self, state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        self.0
            .changed
            .wait(state)
            .unwrap_or_else(|err| err.into_inner())
    }

    pub(in crate::session) fn shutdown(&self) {
        let mut state = self.lock();
        state.stopping = true;
        let ids: Vec<_> = state.jobs.keys().copied().collect();
        for id in ids {
            state.cancel(id, cancelled());
        }
        self.wake();
    }

    pub(super) fn sample_resources(&self, path: &Path) {
        {
            let mut state = self.lock();
            if state
                .last_sample
                .is_some_and(|last| last.elapsed() < Duration::from_secs(3))
            {
                return;
            }
            state.last_sample = Some(Instant::now());
        }
        let battery = resources::low_battery();
        let disk = weave_app::browser::catalog::low_disk_at(path);
        self.observe_resources(battery, disk);
    }

    pub(super) fn observe_resources(&self, battery: Option<bool>, disk: Option<bool>) {
        let mut state = self.lock();
        let low_battery = battery.unwrap_or(state.low_battery);
        let low_disk = disk.unwrap_or(state.low_disk);
        if (state.low_battery, state.low_disk) != (low_battery, low_disk) {
            state.low_battery = low_battery;
            state.low_disk = low_disk;
            state.touch();
            self.wake();
        }
    }

    pub(super) fn mode(&self, mode: Mode) {
        let mut state = self.lock();
        if state.mode != mode {
            state.mode = mode;
            state.touch();
            self.wake();
        }
    }

    pub(in crate::session) fn effective_mode_name(&self) -> &'static str {
        self.snapshot(None).effective_mode_name()
    }

    pub(super) fn snapshot(&self, job: Option<&Job>) -> Snapshot {
        let state = self.lock();
        Snapshot {
            version: 1,
            revision: state.revision.to_string(),
            mode: state.mode,
            effective_mode: state.effective_mode(),
            low_battery: state.low_battery,
            low_disk: state.disk_limited(),
            concurrency: state.capacity(),
            tasks: job
                .map(|job| state.jobs[&job.id].view(job.id))
                .into_iter()
                .collect(),
        }
    }

    pub(super) fn enqueue(&self, priority: Priority) -> Result<Arc<Job>> {
        let mut state = self.lock();
        if state.stopping {
            return Err(cancelled());
        }
        if state.jobs.values().filter(|job| job.worker).count() >= MAX_WORKERS {
            return Err(Error::Query { code: "TASK_LIMIT" });
        }
        let order = state.touch();
        let id = Uuid::new_v4();
        state.jobs.insert(
            id,
            Entry {
                order,
                revision: order,
                priority,
                status: Status::Queued,
                slot: false,
                worker: true,
                low_disk: false,
                waiters: 0,
                progress: ScanProgress::default(),
                last_report: Instant::now(),
                elapsed: Duration::ZERO,
                started: None,
                outcome: None,
            },
        );
        Ok(Arc::new(Job {
            id,
            scheduler: self.clone(),
        }))
    }
}

impl Job {
    pub(super) fn active(&self) -> bool {
        self.scheduler.lock().jobs[&self.id].status.active()
    }

    pub(super) fn cancel(&self) {
        self.scheduler.lock().cancel(self.id, cancelled());
        self.scheduler.wake();
    }

    pub(super) fn cancel_user(&self) {
        self.scheduler.lock().cancel(self.id, cancelled_by_user());
        self.scheduler.wake();
    }

    pub(super) fn view(&self) -> ScanTask {
        self.scheduler.lock().jobs[&self.id].view(self.id)
    }

    pub(super) fn event(&self, cursor: &str) -> ProgressEvent {
        let state = self.scheduler.lock();
        ProgressEvent {
            version: 1,
            cursor: cursor.to_owned(),
            id: self.id.to_string(),
            revision: state.jobs[&self.id].revision.to_string(),
            sequence: state.revision.to_string(),
        }
    }

    pub(super) fn check_active(&self) -> Result<()> {
        self.active().then_some(()).ok_or_else(cancelled)
    }

    pub(super) fn can_commit(&self) -> Result<bool> {
        let state = self.scheduler.lock();
        let job = &state.jobs[&self.id];
        if !job.status.active() {
            return Err(cancelled());
        }
        Ok(job.status == Status::Running && job.slot && !state.should_yield(self.id))
    }

    pub(super) fn control(&self, id: &str, revision: &str, action: Action) -> Result<ScanTask> {
        let mut state = self.scheduler.lock();
        let job = &state.jobs[&self.id];
        if Uuid::parse_str(id).ok() != Some(self.id) || revision != job.revision.to_string() {
            return Err(WorkspaceError::StaleRevision.into());
        }
        let status = job.status;
        let priority = job.priority;
        match action {
            Action::Pause if matches!(status, Status::Running | Status::Queued) => {
                state.transition(self.id, Status::Paused);
            }
            Action::Resume if status == Status::Paused => {
                let status = if job.slot {
                    Status::Running
                } else {
                    Status::Queued
                };
                state.transition(self.id, status);
            }
            Action::Cancel if status.active() => state.cancel(self.id, cancelled_by_user()),
            Action::Retry if matches!(status, Status::Failed | Status::Cancelled) => {}
            Action::Raise if status.active() && priority < Priority::High => {
                let revision = state.touch();
                let job = state.jobs.get_mut(&self.id).unwrap();
                job.revision = revision;
                job.priority = if priority == Priority::Low {
                    Priority::Normal
                } else {
                    Priority::High
                };
            }
            Action::Lower if status.active() && priority > Priority::Low => {
                let revision = state.touch();
                let job = state.jobs.get_mut(&self.id).unwrap();
                job.revision = revision;
                job.priority = if priority == Priority::High {
                    Priority::Normal
                } else {
                    Priority::Low
                };
            }
            _ => return Err(invalid_action()),
        }
        self.scheduler.wake();
        Ok(state.jobs[&self.id].view(self.id))
    }

    pub(super) fn sample_resources(&self, path: &Path) {
        self.scheduler.sample_resources(path);
    }

    pub(super) fn sample_disk(&self, low_disk: Option<bool>) {
        let Some(low_disk) = low_disk else { return };
        let mut state = self.scheduler.lock();
        let job = state.jobs.get_mut(&self.id).unwrap();
        if job.low_disk != low_disk && job.status.active() {
            job.low_disk = low_disk;
            if low_disk {
                state.low_disk_jobs += 1;
            } else {
                state.low_disk_jobs -= 1;
            }
            state.touch();
            self.scheduler.wake();
        }
    }

    pub(super) fn ready(&self) -> Result<()> {
        self.acquire(self.scheduler.lock()).map(drop)
    }

    pub(super) fn checkpoint(&self, progress: ScanProgress) -> Result<bool> {
        let mut state = self.scheduler.lock();
        state = self.acquire(state)?;
        let job = state.jobs.get_mut(&self.id).unwrap();
        let changed = (job.progress.scanned, job.progress.remaining)
            != (progress.scanned, progress.remaining);
        let report = changed
            && (job.last_report.elapsed() >= REPORT_INTERVAL
                || progress.scanned < job.progress.scanned
                || progress.remaining == Some(0));
        if report {
            job.progress = progress;
            job.last_report = Instant::now();
            state.touch();
        }
        Ok(report)
    }

    fn acquire<'a>(&self, mut state: MutexGuard<'a, State>) -> Result<MutexGuard<'a, State>> {
        loop {
            let job = &state.jobs[&self.id];
            if !job.status.active() {
                return Err(cancelled());
            }
            if job.slot {
                if job.status == Status::Running && !state.should_yield(self.id) {
                    return Ok(state);
                }
                state.release(self.id);
                if state.jobs[&self.id].status == Status::Running {
                    state.transition(self.id, Status::Queued);
                }
                self.scheduler.wake();
            }
            if state.needs_slot(self.id)
                && state.slots < state.capacity()
                && state.top_queued() == Some(self.id)
            {
                state.transition(self.id, Status::Running);
                let job = state.jobs.get_mut(&self.id).unwrap();
                job.slot = true;
                job.started = Some(Instant::now());
                state.slots += 1;
                self.scheduler.wake();
                return Ok(state);
            }
            state = self.scheduler.wait(state);
        }
    }

    pub(super) fn finish(&self, outcome: Outcome) {
        let mut state = self.scheduler.lock();
        state.release(self.id);
        if state.jobs[&self.id].status.active() {
            let status = match &outcome {
                Ok(_) => Status::Completed,
                Err(Error::Catalog(CatalogError::Cancelled)) => Status::Cancelled,
                Err(_) => Status::Failed,
            };
            state.transition(self.id, status);
            state.jobs.get_mut(&self.id).unwrap().outcome = Some(outcome);
            state.prune_results();
        }
        state.jobs.get_mut(&self.id).unwrap().worker = false;
        self.scheduler.wake();
    }

    pub(super) fn waiter(self: &Arc<Self>) -> Waiter {
        self.scheduler
            .lock()
            .jobs
            .get_mut(&self.id)
            .unwrap()
            .waiters += 1;
        Waiter(self.clone())
    }

    pub(super) fn join(self: &Arc<Self>, observer: bool, clean: bool) -> Option<Waiter> {
        let mut state = self.scheduler.lock();
        let job = state.jobs.get_mut(&self.id).unwrap();
        let reuse = job.status.active()
            || (observer && clean && job.status == Status::Completed && job.outcome.is_some());
        reuse.then(|| {
            job.waiters += 1;
            Waiter(self.clone())
        })
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        let mut state = self.scheduler.lock();
        if let Some(job) = state.jobs.remove(&self.id) {
            state.low_disk_jobs -= usize::from(job.low_disk && job.status.active());
            state.slots -= usize::from(job.slot);
            state.touch();
            self.scheduler.wake();
        }
    }
}

impl Waiter {
    pub(super) fn is(&self, job: &Arc<Job>) -> bool {
        Arc::ptr_eq(&self.0, job)
    }

    pub(super) fn wait(&self) -> Outcome {
        let scheduler = &self.0.scheduler;
        let mut state = scheduler.lock();
        loop {
            if let Some(result) = &state.jobs[&self.0.id].outcome {
                return result.clone();
            }
            state = scheduler.wait(state);
        }
    }
}

impl Drop for Waiter {
    fn drop(&mut self) {
        let mut state = self.0.scheduler.lock();
        state.jobs.get_mut(&self.0.id).unwrap().waiters -= 1;
        state.prune_results();
    }
}
