//! 统一检索仅返回当前窗口、空间及工作台修订下的短期结果。命中不构成后续操作授权。
use super::*;
use std::{
    collections::VecDeque,
    sync::atomic::{AtomicBool, Ordering},
};
use weave_app::{
    browser::catalog::CatalogError,
    search::{check, query::Query as Expression},
};
mod canvas;
mod files;
mod local;
#[cfg(test)]
mod tests;

fn stale() -> Error {
    WorkspaceError::StaleRevision.into()
}
fn invalid() -> Error {
    Error::Query {
        code: "INVALID_QUERY",
    }
}
const MAX_HITS: usize = 100;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Kind {
    Project,
    File,
    Folder,
    Contact,
    Todo,
    Knowledge,
    Library,
    Note,
    Topic,
    Card,
    Link,
    Version,
    Review,
    Delivery,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    job_id: String,
    space_id: String,
    expected_revision: u64,
    expression: String,
    kind: Option<Kind>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    hit_id: String,
    kind: Kind,
    id: String,
    title: String,
    project_id: Option<String>,
    folder_id: Option<String>,
    rel_path: Option<Vec<String>>,
    catalog_revision: Option<String>,
    source: &'static str,
    excerpt: String,
    ranges: Vec<[usize; 2]>,
    #[serde(skip)]
    rank: u32,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    space_id: String,
    revision: u64,
    job_id: String,
    generation: String,
    total: usize,
    truncated: bool,
    partial: bool,
    paused: bool,
    hits: Vec<Hit>,
}
impl View {
    fn push(&mut self, hit: Hit) {
        self.total += 1;
        let idx = self.hits.partition_point(|h| h.rank <= hit.rank);
        if idx < MAX_HITS {
            self.hits.insert(idx, hit);
            self.hits.truncate(MAX_HITS);
        }
        self.truncated = self.total > self.hits.len();
    }
}

#[derive(Default)]
pub(in crate::session) struct Searches {
    seen: VecDeque<Uuid>,
    active: Option<Job>,
}
struct Job {
    id: Uuid,
    generation: String,
    token: Arc<AtomicBool>,
    _stop: tasks::PreviewStop,
    kind: Option<Kind>,
    results: Option<View>,
    reviews: String,
    roots: Option<Vec<files::Root>>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.token.store(true, Ordering::Release);
    }
}
impl Searches {
    fn reserve(&mut self, id: Uuid) -> bool {
        if self.seen.contains(&id) {
            return false;
        }
        self.seen.push_back(id);
        if self.seen.len() > 128 {
            self.seen.pop_front();
        }
        true
    }
    pub(in crate::session) fn clear(&mut self) {
        self.active = None;
    }
    fn current(&mut self, id: Uuid, generation: &str) -> Result<&mut Job> {
        self.active
            .as_mut()
            .filter(|j| {
                j.id == id && j.generation == generation && !j.token.load(Ordering::Acquire)
            })
            .ok_or_else(|| CatalogError::Cancelled.into())
    }
}

struct Search<'a> {
    host: &'a Desktop,
    session: &'a str,
    state: HubState,
    expression: Expression,
    kind: Option<Kind>,
    token: Arc<AtomicBool>,
    view: View,
    charged: usize,
}
impl Search<'_> {
    fn wants(&self, kind: Kind) -> bool {
        self.kind.is_none_or(|k| k == kind)
    }
}

impl Desktop {
    pub fn hub_search_cancel(&self, s: &str, job: &str) -> Result<bool> {
        let id = Uuid::parse_str(job).map_err(|_| invalid())?;
        let mut inner = self.active(s)?;
        let list = &mut inner.window(&self.label)?.unified;
        list.reserve(id);
        let matches = list.active.as_ref().is_some_and(|j| j.id == id);
        if matches {
            list.clear();
        }
        Ok(matches)
    }

    pub fn hub_search(&self, s: &str, q: Query, _signal: tasks::Signal) -> Result<View> {
        let id = Uuid::parse_str(&q.job_id).map_err(|_| invalid())?;
        let generation = Uuid::new_v4().to_string();
        let token = Arc::new(AtomicBool::new(false));
        let (state, task, paused, warm) = {
            let mut inner = self.active(s)?;
            if inner.store()?.current()?.active_id != q.space_id {
                return Err(WorkspaceError::StaleSession.into());
            }
            let state = self.load_hub_state_raw(&q.space_id)?;
            if state.revision != q.expected_revision {
                return Err(stale());
            }
            let paused = inner.workspace_paused || inner.window(&self.label)?.search.unavailable();
            let list = &mut inner.window(&self.label)?.unified;
            if !list.reserve(id) {
                return Err(CatalogError::Cancelled.into());
            }
            let warm = list
                .active
                .as_mut()
                .filter(|j| {
                    j.kind == q.kind
                        && !paused
                        && j.results.as_ref().is_some_and(|v| {
                            v.revision == state.revision && v.space_id == q.space_id
                        })
                })
                .and_then(|j| j.roots.take())
                .unwrap_or_default();
            list.clear();
            let (task, stop) = inner.tasks.preview_task()?;
            inner.window(&self.label)?.unified.active = Some(Job {
                id,
                kind: q.kind,
                generation: generation.clone(),
                token: token.clone(),
                _stop: stop,
                results: None,
                reviews: String::new(),
                roots: None,
            });
            (state, task, paused, warm)
        };
        let result = (|| {
            let expression = Expression::parse(&q.expression).map_err(|_| invalid())?;
            let view = View {
                space_id: q.space_id.clone(),
                revision: q.expected_revision,
                job_id: q.job_id,
                generation: generation.clone(),
                total: 0,
                truncated: false,
                partial: false,
                paused,
                hits: Vec::new(),
            };
            let mut search = Search {
                host: self,
                session: s,
                state,
                expression,
                kind: q.kind,
                token,
                view,
                charged: 0,
            };
            let mut reviews = String::new();
            let mut roots = Vec::new();
            if !paused && !q.expression.trim().is_empty() {
                task.ready(&self.root)?;
                check(&search.token)?;
                reviews = search.local()?;
                roots = search.files(&task, _signal, warm)?;
            }
            check(&search.token)?;
            #[cfg(test)]
            tests::before_publish();
            let mut inner = self.active(s)?;
            // 等待锁期间可能已有另一窗口暂停或撤权，失效后不得再打开旧根复核。
            check(&search.token)?;
            if self.load_hub_state_raw(&q.space_id)?.revision != q.expected_revision {
                return Err(stale());
            }
            self.check_search_reviews(&q.space_id, &reviews)?;
            for root in &roots {
                root.validate(self, s, &mut inner)?;
            }
            let active = inner
                .window(&self.label)?
                .unified
                .current(id, &generation)?;
            active.roots = Some(roots);
            active.results = Some(search.view.clone());
            active.reviews = reviews;
            Ok(search.view)
        })();
        if result.is_err() {
            if let Ok(mut inner) = self.active(s) {
                let list = &mut inner.window(&self.label)?.unified;
                if list
                    .active
                    .as_ref()
                    .is_some_and(|j| j.generation == generation)
                {
                    list.clear();
                }
            }
        }
        result
    }
    pub fn hub_search_resolve(
        &self,
        s: &str,
        job: &str,
        generation: &str,
        hit_id: &str,
    ) -> Result<Hit> {
        let id = Uuid::parse_str(job).map_err(|_| invalid())?;
        let mut inner = self.active(s)?;
        let space = inner.store()?.current()?.active_id;
        let active = inner.window(&self.label)?.unified.current(id, generation)?;
        let state = self.load_hub_state_raw(&space)?;
        let view = active.results.as_ref().ok_or_else(stale)?;
        if view.revision != state.revision || view.space_id != space {
            return Err(stale());
        }
        self.check_search_reviews(&space, &active.reviews)?;
        let hit = unique_target(view.hits.iter().filter(|h| h.hit_id == hit_id))?.clone();
        let roots = active.roots.take().ok_or_else(stale)?;
        for root in &roots {
            if let Err(err) = root.validate(self, s, &mut inner) {
                inner.window(&self.label)?.unified.clear();
                return Err(err);
            }
        }
        inner
            .window(&self.label)?
            .unified
            .current(id, generation)?
            .roots = Some(roots);
        Ok(hit)
    }
}
