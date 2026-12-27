use super::*;
use session::work_suite::calendar::{ImportPreview, Query, Reminders, SavedFile, Scope, View};
use weave_app::work::calendar::CalendarEvent;

#[tauri::command]
pub async fn work_calendar_read(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: Query,
) -> DesktopResult<View> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.work_calendar_read(&session, query)).await
}

#[tauri::command]
pub async fn work_calendar_save(
    window: WebviewWindow,
    version: u32,
    session: String,
    scope: Scope,
    event: CalendarEvent,
) -> DesktopResult<u64> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.work_calendar_save(&session, scope, event)).await
}

#[tauri::command]
pub async fn work_calendar_import_preview(
    window: WebviewWindow,
    version: u32,
    session: String,
    space_id: String,
    text: String,
) -> DesktopResult<ImportPreview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.work_calendar_import_preview(&session, &space_id, &text)).await
}

#[tauri::command]
pub async fn work_calendar_import_apply(
    window: WebviewWindow,
    version: u32,
    session: String,
    scope: Scope,
    text: String,
) -> DesktopResult<u64> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.work_calendar_import_apply(&session, scope, &text)).await
}

#[tauri::command]
pub async fn work_calendar_holiday_apply(
    window: WebviewWindow,
    version: u32,
    session: String,
    scope: Scope,
    text: String,
) -> DesktopResult<u64> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.work_calendar_holiday_apply(&session, scope, &text)).await
}

#[tauri::command]
pub async fn work_calendar_export(
    window: WebviewWindow,
    version: u32,
    session: String,
    scope: Scope,
) -> DesktopResult<Option<SavedFile>> {
    require_v1(version)?;
    let host = authorized(&window)?;
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        let file = rfd::AsyncFileDialog::new()
            .set_parent(&window)
            .set_file_name("FolderWeave.ics")
            .add_filter("iCalendar", &["ics"])
            .save_file()
            .await;
        let Some(file) = file else { return Ok(None) };
        let path = file.path().to_path_buf();
        blocking(move || {
            host.work_calendar_export_to(&session, scope, &path)
                .map(Some)
        })
        .await
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (host, session, scope);
        Err(session::Error::Query {
            code: "UNSUPPORTED_PLATFORM",
        })
    }
}

#[tauri::command]
pub async fn work_calendar_reminders(
    window: WebviewWindow,
    version: u32,
    session: String,
    space_id: String,
    missed: bool,
) -> DesktopResult<Reminders> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.work_calendar_reminders(&session, &space_id, missed)).await
}
