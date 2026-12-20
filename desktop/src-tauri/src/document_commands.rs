use super::*;
use weave_app::first_save::{
    rename::{History, Operation},
    versions::{Edit, View},
};

#[tauri::command]
pub async fn versions_read(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
) -> DesktopResult<View> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.versions_read(&session, &cursor)).await
}
#[tauri::command]
pub async fn versions_edit(
    window: WebviewWindow,
    session: String,
    cursor: String,
    edit: Edit,
) -> DesktopResult<()> {
    require_v1(edit.version)?;
    let host = authorized(&window)?;
    let change = host.change_for(&session, &cursor, "project", false)?;
    if blocking(move || host.versions_edit(&session, &cursor, edit)).await? {
        notify(&window, change);
    }
    Ok(())
}
#[tauri::command]
pub async fn rename_history(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
) -> DesktopResult<History> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.rename_history(&session, &cursor)).await
}
#[tauri::command]
pub async fn rename_preview(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    record_id: String,
    new_name: String,
) -> DesktopResult<session::RenamePreview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.rename_preview(&session, &cursor, &record_id, &new_name)).await
}
#[tauri::command]
pub async fn rename_undo_preview(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    operation_id: String,
) -> DesktopResult<session::RenamePreview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.rename_undo_preview(&session, &cursor, &operation_id)).await
}
#[tauri::command]
pub async fn rename_execute(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    token: String,
    confirmed: bool,
) -> DesktopResult<Operation> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let change = host.change_for(&session, &cursor, "project", false)?;
    let result =
        blocking(move || host.rename_execute(&session, &cursor, &token, confirmed)).await?;
    notify(&window, change);
    Ok(result)
}
