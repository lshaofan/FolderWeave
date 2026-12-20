//! 在已发布的 B01 记录上核对当前目录、根、规则和主体。不接受 IPC 路径。
use super::{
    administration_root,
    catalog::{
        self,
        records::{Identity, Record},
        CatalogError,
    },
    identity, is_link, is_private, Browser, Folder, Probe,
};
use crate::{
    safe_fs,
    workspace::{WorkspaceError, WorkspaceStore},
};
use cap_fs_ext::MetadataExt;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsStr,
};

pub struct GraphCatalog {
    data: Vec<u8>,
    browser: Browser,
    root: String,
    rules: String,
    revision: String,
}

pub struct GraphFiles {
    pub(crate) entries: Vec<Record>,
    parents: HashMap<Vec<String>, Identity>,
    browser: Browser,
    root: String,
    rules: String,
    revision: String,
}

impl Browser {
    pub(crate) fn graph_root(&self) -> Result<super::AuthorizedRoot, super::BrowseError> {
        self.rules_root()
    }
    pub fn graph_catalog(
        &self,
        store: &mut WorkspaceStore,
        session: &str,
        revision: &str,
    ) -> Result<GraphCatalog, CatalogError> {
        let root = self.root_key()?;
        let (filter, rules, _) = self.current_filter(store, session)?;
        let (base, data) = store.catalog_base(session, &root)?;
        if base == 0 || base.to_string() != revision {
            return Err(WorkspaceError::StaleRevision.into());
        }
        let mut browser = self.fork_reader()?;
        browser.filter = filter;
        Ok(GraphCatalog {
            data,
            browser,
            root,
            rules,
            revision: revision.into(),
        })
    }
}

impl GraphCatalog {
    // 锁外解析目录。多根重读只保留图中使用的记录和祖先证据，避免为每个根常驻整份目录。
    pub fn resolve(self, wanted: Option<&HashSet<String>>) -> Result<GraphFiles, CatalogError> {
        self.select(wanted.is_some(), false, |r| {
            wanted.is_none_or(|ids| {
                ids.contains(&r.entry.id) || r.space_ids().any(|id| ids.contains(id))
            })
        })
    }

    // 右栏选择的是当前目录记录，不能拿项目级 ID 或空间内的旧 ID 代替。
    pub fn resolve_record(self, record_id: &str) -> Result<GraphFiles, CatalogError> {
        self.select(true, false, |r| r.entry.id == record_id)
    }

    fn select(
        self,
        subset: bool,
        review: bool,
        keep: impl Fn(&Record) -> bool,
    ) -> Result<GraphFiles, CatalogError> {
        let Self {
            data,
            browser,
            root,
            rules,
            revision,
        } = self;
        let mut entries: Vec<Record> =
            serde_json::from_slice(&data).map_err(|_| WorkspaceError::StorageError)?;
        entries.retain(|r| {
            !r.hidden
                && (r.entry.state == "present"
                    || (review && r.available && r.entry.state == "review"))
                && r.links == 1
                && r.identity.reliable()
        });
        let mut parents: HashMap<_, _> = entries
            .iter()
            .filter(|r| r.entry.kind == "folder")
            .map(|r| (r.entry.path.clone(), r.identity.clone()))
            .collect();
        if subset {
            entries.retain(keep);
            entries.shrink_to_fit();
            let used: HashSet<_> = entries
                .iter()
                .flat_map(|r| (1..=r.entry.path.len()).map(|n| &r.entry.path[..n]))
                .collect();
            parents.retain(|path, _| used.contains(path.as_slice()));
            parents.shrink_to_fit();
        }
        Ok(GraphFiles {
            entries,
            parents,
            browser,
            root,
            rules,
            revision,
        })
    }

    pub(crate) fn verifies_reconnection(self, source: Option<&Record>, target: &Record) -> bool {
        let Ok(files) = self.select(false, true, |_| true) else {
            return false;
        };
        if !files.entries.iter().any(|r| {
            r.entry.id == target.entry.id
                && r.identity == target.identity
                && r.entry.path == target.entry.path
        }) || files.verify(target, true) != Some(true)
        {
            return false;
        }
        let Some(old) = source else {
            return true;
        };
        if let Some(occupant) = files
            .entries
            .iter()
            .find(|r| r.entry.path == old.entry.path)
        {
            return occupant.identity != old.identity && files.verify(occupant, true) == Some(true);
        }
        // 原始位置（或其父级）必须明确不存在。访问失败、链接、跨卷、父目录被替换都不等于缺失。
        let Ok(mut dir) = files.browser.open_trail(&[]) else {
            return false;
        };
        let Ok(root) = dir.dir_metadata() else {
            return false;
        };
        let mut remaining = 100_000;
        for (index, name) in old.entry.path.iter().enumerate() {
            if std::path::Path::new(name).file_name() != Some(name.as_ref())
                || is_private(name.as_ref())
                || administration_root(&dir)
            {
                return false;
            }
            let meta = match dir.symlink_metadata(name) {
                Err(e) => return e.kind() == std::io::ErrorKind::NotFound,
                Ok(meta) => meta,
            };
            if !super::compare::exact_name(&dir, name.as_ref(), &mut remaining)
                || is_link(&meta)
                || meta.dev() != root.dev()
                || !meta.is_dir()
                || files.parents.get(&old.entry.path[..=index])
                    != Some(&Identity::from_metadata(&meta))
            {
                return false;
            }
            let Ok(next) = safe_fs::open_dir(&dir, name.as_ref()) else {
                return false;
            };
            if !next
                .dir_metadata()
                .is_ok_and(|opened| identity(&opened) == identity(&meta))
            {
                return false;
            }
            dir = next;
        }
        false
    }
}

impl GraphFiles {
    pub fn verifies_record(&self, id: &str) -> bool {
        matches!(self.entries.as_slice(), [record] if record.entry.id == id && self.verified(record))
    }
    pub(crate) fn root_key(&self) -> &str {
        &self.root
    }
    pub fn image_reader(
        &self,
        store: &mut WorkspaceStore,
        session: &str,
    ) -> Result<super::search::SearchReader, CatalogError> {
        self.browser.search_reader(store, session, &self.revision)
    }

    pub fn current(&self, browser: &Browser, store: &mut WorkspaceStore, session: &str) -> bool {
        browser.root_key().as_ref() == Ok(&self.root)
            && store
                .validate_catalog_revision(session, &self.root, &self.revision)
                .is_ok()
            && browser
                .current_filter(store, session)
                .is_ok_and(|(_, rules, _)| rules == self.rules)
    }
    pub(crate) fn evidence(record: &Record) -> String {
        super::project_root::hex_digest(
            Sha256::new()
                .chain_update(serde_json::to_vec(&record.identity).expect("文件身份可序列化")),
        )
    }
    pub(crate) fn verified(&self, r: &Record) -> bool {
        self.verify(r, false) == Some(true)
    }
    pub(crate) fn verified_exact(&self, r: &Record) -> bool {
        self.verify(r, true) == Some(true)
    }
    fn verify(&self, r: &Record, strict: bool) -> Option<bool> {
        let browser = &self.browser;
        catalog::verify_root(browser).ok()?;
        let mut trail = Vec::new();
        let mut dir = browser.open_trail(&trail).ok()?;
        let volume = dir.dir_metadata().ok()?.dev();
        let path = &r.entry.path;
        let mut remaining = 100_000;
        for (i, part) in path.iter().enumerate() {
            let name = OsStr::new(part);
            let last = i + 1 == path.len();
            let folder = !last || r.entry.kind == "folder";
            let git = Probe::discover(&browser.root, &browser.path, &trail, browser.grant.as_ref())
                .ok()?;
            if (strict && !super::compare::exact_name(&dir, name, &mut remaining))
                || is_private(name)
                || administration_root(&dir)
                || browser.filter.ignored(name, folder)
                || (browser.filter.follow_git
                    && (git.ignored(name, folder) || (git.view.is_some() && !git.available())))
            {
                return None;
            }
            let entry = dir.symlink_metadata(name).ok()?;
            if entry.dev() != volume || is_link(&entry) {
                return None;
            }
            if !folder {
                return Some(r.file_stamp()?.matches(&entry) && r.entry.size == Some(entry.len()));
            }
            dir = safe_fs::open_dir(&dir, name).ok()?;
            let meta = dir.dir_metadata().ok()?;
            if meta.dev() != volume
                || administration_root(&dir)
                || self.parents.get(&path[..=i]) != Some(&Identity::from_metadata(&meta))
            {
                return None;
            }
            trail.push(Folder {
                name: name.to_owned(),
                identity: identity(&meta),
            });
            if last {
                return Some(
                    Identity::from_metadata(&meta) == r.identity && (!strict || r.unchanged(&meta)),
                );
            }
        }
        None
    }
}

impl GraphFiles {
    /// 最终页枚举的文件号和创建时间也必须匹配，不能只校验它随后指向的路径。
    pub fn confirms_page(
        &self,
        browser: &Browser,
        page: &super::FolderPage,
        path: &[String],
    ) -> bool {
        let Some(record) = self.entries.iter().find(|r| r.entry.path == path) else {
            return false;
        };
        let Ok(directory) = browser.open_trail(&browser.trail) else {
            return false;
        };
        if page.cursor != browser.cursor || !self.verified(record) {
            return false;
        }
        if record.entry.kind == "folder" {
            return directory
                .dir_metadata()
                .is_ok_and(|meta| Identity::from_metadata(&meta) == record.identity);
        }
        page.entries.iter().any(|entry| entry.kind=="file" && Some(&entry.name)==path.last()
            && matches!(browser.targets.get(&entry.id),Some(super::Target::File(stamp)) if stamp==&record.identity))
    }
}
