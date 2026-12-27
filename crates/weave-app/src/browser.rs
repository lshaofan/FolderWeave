//! 宿主只传入系统选择的根。目录项的展示名不用于访问文件系统。
pub mod catalog;
mod compare;
pub mod directory;
pub mod graph;
mod ignore_rules;
pub mod library;
pub mod search;
use ignore_rules::Filter;
pub use ignore_rules::{IgnoreEdit, IgnoreError, IgnoreView};
mod project_root;
mod repository;
pub use crate::git::Status as GitStatus;
use cap_fs_ext::{DirEntryExt, DirExt, MetadataExt};
use cap_std::fs::{Dir, DirEntry, Metadata, ReadDir};
pub use project_root::export::{ContactOutput, OutputFailure};
pub use project_root::transfer::{DeliveryFailure, PackageProof, TransferDir, TransferStamp};
pub use project_root::AuthorizedRoot;
pub(crate) use project_root::{administration_root, allows_project_write};
use repository::{Grant, Probe};
pub use repository::{RepositoryKind, RepositoryView, StorageHint};
use serde::Serialize;
use std::{
    collections::HashMap,
    ffi::{OsStr, OsString},
    io,
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BrowseError {
    AccessDenied,
    VolumeOffline,
    LinkBlocked,
    StalePage,
    ReadFailed,
    RepositoryMismatch,
}

// 设备错误必须先于 NotFound 判定，避免把掉盘误判为单个目录项失效。
fn device_unavailable(err: &io::Error) -> bool {
    #[cfg(windows)]
    {
        // WinError.h。普通设备 I/O 错误仍按读取失败处理。
        const ERROR_INVALID_DRIVE: i32 = 15;
        const ERROR_BAD_UNIT: i32 = 20;
        const ERROR_NOT_READY: i32 = 21;
        const ERROR_DEV_NOT_EXIST: i32 = 55;
        const ERROR_NO_MEDIA_IN_DRIVE: i32 = 1112;
        const ERROR_DEVICE_NOT_CONNECTED: i32 = 1167;
        matches!(
            err.raw_os_error(),
            Some(
                ERROR_INVALID_DRIVE
                    | ERROR_BAD_UNIT
                    | ERROR_NOT_READY
                    | ERROR_DEV_NOT_EXIST
                    | ERROR_NO_MEDIA_IN_DRIVE
                    | ERROR_DEVICE_NOT_CONNECTED
            )
        )
    }
    #[cfg(unix)]
    {
        matches!(err.raw_os_error(), Some(libc::ENXIO | libc::ENODEV))
    }
    #[cfg(not(any(unix, windows)))]
    {
        false
    }
}

impl From<io::Error> for BrowseError {
    fn from(err: io::Error) -> Self {
        match err.kind() {
            _ if device_unavailable(&err) => Self::VolumeOffline,
            io::ErrorKind::PermissionDenied => Self::AccessDenied,
            io::ErrorKind::NotFound | io::ErrorKind::NotConnected => Self::VolumeOffline,
            _ => Self::ReadFailed,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderPage {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub show_ignored: bool,
    pub git: Option<RepositoryView>,
    pub storage_hint: StorageHint,
    pub cursor: String,
    pub breadcrumbs: Vec<String>,
    pub entries: Vec<FolderEntry>,
    pub page: usize,
    pub has_next: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderEntry {
    pub git_status: Option<GitStatus>,
    pub id: String,
    pub name: String,
    pub kind: &'static str,
    pub size: Option<u64>,
}

const PAGE_SIZE: usize = 100;

pub(crate) fn is_private(name: &OsStr) -> bool {
    name.eq_ignore_ascii_case(".git")
        || name.eq_ignore_ascii_case(".folderweave")
        || name.eq_ignore_ascii_case(".folderweaveignore")
        || name.to_str().is_some_and(|value| {
            [
                ".folderweave-init-",
                ".folderweave-recovery-",
                ".folderweave-space-",
                ".folderweave-upgrade-backup-",
                ".folderweave-upgrade-stage-",
            ]
            .iter()
            .any(|prefix| {
                if !value
                    .get(..prefix.len())
                    .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
                {
                    return false;
                }
                let suffix = &value[prefix.len()..];
                Uuid::try_parse(suffix).is_ok()
                    || (*prefix == ".folderweave-init-"
                        && suffix.split_once('-').is_some_and(|(key, id)| {
                            key.len() == 64
                                && key.bytes().all(|b| b.is_ascii_hexdigit())
                                && Uuid::try_parse(id).is_ok()
                        }))
            })
        })
}

struct Listing {
    items: ReadDir,
    pending: Option<DirEntry>,
}

impl Listing {
    fn next_visible(
        &mut self,
        git: &Probe,
        filter: &Filter,
        show: bool,
    ) -> Result<Option<DirEntry>, BrowseError> {
        for item in self
            .pending
            .take()
            .map(Ok)
            .into_iter()
            .chain(&mut self.items)
        {
            let item = item.map_err(entry_error)?;
            let name = item.file_name();
            if is_private(&name) {
                continue;
            }
            if !show {
                let folder = item.file_type().map_err(entry_error)?.is_dir();
                if filter.ignored(&name, folder)
                    || (filter.follow_git && git.ignored(&name, folder))
                {
                    continue;
                }
            }
            return Ok(Some(item));
        }
        Ok(None)
    }
}

fn entry_error(err: io::Error) -> BrowseError {
    match err.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory if !device_unavailable(&err) => {
            BrowseError::StalePage
        }
        _ => err.into(),
    }
}

fn identity(metadata: &Metadata) -> (u64, u64) {
    (metadata.dev(), metadata.ino())
}

fn is_link(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        // 包括 Windows 目录联接、卷挂载点等重解析点。
        use cap_fs_ext::OsMetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.is_symlink()
}

// 本机持久映射只接受上次存下的绝对路径。重新打开时逐级拒绝链接和重解析点。
pub(crate) fn open_saved_dir(path: &Path) -> Result<Dir, BrowseError> {
    open_saved_dir_checked(path, administration_root)
}

fn open_saved_dir_checked(path: &Path, blocked: impl Fn(&Dir) -> bool) -> Result<Dir, BrowseError> {
    use std::path::Component;
    if !path.is_absolute() || path.iter().any(is_private) {
        return Err(BrowseError::AccessDenied);
    }
    let mut components = path.components();
    let mut prefix = PathBuf::new();
    while let Some(component) = components.clone().next() {
        if !matches!(component, Component::Prefix(_) | Component::RootDir) {
            break;
        }
        prefix.push(component);
        components.next();
    }
    let mut dir = Dir::open_ambient_dir(&prefix, cap_std::ambient_authority())?;
    for part in components {
        if blocked(&dir) {
            return Err(BrowseError::AccessDenied);
        }
        let Component::Normal(name) = part else {
            return Err(BrowseError::AccessDenied);
        };
        dir = crate::safe_fs::open_dir(&dir, name)?;
    }
    Ok(dir)
}

fn open_root(path: &Path) -> Result<Dir, BrowseError> {
    if !path.is_absolute() || path.iter().any(is_private) {
        return Err(BrowseError::AccessDenied);
    }
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => {
            let dir = Dir::open_ambient_dir(parent, cap_std::ambient_authority())?;
            if is_link(&dir.symlink_metadata(name)?) {
                return Err(BrowseError::LinkBlocked);
            }
            Ok(dir.open_dir_nofollow(name)?)
        }
        (None, None) => Ok(Dir::open_ambient_dir(path, cap_std::ambient_authority())?),
        _ => Err(BrowseError::AccessDenied),
    }
}

#[derive(Clone)]
struct Folder {
    name: OsString,
    identity: (u64, u64),
}

enum Target {
    File(catalog::records::Identity),
    Folder(Folder),
    Link,
}

pub struct Browser {
    temporary: crate::workspace::catalog::TemporaryGrant,
    filter: Filter,
    can_authorize: bool,
    unavailable_git: bool,
    has_git: bool,
    show_ignored: bool,
    grant: Option<Grant>,
    trail: Vec<Folder>,
    targets: HashMap<String, Target>,
    path: PathBuf,
    root: Dir,
    label: String,
    cursor: String,
    page: usize,
    listing: Option<Listing>,
    has_next: bool,
}

impl Browser {
    pub fn open(path: &Path) -> Result<(Self, FolderPage), BrowseError> {
        Self::open_bound(path, None)
    }

    pub(crate) fn saved_location(&self) -> Result<(PathBuf, String), BrowseError> {
        let root = self.rules_root()?;
        let key = root.key;
        // 未能确认本机介质身份时保留位置占位，重开需通过面板重新授权。
        if !root.writable {
            return Ok((PathBuf::new(), key));
        }
        let path = self.path.canonicalize()?;
        if identity(&open_root(&path)?.dir_metadata()?) != identity(&self.root.dir_metadata()?) {
            return Err(BrowseError::VolumeOffline);
        }
        Ok((path, key))
    }

    // 恢复授权时先确认还是已保存的本机目录，再交给 Git 识别和目录枚举。
    pub(crate) fn open_bound(
        path: &Path,
        expected: Option<&str>,
    ) -> Result<(Self, FolderPage), BrowseError> {
        let root = if expected.is_some() {
            open_saved_dir(path)?
        } else {
            open_root(path)?
        };
        Self::open_granted(path, root, expected)
    }

    /// 工作台的只读授权也可重开。用同一个句柄先核身份，再生成首屏。
    pub fn open_verified(path: &Path, expected: &str) -> Result<(Self, FolderPage), BrowseError> {
        let root = open_root(path)?;
        if project_root::root_identity(&root, &root.dir_metadata()?).0 != expected {
            return Err(BrowseError::StalePage);
        }
        Self::open_granted(path, root, None)
    }

    /// 后台授权目录扫描只建立根句柄，不读取首屏或触发 Git 工作区状态计算。
    pub fn scan_verified(path: &Path, expected: &str) -> Result<Self, BrowseError> {
        let root = open_root(path)?;
        if project_root::root_identity(&root, &root.dir_metadata()?).0 != expected {
            return Err(BrowseError::StalePage);
        }
        Ok(Self::unlisted(path, root))
    }

    fn unlisted(path: &Path, root: Dir) -> Self {
        Self {
            temporary: Default::default(),
            filter: Filter::default(),
            can_authorize: false,
            unavailable_git: false,
            has_git: false,
            show_ignored: false,
            grant: None,
            trail: Vec::new(),
            targets: HashMap::new(),
            root,
            path: path.to_owned(),
            label: path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned(),
            cursor: String::new(),
            page: 0,
            listing: None,
            has_next: false,
        }
    }

    fn open_granted(
        path: &Path,
        root: Dir,
        expected: Option<&str>,
    ) -> Result<(Self, FolderPage), BrowseError> {
        let mut browser = Self::unlisted(path, root);
        if let Some(expected) = expected {
            let saved = browser.rules_root()?;
            if !saved.writable || saved.key != expected || path.canonicalize()? != path {
                return Err(BrowseError::VolumeOffline);
            }
        }
        let page = browser.read_page(Vec::new(), 1, false, false)?;
        Ok((browser, page))
    }

    /// 子目录也必须校验授权根的卷、文件号和创建时间。
    pub fn root_key(&self) -> Result<String, BrowseError> {
        Ok(self.rules_root()?.key)
    }

    pub fn cursor(&self) -> &str {
        &self.cursor
    }

    pub fn fork(&self) -> Result<(Self, FolderPage), BrowseError> {
        self.fork_at(self.trail.clone())
    }

    pub fn fork_root(&self) -> Result<(Self, FolderPage), BrowseError> {
        self.fork_at(Vec::new())
    }

    fn fork_at(&self, trail: Vec<Folder>) -> Result<(Self, FolderPage), BrowseError> {
        let mut browser = self.fork_reader()?;
        let page = browser.read_page(trail, 1, self.show_ignored, false)?;
        Ok((browser, page))
    }

    // 仅复制授权与规则，不触发第一页的 Git 原件内容比较。
    fn fork_reader(&self) -> Result<Self, BrowseError> {
        let root = self.open_trail(&[])?;
        Ok(Self {
            temporary: self.temporary.clone(),
            can_authorize: false,
            unavailable_git: false,
            has_git: false,
            filter: self.filter.clone(),
            show_ignored: self.show_ignored,
            grant: self.grant.as_ref().map(Grant::duplicate).transpose()?,
            trail: Vec::new(),
            targets: HashMap::new(),
            root,
            path: self.path.clone(),
            label: self.label.clone(),
            cursor: String::new(),
            page: 0,
            listing: None,
            has_next: false,
        })
    }

    pub fn authorize_worktree(
        &mut self,
        cursor: &str,
        primary: &Path,
    ) -> Result<FolderPage, BrowseError> {
        if self.cursor != cursor {
            return Err(BrowseError::StalePage);
        }
        if !self.can_authorize {
            return Err(BrowseError::RepositoryMismatch);
        }
        self.open_trail(&self.trail)?;
        let grant = Grant::new(primary).ok_or(BrowseError::RepositoryMismatch)?;
        let previous = self.grant.replace(grant);
        let result = self.read_page(self.trail.clone(), 1, false, true);
        if result.is_err() {
            self.grant = previous;
        }
        result
    }

    pub fn navigate(
        &mut self,
        cursor: &str,
        action: &str,
        entry: Option<&str>,
    ) -> Result<FolderPage, BrowseError> {
        if self.cursor != cursor {
            return Err(BrowseError::StalePage);
        }
        let mut trail = self.trail.clone();
        let page = match (action, entry) {
            ("showIgnored" | "hideIgnored", None) => {
                if self.unavailable_git && !self.filter.customized() && action == "showIgnored" {
                    return Err(BrowseError::RepositoryMismatch);
                }
                return self.read_page(trail, 1, action == "showIgnored", false);
            }
            ("enter", Some(id)) => {
                match self.targets.get(id) {
                    Some(Target::Folder(folder)) => trail.push(folder.clone()),
                    Some(Target::Link) => return Err(BrowseError::LinkBlocked),
                    Some(Target::File(_)) | None => return Err(BrowseError::StalePage),
                }
                1
            }
            ("up", None) if !trail.is_empty() => {
                trail.pop();
                1
            }
            ("refresh", None) => 1,
            ("next", None) if self.has_next => self.page + 1,
            ("previous", None) if self.page > 1 => self.page - 1,
            _ => return Err(BrowseError::StalePage),
        };
        self.read_page(trail, page, self.show_ignored, false)
    }

    fn open_trail(&self, trail: &[Folder]) -> Result<Dir, BrowseError> {
        let mut current = open_root(&self.path)?;
        if identity(&current.dir_metadata()?) != identity(&self.root.dir_metadata()?) {
            return Err(BrowseError::VolumeOffline);
        }
        for folder in trail {
            if is_link(
                &current
                    .symlink_metadata(&folder.name)
                    .map_err(entry_error)?,
            ) {
                return Err(BrowseError::LinkBlocked);
            }
            let next = current
                .open_dir_nofollow(&folder.name)
                .map_err(entry_error)?;
            if identity(&next.dir_metadata()?) != folder.identity {
                return Err(BrowseError::StalePage);
            }
            current = next;
        }
        Ok(current)
    }

    fn read_page(
        &mut self,
        trail: Vec<Folder>,
        page: usize,
        show: bool,
        authorizing: bool,
    ) -> Result<FolderPage, BrowseError> {
        let dir = self.open_trail(&trail)?;
        let mut git = Probe::discover(&self.root, &self.path, &trail, self.grant.as_ref())?;
        if authorizing
            && !git
                .view
                .as_ref()
                .is_some_and(|v| v.kind == RepositoryKind::Worktree)
        {
            return Err(BrowseError::RepositoryMismatch);
        }
        // 部分平台允许仅持有路径句柄，必须重新取得枚举权限才能复用上页的迭代器。
        let items = dir.entries()?;
        // 顺序翻页只读当前批次及一项预读。回翻和出错重试重新定位，不缓存目录全量。
        let mut listing = match self.listing.take() {
            Some(listing) if page == self.page + 1 => listing,
            _ => {
                let mut listing = Listing {
                    items,
                    pending: None,
                };
                for _ in 0..(page - 1) * PAGE_SIZE {
                    listing
                        .next_visible(&git, &self.filter, show)?
                        .ok_or(BrowseError::StalePage)?;
                }
                listing
            }
        };
        let mut entries = Vec::new();
        let mut targets = HashMap::new();
        for _ in 0..PAGE_SIZE {
            let Some(item) = listing.next_visible(&git, &self.filter, show)? else {
                break;
            };
            let name = item.file_name().to_string_lossy().into_owned();
            let metadata = item.full_metadata().map_err(entry_error)?;
            let id = Uuid::new_v4().to_string();
            let kind = if is_link(&metadata) {
                targets.insert(id.clone(), Target::Link);
                "link"
            } else if metadata.is_dir() {
                targets.insert(
                    id.clone(),
                    Target::Folder(Folder {
                        name: item.file_name(),
                        identity: identity(&metadata),
                    }),
                );
                "folder"
            } else if metadata.is_file() {
                targets.insert(
                    id.clone(),
                    Target::File(catalog::records::Identity::from_metadata(&metadata)),
                );
                "file"
            } else {
                "other"
            };
            let git_status = git.status(&dir, &item.file_name(), kind == "folder");
            entries.push(FolderEntry {
                git_status,
                id,
                name,
                kind,
                size: (kind == "file").then_some(metadata.len()),
            });
        }
        listing.pending = listing.next_visible(&git, &self.filter, show)?;
        self.open_trail(&trail)?;
        if git
            .view
            .as_ref()
            .is_some_and(|view| view.kind == RepositoryKind::Worktree)
        {
            self.grant
                .as_ref()
                .ok_or(BrowseError::StalePage)?
                .revalidate()?;
        }
        let mut breadcrumbs = vec![self.label.clone()];
        breadcrumbs.extend(
            trail
                .iter()
                .map(|folder| folder.name.to_string_lossy().into_owned()),
        );
        self.can_authorize = git.view.as_ref().is_some_and(|v| v.can_authorize);
        self.has_git = git.available();
        self.unavailable_git = git.view.is_some() && !self.has_git;
        self.show_ignored = show;
        if let Some(view) = &mut git.view {
            view.show_ignored = show;
        }
        self.trail = trail;
        self.targets = targets;
        self.has_next = listing.pending.is_some();
        self.listing = self.has_next.then_some(listing);
        self.cursor = Uuid::new_v4().to_string();
        self.page = page;
        Ok(FolderPage {
            show_ignored: show,
            storage_hint: if git.view.is_some() {
                StorageHint::Private
            } else {
                StorageHint::Project
            },
            git: git.view,
            cursor: self.cursor.clone(),
            breadcrumbs,
            entries,
            page,
            has_next: self.has_next,
        })
    }
}

#[cfg(test)]
mod tests;
