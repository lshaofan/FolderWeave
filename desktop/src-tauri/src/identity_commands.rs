use super::*;
use weave_app::first_save::{IdentityAction, IdentityPreview};

#[tauri::command]
pub async fn identity_preview(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
) -> DesktopResult<IdentityPreview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.identity_preview(&session, &cursor)).await
}

#[tauri::command]
pub async fn identity_apply(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    token: String,
    action: IdentityAction,
) -> DesktopResult<Page> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let change = host.change_for(&session, &cursor, "project", false)?;
    let page = blocking(move || host.identity_apply(&session, &cursor, &token, action)).await?;
    if action != IdentityAction::ReadOnly {
        notify(&window, change);
    }
    Ok(page)
}
