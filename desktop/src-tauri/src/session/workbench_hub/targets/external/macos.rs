//! 只把最后一次核验和 AppKit 发起操作送到主线程。选择面板及系统回执均不占用会话锁。
use super::*;
use std::ffi::{c_char, c_void, CString};
use std::sync::mpsc;
use std::time::Duration;

unsafe extern "C" {
    fn FWChooseApplication(
        window: *mut c_void,
        path: *const c_char,
        rememberable: bool,
        output: *mut c_char,
        size: usize,
        remember: *mut bool,
    ) -> i32;
    fn FWDeliver(
        window: *mut c_void,
        action: i32,
        path: *const c_char,
        payload: *const c_char,
        context: *mut c_void,
        done: extern "C" fn(*mut c_void, i32),
    ) -> i32;
}

fn failed() -> Error {
    error("EXTERNAL_FAILED")
}
fn status(value: i32) -> Result<()> {
    match value {
        0 => Ok(()),
        2 => Err(error("EXTERNAL_CANCELLED")),
        3 => Err(error("APP_UNAVAILABLE")),
        _ => Err(failed()),
    }
}
extern "C" fn completed(ctx: *mut c_void, value: i32) {
    // SAFETY: FWDeliver 仅在异步接收后回调一次；同步返回则由调用方完成并回收同一发送端。
    let tx = unsafe { Box::from_raw(ctx.cast::<mpsc::Sender<i32>>()) };
    let _ = tx.send(value);
}
fn on_main<T: Send + 'static>(
    window: &tauri::WebviewWindow,
    op: impl FnOnce(*mut c_void) -> Result<T> + Send + 'static,
) -> Result<T> {
    let w = window.clone();
    let (tx, rx) = mpsc::channel();
    window
        .run_on_main_thread(move || {
            let result = w.ns_window().map_err(|_| failed()).and_then(op);
            let _ = tx.send(result);
        })
        .map_err(|_| failed())?;
    rx.recv().map_err(|_| failed())?
}

pub(super) fn deliver(
    host: &Desktop,
    window: &tauri::WebviewWindow,
    s: &str,
    request: Request,
) -> Result<HubTarget> {
    let path = CString::new(request.path.as_os_str().as_encoded_bytes()).map_err(|_| failed())?;
    let ext = extension(&request.path);
    let mut selected = request.preference.clone();
    let mut remember = false;
    let mut request = request;
    if request.action == Action::OpenWith {
        let file = path.clone();
        let h = host.clone();
        let session = s.to_owned();
        let r = request;
        let (proof, save, checked) = on_main(window, move |owner| {
            drop(r.check(&h, &session)?);
            let mut proof = [0u8; 513];
            let mut save = false;
            // SAFETY: AppKit 仅在当前主线程使用窗口指针与缓冲区，不保留任何借用。
            status(unsafe {
                FWChooseApplication(
                    owner,
                    file.as_ptr(),
                    r.target.kind == TargetKind::File,
                    proof.as_mut_ptr().cast(),
                    proof.len(),
                    &mut save,
                )
            })?;
            let bytes = std::ffi::CStr::from_bytes_until_nul(&proof).map_err(|_| failed())?;
            Ok((bytes.to_str().map_err(|_| failed())?.to_owned(), save, r))
        })?;
        request = checked;
        selected = Some(proof);
        remember = save;
    }
    let action = match request.action {
        Action::CopyPath | Action::CopyName | Action::CopyRelativePath => 1,
        Action::CopyFile => 2,
        Action::DragOut => 3,
        Action::Open | Action::OpenWith | Action::OpenPreferred => 4,
        _ => return Err(error("INVALID_INPUT")),
    };
    let payload = request
        .text
        .as_ref()
        .or(selected.as_ref())
        .map(|v| CString::new(v.as_bytes()))
        .transpose()
        .map_err(|_| failed())?;
    let h = host.clone();
    let session = s.to_owned();
    let r = request;
    let (rx, request) = on_main(window, move |owner| {
        let _guard = r.check(&h, &session)?;
        let (tx, rx) = mpsc::channel::<i32>();
        let ctx = Box::into_raw(Box::new(tx)).cast::<c_void>();
        let bytes = payload.as_ref().map_or(std::ptr::null(), |v| v.as_ptr());
        // SAFETY: 只传宿主生成的本地路径和已核实的选项。外部异步任务仅保留一次性回调与 ctx。
        let code = unsafe { FWDeliver(owner, action, path.as_ptr(), bytes, ctx, completed) };
        if code != -1 {
            completed(ctx, code);
        }
        Ok((rx, r))
    })?;
    status(
        rx.recv_timeout(Duration::from_secs(120))
            .map_err(|_| failed())?,
    )?;
    let mut inner = request.check(host, s)?;
    if remember {
        let proof = selected.ok_or_else(failed)?;
        let (app, _) = proof.split_once(':').ok_or_else(failed)?;
        inner.store()?.remember_handler(s, &ext, app, &proof)?;
    }
    drop(inner);
    Ok(request.target)
}

pub(super) fn copy_preview_path(text: &str) -> Result<()> {
    unsafe extern "C" {
        fn FWCopyPreviewPath(text: *const c_char) -> i32;
    }
    let text = CString::new(text).map_err(|_| failed())?;
    // SAFETY: 仅传本次已复核的文本；同步复制结束后才释放 CString。
    status(unsafe { FWCopyPreviewPath(text.as_ptr()) })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancellation_and_missing_handler_are_not_dispatched_again() {
        for (number, code) in [
            (1, "EXTERNAL_FAILED"),
            (2, "EXTERNAL_CANCELLED"),
            (3, "APP_UNAVAILABLE"),
        ] {
            assert!(matches!(status(number),Err(Error::Query{code:actual}) if actual==code));
        }
        assert!(status(0).is_ok());
    }
}
