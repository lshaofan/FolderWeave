use super::Dir;
use std::{
    mem::MaybeUninit,
    os::windows::io::AsRawHandle,
    ptr::{null, null_mut},
};
use uuid::Uuid;
use windows_sys::Win32::{
    Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{
        CreateFileW, GetFileInformationByHandle, GetFinalPathNameByHandleW,
        GetVolumeInformationByHandleW, BY_HANDLE_FILE_INFORMATION, FILE_ADD_FILE,
        FILE_ADD_SUBDIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_EXISTING, VOLUME_NAME_GUID,
    },
};

// WinNT.h 文件系统标志。目录只读属性和卷只读标志分别检查。
const FILE_READ_ONLY_VOLUME: u32 = 0x0008_0000;

pub(super) fn volume(dir: &Dir) -> Option<(Vec<u8>, bool)> {
    let handle = dir.as_raw_handle();
    // 仅本地挂载卷有卷 GUID。UNC 和映射网络盘均不能仅凭盘符获得写权。
    let mut path = vec![0u16; 32768];
    // SAFETY: 句柄借自有效的 dir，长度以 UTF-16 单元给出。
    let len = unsafe {
        GetFinalPathNameByHandleW(
            handle,
            path.as_mut_ptr(),
            path.len() as u32,
            VOLUME_NAME_GUID,
        )
    } as usize;
    if len == 0 || len >= path.len() {
        return None;
    }
    let prefix =
        String::from_utf16(path[..len].split_inclusive(|&u| u == b'}' as u16).next()?).ok()?;
    let uuid = Uuid::parse_str(prefix.strip_prefix(r"\\?\Volume{")?.strip_suffix('}')?).ok()?;
    if uuid.is_nil() {
        return None;
    }
    let mut flags = 0;
    let mut filesystem = [0u16; 32];
    // SAFETY: 文件系统名缓冲长度以 UTF-16 单元给出，未查询的可选输出传空指针。
    let ok = unsafe {
        GetVolumeInformationByHandleW(
            handle,
            null_mut(),
            0,
            null_mut(),
            null_mut(),
            &mut flags,
            filesystem.as_mut_ptr(),
            filesystem.len() as u32,
        )
    };
    let ntfs = filesystem.starts_with(&[b'N' as u16, b'T' as u16, b'F' as u16, b'S' as u16, 0]);
    if ok == 0 || !ntfs || flags & FILE_READ_ONLY_VOLUME != 0 {
        return Some((uuid.as_bytes().to_vec(), false));
    }
    // Windows 内核不允许 ReOpenFile 把 cap-std 持有的只读目录句柄提权为写权限（返回 ERROR_ACCESS_DENIED）。
    // 改用已由当前句柄解析出的卷 GUID 绝对路径按不跟随重解析点方式检查写权限，并立即核对同一物理文件号防 TOCTOU。
    let writable = unsafe {
        let check = CreateFileW(
            path.as_ptr(),
            FILE_ADD_FILE | FILE_ADD_SUBDIRECTORY,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            null_mut(),
        );
        if check == INVALID_HANDLE_VALUE {
            false
        } else {
            let mut orig_info = MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::zeroed();
            let mut check_info = MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::zeroed();
            let matched = GetFileInformationByHandle(handle, orig_info.as_mut_ptr()) != 0
                && GetFileInformationByHandle(check, check_info.as_mut_ptr()) != 0
                && {
                    let orig = orig_info.assume_init();
                    let next = check_info.assume_init();
                    orig.dwVolumeSerialNumber == next.dwVolumeSerialNumber
                        && orig.nFileIndexHigh == next.nFileIndexHigh
                        && orig.nFileIndexLow == next.nFileIndexLow
                        && (next.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) == 0
                };
            CloseHandle(check);
            matched
        }
    };
    Some((uuid.as_bytes().to_vec(), writable))
}

#[cfg(test)]
pub(super) fn diagnose_volume(dir: &Dir) -> String {
    let handle = dir.as_raw_handle();
    let mut path = vec![0u16; 32768];
    let len = unsafe {
        GetFinalPathNameByHandleW(
            handle,
            path.as_mut_ptr(),
            path.len() as u32,
            VOLUME_NAME_GUID,
        )
    } as usize;
    let path_str = if len > 0 && len < path.len() {
        String::from_utf16_lossy(&path[..len])
    } else {
        format!("<len={len} err={}>", std::io::Error::last_os_error())
    };
    let check = unsafe {
        CreateFileW(
            path.as_ptr(),
            FILE_ADD_FILE | FILE_ADD_SUBDIRECTORY,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            null_mut(),
        )
    };
    let open_err = std::io::Error::last_os_error();
    let opened = check != INVALID_HANDLE_VALUE;
    if opened {
        unsafe {
            CloseHandle(check);
        }
    }
    format!("path={path_str} opened={opened} open_err={open_err}")
}
