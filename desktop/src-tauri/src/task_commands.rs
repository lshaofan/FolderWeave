use super::*;
use session::tasks::{Action, Exit, Mode, ProgressEvent, ScanTask, Snapshot};

pub(super) fn task_progress(
    window: &WebviewWindow,
) -> impl Fn(ProgressEvent) + Send + Sync + 'static {
    let label = window.label().to_owned();
    let app = window.app_handle().clone();
    move |event| {
        let Ok(detail) = serde_json::to_string(&event) else {
            return;
        };
        if let Some(view) = app.get_webview_window(&label) {
            let script = format!(
                "window.dispatchEvent(new CustomEvent('folderweave-task-progress',{{detail:{detail}}}))"
            );
            let _ = view.eval(script);
        }
    }
}

#[tauri::command]
pub async fn tasks_list(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: Option<String>,
) -> DesktopResult<Snapshot> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let emit = task_progress(&window);
    blocking(move || {
        if let Some(cursor) = &cursor {
            host.watch_task_progress(&session, cursor, emit)?;
        }
        host.tasks_list(&session, cursor.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn tasks_start(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
) -> DesktopResult<ScanTask> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let label = window.label().to_owned();
    let app = window.app_handle().clone();
    let emit = task_progress(&window);
    blocking(move || {
        host.watch_task_progress(&session, &cursor, emit)?;
        host.tasks_start(&session, &cursor, move || {
            if let Some(view) = app.get_webview_window(&label) {
                let _ = view.eval("window.dispatchEvent(new Event('folderweave-catalog'))");
            }
        })
    })
    .await
}

#[tauri::command]
pub async fn tasks_control(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    id: String,
    revision: String,
    action: Action,
) -> DesktopResult<ScanTask> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.tasks_control(&session, &cursor, &id, &revision, action)).await
}

#[tauri::command]
pub async fn tasks_set_mode(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: Option<String>,
    mode: Mode,
) -> DesktopResult<Snapshot> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.tasks_set_mode(&session, cursor.as_deref(), mode)).await
}

#[tauri::command]
pub async fn tasks_exit(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: Option<String>,
    confirmed: bool,
) -> DesktopResult<Exit> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.tasks_exit(&session, cursor.as_deref(), confirmed)).await
}
