//! 一次扫描只认宿主持有的根与会话。目录名用于展示，不能反向作为授权。
mod budget;
use budget::Budget;
pub(crate) use budget::SNAPSHOT_LIMIT;
pub(crate) mod records;
mod watch;

use super::{
    administration_root, entry_error, identity, is_link, is_private, BrowseError, Browser, Folder,
    IgnoreError, Probe,
};
use crate::workspace::{WorkspaceError, WorkspaceStore};
use cap_fs_ext::{DirEntryExt, MetadataExt};
use records::{reconcile, Identity, Record};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use watch::Watch;

pub(crate) fn review_fits(view: &impl Serialize) -> bool {
    budget::encode(view, std::io::sink(), budget::IPC_LIMIT).is_ok()
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct CatalogView {
    pub revision: String,
    pub records: Vec<Entry>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub path: Vec<String>,
    pub kind: String,
    pub state: String,
    pub size: Option<u64>,
    #[serde(
        default,
        rename = "modifiedMs",
        skip_serializing_if = "Option::is_none"
    )]
    pub modified_ms: Option<i64>,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CatalogError {
    CatalogLimit,
    WatchFailed,
    /// 候选已生成，发布前又收到了系统通知。宿主放锁后重新启动本轮核对。
    RescanRequired,
    Cancelled,
    #[serde(untagged)]
    Browse(BrowseError),
    #[serde(untagged)]
    Workspace(WorkspaceError),
    #[serde(untagged)]
    Rules(IgnoreError),
}

impl From<BrowseError> for CatalogError {
    fn from(value: BrowseError) -> Self {
        Self::Browse(value)
    }
}
impl From<WorkspaceError> for CatalogError {
    fn from(value: WorkspaceError) -> Self {
        Self::Workspace(value)
    }
}
impl From<IgnoreError> for CatalogError {
    fn from(value: IgnoreError) -> Self {
        Self::Rules(value)
    }
}
type Result<T> = std::result::Result<T, CatalogError>;

fn disk_limited(dir: &cap_std::fs::Dir) -> Option<bool> {
    crate::first_save::space::available(dir)
        .ok()
        .map(|free| free < 1024 * 1024 * 1024)
}

pub fn low_disk_at(path: &std::path::Path) -> Option<bool> {
    let dir = cap_std::fs::Dir::open_ambient_dir(path, cap_std::ambient_authority()).ok()?;
    disk_limited(&dir)
}

#[derive(Default)]
pub struct Catalog {
    signal: Option<watch::Signal>,
    watch: Option<Watch>,
    active: Option<Arc<AtomicBool>>,
}

impl Drop for Catalog {
    fn drop(&mut self) {
        self.cancel();
    }
}

pub struct Scan {
    signal: Option<watch::Signal>,
    cancelled: Arc<AtomicBool>,
    watch: Option<Watch>,
    reader: Browser,
    rules: String,
    bindings: crate::first_save::catalog::Bindings,
    root: String,
    base: u64,
    prior: Vec<u8>,
}

pub struct Scanned {
    scan: Scan,
    view: CatalogView,
    payload: Option<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ScanProgress {
    pub scanned: usize,
    pub remaining: Option<usize>,
}

// 选择裸仓的子目录、或通过父级别名指向管理区，也不能把内部数据当作原件。
// 只对解析后的根逐级检查固定标记，不从父目录加载任何 Git 规则。
pub(super) fn verify_root(browser: &Browser) -> Result<()> {
    let path = browser.path.canonicalize().map_err(BrowseError::from)?;
    let current = super::open_saved_dir(&path)?;
    if administration_root(&current) {
        return Err(BrowseError::AccessDenied.into());
    }
    if identity(&current.dir_metadata().map_err(BrowseError::from)?)
        != identity(&browser.root.dir_metadata().map_err(BrowseError::from)?)
    {
        return Err(BrowseError::VolumeOffline.into());
    }
    Ok(())
}

impl Catalog {
    pub fn dirty(&self) -> bool {
        self.watch.as_ref().is_none_or(Watch::dirty)
    }

    pub fn wait_for_change(&self, timeout: std::time::Duration) -> bool {
        self.watch.as_ref().is_none_or(|watch| watch.wait(timeout))
    }

    pub fn cancel(&mut self) {
        if let Some(active) = self.active.take() {
            active.store(true, Ordering::Release);
        }
        self.watch = None;
        self.signal = None;
    }

    pub fn begin(
        &mut self,
        browser: &Browser,
        store: &mut WorkspaceStore,
        session: &str,
    ) -> Result<Scan> {
        store.validate(session)?;
        verify_root(browser)?;
        let mut reader = browser.fork_reader()?;
        let (filter, rules, bindings) = browser.current_filter(store, session)?;
        reader.filter = filter;
        let root = browser.root_key()?;
        let (base, prior) = store.catalog_base(session, &root)?;
        let watch = self
            .watch
            .take()
            .filter(|watch| watch.root == root && !watch.broken());
        if let Some(old) = self.active.take() {
            old.store(true, Ordering::Release);
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        self.active = Some(cancelled.clone());
        Ok(Scan {
            reader,
            rules,
            bindings,
            root,
            base,
            prior,
            watch,
            cancelled,
            signal: self.signal.clone(),
        })
    }

    pub fn commit(
        &mut self,
        scanned: Scanned,
        browser: &Browser,
        store: &mut WorkspaceStore,
        session: &str,
    ) -> Result<CatalogView> {
        if !self
            .active
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, &scanned.scan.cancelled))
        {
            return Err(CatalogError::Cancelled);
        }
        store.validate(session)?;
        verify_root(browser)?;
        let (_, rules, bindings) = browser.current_filter(store, session)?;
        if rules != scanned.scan.rules || bindings != scanned.scan.bindings {
            return Err(IgnoreError::RulesChanged.into());
        }
        if browser.root_key()? != scanned.scan.root {
            return Err(BrowseError::VolumeOffline.into());
        }
        self.signal = scanned.scan.signal.clone();
        if scanned.scan.watch.as_ref().is_none_or(Watch::dirty) {
            return Err(CatalogError::RescanRequired);
        }
        store.publish_catalog(
            session,
            &scanned.scan.root,
            scanned.scan.base,
            scanned.payload.as_deref(),
        )?;
        self.watch = scanned.scan.watch;
        self.active = None;
        Ok(scanned.view)
    }
}

impl Scan {
    pub fn low_disk(&self) -> Option<bool> {
        disk_limited(&self.reader.root)
    }

    /// 为新订阅或复用的监听绑定标签的唤醒信号。通知不含路径，宿主需重新核验会话。
    pub fn on_change(&mut self, signal: impl Fn() + Send + Sync + 'static) {
        self.signal = Some(Arc::new(signal));
    }

    fn check_cancelled(&self) -> Result<()> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err(CatalogError::Cancelled);
        }
        Ok(())
    }

    fn checkpoint(
        &self,
        inspect: &mut impl FnMut(ScanProgress) -> bool,
        progress: ScanProgress,
    ) -> Result<()> {
        self.check_cancelled()?;
        if inspect(progress) {
            self.check_cancelled()
        } else {
            Err(CatalogError::Cancelled)
        }
    }

    fn enumerate(
        &self,
        prior: &[Record],
        inspect: &mut impl FnMut(ScanProgress) -> bool,
    ) -> Result<(Vec<Record>, HashSet<Vec<String>>, usize)> {
        let mut budget = Budget::default();
        let mut progress = ScanProgress {
            scanned: 0,
            remaining: (self.base > 0).then_some(prior.len()),
        };
        let mut hidden = HashSet::new();
        let mut excluded_identities = HashSet::new();
        let mut prior_children = HashMap::<_, Vec<_>>::new();
        for (index, old) in prior.iter().enumerate() {
            if index % 256 == 0 {
                self.checkpoint(inspect, progress)?;
            }
            let Some((name, parent)) = old.entry.path.split_last() else {
                return Err(WorkspaceError::StorageError.into());
            };
            if self
                .reader
                .filter
                .ignored(OsStr::new(name), old.entry.kind == "folder")
            {
                hidden.insert(old.entry.path.clone());
            }
            prior_children
                .entry(parent)
                .or_default()
                .push((name, &old.entry));
        }
        let reader = &self.reader;
        let volume = reader.root.dir_metadata().map_err(entry_error)?.dev();
        let mut queue = vec![(Vec::new(), Vec::<String>::new())];
        let mut records = vec![];
        while let Some((trail, parent)) = queue.pop() {
            self.checkpoint(inspect, progress)?;
            let dir = reader.open_trail(&trail)?;
            if administration_root(&dir) {
                return Err(BrowseError::AccessDenied.into());
            }
            let git = Probe::discover(&reader.root, &reader.path, &trail, reader.grant.as_ref())?;
            let ignored = |name: &OsStr, folder| {
                reader.filter.ignored(name, folder)
                    || (reader.filter.follow_git && git.ignored(name, folder))
            };
            // 即使原路径已不在本次枚举中，被排除的子树也不得标失联或向外披露。
            if let Some(children) = prior_children.get(parent.as_slice()) {
                for (name, entry) in children {
                    if ignored(OsStr::new(name), entry.kind == "folder") {
                        hidden.insert(entry.path.clone());
                    }
                }
            }
            for item in dir.entries().map_err(entry_error)? {
                self.checkpoint(inspect, progress)?;
                let item = item.map_err(entry_error)?;
                let name = item.file_name();
                if is_private(&name) {
                    continue;
                }
                let meta = item.full_metadata().map_err(entry_error)?;
                let folder = meta.is_dir();
                let mut path = parent.clone();
                path.push(name.to_str().ok_or(BrowseError::ReadFailed)?.to_owned());
                budget.visit(&path)?;
                progress.scanned += 1;
                progress.remaining =
                    (prior.len() > progress.scanned).then(|| prior.len() - progress.scanned);
                if is_link(&meta) || !(folder || meta.is_file()) || meta.dev() != volume {
                    hidden.insert(path);
                    continue;
                }
                if ignored(&name, folder) {
                    // 可见项改名进入忽略范围时只用本次元数据遮蔽旧记录，不登记新名称或递归。
                    let key = Identity::from_metadata(&meta);
                    if key.reliable() && (folder || meta.nlink() == 1) {
                        excluded_identities.insert(key);
                    }
                    hidden.insert(path);
                    continue;
                }
                if folder {
                    let mut next = trail.clone();
                    next.push(Folder {
                        name,
                        identity: identity(&meta),
                    });
                    let child = reader.open_trail(&next)?;
                    if administration_root(&child) {
                        hidden.insert(path);
                        continue;
                    }
                    queue.push((next, path.clone()));
                }
                records.push(Record::new(path, &meta));
            }
            reader.open_trail(&trail)?;
        }
        if let Some(grant) = &reader.grant {
            grant.revalidate()?;
        }
        for old in prior {
            if excluded_identities.contains(&old.identity) {
                hidden.insert(old.entry.path.clone());
            }
        }
        self.checkpoint(inspect, progress)?;
        Ok((records, hidden, progress.scanned))
    }

    pub fn run(self) -> Result<Scanned> {
        self.run_with(|_| true)
    }

    pub fn run_with(mut self, mut inspect: impl FnMut(ScanProgress) -> bool) -> Result<Scanned> {
        self.checkpoint(&mut inspect, ScanProgress::default())?;
        verify_root(&self.reader)?;
        if let Some(watch) = &self.watch {
            watch.update(self.signal.clone())?;
        } else {
            self.watch = Some(Watch::new(
                self.root.clone(),
                &self.reader.path,
                self.signal.clone(),
            )?);
        }
        let watch = self.watch.as_ref().unwrap();
        // 若扫描中发生变化，丢弃本次半旧半新的结果。持续写入交还给宿主稍后重试。
        let mut prior = if self.base == 0 {
            vec![]
        } else {
            serde_json::from_slice(&self.prior).map_err(|_| WorkspaceError::StorageError)?
        };
        let limited = prior.iter().any(|r: &Record| r.history_limited);
        self.bindings
            .seed(&self.root, &mut prior)
            .map_err(|_| WorkspaceError::StorageError)?;
        Budget::count(prior.len())?;
        let mut attempts = 0;
        let (records, hidden, scanned) = loop {
            watch.reset();
            let result = self.enumerate(&prior, &mut inspect);
            if matches!(result, Err(CatalogError::Cancelled)) {
                return Err(CatalogError::Cancelled);
            }
            if watch.broken() {
                return Err(CatalogError::WatchFailed);
            }
            if !watch.dirty() {
                break result?;
            }
            attempts += 1;
            if attempts >= 3 {
                return Err(BrowseError::StalePage.into());
            }
        };
        let final_progress = ScanProgress {
            scanned,
            remaining: Some(0),
        };
        self.checkpoint(&mut inspect, final_progress)?;
        let mut records = reconcile(prior, records, &hidden);
        self.bindings.confirm_reconnected(&self.root, &mut records);
        budget::retain_history(&mut records, &self.bindings, limited);
        Budget::count(records.len())?;
        self.checkpoint(&mut inspect, final_progress)?;
        let mut data = Vec::new();
        if budget::encode(&records, &mut data, SNAPSHOT_LIMIT).is_err() {
            // 证据优先于可省略的改名轨迹。即使目录接近上限也不能提交半份清单。
            for row in &mut records {
                row.renamed_from.clear();
            }
            if let Some(first) = records.first_mut() {
                first.history_limited = true;
            }
            data.clear();
            budget::encode(&records, &mut data, SNAPSHOT_LIMIT)?;
        }
        let payload = (data != std::mem::take(&mut self.prior)).then_some(data);
        let view = CatalogView {
            revision: (self.base + u64::from(payload.is_some())).to_string(),
            records: records
                .into_iter()
                .filter(|item| !item.hidden)
                .map(|record| record.entry)
                .collect(),
        };
        budget::encode(&view, std::io::sink(), budget::IPC_LIMIT)?;
        self.checkpoint(&mut inspect, final_progress)?;
        Ok(Scanned {
            scan: self,
            view,
            payload,
        })
    }
}

#[cfg(test)]
mod tests;

/// 画布可只引用项目或独立画布，无需扫描原件也要持续观察授权根和私有管理库。
pub struct GraphWatch {
    root: Watch,
    private: Option<Watch>,
}

impl GraphWatch {
    pub(crate) fn new(
        browser: &Browser,
        private: Option<&std::path::Path>,
        signal: watch::Signal,
    ) -> Result<Self> {
        verify_root(browser)?;
        let key = browser.root_key()?;
        let root = Watch::new(key.clone(), &browser.path, Some(signal.clone()))?;
        let private = private
            .map(|p| Watch::new(key, p, Some(signal)))
            .transpose()?;
        verify_root(browser)?;
        Ok(Self { root, private })
    }
    pub fn dirty(&self) -> bool {
        self.root.dirty() || self.private.as_ref().is_some_and(Watch::dirty)
    }
}
