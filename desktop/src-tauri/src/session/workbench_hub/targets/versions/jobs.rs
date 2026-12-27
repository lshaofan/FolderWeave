//! 预览任务只属于请求窗口。替换或丢弃任务即通知共享调度器，已过期的扫描不能重新安装。
use super::*;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
use weave_app::browser::catalog::CatalogError;

const PAGE_RECORDS: usize = 200;
pub(super) const PAGE_BYTES: usize = 512 * 1024;
const RESPONSE_BUDGET: usize = 24 * 1024 * 1024;
const MAX_WINDOWS: usize = 4;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    version: u32,
    session: String,
    space_id: String,
    pub(super) job_id: String,
    project_id: String,
    generation: String,
    pub(super) sequence: u64,
    pub(super) scanned: usize,
    pub(super) state: &'static str,
}

pub(in crate::session) struct Run {
    progress: Progress,
    _stop: tasks::PreviewStop,
    space_id: String,
    revision: u64,
    pages: VecDeque<View>,
}

impl Window {
    // IPC 取消可能比阻塞池排队中的首页更早到达，旧任务不得在取消后反过来顶掉新任务。
    fn remember_job(&mut self, id: Uuid) -> bool {
        if self.version_recent.contains(&id) {
            return false;
        }
        if self.version_recent.len() == 32 {
            self.version_recent.pop_front();
        }
        self.version_recent.push_back(id);
        true
    }

    pub(super) fn versions_pending(&self) -> bool {
        self.version_run
            .as_ref()
            .is_some_and(|r| r.progress.state != "completed" || !r.pages.is_empty())
    }

    pub(in crate::session) fn clear_versions(&mut self) {
        self.version_run = None;
        self.version_previews.clear();
    }

    fn version_generation(&mut self, generation: &str) -> Result<&mut Run> {
        self.version_run
            .as_mut()
            .filter(|r| r.progress.generation == generation)
            .ok_or_else(|| CatalogError::Cancelled.into())
    }
}

impl View {
    // 四个数组按相同代次分段传输。任何单项或总体超限均拒绝整次预览。
    fn into_pages(self, progress: &Progress) -> Result<VecDeque<Self>> {
        let mut pages = VecDeque::new();
        let blank = |offset| View {
            space_id: self.space_id.clone(),
            project_id: self.project_id.clone(),
            revision: self.revision,
            job_id: progress.job_id.clone(),
            generation: progress.generation.clone(),
            offset,
            next_offset: None,
            files: vec![],
            groups: vec![],
            suggestions: vec![],
            unavailable: vec![],
        };
        let mut page = blank(0);
        let mut count = 0usize;
        let mut used = 0;
        let mut remaining = RESPONSE_BUDGET;
        macro_rules! add {
            ($field:ident) => {
                for item in self.$field {
                    let size = serde_json::to_vec(&item).map_err(|_| invalid())?.len() + 1;
                    if size > PAGE_BYTES {
                        return Err(CatalogError::CatalogLimit.into());
                    }
                    remaining = remaining
                        .checked_sub(size)
                        .ok_or(CatalogError::CatalogLimit)?;
                    if count - page.offset >= PAGE_RECORDS || used + size > PAGE_BYTES {
                        page.next_offset = Some(count);
                        pages.push_back(page);
                        page = blank(count);
                        used = 0;
                    }
                    page.$field.push(item);
                    count += 1;
                    used += size;
                }
            };
        }
        add!(files);
        add!(groups);
        add!(suggestions);
        add!(unavailable);
        pages.push_back(page);
        Ok(pages)
    }
}

impl Desktop {
    pub fn hub_versions_cancel(&self, s: &str, id: &str) -> Result<bool> {
        let mut inner = self.active(s)?;
        let window = inner.window(&self.label)?;
        window.remember_job(Uuid::parse_str(id).map_err(|_| invalid())?);
        let matches = window
            .version_run
            .as_ref()
            .is_some_and(|r| r.progress.job_id == id);
        if matches {
            window.clear_versions();
        }
        Ok(matches)
    }

    pub fn hub_versions_progress(&self, s: &str, id: &str) -> Result<Option<Progress>> {
        let mut inner = self.active(s)?;
        Ok(inner
            .window(&self.label)?
            .version_run
            .as_ref()
            .filter(|r| r.progress.job_id == id)
            .map(|r| r.progress.clone()))
    }

    fn version_page(&self, inner: &mut Inner, query: &Query, session: &str) -> Result<View> {
        let window = inner.window(&self.label)?;
        window
            .version_run
            .as_ref()
            .filter(|r| {
                r.space_id == query.space_id
                    && r.revision == query.expected_revision
                    && r.progress.project_id == query.project_id
                    && r.progress.job_id == query.job_id
                    && Some(&r.progress.generation) == query.generation.as_ref()
                    && r.pages.front().is_some_and(|p| p.offset == query.offset)
            })
            .ok_or(WorkspaceError::StaleRevision)?;
        // 私有项目的定稿变化不一定触发原件目录监听，也不推进工作台修订。
        // 在会话锁内临时取出预览，只有所有根、目录和 C03 版本仍一致时放回。
        let pending = std::mem::take(&mut window.version_previews);
        let valid = pending
            .values()
            .all(|preview| preview.check(self, session, inner).is_ok());
        let window = inner.window(&self.label)?;
        if !valid {
            window.clear_versions();
            return Err(WorkspaceError::StaleRevision.into());
        }
        window.version_previews = pending;
        window
            .version_run
            .as_mut()
            .and_then(|run| run.pages.pop_front())
            .ok_or_else(|| WorkspaceError::StaleRevision.into())
    }

    #[cfg(test)]
    pub fn hub_versions_read(&self, s: &str, q: Query) -> Result<View> {
        self.hub_versions_read_with(s, q, |_| {})
    }

    pub fn hub_versions_read_with(
        &self,
        s: &str,
        q: Query,
        mut emit: impl FnMut(Progress),
    ) -> Result<View> {
        let job = Uuid::parse_str(&q.job_id).map_err(|_| invalid())?;
        if q.offset == 0 && q.generation.is_some() {
            return Err(invalid());
        }
        let (task, state, mut progress) = {
            let mut inner = self.active(s)?;
            if inner.store()?.current()?.active_id != q.space_id {
                return Err(WorkspaceError::StaleSession.into());
            }
            let state = self.load_hub_state_raw(&q.space_id)?;
            if state.revision != q.expected_revision {
                return Err(WorkspaceError::StaleRevision.into());
            }
            unique_target(state.projects.iter().filter(|p| p.id == q.project_id))?;
            if q.offset > 0 {
                return self.version_page(&mut inner, &q, s);
            }
            if inner
                .windows
                .iter()
                .filter(|(label, w)| *label != &self.label && w.version_run.is_some())
                .count()
                >= MAX_WINDOWS
            {
                return Err(Error::Query { code: "TASK_LIMIT" });
            }
            if !inner.window(&self.label)?.remember_job(job) {
                return Err(CatalogError::Cancelled.into());
            }
            let (task, stop) = inner.tasks.preview_task()?;
            let window = inner.window(&self.label)?;
            window.clear_versions();
            let progress = Progress {
                version: 1,
                session: s.to_owned(),
                space_id: q.space_id.clone(),
                job_id: q.job_id.clone(),
                project_id: q.project_id.clone(),
                generation: Uuid::new_v4().to_string(),
                sequence: 1,
                scanned: 0,
                state: "running",
            };
            window.version_run = Some(Run {
                progress: progress.clone(),
                _stop: stop,
                space_id: q.space_id.clone(),
                revision: q.expected_revision,
                pages: VecDeque::new(),
            });
            (task, state, progress)
        };
        let result = (|| {
            emit(progress.clone());
            task.ready(&self.root)?;
            let mut last = Instant::now();
            let (view, pending) = self.scan_versions(s, q, &state, |scanned| {
                progress.scanned = progress.scanned.max(scanned);
                let Ok(report) = task.checkpoint(progress.scanned) else {
                    return false;
                };
                if report && last.elapsed() >= Duration::from_millis(150) {
                    last = Instant::now();
                    progress.sequence += 1;
                    {
                        let Ok(mut inner) = self.active(s) else {
                            return false;
                        };
                        let Ok(run) = inner
                            .window(&self.label)
                            .and_then(|w| w.version_generation(&progress.generation))
                        else {
                            return false;
                        };
                        run.progress = progress.clone();
                    }
                    emit(progress.clone());
                }
                true
            })?;
            task.checkpoint(progress.scanned)?;
            let mut pages = view.into_pages(&progress)?;
            drop(task);
            let first = pages.pop_front().ok_or_else(invalid)?;
            #[cfg(test)]
            super::super::super::tests::reads::after_io();
            let mut inner = self.active(s)?;
            inner
                .window(&self.label)?
                .version_generation(&progress.generation)?;
            if inner.store()?.current()?.active_id != state.space_id
                || self.load_hub_state_raw(&state.space_id)?.revision != state.revision
            {
                return Err(WorkspaceError::StaleRevision.into());
            }
            for preview in pending.values() {
                preview.check(self, s, &mut inner)?;
            }
            let window = inner.window(&self.label)?;
            let run = window.version_generation(&progress.generation)?;
            progress.sequence += 1;
            progress.state = "completed";
            run.progress = progress.clone();
            run.pages = pages;
            window.version_previews = pending;
            Ok(first)
        })();
        if result.is_ok() {
            emit(progress);
        } else if let Ok(mut inner) = self.active(s) {
            if let Ok(window) = inner.window(&self.label) {
                if window.version_generation(&progress.generation).is_ok() {
                    window.clear_versions();
                }
            }
        }
        result
    }
}
