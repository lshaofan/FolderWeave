//! Git 与项目元数据共用的相对目录读取边界。
use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::fs::{Dir, Metadata, OpenOptions};
use std::{
    ffi::OsStr,
    io::{self, Read},
    path::Path,
};

// nofollow 只约束最后一段，因此多级路径必须逐段开目录。
fn child_metadata(dir: &Dir, name: &OsStr) -> io::Result<Metadata> {
    if Path::new(name).file_name() != Some(name) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    #[cfg(windows)]
    if name.as_encoded_bytes().contains(&b':') {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let metadata = dir.symlink_metadata(name)?;
    #[cfg(windows)]
    {
        use cap_fs_ext::OsMetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    if metadata.is_symlink() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(metadata)
}

pub(crate) fn open_dir(dir: &Dir, name: &OsStr) -> io::Result<Dir> {
    if !child_metadata(dir, name)?.is_dir() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    dir.open_dir_nofollow(name)
}

pub(crate) fn file_metadata(dir: &Dir, name: &OsStr) -> io::Result<Metadata> {
    let metadata = child_metadata(dir, name)?;
    if !metadata.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(metadata)
}

pub(crate) fn open_file(dir: &Dir, name: &OsStr) -> io::Result<(cap_std::fs::File, Metadata)> {
    let metadata = child_metadata(dir, name)?;
    if !metadata.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_fs_ext::OpenOptionsExt;
        // 检查与打开之间即使被换成管道，也不能挂起浏览线程。
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY);
    }
    let file = dir.open_with(name, &options)?;
    let opened = file.metadata()?;
    if !opened.is_file() || opened.len() != metadata.len() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok((file, opened))
}

pub(crate) fn read_file(dir: &Dir, name: &OsStr, limit: usize) -> io::Result<Vec<u8>> {
    read_with_metadata(dir, name, limit).map(|(bytes, _)| bytes)
}

pub(crate) fn read_with_metadata(
    dir: &Dir,
    name: &OsStr,
    limit: usize,
) -> io::Result<(Vec<u8>, Metadata)> {
    let (file, metadata) = open_file(dir, name)?;
    let size = metadata.len();
    if size > limit as u64 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = Vec::new();
    file.take(size.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != size {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok((bytes, metadata))
}
