//! Windows 只需要知道“这棵树变过”。目录变化句柄不保存明细或文件名，
//! 无需依赖 ReadDirectoryChangesW 在明细缓冲区溢出时送达某一条事件。
use super::{CatalogError, Result};
use std::{
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr::null,
    sync::{mpsc, Arc},
    thread::{self, JoinHandle},
};
use windows_sys::Win32::{
    Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0},
    Storage::FileSystem::{
        FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
        FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_CREATION, FILE_NOTIFY_CHANGE_DIR_NAME,
        FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SECURITY,
        FILE_NOTIFY_CHANGE_SIZE,
    },
    System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE},
};

struct Notification(HANDLE);
impl Drop for Notification {
    fn drop(&mut self) {
        // SAFETY: 只有监听线程持有此有效变化句柄，且所有等待均已结束。
        unsafe {
            FindCloseChangeNotification(self.0);
        }
    }
}

pub(super) struct Subscription {
    stop: Arc<OwnedHandle>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        // SAFETY: 共享的手动复位事件在监听线程退出前一直有效。
        unsafe {
            SetEvent(self.stop.as_raw_handle());
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub(super) fn subscribe(
    path: &Path,
    changed: impl Fn(bool) + Send + 'static,
) -> Result<Subscription> {
    let name: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: 无名事件，不继承句柄。创建成功后由 OwnedHandle 唯一负责关闭。
    let event = unsafe { CreateEventW(null(), 1, 0, null()) };
    if event.is_null() {
        return Err(CatalogError::WatchFailed);
    }
    let stop = Arc::new(unsafe { OwnedHandle::from_raw_handle(event) });
    let worker_stop = stop.clone();
    let (ready, started) = mpsc::sync_channel(1);
    let worker = thread::Builder::new()
        .name("catalog-watch".into())
        .spawn(move || {
            let flags = FILE_NOTIFY_CHANGE_ATTRIBUTES
                | FILE_NOTIFY_CHANGE_CREATION
                | FILE_NOTIFY_CHANGE_DIR_NAME
                | FILE_NOTIFY_CHANGE_FILE_NAME
                | FILE_NOTIFY_CHANGE_LAST_WRITE
                | FILE_NOTIFY_CHANGE_SECURITY
                | FILE_NOTIFY_CHANGE_SIZE;
            // SAFETY: name 是整个调用期有效的 NUL 结尾宽字符串，来自已经授权的系统目录。
            let handle = unsafe { FindFirstChangeNotificationW(name.as_ptr(), 1, flags) };
            if handle == INVALID_HANDLE_VALUE {
                return;
            }
            let change = Notification(handle);
            let handles = [worker_stop.as_raw_handle(), change.0];
            if ready.send(()).is_err() {
                return;
            }
            loop {
                // SAFETY: 两个句柄均由本线程持有，在本次阻塞等待结束前不会释放。
                let result = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
                if result == WAIT_OBJECT_0 {
                    return;
                }
                // SAFETY: 只有变化句柄已就绪时才重新布防；等待或重新订阅失败必须使旧结果失效。
                let failed = result != WAIT_OBJECT_0 + 1
                    || unsafe { FindNextChangeNotification(change.0) } == 0;
                changed(failed);
                if failed {
                    return;
                }
            }
        })
        .map_err(|_| CatalogError::WatchFailed)?;
    let guard = Subscription {
        stop,
        worker: Some(worker),
    };
    started.recv().map_err(|_| CatalogError::WatchFailed)?;
    Ok(guard)
}
