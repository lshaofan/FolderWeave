use super::*;
use session::{WireOutputGuardPolicy, WireTrashSummary};
use weave_app::{
    file_ops::history::HistorySummary,
    health::HealthReport,
    output_guard::OutputCheckResult,
    snapshot_policy::{AutoSnapshotPolicy, RestoreReport},
};

#[tauri::command]
pub async fn safety_snapshot_policy_read(
    window: WebviewWindow,
    version: u32,
    session: String,
) -> DesktopResult<AutoSnapshotPolicy> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.safety_snapshot_policy_read(&session)).await
}

#[tauri::command]
pub async fn safety_snapshot_policy_save(
    window: WebviewWindow,
    session: String,
    policy: AutoSnapshotPolicy,
) -> DesktopResult<AutoSnapshotPolicy> {
    require_v1(policy.version)?;
    let host = authorized(&window)?;
    blocking(move || host.safety_snapshot_policy_save(&session, policy)).await
}

#[tauri::command]
pub async fn safety_snapshot_restore_as_new(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    snapshot_id: String,
    dest_name: String,
) -> DesktopResult<RestoreReport> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let change = host.change_for(&session, &cursor, "project", false)?;
    let result = blocking(move || {
        host.safety_snapshot_restore_as_new(&session, &cursor, &snapshot_id, &dest_name)
    })
    .await?;
    notify(&window, change);
    Ok(result)
}

#[tauri::command]
pub async fn safety_health_check(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    project_id: Option<String>,
) -> DesktopResult<HealthReport> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.safety_health_check(&session, &cursor, project_id.as_deref())).await
}

#[tauri::command]
pub async fn safety_output_guard_check(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    policy: WireOutputGuardPolicy,
    project_id: Option<String>,
) -> DesktopResult<OutputCheckResult> {
    require_v1(version)?;
    require_v1(policy.version)?;
    let host = authorized(&window)?;
    blocking(move || {
        host.safety_output_guard_check(&session, &cursor, policy, project_id.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn safety_trash_summary(
    window: WebviewWindow,
    version: u32,
    session: String,
) -> DesktopResult<WireTrashSummary> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.safety_trash_summary(&session)).await
}

#[tauri::command]
pub async fn safety_history_summary(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    project_id: Option<String>,
) -> DesktopResult<HistorySummary> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.safety_history_summary(&session, &cursor, project_id.as_deref())).await
}
