//! 只接受单个文件名。每次使用前从授权根逐级重开，校验目录中实际枚举的拼写。
use super::*;
use crate::browser::catalog::records::{Identity, Record};
use crate::safe_fs;
use cap_std::fs::Metadata;
use sha2::{Digest, Sha256};
use std::io::Read;
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Proof {
    parents: Vec<Identity>,
    identity: Identity,
    modified: u128,
    size: u64,
    digest: String,
}

impl Proof {
    pub(super) fn matches_snapshot(&self, sha256: &str, size: u64) -> bool {
        self.digest == sha256 && self.size == size
    }
}

pub(super) fn valid(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !name.is_empty()
        && name.len() <= 255
        && name.trim() == name
        && !name.starts_with('.')
        && !name.ends_with('.')
        && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !name.contains(char::is_control)
        && !matches!(
            stem.as_str(),
            "CON" | "AUX" | "NUL" | "PRN" | "CONIN$" | "CONOUT$"
        )
        && !((stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(
                stem.get(3..),
                Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
            ))
}

pub(super) fn case_only(from: &str, to: &str) -> bool {
    from != to
        && from.nfc().collect::<String>().to_lowercase()
            == to.nfc().collect::<String>().to_lowercase()
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub(super) fn isolated(root: &Dir, home: &Dir) -> bool {
    use std::{
        ffi::OsStr,
        os::{fd::AsRawFd, unix::ffi::OsStrExt},
        path::PathBuf,
    };
    let path = |dir: &Dir| -> Option<PathBuf> {
        let mut bytes = [0u8; libc::PATH_MAX as usize];
        // SAFETY: 两个目录句柄由调用方持有，F_GETPATH 的输出区满足 PATH_MAX。
        if unsafe { libc::fcntl(dir.as_raw_fd(), libc::F_GETPATH, bytes.as_mut_ptr()) } < 0 {
            return None;
        }
        let len = bytes.iter().position(|b| *b == 0)?;
        let path = PathBuf::from(OsStr::from_bytes(&bytes[..len]));
        path.is_absolute().then_some(path)
    };
    matches!((path(root), path(home)), (Some(a), Some(b)) if !a.starts_with(&b) && !b.starts_with(&a))
}
#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
pub(super) fn isolated(_: &Dir, _: &Dir) -> bool {
    false
}

fn actual(dir: &Dir, name: &str) -> Result<bool> {
    for entry in dir.entries()? {
        if entry?.file_name() == name {
            return Ok(true);
        }
    }
    Ok(false)
}

fn lookup(dir: &Dir, name: &str) -> Result<Option<Metadata>> {
    match dir.symlink_metadata(name) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn protect(dir: &Dir, nested: bool) -> Result<()> {
    if crate::browser::administration_root(dir) || !allows_project_write(dir) {
        return Err(ReadOnly);
    }
    for entry in dir.entries()? {
        let name = entry?.file_name();
        if name.eq_ignore_ascii_case(".git") || (nested && name.eq_ignore_ascii_case(LOCAL)) {
            return Err(ReadOnly);
        }
    }
    Ok(())
}

pub(super) struct Inspected {
    pub file: std::fs::File,
    changed: (i64, i64),
}

#[cfg(unix)]
fn change_stamp(file: &std::fs::File) -> Result<(i64, i64)> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata()?;
    Ok((meta.ctime(), meta.ctime_nsec()))
}

#[cfg(not(unix))]
fn change_stamp(_: &std::fs::File) -> Result<(i64, i64)> {
    Err(ReadOnly)
}

pub(super) struct Parent {
    pub dir: Dir,
    volume: u64,
    parents: Vec<Identity>,
}

impl Parent {
    pub fn open(
        root: &AuthorizedRoot,
        parents: &[String],
        rows: Option<&[Record]>,
    ) -> Result<Self> {
        let mut dir = root.dir.try_clone()?;
        let volume = dir.dir_metadata()?.dev();
        let mut chain = Vec::new();
        protect(&dir, false)?;
        for (i, part) in parents.iter().enumerate() {
            if !valid(part) || !actual(&dir, part)? {
                return Err(IdentityChanged);
            }
            dir = safe_fs::open_dir(&dir, part.as_ref())?;
            let metadata = dir.dir_metadata()?;
            let identity = Identity::from_metadata(&metadata);
            if metadata.dev() != volume || !identity.reliable() {
                return Err(IdentityChanged);
            }
            if let Some(rows) = rows {
                let mut candidates = rows
                    .iter()
                    .filter(|r| r.available && r.entry.path == parents[..=i]);
                let row = candidates.next().ok_or(IdentityChanged)?;
                if candidates.next().is_some()
                    || row.hidden
                    || row.entry.kind != "folder"
                    || row.entry.state != "present"
                    || row.identity != identity
                {
                    return Err(IdentityChanged);
                }
            }
            protect(&dir, true)?;
            chain.push(identity);
        }
        Ok(Self {
            dir,
            volume,
            parents: chain,
        })
    }

    pub fn inspect(&self, name: &str, row: &Record) -> Result<(Proof, Inspected)> {
        if !actual(&self.dir, name)? {
            return Err(IdentityChanged);
        }
        let (input, meta) = safe_fs::open_file(&self.dir, name.as_ref())?;
        let identity = Identity::from_metadata(&meta);
        if meta.dev() != self.volume
            || !identity.reliable()
            || meta.nlink() != 1
            || !row.unchanged(&meta)
        {
            return Err(IdentityChanged);
        }
        if meta.permissions().readonly() {
            return Err(ReadOnly);
        }
        if meta.len() > 64 * 1024 * 1024 {
            return Err(CompareLimit);
        }
        let modified = meta
            .modified()?
            .into_std()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| IdentityChanged)?
            .as_nanos();
        let file = input.into_std();
        writable(&file, &self.dir, name)?;
        let changed = change_stamp(&file)?;
        let mut digest = Sha256::new();
        let mut input = (&file).take(meta.len() + 1);
        let mut bytes = 0;
        let mut buf = [0; 32 * 1024];
        loop {
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            digest.update(&buf[..n]);
            bytes += n as u64;
        }
        let after = self.dir.symlink_metadata(name)?;
        if changed != change_stamp(&file)?
            || bytes != meta.len()
            || after.len() != bytes
            || after.nlink() != 1
            || after.modified()? != meta.modified()?
            || Identity::from_metadata(&after) != identity
            || !actual(&self.dir, name)?
        {
            return Err(IdentityChanged);
        }
        Ok((
            Proof {
                parents: self.parents.clone(),
                identity,
                modified,
                size: bytes,
                digest: migration::hex(&digest.finalize()),
            },
            Inspected { file, changed },
        ))
    }

    // 校验正文需要时间。临近系统调用从授权根重开整条链，不能仅凭旧父目录描述符改名。
    pub fn at_commit(
        root: &AuthorizedRoot,
        plan: &Plan,
        from: &str,
        opened: &Inspected,
    ) -> Result<Self> {
        let parent = Self::open(root, &plan.parents, None)?;
        if parent.parents != plan.proof.parents || !actual(&parent.dir, from)? {
            return Err(IdentityChanged);
        }
        for name in [&plan.source, &plan.target]
            .into_iter()
            .chain(&plan.middle)
            .chain(&plan.rollback_target)
        {
            if name != from {
                parent.free(name, case_only(from, name).then_some(&plan.proof))?;
            }
        }
        writable(&opened.file, &parent.dir, from)?;
        let meta = parent.dir.symlink_metadata(from)?;
        if !meta.is_file()
            || meta.nlink() != 1
            || meta.dev() != parent.volume
            || meta.len() != plan.proof.size
            || meta.permissions().readonly()
            || Identity::from_metadata(&meta) != plan.proof.identity
            || opened.changed != change_stamp(&opened.file)?
        {
            return Err(IdentityChanged);
        }
        Ok(parent)
    }

    pub fn free(&self, target: &str, alias: Option<&Proof>) -> Result<()> {
        // 与浏览器对裸库和关联工作树的判断一致，不让最后一个标记由改名补齐。
        let present = |name: &str| {
            target.eq_ignore_ascii_case(name) || !matches!(lookup(&self.dir, name), Ok(None))
        };
        if present("HEAD")
            && ((present("objects") && present("refs"))
                || (present("gitdir") && present("commondir")))
        {
            return Err(ReadOnly);
        }
        if let Some(meta) = lookup(&self.dir, target)? {
            if !alias.is_some_and(|proof| {
                meta.nlink() == 1
                    && meta.is_file()
                    && proof.identity == Identity::from_metadata(&meta)
            }) || actual(&self.dir, target)?
            {
                return Err(AlreadyExists);
            }
        }
        Ok(())
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn writable(file: &std::fs::File, dir: &Dir, name: &str) -> Result<()> {
    use std::{
        ffi::CString,
        os::{fd::AsRawFd, macos::fs::MetadataExt},
    };
    let name = CString::new(name).map_err(|_| InvalidName)?;
    let flags = file.metadata()?.st_flags();
    // SAFETY: 当前父目录下的单一名称，拒绝追随末段链接。
    let ok = unsafe {
        libc::faccessat(
            dir.as_raw_fd(),
            name.as_ptr(),
            libc::W_OK,
            libc::AT_EACCESS | libc::AT_SYMLINK_NOFOLLOW,
        )
    } == 0;
    if !ok
        || flags & (libc::UF_IMMUTABLE | libc::SF_IMMUTABLE | libc::UF_APPEND | libc::SF_APPEND)
            != 0
    {
        return Err(ReadOnly);
    }
    Ok(())
}
#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
fn writable(_: &std::fs::File, _: &Dir, _: &str) -> Result<()> {
    Err(ReadOnly)
}

// 系统从授权根解析两端并禁止中间链接。先后各核对一次同一打开文件，发现异常
// 就保留计划并停止，不尝试对未知对象做反向操作。最终源校验和改名仍是两次调用。
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub(super) fn move_one(
    root: &AuthorizedRoot,
    parent: &Dir,
    plan: &Plan,
    opened: &Inspected,
    from: &str,
    to: &str,
) -> Result<()> {
    use std::{
        ffi::CString,
        mem::MaybeUninit,
        os::{fd::AsRawFd, unix::fs::MetadataExt},
    };
    if !EXECUTION_SUPPORTED {
        return Err(ReadOnly);
    }
    // Darwin SDK sys/stdio.h、sys/fcntl.h。系统拒绝这些标记时不得回退到普通改名。
    const RENAME_NOFOLLOW_ANY: u32 = 0x10;
    const RENAME_RESOLVE_BENEATH: u32 = 0x20;
    const AT_SYMLINK_NOFOLLOW_ANY: i32 = 0x0800;
    const AT_RESOLVE_BENEATH: i32 = 0x2000;
    let relative = |name: &str| {
        if std::path::Path::new(name).file_name() != Some(name.as_ref())
            || plan.parents.iter().any(|part| !valid(part))
        {
            return Err(InvalidName);
        }
        CString::new(plan.path(name).join("/")).map_err(|_| InvalidName)
    };
    let from = relative(from)?;
    let to = relative(to)?;
    let fd = root.dir.as_raw_fd();
    let held = opened.file.metadata()?;
    let check = |name: &CString, before: bool| {
        let mut entry = MaybeUninit::<libc::stat>::uninit();
        let flags = libc::AT_SYMLINK_NOFOLLOW | AT_SYMLINK_NOFOLLOW_ANY | AT_RESOLVE_BENEATH;
        // SAFETY: 目录句柄、相对路径和输出结构均在调用期间有效；成功前不读输出。
        if unsafe { libc::fstatat(fd, name.as_ptr(), entry.as_mut_ptr(), flags) } != 0 {
            return Err(IdentityChanged);
        }
        // SAFETY: fstatat 已成功填充结构体。
        let entry = unsafe { entry.assume_init() };
        if entry.st_mode & libc::S_IFMT != libc::S_IFREG
            || entry.st_nlink != 1
            || entry.st_dev as u64 != std::os::unix::fs::MetadataExt::dev(&held)
            || entry.st_ino != std::os::unix::fs::MetadataExt::ino(&held)
            || entry.st_size as u64 != held.size()
            || entry.st_mtime != held.mtime()
            || entry.st_mtime_nsec != held.mtime_nsec()
            || (before && (entry.st_ctime, entry.st_ctime_nsec) != opened.changed)
        {
            return Err(IdentityChanged);
        }
        Ok(())
    };
    let flags = libc::RENAME_EXCL | RENAME_NOFOLLOW_ANY | RENAME_RESOLVE_BENEATH;
    check(&from, true)?;
    // SAFETY: 同一授权根的句柄与两个经校验的相对路径在调用期间有效。
    if unsafe { libc::renameatx_np(fd, from.as_ptr(), fd, to.as_ptr(), flags) } != 0 {
        let error = io::Error::last_os_error();
        return Err(if error.kind() == io::ErrorKind::AlreadyExists {
            AlreadyExists
        } else {
            error.into()
        });
    }
    check(&to, false)?;
    project::publish::sync(parent)?;
    Ok(())
}

#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
pub(super) fn move_one(
    _: &AuthorizedRoot,
    _: &Dir,
    _: &Plan,
    _: &Inspected,
    _: &str,
    _: &str,
) -> Result<()> {
    Err(ReadOnly)
}

pub(super) struct Lease {
    chain: Vec<(u64, u64)>,
    lock: std::fs::File,
}

impl Lease {
    pub fn acquire(access: &Access) -> Result<Self> {
        let parent = access.owner.private_parent(&access.root, true)?;
        let chain = parent.chain.clone();
        let lock = migration::lock(&parent.for_write()?)?;
        Ok(Self { chain, lock })
    }

    pub fn check(&self, access: &Access) -> Result<()> {
        let parent = access.owner.private_parent(&access.root, false)?;
        if parent.chain != self.chain {
            return Err(StorageChanged);
        }
        let (probe, meta) = safe_fs::open_file(&parent.for_write()?, "migration.lock".as_ref())
            .map_err(|_| StorageChanged)?;
        let held = cap_std::fs::File::from_std(self.lock.try_clone()?).metadata()?;
        if meta.nlink() != 1
            || meta.len() != 0
            || (meta.dev(), meta.ino()) != (held.dev(), held.ino())
            || !matches!(
                probe.into_std().try_lock(),
                Err(std::fs::TryLockError::WouldBlock)
            )
        {
            return Err(StorageChanged);
        }
        Ok(())
    }
}
