//! 双击与系统面板共用同一个打开流程。应用启动和 WebView 就绪顺序不固定。
use super::*;
use session::space::{RootSelection, SpaceView};
use std::{collections::VecDeque, path::PathBuf, sync::Mutex};

#[derive(Default)]
pub struct Pending(Mutex<VecDeque<PathBuf>>);

impl Pending {
    fn push(&self, path: PathBuf) -> bool {
        if !path.is_absolute()
            || !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("fwspace"))
        {
            return false;
        }
        let Ok(mut q) = self.0.lock() else {
            return false;
        };
        if q.len() >= 16 || q.contains(&path) {
            return false;
        }
        q.push_back(path);
        true
    }
}
pub fn enqueue(app: &tauri::AppHandle, path: PathBuf) {
    if app.state::<Pending>().push(path) {
        if let Some(view) = app.get_webview_window("main") {
            let _ = view.unminimize();
            let _ = view.set_focus();
            let _ = view.eval("window.dispatchEvent(new Event('folderweave-open'))");
        }
    }
}

#[tauri::command]
pub async fn space_file_pending(
    window: WebviewWindow,
    session: String,
) -> DesktopResult<Option<SpaceView>> {
    if window.label() != "main" {
        return Ok(None);
    }
    let host = authorized(&window)?;
    let path = {
        let state = window.state::<Pending>();
        let mut q = state.0.lock().map_err(|_| WorkspaceError::StorageError)?;
        if q.is_empty() {
            return Ok(None);
        }
        let ticket = host.begin(&session)?;
        (ticket, q.pop_front())
    };
    blocking(move || host.open_space(&session, path.0, path.1.as_deref())).await
}

enum Dialog {
    Open,
    Save(Vec<RootSelection>),
    Reconnect(String, String),
}
async fn choose(window: WebviewWindow, s: String, op: Dialog) -> DesktopResult<Option<SpaceView>> {
    let host = authorized(&window)?;
    let ticket = host.begin(&s)?;
    let dialog = rfd::AsyncFileDialog::new().set_parent(&window);
    let selected = match op {
        Dialog::Reconnect(..) => dialog.pick_folder().await,
        Dialog::Open => {
            dialog
                .add_filter("FolderWeave", &["fwspace"])
                .pick_file()
                .await
        }
        Dialog::Save(_) => {
            dialog
                .add_filter("FolderWeave", &["fwspace"])
                .set_file_name("Workspace.fwspace")
                .save_file()
                .await
        }
    };
    blocking(move || {
        let path = selected.as_ref().map(|f| f.path());
        match op {
            Dialog::Open => host.open_space(&s, ticket, path),
            Dialog::Save(roots) => host.save_space(&s, ticket, path, roots),
            Dialog::Reconnect(doc, root) => host.reconnect_space(&s, ticket, path, &doc, &root),
        }
    })
    .await
}
#[tauri::command]
pub async fn space_file_open(
    window: WebviewWindow,
    session: String,
) -> DesktopResult<Option<SpaceView>> {
    choose(window, session, Dialog::Open).await
}
#[tauri::command]
pub async fn space_file_save(
    window: WebviewWindow,
    session: String,
    roots: Vec<RootSelection>,
) -> DesktopResult<Option<SpaceView>> {
    choose(window, session, Dialog::Save(roots)).await
}
#[tauri::command]
pub async fn space_file_reconnect(
    window: WebviewWindow,
    session: String,
    document_id: String,
    root_id: String,
) -> DesktopResult<Option<SpaceView>> {
    choose(window, session, Dialog::Reconnect(document_id, root_id)).await
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shell_only_accepts_absolute_workspace_files_and_coalesces_duplicates() {
        let q = Pending::default();
        let tmp = tempfile::tempdir().unwrap();
        assert!(!q.push("other.fwspace".into()));
        assert!(!q.push(tmp.path().join("test.fwspace.exe")));
        assert!(q.push(tmp.path().join("绘图.FWSPACE")));
        assert!(!q.push(tmp.path().join("绘图.FWSPACE")));
    }
}
