use super::*;
use session::{CopyTargetReply, UpgradeApplyReply, WirePreviewPrefs};
use weave_app::{preview_prefs::CopyKind, upgrade::UpgradePlan};
use weave_preview::{cache::CacheStatusView, components::ComponentListView};

#[tauri::command]
pub async fn preview_prefs_read(
    window: WebviewWindow,
    version: u32,
    session: String,
) -> DesktopResult<WirePreviewPrefs> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.preview_prefs_read(&session)).await
}

#[tauri::command]
pub async fn preview_prefs_save(
    window: WebviewWindow,
    session: String,
    prefs: WirePreviewPrefs,
) -> DesktopResult<WirePreviewPrefs> {
    require_v1(prefs.version)?;
    let host = authorized(&window)?;
    blocking(move || host.preview_prefs_save(&session, prefs)).await
}

#[tauri::command]
pub async fn preview_components_list(
    window: WebviewWindow,
    version: u32,
    session: String,
) -> DesktopResult<ComponentListView> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.preview_components_list(&session)).await
}

#[tauri::command]
pub async fn preview_cache_status(
    window: WebviewWindow,
    version: u32,
    session: String,
) -> DesktopResult<CacheStatusView> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.preview_cache_status(&session)).await
}

#[tauri::command]
pub async fn preview_cache_clear(
    window: WebviewWindow,
    version: u32,
    session: String,
) -> DesktopResult<CacheStatusView> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.preview_cache_clear(&session)).await
}

#[tauri::command]
pub async fn preview_copy_target(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    record_id: String,
    kind: CopyKind,
) -> DesktopResult<CopyTargetReply> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.preview_copy_target(&session, &cursor, &record_id, kind)).await
}

#[tauri::command]
pub async fn upgrade_plan(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
) -> DesktopResult<UpgradePlan> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.upgrade_plan(&session, &cursor)).await
}

#[tauri::command]
pub async fn upgrade_apply(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    expected_version: u32,
) -> DesktopResult<UpgradeApplyReply> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let change = host.change_for(&session, &cursor, "project", false)?;
    let result = blocking(move || host.upgrade_apply(&session, &cursor, expected_version)).await?;
    notify(&window, change);
    Ok(result)
}
