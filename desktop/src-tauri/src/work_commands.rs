use super::*;
use session::work_suite::{
    WireCanvasExportOptions, WireCanvasExportResult, WireProgressSummary, WireReviewSession,
    WireTemplateExtractRequest, WireTemplatePackage, WireUpgradeTodoInput, WireWorkItem,
    WireWorkItemList,
};
use weave_app::work::calendar::CalendarSettings;

#[tauri::command]
pub async fn work_canvas_export_offline(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    options: WireCanvasExportOptions,
) -> DesktopResult<WireCanvasExportResult> {
    require_v1(version)?;
    require_v1(options.version)?;
    let host = authorized(&window)?;
    blocking(move || host.work_canvas_export_offline(&session, &cursor, options)).await
}

#[tauri::command]
pub async fn work_template_extract(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    request: WireTemplateExtractRequest,
) -> DesktopResult<WireTemplatePackage> {
    require_v1(version)?;
    require_v1(request.version)?;
    let host = authorized(&window)?;
    blocking(move || host.work_template_extract(&session, &cursor, request)).await
}

#[tauri::command]
pub async fn work_items_list(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
) -> DesktopResult<WireWorkItemList> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.work_items_list(&session, &cursor)).await
}

#[tauri::command]
pub async fn work_todo_upgrade(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    item_id: String,
    options: Option<WireUpgradeTodoInput>,
) -> DesktopResult<WireWorkItem> {
    require_v1(version)?;
    if let Some(opt_ver) = options.as_ref().and_then(|o| o.version) {
        require_v1(opt_ver)?;
    }
    let host = authorized(&window)?;
    blocking(move || host.work_todo_upgrade(&session, &cursor, &item_id, options)).await
}

#[tauri::command]
pub async fn work_progress_summary(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    mode: Option<String>,
) -> DesktopResult<WireProgressSummary> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.work_progress_summary(&session, &cursor, mode.as_deref())).await
}

#[tauri::command]
pub async fn work_calendar_settings_read(
    window: WebviewWindow,
    version: u32,
    session: String,
) -> DesktopResult<CalendarSettings> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.work_calendar_settings_read(&session)).await
}

#[tauri::command]
pub async fn work_calendar_settings_save(
    window: WebviewWindow,
    session: String,
    settings: CalendarSettings,
) -> DesktopResult<CalendarSettings> {
    require_v1(settings.version)?;
    let host = authorized(&window)?;
    blocking(move || host.work_calendar_settings_save(&session, settings)).await
}

#[tauri::command]
pub async fn work_review_session_read(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    review_id: Option<String>,
) -> DesktopResult<WireReviewSession> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.work_review_session_read(&session, &cursor, review_id.as_deref())).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn work_review_comment_transition(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    review_id: String,
    comment_id: String,
    status: String,
    note: Option<String>,
) -> DesktopResult<WireReviewSession> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || {
        host.work_review_comment_transition(
            &session,
            &cursor,
            &review_id,
            &comment_id,
            &status,
            note.as_deref(),
        )
    })
    .await
}
