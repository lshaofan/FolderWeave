use super::*;
use weave_app::smart::{Edit, View};

#[tauri::command]
pub async fn smart_current(
    window: WebviewWindow,
    version: u32,
    session: String,
) -> DesktopResult<View> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.smart_current(&session)).await
}

#[tauri::command]
pub async fn smart_apply(
    window: WebviewWindow,
    version: u32,
    session: String,
    edit: Edit,
) -> DesktopResult<View> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let saved = blocking(move || host.smart_apply(&session, edit)).await?;
    for other in window.webview_windows().into_values() {
        if other.label() != window.label() {
            let _ = other.eval("window.dispatchEvent(new Event('folderweave-smart'))");
        }
    }
    Ok(saved)
}
