//! 工作台直接子项。只遍历指定的一层，逐段确认授权、目录身份、忽略规则与同卷边界。
use super::*;
mod share;
use crate::workspace::{WorkspaceError, WorkspaceStore};
use catalog::records::Identity;
use catalog::{CatalogError, GraphWatch};
pub use share::{ReferenceOrigin, ShareLabel};
use std::collections::HashMap;
use std::time::SystemTime;

pub struct Directory {
    browser: Browser,
    key: String,
    rules: String,
    revision: Option<String>,
    watch: GraphWatch,
    stamps: Vec<Stamp>,
    protected: Option<(u64, u64)>,
    order: Option<(graph::GraphCatalog, HashMap<Identity, String>)>,
}
struct Stamp {
    trail: Vec<Folder>,
    time: SystemTime,
    ignores: Vec<Option<String>>,
}

// FSEvents 可能晚于续页请求。在通知到来之前也不可继续返回刚被隐藏的项。
fn ignore_stamp(dir: &Dir) -> Result<Option<String>> {
    match crate::safe_fs::read_file(dir, OsStr::new(".gitignore"), 256 * 1024) {
        Ok(bytes) => Ok(Some(crate::sha256_hex(&bytes))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(BrowseError::AccessDenied.into()),
    }
}

pub struct Child {
    pub name: String,
    pub folder: bool,
    pub modified: Option<u64>,
    pub size: u64,
}
pub struct ListingPage {
    pub entries: Vec<Child>,
    pub complete: bool,
    pub modified: Option<u64>,
}
type Result<T> = std::result::Result<T, CatalogError>;

fn check(active: bool) -> Result<()> {
    active.then_some(()).ok_or(CatalogError::Cancelled)
}
fn stale() -> CatalogError {
    WorkspaceError::StaleRevision.into()
}
fn changed(dir: &Dir) -> Result<SystemTime> {
    dir.dir_metadata()
        .and_then(|m| m.modified())
        .map(|t| t.into_std())
        .map_err(|_| stale())
}
fn seconds(t: SystemTime) -> Option<u64> {
    t.duration_since(SystemTime::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}
impl Directory {
    pub fn open(path: &Path, expected: &str, private: &Path) -> Result<Self> {
        let root = open_root(path)?;
        let browser = Browser::unlisted(path, root);
        if browser.root_key()? != expected {
            return Err(stale());
        }
        let protected = Dir::open_ambient_dir(private, cap_std::ambient_authority())
            .and_then(|d| d.dir_metadata())
            .map_err(BrowseError::from)
            .map(|m| Some(identity(&m)))?;
        if protected
            == Some(identity(
                &browser.root.dir_metadata().map_err(BrowseError::from)?,
            ))
            || path
                .canonicalize()
                .map_err(BrowseError::from)?
                .starts_with(private.canonicalize().map_err(BrowseError::from)?)
        {
            return Err(BrowseError::AccessDenied.into());
        }
        let watch = GraphWatch::new(&browser, None, std::sync::Arc::new(|| {}))?;
        Ok(Self {
            browser,
            key: expected.to_owned(),
            rules: String::new(),
            revision: None,
            watch,
            stamps: vec![],
            protected,
            order: None,
        })
    }
    pub fn prepare(&mut self, store: &mut WorkspaceStore, s: &str) -> Result<()> {
        let (filter, revision, _) = self.browser.filter_for(store, s, true, true)?;
        self.browser.filter = filter;
        self.rules = revision;
        Ok(())
    }
    pub fn browser(&self) -> &Browser {
        &self.browser
    }
    pub fn verify(&self, store: &mut WorkspaceStore, s: &str) -> Result<()> {
        if let Some(revision) = &self.revision {
            store.validate_catalog_revision(s, &self.key, revision)?;
        }
        if self.watch.dirty()
            || self.browser.root_key()? != self.key
            || self.browser.filter_for(store, s, true, true)?.1 != self.rules
        {
            return Err(stale());
        }
        self.verify_stamps(self.stamps.iter().take(1), || true)
    }
    pub fn verify_descendants(&self) -> Result<()> {
        self.verify_descendants_with(|| true)
    }
    pub fn verify_descendants_with(&self, active: impl FnMut() -> bool) -> Result<()> {
        self.verify_stamps(self.stamps.iter().skip(1), active)
    }
    fn verify_stamps<'a>(
        &self,
        stamps: impl Iterator<Item = &'a Stamp>,
        mut active: impl FnMut() -> bool,
    ) -> Result<()> {
        for Stamp {
            trail,
            time,
            ignores,
        } in stamps
        {
            check(active())?;
            if !ignores.is_empty() {
                let mut current = self.browser.open_trail(&[])?;
                for (depth, expected) in ignores.iter().enumerate() {
                    check(active())?;
                    if depth > 0 {
                        current = crate::safe_fs::open_dir(&current, &trail[depth - 1].name)
                            .map_err(|_| stale())?;
                    }
                    if ignore_stamp(&current)? != *expected {
                        return Err(stale());
                    }
                }
            }
            check(active())?;
            let dir = self.browser.open_trail(trail).map_err(|_| stale())?;
            if changed(&dir)? != *time {
                return Err(stale());
            }
        }
        if self.watch.dirty() {
            return Err(stale());
        }
        Ok(())
    }

    fn git(&self, trail: &[Folder]) -> Result<Option<Probe>> {
        if !self.browser.filter.follow_git {
            return Ok(None);
        }
        let git = Probe::discover(&self.browser.root, &self.browser.path, trail, None)?;
        if git.view.is_some() && !git.available() {
            return Err(BrowseError::AccessDenied.into());
        }
        Ok(Some(git))
    }
    fn ignored(&self, git: &Option<Probe>, name: &OsStr, folder: bool) -> bool {
        is_private(name)
            || self.browser.filter.ignored(name, folder)
            || git.as_ref().is_some_and(|p| p.ignored(name, folder))
    }
    pub fn read(
        &mut self,
        path: &[String],
        limit: usize,
        visible: impl FnMut(&[String], &str, bool) -> bool,
    ) -> Result<ListingPage> {
        self.read_with(path, limit, visible, |_| true)
    }
    pub fn read_with(
        &mut self,
        path: &[String],
        limit: usize,
        visible: impl FnMut(&[String], &str, bool) -> bool,
        proceed: impl FnMut(usize) -> bool,
    ) -> Result<ListingPage> {
        self.read_while(path, limit, visible, proceed, || true)
    }

    /// 授权核对采用每步一次的轻量令牌，调度器进度检查仍只在每批执行。
    pub fn read_while(
        &mut self,
        path: &[String],
        limit: usize,
        mut visible: impl FnMut(&[String], &str, bool) -> bool,
        mut proceed: impl FnMut(usize) -> bool,
        mut active: impl FnMut() -> bool,
    ) -> Result<ListingPage> {
        check(active())?;
        if self.rules.is_empty() || path.len() > 128 {
            return Err(BrowseError::AccessDenied.into());
        }
        let mut dir = self.browser.open_trail(&[])?;
        let mut trail = Vec::new();
        let mut ignores = Vec::new();
        if self.browser.filter.follow_git {
            ignores.push(ignore_stamp(&dir)?);
        }
        let volume = dir.dir_metadata().map_err(BrowseError::from)?.dev();
        let mut budget = 1_000_000;
        for (n, name) in path.iter().enumerate() {
            check(active())?;
            if Path::new(name).file_name() != Some(name.as_ref())
                || name.contains(['/', ':', '\\', '\0'])
                || administration_root(&dir)
                || self.ignored(&self.git(&trail)?, name.as_ref(), true)
                || !visible(&path[..n], name, true)
                || !compare::exact_name_with(&dir, name.as_ref(), &mut budget, &mut active)
                    .ok_or(CatalogError::Cancelled)?
            {
                return Err(BrowseError::AccessDenied.into());
            }
            check(active())?;
            let child = dir.open_dir_nofollow(name).map_err(entry_error)?;
            let meta = child.dir_metadata().map_err(entry_error)?;
            if is_link(&meta) || meta.dev() != volume || Some(identity(&meta)) == self.protected {
                return Err(BrowseError::AccessDenied.into());
            }
            trail.push(Folder {
                name: name.into(),
                identity: identity(&meta),
            });
            dir = child;
            if self.browser.filter.follow_git {
                ignores.push(ignore_stamp(&dir)?);
            }
        }
        check(active())?;
        if administration_root(&dir) {
            return Err(BrowseError::AccessDenied.into());
        }
        let git = self.git(&trail)?;
        let stamp = changed(&dir)?;
        if let Some((_, seen)) = &mut self.order {
            let meta = dir.dir_metadata().map_err(entry_error)?;
            seen.insert(Identity::from_metadata(&meta), String::new());
        }
        let mut entries = Vec::new();
        let mut complete = true;
        let mut listing = dir.entries().map_err(BrowseError::from)?;
        for n in 0.. {
            check(active())?;
            let Some(item) = listing.next() else {
                break;
            };
            if n % 512 == 0 {
                check(proceed(n) && active())?;
            }
            let Ok(item) = item else {
                complete = false;
                continue;
            };
            let Ok(name) = item.file_name().into_string() else {
                complete = false;
                continue;
            };
            if is_private(name.as_ref()) {
                continue;
            }
            check(active())?;
            let Ok(meta) = item.full_metadata() else {
                complete = false;
                continue;
            };
            let folder = meta.is_dir();
            if is_link(&meta)
                || meta.dev() != volume
                || (!folder && !meta.is_file())
                || Some(identity(&meta)) == self.protected
                || self.ignored(&git, name.as_ref(), folder)
                || !visible(path, &name, folder)
            {
                continue;
            }
            if entries.len() >= limit {
                complete = false;
                break;
            }
            if let Some((_, seen)) = &mut self.order {
                if folder || meta.nlink() == 1 {
                    seen.insert(Identity::from_metadata(&meta), name.clone());
                }
            }
            entries.push(Child {
                name,
                folder,
                modified: meta.modified().ok().and_then(|m| seconds(m.into_std())),
                size: meta.len(),
            });
        }
        check(active())?;
        if stamp != changed(&dir)? || self.watch.dirty() {
            return Err(stale());
        }
        self.stamps.push(Stamp {
            trail,
            time: stamp,
            ignores,
        });
        Ok(ListingPage {
            entries,
            complete,
            modified: seconds(stamp),
        })
    }
}

impl Directory {
    /// 只在当前根已有手序或明确请求编辑时启用，复用本次枚举取得的同卷身份。
    pub fn capture_order(&mut self, store: &mut WorkspaceStore, s: &str) -> Result<Option<String>> {
        self.order = self
            .records(store, s)?
            .map(|records| (records, HashMap::new()));
        Ok(self.revision.clone())
    }

    /// 空名称代表分支自身。只输出本次确认的在位、唯一、可靠的记录和同根旧编号。
    pub fn take_order_ids(
        &mut self,
        active: impl Fn() -> bool,
    ) -> Result<HashMap<String, Vec<String>>> {
        let mut ids = HashMap::new();
        if let Some((source, seen)) = self.order.take() {
            check(active())?;
            for r in source.resolve(None)?.entries {
                check(active())?;
                if let Some(name) = seen.get(&r.identity) {
                    let values = std::iter::once(&r.entry.id)
                        .chain(r.space_ids())
                        .cloned()
                        .collect();
                    ids.entry(name.clone())
                        .and_modify(Vec::clear)
                        .or_insert(values);
                }
            }
        }
        Ok(ids)
    }

    /// 只对已登记过的真实标签或版本成员加载现有记录，不为目录聚合创建新记录。
    pub fn records(
        &mut self,
        store: &mut WorkspaceStore,
        s: &str,
    ) -> Result<Option<graph::GraphCatalog>> {
        let (base, data) = store.catalog_base(s, &self.key)?;
        if base == 0 {
            return Ok(None);
        }
        let revision = base.to_string();
        self.revision = Some(revision.clone());
        Ok(Some(graph::GraphCatalog::preview(
            data,
            self.browser.fork_reader()?,
            self.key.clone(),
            self.rules.clone(),
            revision,
        )))
    }
}
impl graph::GraphFiles {
    pub fn direct_files<'a>(
        &'a self,
        path: &'a [String],
    ) -> impl Iterator<Item = (&'a str, &'a str)> + 'a {
        self.direct_files_with(path, || true)
            .map(|row| row.expect("不取消的目录记录核验"))
    }
    pub fn direct_files_with<'a>(
        &'a self,
        path: &'a [String],
        mut active: impl FnMut() -> bool + 'a,
    ) -> impl Iterator<Item = Result<(&'a str, &'a str)>> + 'a {
        self.entries.iter().filter_map(move |r| {
            let (name, parent) = r.entry.path.split_last()?;
            if r.entry.kind != "file" || parent != path {
                return None;
            }
            if !active() {
                return Some(Err(CatalogError::Cancelled));
            }
            self.verified(r)
                .then_some(Ok((name.as_str(), r.entry.id.as_str())))
        })
    }
}
