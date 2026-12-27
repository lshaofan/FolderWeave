use super::*;
use std::{
    ffi::{c_char, c_void, CStr},
    os::unix::ffi::OsStrExt,
    sync::mpsc,
};
unsafe extern "C" {
    fn FWLibraryDrop(owner: *mut c_void, buffer: *mut c_char, capacity: usize) -> i32;
}
pub fn pick(window: tauri::WebviewWindow) -> Result<Option<PathBuf>> {
    let owner = window.clone();
    let (tx, rx) = mpsc::channel();
    let failed = || fault("DROP_UNAVAILABLE");
    window
        .run_on_main_thread(move || {
            let result = owner.ns_window().map_err(|_| failed()).and_then(|ptr| {
                let mut buffer = [0u8; 4096];
                // SAFETY: 窗口由主线程持有，接收区只在同步调用期间填写给定容量的缓冲区。
                match unsafe { FWLibraryDrop(ptr, buffer.as_mut_ptr().cast(), buffer.len()) } {
                    0 => Ok(None),
                    1 => {
                        let name = CStr::from_bytes_until_nul(&buffer).map_err(|_| failed())?;
                        Ok(Some(PathBuf::from(std::ffi::OsStr::from_bytes(
                            name.to_bytes(),
                        ))))
                    }
                    _ => Err(failed()),
                }
            });
            let _ = tx.send(result);
        })
        .map_err(|_| failed())?;
    rx.recv().map_err(|_| failed())?
}
