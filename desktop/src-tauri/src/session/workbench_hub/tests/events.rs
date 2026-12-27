//! 只同步测试夹具在扫描前主动产生的文件事件，不重试被测调用。
use std::{fs, path::Path};
#[cfg(target_os = "macos")]
use weave_app::browser::catalog::test_fs_events as native;

pub(crate) fn new_file(path: impl AsRef<Path>, bytes: impl AsRef<[u8]>) {
    let path = path.as_ref();
    let edit = || fs::write(path, bytes).unwrap();
    #[cfg(target_os = "macos")]
    native::after_create_write(path, edit);
    #[cfg(not(target_os = "macos"))]
    edit();
}

pub(crate) fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) {
    let from = from.as_ref();
    let edit = || fs::rename(from, to).unwrap();
    #[cfg(target_os = "macos")]
    native::after_rename(from, edit);
    #[cfg(not(target_os = "macos"))]
    edit();
}

pub(crate) fn remove_file(path: impl AsRef<Path>) {
    let path = path.as_ref();
    let edit = || fs::remove_file(path).unwrap();
    #[cfg(target_os = "macos")]
    native::after_remove(path, edit);
    #[cfg(not(target_os = "macos"))]
    edit();
}

pub(crate) fn create(path: impl AsRef<Path>, make: impl FnOnce(&Path)) {
    let path = path.as_ref();
    #[cfg(target_os = "macos")]
    native::after_create(path, || make(path));
    #[cfg(not(target_os = "macos"))]
    make(path);
}
