use super::*;
use weave_app::overview::{Overview, OverviewAction, OverviewEdit};

#[tauri::command]
pub async fn overview_current(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
) -> DesktopResult<Overview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.overview_current(&session, &cursor)).await
}

#[tauri::command]
pub async fn overview_update(
    window: WebviewWindow,
    session: String,
    cursor: String,
    edit: OverviewEdit,
) -> DesktopResult<Overview> {
    let host = authorized(&window)?;
    let change = host.change_for(
        &session,
        &cursor,
        "overview",
        matches!(edit.action, OverviewAction::Default { .. }),
    )?;
    let result = blocking(move || host.overview_update(&session, &cursor, edit)).await?;
    notify(&window, change);
    Ok(result)
}

#[tauri::command]
pub async fn overview_create(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    revision: String,
    name: String,
    generation: Option<String>,
) -> DesktopResult<Overview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let change = host.change_for(&session, &cursor, "project", false)?;
    let result = blocking(move || {
        host.overview_create(&session, &cursor, &revision, &name, generation.as_deref())
    })
    .await?;
    notify(&window, change);
    Ok(result)
}
