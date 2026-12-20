use super::*;
use session::catalog::Panel;
use weave_app::{
    browser::catalog::CatalogView,
    metadata::{MetadataEdit, Scope},
};

#[tauri::command]
pub async fn catalog_read(
    window: WebviewWindow,
    session: String,
    cursor: String,
    known: Option<String>,
) -> DesktopResult<Option<CatalogView>> {
    let host = authorized(&window)?;
    // 只通知所属窗口重新核对，不向 WebView 发送系统路径或文件名。
    let label = window.label().to_owned();
    let app = window.app_handle().clone();
    let emit = task_commands::task_progress(&window);
    blocking(move || {
        host.watch_task_progress(&session, &cursor, emit)?;
        host.observe_catalog(&session, &cursor, known.as_deref(), move || {
            if let Some(view) = app.get_webview_window(&label) {
                let _ = view.eval("window.dispatchEvent(new Event('folderweave-catalog'))");
            }
        })
    })
    .await
}
#[tauri::command]
pub async fn catalog_cancel(
    window: WebviewWindow,
    session: String,
    cursor: String,
) -> DesktopResult<()> {
    let host = authorized(&window)?;
    blocking(move || host.cancel_catalog(&session, &cursor)).await
}
#[tauri::command]
pub async fn metadata_current(
    window: WebviewWindow,
    session: String,
    cursor: String,
    scope: Scope,
) -> DesktopResult<Panel> {
    let host = authorized(&window)?;
    blocking(move || host.metadata(&session, &cursor, scope)).await
}
#[tauri::command]
pub async fn metadata_apply(
    window: WebviewWindow,
    session: String,
    cursor: String,
    catalog_revision: String,
    edit: MetadataEdit,
) -> DesktopResult<Panel> {
    let host = authorized(&window)?;
    let change = host.change_for(
        &session,
        &cursor,
        if edit.scope == Scope::Project {
            "project"
        } else {
            "metadata"
        },
        edit.scope == Scope::Space,
    )?;
    let saved =
        blocking(move || host.apply_metadata(&session, &cursor, &catalog_revision, edit)).await?;
    notify(&window, change);
    Ok(saved)
}

#[tauri::command]
pub async fn overview_thumbnail(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    record_id: String,
    revision: String,
) -> DesktopResult<Option<String>> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.thumbnail(&session, &cursor, &record_id, &revision)).await
}
