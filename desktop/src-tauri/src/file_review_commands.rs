use super::*;
use weave_app::first_save::file_review::{Comparison, View};

#[tauri::command]
pub async fn file_review(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
) -> DesktopResult<View> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.file_review(&session, &cursor)).await
}

#[tauri::command]
pub async fn file_compare(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    revision: String,
    source: String,
    target: String,
) -> DesktopResult<Comparison> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.file_compare(&session, &cursor, &revision, &source, &target)).await
}

#[tauri::command]
pub async fn file_reconnect(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    revision: String,
    source: String,
    target: String,
) -> DesktopResult<()> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let change = host.change_for(&session, &cursor, "project", false)?;
    blocking(move || host.file_reconnect(&session, &cursor, &revision, &source, &target)).await?;
    notify(&window, change);
    Ok(())
}
