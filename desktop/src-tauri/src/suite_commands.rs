use super::*;
use session::suite_prefs::{WireDeliveryState, WireDiagnosticPreview, WirePlatformPrefs};

#[tauri::command]
pub async fn platform_prefs_read(
    window: WebviewWindow,
    version: u32,
    session: String,
) -> DesktopResult<WirePlatformPrefs> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.platform_prefs_read(&session)).await
}

#[tauri::command]
pub async fn platform_prefs_save(
    window: WebviewWindow,
    version: u32,
    session: String,
    prefs: WirePlatformPrefs,
) -> DesktopResult<WirePlatformPrefs> {
    require_v1(version)?;
    require_v1(prefs.version)?;
    let host = authorized(&window)?;
    blocking(move || host.platform_prefs_save(&session, prefs)).await
}

#[tauri::command]
pub async fn platform_appearance_patch(
    window: WebviewWindow,
    version: u32,
    session: String,
    patch: serde_json::Value,
) -> DesktopResult<WirePlatformPrefs> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.platform_appearance_patch(&session, patch)).await
}

#[tauri::command]
pub async fn diagnostics_preview_generate(
    window: WebviewWindow,
    version: u32,
    session: String,
    sample_note: Option<String>,
) -> DesktopResult<WireDiagnosticPreview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.diagnostics_preview_generate(&session, sample_note.as_deref())).await
}

#[tauri::command]
pub async fn delivery_state_read(
    window: WebviewWindow,
    version: u32,
    session: String,
) -> DesktopResult<WireDeliveryState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.delivery_state_read(&session)).await
}

#[tauri::command]
pub async fn delivery_state_save(
    window: WebviewWindow,
    version: u32,
    session: String,
    state: WireDeliveryState,
) -> DesktopResult<WireDeliveryState> {
    require_v1(version)?;
    require_v1(state.version)?;
    let host = authorized(&window)?;
    blocking(move || host.delivery_state_save(&session, state)).await
}
