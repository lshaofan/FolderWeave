use super::*;
use std::sync::Arc;
use weave_app::search::{Edit, SearchView};

#[tauri::command]
pub async fn search_read(
    window: WebviewWindow,
    version: u32,
    session: String,
    request_id: String,
    query: String,
    settings_only: Option<bool>,
) -> DesktopResult<SearchView> {
    require_v1(version)?;
    let host = authorized(&window)?;
    if settings_only == Some(true) {
        return blocking(move || host.search_settings(&session)).await;
    }
    let task = host.begin_search(&session, &request_id)?;
    let label = window.label().to_owned();
    let app = window.app_handle().clone();
    blocking(move || {
        task.run(
            &query,
            Some(Arc::new(move || {
                if let Some(window) = app.get_webview_window(&label) {
                    let _ = window.eval("window.dispatchEvent(new Event('folderweave-search'))");
                }
            })),
        )
    })
    .await
}

#[tauri::command]
pub async fn search_control(
    window: WebviewWindow,
    version: u32,
    session: String,
    edit: Edit,
) -> DesktopResult<()> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let shared = matches!(edit, Edit::Workspace { .. });
    blocking(move || host.search_control(&session, edit)).await?;
    if shared {
        for other in window.webview_windows().into_values() {
            if other.label() != window.label() {
                let _ = other.eval("window.dispatchEvent(new Event('folderweave-search'))");
            }
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn search_cancel(
    window: WebviewWindow,
    version: u32,
    session: String,
    request_id: String,
) -> DesktopResult<()> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.search_cancel(&session, &request_id)).await
}
