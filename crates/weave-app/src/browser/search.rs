//! 从已提交目录取得文件证据，按已授权句柄逐段核验；不把 IPC 字符串当路径。
use super::{
    administration_root,
    catalog::{
        self,
        records::{FileStamp, Identity, Record},
        CatalogError,
    },
    identity, is_private, BrowseError, Browser, Dir, Folder, Metadata, Probe,
};
use crate::{
    safe_fs,
    workspace::{WorkspaceError, WorkspaceStore},
};
use cap_fs_ext::MetadataExt;
use std::{cell::OnceCell, collections::HashMap, ffi::OsStr, io::Read, path::Path};
type Result<T> = std::result::Result<T, CatalogError>;

struct Records {
    ids: HashMap<String, Record>,
    directories: HashMap<Vec<String>, Identity>,
    review_directories: HashMap<Vec<String>, Identity>,
}

pub struct SearchReader {
    browser: Browser,
    payload: Vec<u8>,
    records: OnceCell<Result<Records>>,
}

impl Browser {
    pub fn search_reader(
        &self,
        store: &mut WorkspaceStore,
        session: &str,
        revision: &str,
    ) -> Result<SearchReader> {
        catalog::verify_root(self)?;
        let filter = self.current_filter(store, session)?.0;
        let (base, payload) = store.catalog_base(session, &self.root_key()?)?;
        if base == 0 || base.to_string() != revision {
            return Err(WorkspaceError::StaleRevision.into());
        }
        let mut browser = self.fork_reader()?;
        browser.filter = filter;
        Ok(SearchReader {
            browser,
            payload,
            records: OnceCell::new(),
        })
    }
}

impl SearchReader {
    // 大目录反序列化和实际读取在宿主锁外完成。
    fn records(&self) -> Result<&Records> {
        self.records
            .get_or_init(|| {
                let rows: Vec<Record> = serde_json::from_slice(&self.payload)
                    .map_err(|_| WorkspaceError::StorageError)?;
                let mut ids = HashMap::new();
                let mut directories = HashMap::new();
                let mut review_directories = HashMap::new();
                for row in rows
                    .into_iter()
                    .filter(|r| !r.hidden && r.identity.reliable())
                {
                    if row.entry.state != "present" {
                        if row.entry.kind == "folder"
                            && row.available
                            && row.entry.state == "review"
                        {
                            review_directories.insert(row.entry.path, row.identity);
                        }
                        continue;
                    }
                    if row.entry.kind == "folder" {
                        directories.insert(row.entry.path, row.identity);
                    } else if row.entry.kind == "file" && row.links == 1 {
                        ids.insert(row.entry.id.clone(), row);
                    }
                }
                Ok(Records {
                    ids,
                    directories,
                    review_directories,
                })
            })
            .as_ref()
            .map_err(|e| *e)
    }

    pub fn read_image(&self, id: &str, max_bytes: usize) -> Result<Option<Vec<u8>>> {
        self.read(id, max_bytes.min(8 * 1024 * 1024), &["png", "jpg", "jpeg"])
    }

    pub(crate) fn parent(&self, path: &[String], exact_names: bool) -> Result<Dir> {
        // 显式比较时逐段核对名称，每条路径最多枚举 B01 的单次扫描条目上限。
        let mut remaining = 100_000;
        let browser = &self.browser;
        catalog::verify_root(browser)?;
        let mut trail = vec![];
        let mut dir = browser.open_trail(&trail)?;
        let volume = dir.dir_metadata().map_err(BrowseError::from)?.dev();
        for (i, component) in path.iter().enumerate() {
            let name = OsStr::new(component);
            let folder = i + 1 < path.len();
            let git =
                Probe::discover(&browser.root, &browser.path, &trail, browser.grant.as_ref())?;
            if is_private(name)
                || administration_root(&dir)
                || browser.filter.ignored(name, folder)
                || (browser.filter.follow_git
                    && (git.ignored(name, folder) || (git.view.is_some() && !git.available())))
            {
                return Err(BrowseError::AccessDenied.into());
            }
            if exact_names && !super::compare::exact_name(&dir, name, &mut remaining) {
                return Err(BrowseError::StalePage.into());
            }
            if !folder {
                break;
            }
            dir = safe_fs::open_dir(&dir, name).map_err(BrowseError::from)?;
            let meta = dir.dir_metadata().map_err(BrowseError::from)?;
            let evidence = self.records()?;
            // 只有显式比较允许使用新目录的在位证据，搜索与缩略图仍限定已确认的目录。
            let expected = evidence.directories.get(&path[..=i]).or_else(|| {
                if exact_names {
                    evidence.review_directories.get(&path[..=i])
                } else {
                    None
                }
            });
            if volume != meta.dev() || expected != Some(&Identity::from_metadata(&meta)) {
                return Err(BrowseError::StalePage.into());
            }
            trail.push(Folder {
                name: name.to_owned(),
                identity: identity(&meta),
            });
        }
        browser.open_trail(&trail)?;
        Ok(dir)
    }

    fn read(&self, id: &str, max: usize, types: &[&str]) -> Result<Option<Vec<u8>>> {
        let Some(record) = self.records()?.ids.get(id) else {
            return Ok(None);
        };
        let e = &record.entry;
        let Some(name) = e.path.last() else {
            return Err(BrowseError::AccessDenied.into());
        };
        if !Path::new(name)
            .extension()
            .is_some_and(|ext| types.iter().any(|ty| ext.eq_ignore_ascii_case(ty)))
            || e.size.is_none_or(|n| n > max as u64)
        {
            return Ok(None);
        }
        let parent = self.parent(&e.path, false)?;
        let (file, meta) = safe_fs::open_file(&parent, name.as_ref()).map_err(BrowseError::from)?;
        let dev = parent.dir_metadata().map_err(BrowseError::from)?.dev();
        let stamp = record.file_stamp().ok_or(BrowseError::StalePage)?;
        let valid = |m: &Metadata| {
            m.dev() == dev && m.nlink() == 1 && Some(m.len()) == e.size && stamp.matches(m)
        };
        if !valid(&meta) {
            return Err(BrowseError::StalePage.into());
        }
        let mut bytes = Vec::new();
        (&file)
            .take(meta.len() + 1)
            .read_to_end(&mut bytes)
            .map_err(BrowseError::from)?;
        let current = file.metadata().map_err(BrowseError::from)?;
        let again = self
            .parent(&e.path, false)?
            .symlink_metadata(name)
            .map_err(BrowseError::from)?;
        if !valid(&again)
            || !valid(&current)
            || bytes.len() as u64 != meta.len()
            || current.modified().ok() != meta.modified().ok()
        {
            return Err(BrowseError::StalePage.into());
        }
        Ok(Some(bytes))
    }
}
/// 授权绑定逐级目录身份和根，显示用路径不能重新获得授权。
#[derive(Clone)]
pub struct TextGrant {
    root: String,
    path: Vec<String>,
    directories: Vec<Identity>,
    types: Vec<String>,
}
impl Browser {
    pub fn text_grant(&self, current: bool, types: Vec<String>) -> Result<TextGrant> {
        let mut grant = TextGrant {
            root: self.root_key()?,
            path: vec![],
            directories: vec![],
            types,
        };
        for (i, ty) in grant.types.iter().enumerate() {
            if !matches!(ty.as_str(), "txt" | "md" | "csv" | "json" | "log")
                || grant.types[..i].contains(ty)
            {
                return Err(BrowseError::AccessDenied.into());
            }
        }
        if current {
            for (i, folder) in self.trail.iter().enumerate() {
                let name = folder.name.to_str().ok_or(BrowseError::AccessDenied)?;
                let dir = self.open_trail(&self.trail[..=i])?;
                let meta = dir.dir_metadata().map_err(BrowseError::from)?;
                let id = Identity::from_metadata(&meta);
                if !id.reliable() || administration_root(&dir) {
                    return Err(BrowseError::AccessDenied.into());
                }
                grant.path.push(name.to_owned());
                grant.directories.push(id);
            }
        }
        if !grant.live(self)? {
            return Err(BrowseError::AccessDenied.into());
        }
        Ok(grant)
    }
}

impl TextGrant {
    /// 设置页即使不运行索引，也不能返回已被替换或隐藏的目录名。
    pub fn live(&self, browser: &Browser) -> Result<bool> {
        catalog::verify_root(browser)?;
        if browser.root_key()? != self.root {
            return Ok(false);
        }
        let mut trail = Vec::new();
        let mut dir = browser.open_trail(&trail)?;
        let volume = dir.dir_metadata().map_err(BrowseError::from)?.dev();
        for (part, identity_at_grant) in self.path.iter().zip(&self.directories) {
            let name = OsStr::new(part);
            let git =
                Probe::discover(&browser.root, &browser.path, &trail, browser.grant.as_ref())?;
            if is_private(name)
                || browser.filter.ignored(name, true)
                || (browser.filter.follow_git
                    && (git.ignored(name, true) || (git.view.is_some() && !git.available())))
            {
                return Ok(false);
            }
            dir = safe_fs::open_dir(&dir, name).map_err(BrowseError::from)?;
            let meta = dir.dir_metadata().map_err(BrowseError::from)?;
            if meta.dev() != volume
                || Identity::from_metadata(&meta) != *identity_at_grant
                || administration_root(&dir)
            {
                return Ok(false);
            }
            trail.push(Folder {
                name: name.to_owned(),
                identity: identity(&meta),
            });
        }
        browser.open_trail(&trail)?;
        Ok(true)
    }

    pub fn scope(&self, tab_id: &str) -> crate::search::Scope {
        crate::search::Scope {
            tab_id: tab_id.to_owned(),
            path: self.path.clone(),
            types: self.types.clone(),
        }
    }
    pub fn valid(&self, reader: &SearchReader) -> Result<bool> {
        let dirs = &reader.records()?.directories;
        Ok(reader.browser.root_key()? == self.root
            && self
                .directories
                .iter()
                .enumerate()
                .all(|(i, id)| dirs.get(&self.path[..=i]) == Some(id)))
    }

    pub(crate) fn text(
        &self,
        reader: &SearchReader,
        entry: &catalog::Entry,
    ) -> Result<Option<(String, FileStamp)>> {
        if entry.kind != "file" || !entry.path.starts_with(&self.path) {
            return Ok(None);
        }
        let Some(record) = reader.records()?.ids.get(&entry.id) else {
            return Ok(None);
        };
        if record.entry != *entry {
            return Err(BrowseError::StalePage.into());
        }
        let types = self.types.iter().map(String::as_str).collect::<Vec<_>>();
        if let Some(bytes) = reader.read(&entry.id, 1024 * 1024, &types)? {
            if !bytes.contains(&0) {
                return Ok(String::from_utf8(bytes).ok().zip(record.file_stamp()));
            }
        }
        Ok(None)
    }
}

impl Browser {
    /// 读取根项目属性无需枚举第一页，更不能触发 Git 原件内容比较。
    pub fn search_context(&self, store: &mut WorkspaceStore, s: &str) -> Result<(Browser, String)> {
        catalog::verify_root(self)?;
        let mut root = self.fork_reader()?;
        root.cursor.clone_from(&self.cursor);
        let (filter, revision, _) = self.current_filter(store, s)?;
        root.filter = filter;
        Ok((root, revision))
    }
}

// 监听可能延后。命中交付前再按已有相对层级检查，不重枚举或读取原件正文。
// B01 的相对路径已排序，同一路径前缀复用目录句柄和 Git 忽略规则。
impl Browser {
    pub(crate) fn search_proof<'a>(
        &self,
        entries: impl Iterator<Item = (&'a catalog::Entry, Option<&'a FileStamp>)>,
        cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<[u8; 32]> {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        let mut stamp = |m: &Metadata| {
            hash.update(m.dev().to_le_bytes());
            hash.update(m.ino().to_le_bytes());
            hash.update(m.len().to_le_bytes());
            hash.update(m.nlink().to_le_bytes());
            for time in [m.created(), m.modified()] {
                let t = time
                    .ok()
                    .and_then(|t| t.into_std().duration_since(std::time::UNIX_EPOCH).ok());
                hash.update(t.map_or(0, |t| t.as_nanos()).to_le_bytes());
            }
        };
        catalog::verify_root(self)?;
        let mut trail = Vec::<Folder>::new();
        let mut dir = self.open_trail(&trail)?;
        let root = dir.dir_metadata().map_err(BrowseError::from)?;
        stamp(&root);
        let mut git = Probe::discover(&self.root, &self.path, &trail, self.grant.as_ref())?;
        for (e, body) in entries {
            crate::search::check(cancelled)?;
            let (name, parent) = e.path.split_last().ok_or(BrowseError::AccessDenied)?;
            if !trail
                .iter()
                .map(|f| f.name.as_os_str())
                .eq(parent.iter().map(OsStr::new))
            {
                let shared = trail
                    .iter()
                    .zip(parent)
                    .take_while(|(f, n)| f.name == OsStr::new(n))
                    .count();
                if shared < trail.len() {
                    trail.truncate(shared);
                    dir = self.open_trail(&trail)?;
                }
                for part in &parent[shared..] {
                    dir = safe_fs::open_dir(&dir, OsStr::new(part)).map_err(BrowseError::from)?;
                    let meta = dir.dir_metadata().map_err(BrowseError::from)?;
                    if meta.dev() != root.dev() || administration_root(&dir) {
                        return Err(BrowseError::AccessDenied.into());
                    }
                    trail.push(Folder {
                        name: part.into(),
                        identity: identity(&meta),
                    });
                }
                git = Probe::discover(&self.root, &self.path, &trail, self.grant.as_ref())?;
            }
            let name = OsStr::new(name);
            let folder = e.kind == "folder";
            if is_private(name)
                || self.filter.ignored(name, folder)
                || (self.filter.follow_git && git.ignored(name, folder))
            {
                return Err(CatalogError::RescanRequired);
            }
            let meta = dir.symlink_metadata(name).map_err(BrowseError::from)?;
            if super::is_link(&meta)
                || folder != meta.is_dir()
                || meta.dev() != root.dev()
                || (!folder && !meta.is_file())
            {
                return Err(CatalogError::RescanRequired);
            }
            if let Some(body) = body {
                if !body.matches(&meta)
                    || (self.filter.follow_git && git.view.is_some() && !git.available())
                {
                    return Err(CatalogError::RescanRequired);
                }
                // 核对当前读权限，不消费正文。
                let (_, opened) = safe_fs::open_file(&dir, name).map_err(BrowseError::from)?;
                if !body.matches(&opened) {
                    return Err(CatalogError::RescanRequired);
                }
            }
            stamp(&meta);
        }
        Ok(hash.finalize().into())
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        browser::{catalog::Catalog, Browser},
        workspace::WorkspaceStore,
    };
    use std::fs;
    #[test]
    fn search_image_reader_rechecks_catalog_identity_and_size() {
        let app = tempfile::tempdir().unwrap();
        let mut store = WorkspaceStore::open(app.path()).unwrap();
        let session = store.current().unwrap().session;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("样本.png");
        let create = || fs::write(&file, b"image").unwrap();
        // 等样本写入事件送达再建立目录基线，后续换件仍由真实监听器识别。
        #[cfg(target_os = "macos")]
        crate::browser::catalog::test_fs_events::after_create_write(&file, create);
        #[cfg(not(target_os = "macos"))]
        create();
        let (browser, _) = Browser::open(dir.path()).unwrap();
        let mut catalog = Catalog::default();
        let scanned = catalog
            .begin(&browser, &mut store, &session)
            .unwrap()
            .run()
            .unwrap();
        let view = catalog
            .commit(scanned, &browser, &mut store, &session)
            .unwrap();
        let id = &view.records[0].id;
        let reader = browser
            .search_reader(&mut store, &session, &view.revision)
            .unwrap();
        assert_eq!(reader.read_image(id, 5).unwrap().unwrap(), b"image");
        assert_eq!(reader.read_image(id, 4).unwrap(), None);
        assert_eq!(reader.read_image("另一根", 5).unwrap(), None);
        fs::write(&file, b"newer").unwrap();
        let advanced = std::time::SystemTime::now() + std::time::Duration::from_secs(10);
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(advanced)
            .unwrap();
        assert!(reader.read_image(id, 5).is_err());
        fs::rename(&file, dir.path().join("原件.png")).unwrap();
        fs::write(&file, b"other").unwrap();
        assert!(reader.read_image(id, 5).is_err());
    }
}
