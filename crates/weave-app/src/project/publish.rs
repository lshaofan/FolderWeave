use super::{Dir, ProjectError, ProjectError::*, DATABASE, MANIFEST};
use cap_fs_ext::{FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
use cap_std::fs::{DirBuilder, Metadata, OpenOptions};
use std::io::{self, Write};
use uuid::Uuid;

pub(super) fn install(
    parent: &Dir,
    name: &str,
    manifest: &[u8],
    db: &[u8],
    recheck: impl FnOnce() -> Result<(), ProjectError>,
) -> Result<(), ProjectError> {
    // 私有父目录只按物理位置隔离，中断时必须保留首存时的完整根身份。
    let prefix = if name == ".folderweave" {
        ".folderweave-init-".to_owned()
    } else {
        format!(".folderweave-init-{name}-")
    };
    stage_and_publish(parent, name, manifest, db, &prefix, |_| recheck())
}

pub(crate) fn stage_and_publish(
    parent: &Dir,
    name: &str,
    manifest: &[u8],
    db: &[u8],
    prefix: &str,
    recheck: impl FnOnce(&Dir) -> Result<(), ProjectError>,
) -> Result<(), ProjectError> {
    let staging = format!("{prefix}{}", Uuid::new_v4());
    let builder = DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        use cap_std::fs::DirBuilderExt;
        let mut builder = builder;
        builder.mode(0o700);
        builder
    };
    parent.create_dir_with(&staging, &builder)?;
    let dir = open_stage(parent, &staging)?;
    let stage = Stage {
        parent,
        staging,
        dir,
    };
    let mut files = Vec::with_capacity(2);
    let result = (|| {
        for (path, contents) in [(MANIFEST, manifest), (DATABASE, db)] {
            let mut options = OpenOptions::new();
            options
                .create_new(true)
                .write(true)
                .follow(FollowSymlinks::No);
            let mut file = stage.dir.open_with(path, &options)?;
            files.push(Part {
                path,
                contents,
                identity: file.metadata()?,
            });
            file.write_all(contents)?;
            file.sync_all()?;
        }
        #[cfg(unix)]
        stage.dir.try_clone()?.into_std_file().sync_all()?;
        recheck(&stage.dir)?;
        if !stage.at_original_location()
            || !stage.has_only(&files)?
            || !stage.at_original_location()
        {
            return Err(StorageChanged);
        }
        rename_exclusive(&stage, name).map_err(|err| match err.kind() {
            io::ErrorKind::AlreadyExists => AlreadyExists,
            _ => err.into(),
        })
    })();
    if result.is_err() {
        stage.discard(&files);
    }
    result
}

struct Part<'a> {
    path: &'static str,
    contents: &'a [u8],
    identity: Metadata,
}

fn same_file(a: &Metadata, b: &Metadata) -> bool {
    a.dev() == b.dev() && a.ino() == b.ino()
}

impl Part<'_> {
    fn matches(&self, dir: &Dir) -> bool {
        crate::safe_fs::read_with_metadata(dir, self.path.as_ref(), self.contents.len()).is_ok_and(
            |(bytes, current)| {
                same_file(&self.identity, &current)
                    && current.nlink() == 1
                    && bytes == self.contents
            },
        )
    }
}

struct Stage<'a> {
    parent: &'a Dir,
    staging: String,
    dir: Dir,
}

impl Stage<'_> {
    fn at_original_location(&self) -> bool {
        let original = self.dir.dir_metadata();
        let current = self.parent.symlink_metadata(&self.staging);
        matches!((original, current), (Ok(a), Ok(b)) if b.is_dir() && same_file(&a, &b))
    }

    fn has_only(&self, files: &[Part<'_>]) -> io::Result<bool> {
        for entry in self.dir.entries()? {
            let name = entry?.file_name();
            if !files.iter().any(|part| name == part.path) {
                return Ok(false);
            }
        }
        Ok(files.iter().all(|part| part.matches(&self.dir)))
    }

    // 不递归清理。来源或内容存疑时保留现场，旧暂存目录不会被当作项目。
    fn discard(self, files: &[Part<'_>]) {
        if !self.at_original_location() {
            return;
        }
        for part in files {
            if part.matches(&self.dir) {
                let _ = self.dir.remove_file(part.path);
            }
        }
        if self.at_original_location() {
            drop(self.dir);
            let _ = self.parent.remove_dir(self.staging);
        }
    }
}

#[cfg(not(windows))]
fn open_stage(parent: &Dir, staging: &str) -> io::Result<Dir> {
    crate::safe_fs::open_dir(parent, staging.as_ref())
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn rename_exclusive(stage: &Stage, name: &str) -> io::Result<()> {
    use std::{ffi::CString, os::fd::AsRawFd};
    let fd = stage.parent.as_raw_fd();
    let from = CString::new(stage.staging.as_str())?;
    let to = CString::new(name)?;
    // 两个名称均为单组件，目录描述符和 C 字符串在调用期间有效。
    let result = unsafe {
        #[cfg(target_os = "macos")]
        {
            libc::renameatx_np(fd, from.as_ptr(), fd, to.as_ptr(), libc::RENAME_EXCL)
        }
        #[cfg(target_os = "linux")]
        {
            libc::renameat2(fd, from.as_ptr(), fd, to.as_ptr(), libc::RENAME_NOREPLACE)
        }
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(windows)]
fn open_stage(parent: &Dir, staging: &str) -> io::Result<Dir> {
    use cap_fs_ext::{OpenOptionsExt, OsMetadataExt};
    use windows_sys::Win32::{
        Foundation::GENERIC_READ,
        Storage::FileSystem::{
            DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_READ,
            FILE_SHARE_WRITE,
        },
    };
    // 用同一个不共享删除权的句柄写入并发布，防止目录在两步间被改名。
    let mut options = OpenOptions::new();
    options
        .read(true)
        .access_mode(GENERIC_READ | DELETE)
        .follow(FollowSymlinks::No)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
    let file = parent.open_with(staging, &options)?;
    let metadata = file.metadata()?;
    if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Dir::from_std_file(file.into_std()))
}

#[cfg(windows)]
fn rename_exclusive(stage: &Stage, name: &str) -> io::Result<()> {
    use std::{mem, os::windows::io::AsRawHandle};
    use windows_sys::{
        Wdk::Storage::FileSystem::{FileRenameInformation, NtSetInformationFile},
        Win32::{
            Foundation::{RtlNtStatusToDosError, HANDLE},
            System::IO::IO_STATUS_BLOCK,
        },
    };
    // FILE_RENAME_INFORMATION 尾部为变长 UTF-16 数组。上层限定 ASCII 名最长 64 字符。
    #[repr(C)]
    struct Rename {
        replace: u32,
        root: HANDLE,
        length: u32,
        name: [u16; 64],
    }
    let mut info = Rename {
        replace: 0,
        root: stage.parent.as_raw_handle(),
        length: (2 * name.len()) as u32,
        name: [0; 64],
    };
    for (dest, unit) in info.name.iter_mut().zip(name.encode_utf16()) {
        *dest = unit;
    }
    let mut result = IO_STATUS_BLOCK::default();
    // 两个目录保持打开，输入和输出在同步调用期间有效。禁止替换目标。
    let status = unsafe {
        NtSetInformationFile(
            stage.dir.as_raw_handle(),
            &mut result,
            (&mut info as *mut Rename).cast(),
            mem::size_of::<Rename>() as u32,
            FileRenameInformation,
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(
            unsafe { RtlNtStatusToDosError(status) } as i32,
        ))
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn rename_exclusive(_: &Stage, _: &str) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

// 保留原库，不删除内容。仅允许已核对身份的单级目录排他改名。
pub(crate) fn retain(
    parent: &Dir,
    name: &str,
    expected: &super::image::Image,
) -> Result<(), ProjectError> {
    let stage = Stage {
        parent,
        staging: name.into(),
        dir: open_stage(parent, name)?,
    };
    if !stage.at_original_location()
        || &super::image::Image::read(&stage.dir)? != expected
        || !stage.at_original_location()
    {
        return Err(StorageChanged);
    }
    let recovery = format!(".folderweave-recovery-{}", Uuid::new_v4());
    rename_exclusive(&stage, &recovery)?;
    let retained = Stage {
        staging: recovery,
        ..stage
    };
    if !retained.at_original_location() || &super::image::Image::read(&retained.dir)? != expected {
        return Err(StorageChanged);
    }
    sync(parent)?;
    Ok(())
}

pub(crate) fn sync(_dir: &Dir) -> Result<(), ProjectError> {
    #[cfg(unix)]
    _dir.try_clone()?.into_std_file().sync_all()?;
    Ok(())
}

// 组织编辑只替换经授权的管理库。临时文件放在同卷的管理目录旁，
// 中断遗留项不会成为有效项目，也不会影响下一次识别或迁移。
pub(crate) fn replace_database(
    parent: &Dir,
    name: &str,
    expected: &super::image::Image,
    bytes: &[u8],
    recheck: impl FnOnce() -> Result<(), ProjectError>,
) -> Result<(), ProjectError> {
    let dir = crate::safe_fs::open_dir(parent, name.as_ref())?;
    if &super::image::Image::read(&dir)? != expected {
        return Err(StorageChanged);
    }
    let stage = format!(".folderweave-recovery-{}", Uuid::new_v4());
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
    let mut file = parent.open_with(&stage, &options)?;
    let identity = file.metadata()?;
    let verified = || {
        crate::safe_fs::read_with_metadata(parent, stage.as_ref(), bytes.len()).is_ok_and(
            |(content, meta)| same_file(&identity, &meta) && meta.nlink() == 1 && content == bytes,
        )
    };
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        recheck()?;
        if super::image::Image::at(parent, name)?.as_ref() != Some(expected) || !verified() {
            return Err(StorageChanged);
        }
        parent.rename(&stage, &dir, DATABASE)?;
        sync(&dir)?;
        sync(parent)
    })();
    if result.is_err() && verified() {
        let _ = parent.remove_file(stage);
    }
    result
}
