//! 无主根工作区。文件只描述布局与关联，本机路径和授权留在当前空间。
use super::{layout::Layout, new_id, Result, WorkspaceError::*, WorkspaceStore};
use crate::browser::{allows_project_write, is_private, Browser, FolderPage};
use cap_fs_ext::{FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
use cap_std::fs::{Dir, OpenOptions};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
};
use uuid::Uuid;

const LIMIT: usize = 128 * 1024;

pub struct SaveRoot<'a> {
    pub browser: &'a Browser,
    pub label: &'a str,
    pub layout: Option<Layout>,
    pub linked_to: Option<usize>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SpaceRoot {
    pub id: String,
    pub label: String,
    pub layout: Option<Layout>,
    pub linked_to: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u32,
    id: String,
    roots: Vec<SpaceRoot>,
}

fn valid_id(value: &str) -> bool {
    Uuid::parse_str(value).is_ok_and(|id| !id.is_nil() && id.to_string() == value)
}

impl Document {
    fn validate(&self) -> Result<()> {
        if self.version != 1 || !valid_id(&self.id) || !(1..=64).contains(&self.roots.len()) {
            return Err(InvalidLayout);
        }
        let ids: HashSet<_> = self.roots.iter().map(|r| &r.id).collect();
        if ids.len() != self.roots.len() {
            return Err(InvalidLayout);
        }
        for r in &self.roots {
            if !valid_id(&r.id)
                || r.id == self.id
                || r.label.is_empty()
                || r.label.trim() != r.label
                || r.label.chars().count() > 512
                || r.label.contains(char::is_control)
                || r.label.contains(['/', '\\'])
                || r.linked_to
                    .as_ref()
                    .is_some_and(|id| id == &r.id || !ids.contains(id))
            {
                return Err(InvalidLayout);
            }
            if let Some(layout) = &r.layout {
                layout.validate()?;
            }
        }
        Ok(())
    }
}

#[derive(PartialEq, Eq)]
struct Binding {
    key: String,
    path: String,
}

fn binding(browser: &Browser) -> Result<Binding> {
    let (location, key) = browser.saved_location().map_err(|_| StaleRevision)?;
    let path = location
        .into_os_string()
        .into_string()
        .map_err(|_| InvalidName)?;
    Ok(Binding { path, key })
}

#[derive(Clone, Serialize)]
pub struct SpaceFile {
    pub version: u32,
    pub id: String,
    pub roots: Vec<SpaceRoot>,
    #[serde(skip)]
    local: Arc<Local>,
}

// 每次打开各自记录预期映射；只在同一次打开的克隆之间共享快照。
// 进程内的代次还会拒绝映射从 A 变到 B 又回到 A 时的旧请求。
#[derive(Default)]
pub(super) struct Grants {
    session: Arc<()>,
    active: HashMap<Vec<u8>, Arc<()>>,
}

struct Local {
    session: Weak<()>,
    path: PathBuf,
    stamp: Vec<u8>,
    snapshot: Mutex<Snapshot>,
}

struct Snapshot {
    revision: Weak<()>,
    bindings: HashMap<String, Binding>,
}

impl Grants {
    fn attach(
        &mut self,
        path: &Path,
        doc: Document,
        stamp: Vec<u8>,
        targets: HashMap<String, Binding>,
    ) -> SpaceFile {
        self.active
            .retain(|_, revision| Arc::weak_count(revision) > 0);
        let revision = Arc::downgrade(self.active.entry(stamp.clone()).or_default());
        let local = Arc::new(Local {
            path: path.to_owned(),
            stamp,
            session: Arc::downgrade(&self.session),
            snapshot: Mutex::new(Snapshot {
                revision,
                bindings: targets,
            }),
        });
        SpaceFile {
            version: doc.version,
            id: doc.id,
            roots: doc.roots,
            local,
        }
    }
}

impl SpaceFile {
    pub fn resolve(&self, id: &str) -> Option<(Browser, FolderPage)> {
        if self.local.session.strong_count() == 0
            || read(&self.local.path).ok()?.1 != self.local.stamp
        {
            return None;
        }
        let snapshot = self.local.snapshot.lock().ok()?;
        if snapshot.revision.strong_count() == 0 {
            return None;
        }
        let target = snapshot.bindings.get(id)?;
        if target.path.is_empty() {
            return None;
        }
        let opened = Browser::open_bound(Path::new(&target.path), Some(&target.key)).ok()?;
        (read(&self.local.path).ok()?.1 == self.local.stamp
            && self.local.session.strong_count() != 0
            && snapshot.revision.strong_count() != 0)
            .then_some(opened)
    }
}

// 文件选择器传入绝对路径。逐级打开，拒绝重解析点、控制目录和上级跳转。
fn parent(path: &Path) -> Result<Dir> {
    if !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("fwspace"))
        || path.iter().any(is_private)
        || path
            .file_name()
            .is_none_or(|n| n.as_encoded_bytes().contains(&b':'))
    {
        return Err(InvalidName);
    }
    let folder = path.parent().ok_or(InvalidName)?;
    #[cfg(target_os = "macos")]
    let normalized = ["var", "tmp"].iter().find_map(|name| {
        let alias = Path::new("/").join(name);
        let target = Path::new("/private").join(name);
        let tail = folder.strip_prefix(&alias).ok()?;
        (alias.canonicalize().ok()? == target).then(|| target.join(tail))
    });
    #[cfg(target_os = "macos")]
    let folder = normalized.as_deref().unwrap_or(folder);
    let dir = crate::browser::open_saved_dir(folder).map_err(|_| StorageError)?;
    if crate::browser::administration_root(&dir) {
        return Err(InvalidName);
    }
    Ok(dir)
}

fn read(path: &Path) -> Result<(Document, Vec<u8>)> {
    let dir = parent(path)?;
    let name = path.file_name().ok_or(InvalidName)?;
    let (bytes, file) = crate::safe_fs::read_with_metadata(&dir, name, LIMIT)?;
    let live = dir.symlink_metadata(name)?;
    if file.nlink() != 1
        || !live.is_file()
        || live.nlink() != 1
        || (file.dev(), file.ino()) != (live.dev(), live.ino())
    {
        return Err(StaleRevision);
    }
    let doc: Document = serde_json::from_slice(&bytes).map_err(|_| InvalidLayout)?;
    doc.validate()?;
    Ok((doc, stamp(path, &dir, file, &bytes)?))
}

fn stamp(path: &Path, dir: &Dir, file: cap_std::fs::Metadata, bytes: &[u8]) -> Result<Vec<u8>> {
    let mut digest = Sha256::new()
        .chain_update(b"fwspace/v1")
        .chain_update(path.as_os_str().as_encoded_bytes());
    for meta in [dir.dir_metadata()?, file] {
        digest.update(meta.dev().to_le_bytes());
        digest.update(meta.ino().to_le_bytes());
        digest.update(
            meta.created()?
                .into_std()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| StorageError)?
                .as_nanos()
                .to_le_bytes(),
        );
    }
    digest.update(bytes);
    Ok(digest.finalize().to_vec())
}

fn stage_name() -> String {
    format!(".folderweave-space-{}", new_id())
}

fn open_stage(dir: &Dir, stage: &str) -> std::io::Result<cap_std::fs::File> {
    let mut options = OpenOptions::new();
    options
        .write(true)
        .create_new(true)
        .follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(windows)]
    {
        use cap_fs_ext::OpenOptionsExt;
        use windows_sys::Win32::{
            Foundation::{GENERIC_READ, GENERIC_WRITE},
            Storage::FileSystem::{DELETE, FILE_SHARE_READ},
        };
        // 同一暂存句柄负责写入和改名。禁止其他句柄改名或修改暂存文件。
        options
            .access_mode(GENERIC_READ | GENERIC_WRITE | DELETE)
            .share_mode(FILE_SHARE_READ);
    }
    dir.open_with(stage, &options)
}

// 同目录排他发布。只允许完成发布的同一文件继承映射，重放相同字节也不能改绑。
fn publish(path: &Path, bytes: &[u8]) -> Result<Vec<u8>> {
    let dir = parent(path)?;
    if !allows_project_write(&dir) || bytes.len() > LIMIT {
        return Err(StorageError);
    }
    let name = path.file_name().ok_or(InvalidName)?;
    match dir.symlink_metadata(name) {
        Ok(_) => return Err(TargetExists),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
        Err(error) => return Err(error.into()),
    }
    let stage = stage_name();
    let mut file = open_stage(&dir, &stage)?;
    let meta = file.metadata()?;
    let same = || {
        dir.symlink_metadata(&stage)
            .is_ok_and(|m| m.is_file() && (m.dev(), m.ino()) == (meta.dev(), meta.ino()))
    };
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        let live = parent(path)?;
        let current = live.dir_metadata()?;
        let saved = dir.dir_metadata()?;
        if !same()
            || file.metadata()?.nlink() != 1
            || !allows_project_write(&live)
            || (current.dev(), current.ino()) != (saved.dev(), saved.ino())
            || crate::safe_fs::read_file(&dir, stage.as_ref(), LIMIT)? != bytes
        {
            return Err(StaleRevision);
        }
        let expected = stamp(path, &dir, file.metadata()?, bytes)?;
        publish_new(&dir, &file, &stage, name).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                TargetExists
            } else {
                StorageError
            }
        })?;
        Ok(expected)
    })();
    drop(file);
    if same() {
        dir.remove_file(&stage)?;
    }
    let expected = result?;
    crate::project::publish::sync(&dir).map_err(|_| StorageError)?;
    Ok(expected)
}

#[cfg(target_os = "macos")]
fn publish_new(
    dir: &Dir,
    _file: &cap_std::fs::File,
    stage: &str,
    name: &std::ffi::OsStr,
) -> std::io::Result<()> {
    use std::{
        ffi::CString,
        os::{fd::AsRawFd, unix::ffi::OsStrExt},
    };
    let source = CString::new(stage)?;
    let target = CString::new(name.as_bytes())?;
    let fd = dir.as_raw_fd();
    // SAFETY: 两个单段名称由已授权的同一目录句柄解析，排他改名拒绝覆盖。
    if unsafe { libc::renameatx_np(fd, source.as_ptr(), fd, target.as_ptr(), libc::RENAME_EXCL) }
        == 0
    {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(windows)]
fn publish_new(
    dir: &Dir,
    file: &cap_std::fs::File,
    _stage: &str,
    name: &std::ffi::OsStr,
) -> std::io::Result<()> {
    use std::{
        io, mem,
        os::windows::{ffi::OsStrExt, io::AsRawHandle},
    };
    use windows_sys::{
        Wdk::Storage::FileSystem::{FileRenameInformation, NtSetInformationFile},
        Win32::{
            Foundation::{RtlNtStatusToDosError, HANDLE},
            System::IO::IO_STATUS_BLOCK,
        },
    };
    // FILE_RENAME_INFORMATION 的尾部是单段 UTF-16 文件名。长度按字节传入，超长不截断。
    #[repr(C)]
    struct Rename {
        replace: u32,
        root: HANDLE,
        length: u32,
        name: [u16; 255],
    }
    if Path::new(name).file_name() != Some(name) || name.as_encoded_bytes().contains(&b':') {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut info = Rename {
        replace: 0,
        root: dir.as_raw_handle(),
        length: 0,
        name: [0; 255],
    };
    for (i, unit) in name.encode_wide().enumerate() {
        if unit == 0 || i >= info.name.len() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        info.name[i] = unit;
        info.length += 2;
    }
    let mut result = IO_STATUS_BLOCK::default();
    // SAFETY: 两个句柄在同步调用期间保持打开，目标相对于授权父目录。replace=0 排他发布。
    let status = unsafe {
        NtSetInformationFile(
            file.as_raw_handle(),
            &mut result,
            (&raw mut info).cast(),
            mem::size_of::<Rename>() as u32,
            FileRenameInformation,
        )
    };
    if status == 0 {
        Ok(())
    } else {
        // SAFETY: 使用上面系统调用返回的 NTSTATUS，不解引用外部指针。
        Err(io::Error::from_raw_os_error(
            unsafe { RtlNtStatusToDosError(status) } as i32,
        ))
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn publish_new(
    _: &Dir,
    _: &cap_std::fs::File,
    _: &str,
    _: &std::ffi::OsStr,
) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

fn mappings(
    db: &rusqlite::Connection,
    space: &str,
    stamp: &[u8],
) -> Result<HashMap<String, Binding>> {
    if !db.table_exists(None, "space_roots_v1")? {
        return Ok(HashMap::new());
    }
    let mut query = db.prepare(
        "SELECT root_id, location, root_key FROM space_roots_v1 WHERE space_id=?1 AND stamp=?2",
    )?;
    let rows = query.query_map(params![space, stamp], |r| {
        Ok((
            r.get(0)?,
            Binding {
                path: r.get(1)?,
                key: r.get(2)?,
            },
        ))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn persist(
    db: &rusqlite::Connection,
    space: &str,
    stamp: &[u8],
    id: &str,
    target: &Binding,
) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS space_roots_v1 (
        space_id TEXT, stamp BLOB, root_id TEXT, location TEXT, root_key TEXT,
        PRIMARY KEY(space_id,stamp,root_id))",
    )?;
    db.execute("INSERT INTO space_roots_v1 VALUES (?1,?2,?3,?4,?5)
        ON CONFLICT(space_id,stamp,root_id) DO UPDATE SET location=excluded.location,root_key=excluded.root_key",
        params![space, stamp, id, target.path,target.key])?;
    Ok(())
}

impl WorkspaceStore {
    pub fn save_space_file(
        &mut self,
        s: &str,
        path: &Path,
        roots: &[SaveRoot<'_>],
    ) -> Result<SpaceFile> {
        self.validate(s)?;
        let view = self.current()?;
        if !view.mode.can_organize() || !allows_project_write(&self.home) {
            return Err(StorageError);
        }
        if !(1..=64).contains(&roots.len()) {
            return Err(InvalidLayout);
        }
        let ids: Vec<_> = roots.iter().map(|_| new_id()).collect();
        let mut keys = HashSet::new();
        let mut targets = Vec::new();
        let mut doc = Document {
            version: 1,
            id: new_id(),
            roots: Vec::new(),
        };
        for (root, id) in roots.iter().zip(&ids) {
            let linked_to = root
                .linked_to
                .map(|i| ids.get(i).cloned().ok_or(InvalidLayout))
                .transpose()?;
            let target = binding(root.browser)?;
            if !keys.insert(target.key.clone()) {
                return Err(InvalidLayout);
            }
            targets.push(target);
            doc.roots.push(SpaceRoot {
                id: id.clone(),
                label: root.label.to_owned(),
                layout: root.layout.clone(),
                linked_to,
            });
        }
        doc.validate()?;
        let bytes = serde_json::to_vec(&doc).map_err(|_| InvalidLayout)?;
        let stamp = publish(path, &bytes)?;
        if read(path)?.1 != stamp {
            return Err(StaleRevision);
        }
        let tx = self.db.transaction()?;
        for (id, target) in ids.iter().zip(&targets) {
            persist(&tx, &view.active_id, &stamp, id, target)?;
        }
        if read(path)?.1 != stamp {
            return Err(StaleRevision);
        }
        tx.commit()?;
        Ok(self
            .grants
            .attach(path, doc, stamp, ids.into_iter().zip(targets).collect()))
    }

    pub fn open_space_file(&mut self, s: &str, path: &Path) -> Result<SpaceFile> {
        self.validate(s)?;
        let (doc, stamp) = read(path)?;
        let space = self.current()?.active_id;
        let targets = mappings(&self.db, &space, &stamp)?;
        Ok(self.grants.attach(path, doc, stamp, targets))
    }

    pub fn reconnect_space_root(
        &mut self,
        s: &str,
        file: &SpaceFile,
        id: &str,
        browser: &Browser,
    ) -> Result<()> {
        self.validate(s)?;
        if !Weak::ptr_eq(&file.local.session, &Arc::downgrade(&self.grants.session)) {
            return Err(StaleSession);
        }
        if !allows_project_write(&self.home) {
            return Err(StorageError);
        }
        let space = self.current()?.active_id;
        let target = binding(browser)?;
        let mut snapshot = file.local.snapshot.lock().map_err(|_| StorageError)?;
        let tx = self.db.transaction()?;
        let mut latest = mappings(&tx, &space, &file.local.stamp)?;
        if snapshot.revision.strong_count() == 0 || snapshot.bindings != latest {
            return Err(StaleRevision);
        }
        if latest
            .iter()
            .any(|(other, value)| other != id && value.key == target.key)
        {
            return Err(InvalidLayout);
        }
        let (doc, stamp) = read(&file.local.path)?;
        if stamp != file.local.stamp || doc.id != file.id {
            return Err(StaleRevision);
        }
        if !doc.roots.iter().any(|root| root.id == id) {
            return Err(InvalidLayout);
        }
        persist(&tx, &space, &file.local.stamp, id, &target)?;
        tx.commit()?;
        latest.insert(id.to_owned(), target);
        let revision = Arc::new(());
        snapshot.revision = Arc::downgrade(&revision);
        snapshot.bindings = latest;
        self.grants
            .active
            .insert(file.local.stamp.clone(), revision);
        Ok(())
    }
}
#[cfg(all(test, any(target_os = "macos", windows)))]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn saves_links_and_layout_without_writing_any_project() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("联合.fwspace");
        let home = temp.path().join("app");
        let mut store = WorkspaceStore::open(&home).unwrap();
        let s = store.current().unwrap().session;
        let dirs = [temp.path().join("A"), temp.path().join("B")];
        let [a, b] = dirs.each_ref().map(|dir| {
            fs::create_dir(dir).unwrap();
            Browser::open(dir).unwrap().0
        });
        let layout =
            || serde_json::from_str(include_str!("../../../../tests/layout-v1.json")).unwrap();
        let file = store
            .save_space_file(
                &s,
                &path,
                &[
                    SaveRoot {
                        browser: &a,
                        label: "草图",
                        layout: Some(layout()),
                        linked_to: Some(1),
                    },
                    SaveRoot {
                        browser: &b,
                        label: "资料",
                        layout: None,
                        linked_to: None,
                    },
                ],
            )
            .unwrap();
        assert!(!fs::read_to_string(&path)
            .unwrap()
            .contains(temp.path().to_str().unwrap()));
        for dir in &dirs {
            assert_eq!(dir.read_dir().unwrap().count(), 0);
        }
        drop(store);
        assert!(file.resolve(&file.roots[0].id).is_none());
        let mut store = WorkspaceStore::open(&home).unwrap();
        let s = store.current().unwrap().session;
        let opened = store.open_space_file(&s, &path).unwrap();
        assert_eq!(opened.id, file.id);
        assert_eq!(
            opened.roots[0].linked_to.as_ref(),
            Some(&opened.roots[1].id)
        );
        assert_eq!(opened.roots[0].layout, Some(layout()));
        for root in &opened.roots {
            assert!(opened.resolve(&root.id).is_some());
        }
    }

    fn save_one<'a>(browser: &'a Browser) -> SaveRoot<'a> {
        SaveRoot {
            browser,
            label: "项目",
            layout: None,
            linked_to: None,
        }
    }

    #[test]
    fn file_copy_replacement_and_other_spaces_never_inherit_grants() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("project.fwspace");
        let copy = tmp.path().join("copy.fwspace");
        let dir = tmp.path().join("root");
        fs::create_dir(&dir).unwrap();
        let browser = Browser::open(&dir).unwrap().0;
        let mut store = WorkspaceStore::open(&tmp.path().join("home")).unwrap();
        let first = store.current().unwrap();
        let s = &first.session;
        let file = store
            .save_space_file(s, &path, &[save_one(&browser)])
            .unwrap();
        let id = &file.roots[0].id;
        let original = fs::read(&path).unwrap();
        assert!(matches!(
            store.save_space_file(s, &path, &[save_one(&browser)]),
            Err(TargetExists)
        ));
        assert_eq!(fs::read(&path).unwrap(), original);
        fs::copy(&path, &copy).unwrap();
        assert!(store
            .open_space_file(s, &copy)
            .unwrap()
            .resolve(id)
            .is_none());
        let second = store.create(s, "新空间").unwrap();
        assert!(file.resolve(id).is_none());
        assert!(store
            .open_space_file(&second.session, &path)
            .unwrap()
            .resolve(id)
            .is_none());
        assert!(store
            .reconnect_space_root(&second.session, &file, id, &browser)
            .is_err());
        let back = store.switch(&second.session, &first.active_id).unwrap();
        let s = &back.session;
        let opened = store.open_space_file(s, &path).unwrap();
        assert!(opened.resolve(id).is_some());
        let mut modified = original.clone();
        modified.push(b' ');
        fs::write(&path, modified).unwrap();
        assert!(opened.resolve(id).is_none());
        assert!(store
            .open_space_file(s, &path)
            .unwrap()
            .resolve(id)
            .is_none());
        assert!(store
            .reconnect_space_root(s, &opened, id, &browser)
            .is_err());
        fs::rename(&copy, &path).unwrap();
        assert_eq!(original, fs::read(&path).unwrap());
        assert!(store
            .open_space_file(s, &path)
            .unwrap()
            .resolve(id)
            .is_none());
        assert_eq!(dir.read_dir().unwrap().count(), 0);
    }

    #[test]
    fn offline_document_accepts_only_explicit_per_root_remaps() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("import.fwspace");
        let data = include_bytes!("../../../../tests/space-file-v1.json");
        fs::write(&path, data).unwrap();
        let mut store = WorkspaceStore::open(&tmp.path().join("home")).unwrap();
        let s = store.current().unwrap().session;
        let file = store.open_space_file(&s, &path).unwrap();
        let id = &file.roots[0].id;
        let other = &file.roots[1].id;
        let dir = tmp.path().join("root");
        fs::create_dir(&dir).unwrap();
        let browser = Browser::open(&dir).unwrap().0;
        assert!(file.resolve(id).is_none());
        store.reconnect_space_root(&s, &file, id, &browser).unwrap();
        assert!(file.resolve(id).is_some());
        assert!(store
            .reconnect_space_root(&s, &file, other, &browser)
            .is_err());
        assert!(file.resolve(other).is_none());
        fs::rename(&dir, tmp.path().join("moved")).unwrap();
        fs::create_dir(&dir).unwrap();
        assert!(file.resolve(id).is_none());
        let replacement = Browser::open(&dir).unwrap().0;
        store
            .reconnect_space_root(&s, &file, id, &replacement)
            .unwrap();
        assert!(store
            .open_space_file(&s, &path)
            .unwrap()
            .resolve(id)
            .is_some());
        assert_eq!(fs::read(&path).unwrap(), data);
    }

    #[test]
    fn refuses_control_paths_links_and_malformed_documents() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("import.fwspace");
        let data = include_bytes!("../../../../tests/space-file-v1.json");
        let mut store = WorkspaceStore::open(&tmp.path().join("home")).unwrap();
        let s = store.current().unwrap().session;
        let dir = tmp.path().join("root");
        fs::create_dir(&dir).unwrap();
        let browser = Browser::open(&dir).unwrap().0;
        let mut invalid: serde_json::Value = serde_json::from_slice(data).unwrap();
        invalid["roots"][0]["path"] = serde_json::json!("../../escape");
        fs::write(&path, serde_json::to_vec(&invalid).unwrap()).unwrap();
        assert!(store.open_space_file(&s, &path).is_err());
        fs::write(&path, vec![b' '; LIMIT + 1]).unwrap();
        assert!(store.open_space_file(&s, &path).is_err());
        fs::write(&path, data).unwrap();
        let hard = tmp.path().join("hard.fwspace");
        fs::hard_link(&path, &hard).unwrap();
        assert!(store.open_space_file(&s, &path).is_err());
        for control in [".git", ".folderweave", "bare"] {
            let child = tmp.path().join(control);
            fs::create_dir(&child).unwrap();
            if control == "bare" {
                fs::write(child.join("HEAD"), "ref: refs/heads/main").unwrap();
                for name in ["objects", "refs"] {
                    fs::create_dir(child.join(name)).unwrap();
                }
            }
            assert!(store
                .save_space_file(&s, &child.join("bad.fwspace"), &[save_one(&browser)])
                .is_err());
            assert!(!child.join("bad.fwspace").exists());
        }
        #[cfg(unix)]
        {
            let alias = tmp.path().join("alias");
            std::os::unix::fs::symlink(&dir, &alias).unwrap();
            assert!(store
                .save_space_file(&s, &alias.join("bad.fwspace"), &[save_one(&browser)])
                .is_err());
            assert_eq!(dir.read_dir().unwrap().count(), 0);
        }
    }

    #[test]
    fn remapping_replaces_the_old_grant_in_other_windows() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("mapping.fwspace");
        let mut store = WorkspaceStore::open(&tmp.path().join("home")).unwrap();
        let s = store.current().unwrap().session;
        let [a, b] = ["旧", "新"].map(|name| {
            let dir = tmp.path().join(name);
            fs::create_dir(&dir).unwrap();
            Browser::open(&dir).unwrap().0
        });
        let older = store.save_space_file(&s, &path, &[save_one(&a)]).unwrap();
        let file = store.open_space_file(&s, &path).unwrap();
        let id = &file.roots[0].id;
        store.reconnect_space_root(&s, &file, id, &b).unwrap();
        // 旧窗口已展示的关联不能被静默换成新的授权，重开后才能读取。
        assert!(older.resolve(id).is_none());
        let opened = store.open_space_file(&s, &path).unwrap();
        assert_eq!(
            opened.resolve(id).unwrap().0.root_key().unwrap(),
            b.root_key().unwrap()
        );
    }

    #[test]
    fn failed_local_transaction_leaves_only_an_offline_document() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("interrupted.fwspace");
        let home = tmp.path().join("home");
        let mut store = WorkspaceStore::open(&home).unwrap();
        let s = store.current().unwrap().session;
        let dir = tmp.path().join("root");
        fs::create_dir(&dir).unwrap();
        let browser = Browser::open(&dir).unwrap().0;
        store.db.execute_batch("PRAGMA query_only=ON").unwrap();
        assert!(store
            .save_space_file(&s, &path, &[save_one(&browser)])
            .is_err());
        drop(store);
        let mut store = WorkspaceStore::open(&home).unwrap();
        let s = store.current().unwrap().session;
        let file = store.open_space_file(&s, &path).unwrap();
        let id = &file.roots[0].id;
        assert!(file.resolve(id).is_none());
        store.reconnect_space_root(&s, &file, id, &browser).unwrap();
        assert!(file.resolve(id).is_some());
        assert_eq!(dir.read_dir().unwrap().count(), 0);
    }

    #[test]
    fn interrupted_immediately_after_publish_has_one_readable_name() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("原稿🧵.fwspace");
        let dir = parent(&path).unwrap();
        let stage = stage_name();
        let bytes = include_bytes!("../../../../tests/space-file-v1.json");
        let mut file = open_stage(&dir, &stage).unwrap();
        file.write_all(bytes).unwrap();
        file.sync_all().unwrap();
        publish_new(&dir, &file, &stage, path.file_name().unwrap()).unwrap();
        // 进程在发布系统调用完成后中止，无机会再清理暂存名。
        drop(file);
        assert!(read(&path).is_ok());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert!(!tmp.path().join(stage).exists());
        assert_eq!(tmp.path().read_dir().unwrap().count(), 1);
    }

    #[test]
    fn a_late_name_conflict_keeps_both_originals_intact() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("目标.fwspace");
        let dir = parent(&path).unwrap();
        let stage = stage_name();
        let mut file = open_stage(&dir, &stage).unwrap();
        file.write_all(b"draft").unwrap();
        file.sync_all().unwrap();
        fs::write(&path, b"winner").unwrap();
        let error = publish_new(&dir, &file, &stage, path.file_name().unwrap()).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        drop(file);
        assert_eq!(fs::read(&path).unwrap(), b"winner");
        assert_eq!(fs::read(tmp.path().join(stage)).unwrap(), b"draft");
    }

    #[test]
    fn bare_repository_descendants_cannot_receive_or_open_workspaces() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("裸仓");
        let worktree = tmp.path().join("工作树");
        fs::create_dir_all(worktree.join(".git")).unwrap();
        fs::create_dir_all(repo.join("objects")).unwrap();
        fs::create_dir_all(repo.join("refs/heads")).unwrap();
        fs::write(repo.join("HEAD"), "ref: refs/heads/main").unwrap();
        let mut store = WorkspaceStore::open(&tmp.path().join("home")).unwrap();
        let s = store.current().unwrap().session;
        let browser = Browser::open(&worktree).unwrap().0;
        for child in ["refs/heads", "objects"] {
            let path = repo.join(child).join("item.fwspace");
            assert!(store
                .save_space_file(&s, &path, &[save_one(&browser)])
                .is_err());
            assert!(!path.exists());
            fs::write(
                &path,
                include_bytes!("../../../../tests/space-file-v1.json"),
            )
            .unwrap();
            assert!(store.open_space_file(&s, &path).is_err());
        }
        let allowed = worktree.join("item.fwspace");
        store
            .save_space_file(&s, &allowed, &[save_one(&browser)])
            .unwrap();
        assert_eq!(fs::read_dir(worktree.join(".git")).unwrap().count(), 0);
    }

    #[test]
    fn interrupted_space_staging_is_hidden_and_not_a_project_recovery_candidate() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("资料");
        fs::create_dir(&dir).unwrap();
        let stage = stage_name();
        fs::write(dir.join(&stage), b"incomplete").unwrap();
        fs::write(dir.join(".folderweave-space-not-a-uuid"), b"visible").unwrap();
        let (browser, page) = Browser::open(&dir).unwrap();
        assert_eq!(page.entries.len(), 1);
        assert_eq!(page.entries[0].name, ".folderweave-space-not-a-uuid");
        let mut store = WorkspaceStore::open(&tmp.path().join("home")).unwrap();
        let s = store.current().unwrap().session;
        let scope = store.project_scope(&s).unwrap();
        assert!(matches!(
            scope.migration_preview(&browser, browser.cursor()),
            Err(crate::project::ProjectError::NoRecovery)
        ));
        assert_eq!(fs::read(dir.join(stage)).unwrap(), b"incomplete");
    }

    #[test]
    fn two_windows_cannot_replace_the_other_windows_reconnection() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("独立窗口.fwspace");
        let bytes = include_bytes!("../../../../tests/space-file-v1.json");
        fs::write(&path, bytes).unwrap();
        let mut store = WorkspaceStore::open(&tmp.path().join("home")).unwrap();
        let s = store.current().unwrap().session;
        let [a, b, c] = ["甲", "乙", "丙"].map(|name| {
            let dir = tmp.path().join(name);
            fs::create_dir(&dir).unwrap();
            Browser::open(&dir).unwrap().0
        });
        let main = store.open_space_file(&s, &path).unwrap();
        let detached = store.open_space_file(&s, &path).unwrap();
        let first = &main.roots[0].id;
        let second = &main.roots[1].id;
        store
            .reconnect_space_root(&s, &main.clone(), first, &a)
            .unwrap();
        for id in [first, second] {
            assert_eq!(
                store.reconnect_space_root(&s, &detached, id, &b),
                Err(StaleRevision)
            );
        }
        assert!(detached.resolve(first).is_none());
        store.reconnect_space_root(&s, &main, second, &c).unwrap();
        let latest = store.open_space_file(&s, &path).unwrap();
        for (id, browser) in [(first, &a), (second, &c)] {
            assert_eq!(
                latest.resolve(id).unwrap().0.root_key().unwrap(),
                browser.root_key().unwrap()
            );
        }
        // 即使中途重新映射后又回到原值，旧窗口也没有获得新一代授权。
        store.reconnect_space_root(&s, &latest, first, &b).unwrap();
        store.reconnect_space_root(&s, &latest, first, &a).unwrap();
        assert_eq!(
            store.reconnect_space_root(&s, &main, first, &b),
            Err(StaleRevision)
        );
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}
