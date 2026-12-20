use super::*;
use std::sync::Arc;
use weave_app::inbox::{Edit, Sources, View};

#[tauri::command]
pub async fn inbox_current(
    window: WebviewWindow,
    version: u32,
    session: String,
) -> DesktopResult<View> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.inbox_current(&session)).await
}

#[tauri::command]
pub async fn inbox_sources(
    window: WebviewWindow,
    version: u32,
    session: String,
    tab_id: String,
    name: String,
    kind: String,
) -> DesktopResult<Sources> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.inbox_sources(&session, &tab_id, &name, &kind)).await
}

fn changed(app: &tauri::AppHandle, exclude: Option<&str>) {
    for view in app.webview_windows().into_values() {
        if Some(view.label()) != exclude {
            let _ = view.eval("window.dispatchEvent(new Event('folderweave-inbox'))");
        }
    }
}

#[tauri::command]
pub async fn inbox_apply(
    window: WebviewWindow,
    version: u32,
    session: String,
    revision: String,
    edit: Edit,
) -> DesktopResult<View> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let change = match &edit {
        Edit::Reference { cursor, .. } => {
            Some(host.change_for(&session, cursor, "project", false)?)
        }
        _ => None,
    };
    let app = window.app_handle().clone();
    let saved = blocking(move || {
        host.inbox_apply(
            &session,
            &revision,
            edit,
            Arc::new(move || {
                // 监听器在会话锁下只派发无路径刷新请求，窗口调用在锁外执行。
                let app = app.clone();
                tauri::async_runtime::spawn(async move { changed(&app, None) });
            }),
        )
    })
    .await?;
    if let Some(change) = change {
        notify(&window, change);
    }
    changed(window.app_handle(), Some(window.label()));
    Ok(saved)
}
