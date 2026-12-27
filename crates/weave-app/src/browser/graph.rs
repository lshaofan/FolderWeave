//! 在已发布的 B01 记录上核对当前目录、根、规则和主体。不接受 IPC 路径。
use super::{
    administration_root,
    catalog::{
        self,
        records::{Identity, Record},
        CatalogError,
    },
    identity, is_link, is_private, BrowseError, Browser, Folder, Probe,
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
        self.published_catalog(store, session, Some(revision))
    }

    /// 只读取本空间最近一次已发布的清单，不因读取历史而启动扫描或登记新件。
    pub fn activity_graph(
        &self,
        store: &mut WorkspaceStore,
        session: &str,
    ) -> Result<GraphFiles, CatalogError> {
        self.published_catalog(store, session, None)?.resolve(None)
    }

    /// 只把完整清单中受限实体的当前和历史位置加入否决集。缺失、待复核与隐藏件
    /// 同样参加否决，但可读取的图仍只包含经原有条件筛选的在位记录。
    pub fn activity_graph_excluding(
        &self,
        store: &mut WorkspaceStore,
        session: &str,
        denied: &mut HashSet<Vec<String>>,
        mut restricted: impl FnMut(bool, &str) -> bool,
    ) -> Result<GraphFiles, CatalogError> {
        let mut limited = false;
        let mut matched = false;
        let files = self
            .published_catalog(store, session, None)?
            .select_inspected(
                false,
                false,
                |_| true,
                |_| {},
                |row| {
                    limited |= row.history_limited;
                    if std::iter::once(&row.entry.id)
                        .chain(row.space_ids())
                        .any(|id| restricted(row.entry.kind == "folder", id))
                    {
                        matched = true;
                        denied.insert(row.entry.path.clone());
                        denied.extend(row.renamed_from.iter().cloned());
                    }
                },
            )?;
        if limited && matched {
            return Err(BrowseError::AccessDenied.into());
        }
        Ok(files)
    }

    fn published_catalog(
        &self,
        store: &mut WorkspaceStore,
        session: &str,
        expected: Option<&str>,
    ) -> Result<GraphCatalog, CatalogError> {
        let root = self.root_key()?;
        let (filter, rules, _) = self.current_filter(store, session)?;
        let (base, data) = store.catalog_base(session, &root)?;
        if base == 0 || expected.is_some_and(|r| base.to_string() != r) {
            return Err(WorkspaceError::StaleRevision.into());
        }
        let mut browser = self.fork_reader()?;
        browser.filter = filter;
        Ok(GraphCatalog {
            data,
            browser,
            root,
            rules,
            revision: base.to_string(),
        })
    }
}

impl GraphCatalog {
    pub(super) fn preview(
        data: Vec<u8>,
        browser: Browser,
        root: String,
        rules: String,
        revision: String,
    ) -> Self {
        Self {
            data,
            browser,
            root,
            rules,
            revision,
        }
    }

    // 锁外解析目录。多根重读只保留图中使用的记录和祖先证据，避免为每个根常驻整份目录。
    pub fn resolve(self, wanted: Option<&HashSet<String>>) -> Result<GraphFiles, CatalogError> {
        self.select(wanted.is_some(), false, |r| {
            wanted.is_none_or(|ids| {
                ids.contains(&r.entry.id) || r.space_ids().any(|id| ids.contains(id))
            })
        })
    }

    /// 仅供用户人工复核引用。允许在位的新候选，绝不把同路径的旧记录当作在位。
    pub fn resolve_reference_candidates(
        self,
        wanted: &HashSet<String>,
    ) -> Result<GraphFiles, CatalogError> {
        self.select(true, true, |record| wanted.contains(&record.entry.id))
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
        self.select_inspected(subset, review, keep, |_| {}, |_| {})
    }

    /// 目录展开只报告当前可见的待核实子项是否存在。已移走的历史记录也可能处于 review 状态。
    pub fn resolve_reference_listing(
        self,
        wanted: &HashSet<String>,
        review_children: &HashSet<&str>,
    ) -> Result<(GraphFiles, bool), CatalogError> {
        let mut has_review = false;
        let files = self.select_inspected(
            true,
            true,
            |row| wanted.contains(&row.entry.id),
            |row| {
                has_review |= review_children.contains(row.entry.id.as_str());
            },
            |_| {},
        )?;
        Ok((files, has_review))
    }

    fn select_inspected(
        self,
        subset: bool,
        review: bool,
        keep: impl Fn(&Record) -> bool,
        mut inspect_review: impl FnMut(&Record),
        mut inspect_all: impl FnMut(&Record),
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
            inspect_all(r);
            if review && !r.hidden && r.available && r.entry.state == "review" {
                inspect_review(r);
            }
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

pub(super) fn delivery_scope(
    browser: &Browser,
    expected: &str,
    keys: &HashSet<&str>,
) -> Result<(bool, Vec<u8>), BrowseError> {
    use super::project_root::{project_volume, root_identity};
    let root = browser.rules_root()?;
    if root.key != expected {
        return Err(BrowseError::StalePage);
    }
    let nested = std::cell::Cell::new(false);
    let checked = super::open_saved_dir_checked(&root.path, |dir| {
        let Ok(meta) = dir.dir_metadata() else {
            return true;
        };
        if keys.contains(root_identity(dir, &meta).0.as_str()) {
            nested.set(true);
        }
        administration_root(dir)
    })?;
    let meta = checked.dir_metadata()?;
    if root_identity(&checked, &meta).0 != expected {
        return Err(BrowseError::StalePage);
    }
    Ok((nested.get(), project_volume(&checked, &meta).0))
}

impl GraphFiles {
    /// 仅在已授根的正常句柄链和当前目录清单内判定父子重叠。其它根只提供
    /// 否决键，不打开它们的旧路径，也不把同一目录的重新授权误判为嵌套。
    /// 返回的迭代器纯内存计算，调用方可在逐项筛选前释放会话锁。
    pub fn delivery_exclusions<'a>(
        &'a self,
        keys: &'a HashSet<&'a str>,
    ) -> Result<impl Iterator<Item = Vec<String>> + 'a, BrowseError> {
        let (nested, volume) = if keys.is_empty() {
            (false, Vec::new())
        } else {
            delivery_scope(&self.browser, &self.root, keys)?
        };
        let count = if nested || keys.is_empty() {
            0
        } else {
            self.parents.len()
        };
        let children = self
            .parents
            .iter()
            .take(count)
            .filter(move |(_, id)| {
                id.folder_key(&volume)
                    .is_none_or(|key| keys.contains(key.as_str()))
            })
            .map(|(path, _)| path.clone());
        Ok(nested.then(Vec::new).into_iter().chain(children))
    }

    // 只检查本次选择的目录记录，调用方提交前仍要复核同一批原件。改名和同内容副本不能互相接替。
    pub fn includes_transfer_file(
        &self,
        wanted: &HashSet<String>,
        stamp: &super::TransferStamp,
    ) -> Result<bool, CatalogError> {
        let root = self.browser.rules_root()?;
        if root.key != self.root {
            return Err(BrowseError::StalePage.into());
        }
        let meta = root.dir.dir_metadata().map_err(BrowseError::from)?;
        let (volume, _) = super::project_root::project_volume(&root.dir, &meta);
        Ok(self
            .entries
            .iter()
            .filter(|r| wanted.contains(&r.entry.id))
            .any(|r| {
                r.identity.file_parts().is_some_and(|(number, created)| {
                    stamp.matches_record_identity(&volume, number, created)
                })
            }))
    }
    // 只供宿主拼出当前作用域的身份，返回前仍需逐件验证目标，不向 IPC 暴露本机编号。
    pub fn activity_identities(
        &self,
    ) -> impl Iterator<Item = (&catalog::Entry, impl Iterator<Item = &String>)> {
        self.entries.iter().map(|row| {
            (
                &row.entry,
                std::iter::once(&row.entry.id).chain(row.space_ids()),
            )
        })
    }
    pub fn verifies_record(&self, id: &str) -> bool {
        matches!(self.entries.as_slice(), [record] if record.entry.id == id && self.verified(record))
    }
    /// 只给同代目录的搜索计数和排名使用。读取原件或发布结果前还要重新核验身份。
    pub(crate) fn searchable_record(&self, revision: &str, row: &Record) -> bool {
        self.revision == revision
            && row.available
            && !row.hidden
            && row.links == 1
            && row.entry.state == "present"
            && row.identity.reliable()
            && !row.entry.path.is_empty()
            && (if row.identity.is_file() {
                row.entry.kind == "file" && row.entry.size.is_some() && row.file_stamp().is_some()
            } else {
                row.entry.kind == "folder"
            })
            && (1..row.entry.path.len()).all(|end| {
                self.parents
                    .get(&row.entry.path[..end])
                    .is_some_and(Identity::reliable)
            })
    }

    /// 批查只返回已复核的当前记录 ID，空间别名不能代替本次选择的记录。
    pub fn verified_record_ids(&self, wanted: &HashSet<String>) -> HashSet<String> {
        self.verified_record_ids_with(wanted, || true)
            .expect("不取消的记录核验")
    }

    pub fn verified_record_ids_with(
        &self,
        wanted: &HashSet<String>,
        mut proceed: impl FnMut() -> bool,
    ) -> Result<HashSet<String>, CatalogError> {
        let mut verified = HashSet::new();
        for r in &self.entries {
            if !proceed() {
                return Err(CatalogError::Cancelled);
            }
            if wanted.contains(&r.entry.id) && self.verified(r) {
                verified.insert(r.entry.id.clone());
            }
        }
        Ok(verified)
    }

    /// 按目录顺序逐个复核，达到交互页上限即停止读取原件元数据。
    pub fn verified_reference_candidates(
        &self,
        offset: usize,
        limit: usize,
    ) -> Vec<catalog::Entry> {
        self.verified_reference_candidates_with(offset, limit, || true)
            .expect("不取消的候选核验")
    }

    /// 跳过前页同样需要核实原件。每次打开下一条路径前都重新检查调用方授权。
    pub fn verified_reference_candidates_with(
        &self,
        mut offset: usize,
        limit: usize,
        mut proceed: impl FnMut() -> bool,
    ) -> Result<Vec<catalog::Entry>, CatalogError> {
        let mut page = Vec::new();
        for record in &self.entries {
            if page.len() == limit {
                break;
            }
            if !proceed() {
                return Err(CatalogError::Cancelled);
            }
            if self.verified(record) {
                if offset == 0 {
                    page.push(record.entry.clone());
                } else {
                    offset -= 1;
                }
            }
        }
        Ok(page)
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
        #[cfg(test)]
        CHECKS.set(CHECKS.get() + 1);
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

#[cfg(test)]
thread_local! {
    static CHECKS:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn search_ranking_uses_the_same_catalog_and_only_verifies_the_returned_page() {
    use crate::search::{query::Query, Attributes, Index, SearchView};
    use std::{fs, sync::atomic::AtomicBool};
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let anchor = home.path().join("source");
    fs::write(&anchor, b"x").unwrap();
    for n in 0..101 {
        fs::hard_link(&anchor, root.path().join(format!("a{n:03}.txt"))).unwrap();
    }
    for n in 0..205 {
        fs::write(root.path().join(format!("z{n:03}.txt")), b"y").unwrap();
    }
    let mut store = WorkspaceStore::open(home.path()).unwrap();
    let s = store.current().unwrap().session;
    let browser = Browser::open(root.path()).unwrap().0;
    let mut catalog = catalog::Catalog::default();
    let scan = catalog
        .begin(&browser, &mut store, &s)
        .unwrap()
        .run()
        .unwrap();
    let view = catalog.commit(scan, &browser, &mut store, &s).unwrap();
    let files = browser
        .graph_catalog(&mut store, &s, &view.revision)
        .unwrap()
        .resolve(None)
        .unwrap();
    let token = AtomicBool::new(false);
    let index = Index::build(
        "tab".into(),
        "root".into(),
        view,
        Attributes::default(),
        None,
        &token,
    )
    .unwrap();
    let query = Query::parse("ext:txt").unwrap();
    for _ in 0..8 {
        CHECKS.set(0);
        let mut found = SearchView::default();
        assert!(index
            .append_verified(&mut found, &query, &token, &files)
            .unwrap());
        assert_eq!((found.total, found.hits.len()), (205, 100));
        let ids = found.hits.iter().map(|hit| hit.record_id.clone()).collect();
        assert_eq!(files.verified_record_ids(&ids), ids);
        assert_eq!(CHECKS.get(), 100, "统计和排序不得逐项重新访问文件系统");
    }
    fs::write(root.path().join("z000.txt"), b"replacement").unwrap();
    let mut found = SearchView::default();
    index
        .append_verified(&mut found, &query, &token, &files)
        .unwrap();
    let ids = found.hits.iter().map(|hit| hit.record_id.clone()).collect();
    assert_ne!(files.verified_record_ids(&ids), ids);
    assert!(matches!(
        index.append_verified(&mut found, &query, &AtomicBool::new(true), &files),
        Err(CatalogError::Cancelled)
    ));
}
