use super::*;

#[cfg(test)]
thread_local! {
    pub(crate) static LIMIT: std::cell::Cell<u64> = const { std::cell::Cell::new(u64::MAX) };
}

pub(crate) fn available(dir: &Dir) -> Result<u64> {
    let bytes = disk_space(dir)?;
    #[cfg(test)]
    let bytes = bytes.min(LIMIT.get());
    Ok(bytes.min((1u64 << 53) - 1))
}

#[cfg(unix)]
fn disk_space(dir: &Dir) -> Result<u64> {
    use std::{mem::MaybeUninit, os::fd::AsRawFd};
    let mut data = MaybeUninit::uninit();
    // SAFETY: 目录句柄由调用方持有，系统调用成功后才读取输出。
    let data = unsafe {
        if libc::fstatvfs(dir.as_raw_fd(), data.as_mut_ptr()) != 0 {
            return Err(io::Error::last_os_error().into());
        }
        data.assume_init()
    };
    #[allow(clippy::unnecessary_cast)]
    Ok((data.f_bavail as u64).saturating_mul(data.f_frsize as u64))
}

#[cfg(windows)]
fn disk_space(dir: &Dir) -> Result<u64> {
    use std::{os::windows::io::AsRawHandle, ptr::null_mut};
    use windows_sys::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetFinalPathNameByHandleW, VOLUME_NAME_GUID,
    };
    let mut path = vec![0u16; 32768];
    let mut bytes = 0;
    // SAFETY: 只用已授权句柄解析出的本机目录查询空间，检查缓冲长度和终止符。
    let len = unsafe {
        GetFinalPathNameByHandleW(
            dir.as_raw_handle(),
            path.as_mut_ptr(),
            path.len() as u32,
            VOLUME_NAME_GUID,
        )
    } as usize;
    if len == 0
        || len >= path.len()
        || path[len] != 0
        || unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut bytes, null_mut(), null_mut()) } == 0
    {
        return Err(ProjectError::StorageError);
    }
    Ok(bytes)
}
