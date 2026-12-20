use super::Dir;
use std::{os::windows::io::AsRawHandle, ptr::null_mut};
use uuid::Uuid;
use windows_sys::Win32::{
    Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{
        GetFinalPathNameByHandleW, GetVolumeInformationByHandleW, ReOpenFile, FILE_ADD_FILE,
        FILE_ADD_SUBDIRECTORY, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, VOLUME_NAME_GUID,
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
    // SAFETY: 以新增文件和子目录权限重开同一目录，不写入内容。新句柄独立关闭。
    let writable = unsafe {
        let check = ReOpenFile(
            handle,
            FILE_ADD_FILE | FILE_ADD_SUBDIRECTORY,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            FILE_FLAG_BACKUP_SEMANTICS,
        );
        check != INVALID_HANDLE_VALUE && CloseHandle(check) != 0
    };
    Some((uuid.as_bytes().to_vec(), writable))
}
