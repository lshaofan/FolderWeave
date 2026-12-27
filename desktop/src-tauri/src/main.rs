#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[tauri::command]
fn handshake(protocol: u32) -> Result<weave_app::HostInfo, weave_app::HostError> {
    let result = weave_app::handshake(protocol);
    #[cfg(debug_assertions)]
    if result.is_ok() {
        eprintln!("FolderWeave: desktop handshake accepted");
    }
    result
}

mod catalog_commands;
mod document_commands;
mod file_review_commands;
mod graph_commands;
mod hub_commands;
mod identity_commands;
mod inbox_commands;
mod knowledge_commands;
mod knowledge_exit;
mod overview_commands;
mod preview_commands;
mod pro_preview_commands;
mod safety_commands;
mod search_commands;
mod session;
mod smart_commands;
#[cfg(any(target_os = "macos", windows))]
mod space_commands;
mod suite_commands;
mod task_commands;
mod updater_commands;
mod work_calendar_commands;
mod work_commands;
use session::{Change, Desktop, FileTab, InitialPage, Page, Result as DesktopResult};
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(not(target_os = "macos"))]
use tauri::tray::{MouseButton, MouseButtonState, TrayIconEvent};
use tauri::{
    image::Image,
    menu::{MenuBuilder, MenuItemBuilder},
    tray::TrayIconBuilder,
    AppHandle, Manager, WebviewWindow,
};
use weave_app::{
    browser::{IgnoreEdit, IgnoreView, StorageHint},
    first_save::{MigrationPreview, ProjectView},
    organization::{OrganizationEdit, OrganizationView},
    sharing::SharingView,
    workspace::{
        layout::{Layout, LayoutView, Revision},
        AccessMode, WorkspaceError, WorkspaceView,
    },
};

fn require_v1(version: u32) -> DesktopResult<()> {
    weave_app::handshake(version)
        .map(|_| ())
        .map_err(session::Error::Host)
}

#[test]
fn search_and_overview_reject_unknown_protocol_before_dispatch() {
    let contract: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/search-v1.json")).unwrap();
    assert!(require_v1(contract["version"].as_u64().unwrap() as u32).is_ok());
    for version in [0, 2, u32::MAX] {
        let error = require_v1(version).unwrap_err();
        assert_eq!(
            serde_json::to_value(error).unwrap()["code"],
            "INCOMPATIBLE_HOST"
        );
    }
}

struct TrayAppState {
    allow_exit: AtomicBool,
}

impl Default for TrayAppState {
    fn default() -> Self {
        Self {
            allow_exit: AtomicBool::new(false),
        }
    }
}

fn show_main_window(app: &AppHandle) -> Option<WebviewWindow> {
    let window = app
        .get_webview_window("main")
        .or_else(|| app.webview_windows().into_values().next())?;
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    Some(window)
}

fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    let show_item = MenuItemBuilder::with_id("tray-show", "显示主窗口").build(app)?;
    let update_item = MenuItemBuilder::with_id("tray-check-update", "检查更新").build(app)?;
    let quit_item = MenuItemBuilder::with_id("tray-quit", "退出织档").build(app)?;
    let menu = MenuBuilder::new(app)
        .items(&[&show_item, &update_item])
        .separator()
        .item(&quit_item)
        .build()?;

    #[cfg(target_os = "macos")]
    let icon = Image::from_bytes(include_bytes!("../icons/tray-macos.png"))?;
    #[cfg(not(target_os = "macos"))]
    let icon = Image::from_bytes(include_bytes!("../icons/32x32.png"))?;

    let mut tray_builder = TrayIconBuilder::with_id("main-tray")
        .tooltip("织档 · FolderWeave")
        .menu(&menu)
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(|app, event| match event.id().as_ref() {
            "tray-show" => {
                let _ = show_main_window(app);
            }
            "tray-check-update" => {
                if let Some(window) = show_main_window(app) {
                    let _ =
                        window.eval("window.dispatchEvent(new Event('folderweave-open-updater'))");
                }
            }
            "tray-quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            #[cfg(not(target_os = "macos"))]
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = show_main_window(tray.app_handle());
            }
            #[cfg(target_os = "macos")]
            let _ = (tray, event);
        });

    #[cfg(target_os = "macos")]
    {
        tray_builder = tray_builder.icon_templated(icon);
    }
    #[cfg(not(target_os = "macos"))]
    {
        tray_builder = tray_builder.icon(icon);
    }

    tray_builder.build(app)?;
    Ok(())
}

#[tauri::command]
fn window_hide_to_tray(window: WebviewWindow) -> DesktopResult<()> {
    window.hide().map_err(|_| session::Error::Query {
        code: "WINDOW_HIDE_FAILED",
    })
}

#[tauri::command]
fn app_quit_now(app: AppHandle) -> DesktopResult<()> {
    app.exit(0);
    Ok(())
}

#[tauri::command]
fn tasks_request_quit(
    window: WebviewWindow,
    version: u32,
    session: String,
    token: uuid::Uuid,
) -> DesktopResult<()> {
    require_v1(version)?;
    authorized(&window)?.confirm_quit(&session, token)?;
    window.app_handle().exit(0);
    Ok(())
}

#[tauri::command]
fn tasks_request_close(window: WebviewWindow, version: u32, session: String) -> DesktopResult<()> {
    require_v1(version)?;
    let host = authorized(&window)?;
    host.tasks_exit(&session, None, false)?;
    window.close().map_err(|_| session::Error::Query {
        code: "WINDOW_CLOSE_FAILED",
    })
}

fn authorized(window: &WebviewWindow) -> DesktopResult<Desktop> {
    window.state::<Desktop>().window(window.label())
}

async fn blocking<T: Send + 'static>(
    op: impl FnOnce() -> DesktopResult<T> + Send + 'static,
) -> DesktopResult<T> {
    tauri::async_runtime::spawn_blocking(op)
        .await
        .map_err(|_| WorkspaceError::StorageError)?
}

// 事件仅携带宿主生成的页标识、空间隔离键和变更类型。无文件名、路径和正文。
fn notify(window: &WebviewWindow, change: Change) {
    if let Ok(detail) = serde_json::to_string(&change) {
        let script = format!(
            "window.dispatchEvent(new CustomEvent('folderweave-change',{{detail:{detail}}}))"
        );
        for view in window.webview_windows().into_values() {
            let _ = view.eval(&script);
        }
    }
}

fn broadcast_workspace(window: &WebviewWindow, view: WorkspaceView) -> WorkspaceView {
    for other in window.webview_windows().into_values() {
        if other.label() != window.label() {
            let _ = other.reload();
        }
    }
    view
}

#[tauri::command]
async fn workspace_current(window: WebviewWindow) -> DesktopResult<WorkspaceView> {
    let view = authorized(&window)?.current()?;
    #[cfg(debug_assertions)]
    eprintln!("FolderWeave: workspace ready");
    Ok(view)
}

#[tauri::command]
async fn workspace_create(
    window: WebviewWindow,
    session: String,
    name: String,
) -> DesktopResult<WorkspaceView> {
    let view = authorized(&window)?.change(|store| store.create(&session, &name))?;
    Ok(broadcast_workspace(&window, view))
}

#[tauri::command]
async fn workspace_switch(
    window: WebviewWindow,
    session: String,
    id: String,
) -> DesktopResult<WorkspaceView> {
    let view = authorized(&window)?.change(|store| store.switch(&session, &id))?;
    Ok(broadcast_workspace(&window, view))
}

#[tauri::command]
async fn workspace_mode(
    window: WebviewWindow,
    session: String,
    mode: AccessMode,
) -> DesktopResult<WorkspaceView> {
    let view = authorized(&window)?.change(|store| store.set_mode(&session, mode))?;
    Ok(broadcast_workspace(&window, view))
}

#[tauri::command]
async fn folder_pick(
    window: WebviewWindow,
    session: String,
    worktree_cursor: Option<String>,
) -> DesktopResult<Option<Page>> {
    let host = authorized(&window)?;
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        let ticket = host.begin(&session)?;
        let selected = rfd::AsyncFileDialog::new()
            .set_parent(&window)
            .pick_folder()
            .await;
        blocking(move || {
            let path = selected.as_ref().map(|f| f.path());
            match worktree_cursor {
                Some(cursor) => host.authorize_worktree(&session, ticket, &cursor, path),
                None => host.selected(&session, ticket, path),
            }
        })
        .await
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (host, session, worktree_cursor);
        Err(weave_app::browser::BrowseError::AccessDenied.into())
    }
}

#[tauri::command]
async fn folder_navigate(
    window: WebviewWindow,
    session: String,
    cursor: String,
    action: String,
    entry: Option<String>,
) -> DesktopResult<Page> {
    let host = authorized(&window)?;
    blocking(move || host.navigate(&session, &cursor, &action, entry.as_deref())).await
}
#[tauri::command]
async fn folder_close(
    window: WebviewWindow,
    session: String,
    cursor: Option<String>,
) -> DesktopResult<()> {
    authorized(&window)?.close_tab(&session, cursor.as_deref())
}

#[tauri::command]
async fn project_current(
    window: WebviewWindow,
    session: String,
    cursor: String,
) -> DesktopResult<ProjectView> {
    let host = authorized(&window)?;
    blocking(move || host.project_current(&session, &cursor)).await
}

#[tauri::command]
async fn project_save(
    window: WebviewWindow,
    session: String,
    cursor: String,
    topic: String,
    storage: StorageHint,
    private_only: Option<bool>,
    generation: Option<String>,
) -> DesktopResult<ProjectView> {
    let host = authorized(&window)?;
    let change = host.change_for(&session, &cursor, "project", false)?;
    let result = blocking(move || {
        host.save_topic(
            &session,
            &cursor,
            &topic,
            storage,
            private_only.unwrap_or_default(),
            generation.as_deref(),
        )
    })
    .await?;
    notify(&window, change);
    Ok(result)
}

#[tauri::command]
async fn organization_current(
    window: WebviewWindow,
    session: String,
    cursor: String,
) -> DesktopResult<OrganizationView> {
    let host = authorized(&window)?;
    blocking(move || host.organization_current(&session, &cursor)).await
}

#[tauri::command]
async fn organization_save(
    window: WebviewWindow,
    session: String,
    cursor: String,
    edit: OrganizationEdit,
    generation: Option<String>,
) -> DesktopResult<OrganizationView> {
    let host = authorized(&window)?;
    let change = host.change_for(&session, &cursor, "project", false)?;
    let result =
        blocking(move || host.organization_save(&session, &cursor, edit, generation.as_deref()))
            .await?;
    notify(&window, change);
    Ok(result)
}

#[tauri::command]
async fn sharing_status(
    window: WebviewWindow,
    session: String,
    cursor: String,
) -> DesktopResult<SharingView> {
    let host = authorized(&window)?;
    blocking(move || host.sharing_status(&session, &cursor)).await
}

#[tauri::command]
async fn sharing_acquire(
    window: WebviewWindow,
    session: String,
    cursor: String,
    editor: String,
) -> DesktopResult<SharingView> {
    let host = authorized(&window)?;
    let change = host.change_for(&session, &cursor, "sharing", false)?;
    let result = blocking(move || host.sharing_acquire(&session, &cursor, &editor)).await?;
    notify(&window, change);
    Ok(result)
}

#[tauri::command]
async fn sharing_release(
    window: WebviewWindow,
    session: String,
    cursor: String,
    generation: String,
) -> DesktopResult<SharingView> {
    let host = authorized(&window)?;
    let change = host.change_for(&session, &cursor, "sharing", false)?;
    let result = blocking(move || host.sharing_release(&session, &cursor, &generation)).await?;
    notify(&window, change);
    Ok(result)
}

#[tauri::command]
async fn migration_preview(
    window: WebviewWindow,
    session: String,
    cursor: String,
) -> DesktopResult<MigrationPreview> {
    let host = authorized(&window)?;
    blocking(move || host.migration_preview(&session, &cursor)).await
}

#[tauri::command]
async fn migration_apply(
    window: WebviewWindow,
    session: String,
    cursor: String,
    token: String,
) -> DesktopResult<ProjectView> {
    let host = authorized(&window)?;
    let change = host.change_for(&session, &cursor, "project", false)?;
    let result = blocking(move || host.migration_apply(&session, &cursor, &token)).await?;
    notify(&window, change);
    Ok(result)
}

#[tauri::command]
async fn ignore_current(
    window: WebviewWindow,
    session: String,
    cursor: String,
) -> DesktopResult<IgnoreView> {
    let host = authorized(&window)?;
    blocking(move || host.ignore_current(&session, &cursor)).await
}

#[tauri::command]
async fn ignore_save(
    window: WebviewWindow,
    session: String,
    cursor: String,
    edit: IgnoreEdit,
) -> DesktopResult<Page> {
    let host = authorized(&window)?;
    let change = host.change_for(&session, &cursor, "rules", edit.is_global())?;
    let result = blocking(move || host.ignore_save(&session, &cursor, edit)).await?;
    notify(&window, change);
    Ok(result)
}

#[tauri::command]
async fn layout_current(
    window: WebviewWindow,
    session: String,
    cursor: String,
) -> DesktopResult<LayoutView> {
    let host = authorized(&window)?;
    blocking(move || host.layout_current(&session, &cursor)).await
}

#[tauri::command]
async fn layout_save(
    window: WebviewWindow,
    session: String,
    cursor: String,
    expected_revision: String,
    layout: Layout,
) -> DesktopResult<Revision> {
    let host = authorized(&window)?;
    let expected_revision = expected_revision
        .parse::<u64>()
        .ok()
        .filter(|value| value.to_string() == expected_revision)
        .ok_or(WorkspaceError::InvalidLayout)?;
    let change = host.change_for(&session, &cursor, "layout", false)?;
    let result =
        blocking(move || host.layout_save(&session, &cursor, expected_revision, &layout)).await?;
    notify(&window, change);
    Ok(result)
}

#[tauri::command]
async fn layout_restore(
    window: WebviewWindow,
    session: String,
    cursor: String,
    location: Vec<String>,
    name: Option<String>,
) -> DesktopResult<Page> {
    let host = authorized(&window)?;
    blocking(move || host.restore(&session, &cursor, &location, name.as_deref())).await
}

#[tauri::command]
async fn layout_resolve(
    window: WebviewWindow,
    session: String,
    cursor: String,
    location: Vec<String>,
    name: String,
) -> DesktopResult<Option<FileTab>> {
    let host = authorized(&window)?;
    blocking(move || host.resolve(&session, &cursor, &location, &name)).await
}

#[tauri::command]
fn window_dirty(window: WebviewWindow, session: String, dirty: bool) -> DesktopResult<()> {
    authorized(&window)?.set_dirty(&session, dirty)
}

#[tauri::command]
async fn window_initial(
    window: WebviewWindow,
    session: String,
) -> DesktopResult<Option<InitialPage>> {
    let host = authorized(&window)?;
    blocking(move || host.initial(&session)).await
}

#[tauri::command]
async fn window_detach(
    window: WebviewWindow,
    session: String,
    cursor: String,
    tab: Option<FileTab>,
) -> DesktopResult<()> {
    let host = authorized(&window)?;
    let label = blocking(move || host.detach(&session, &cursor, tab)).await?;
    let built = tauri::WebviewWindowBuilder::new(
        window.app_handle(),
        &label,
        tauri::WebviewUrl::App("index.html".into()),
    )
    .title("织档 · FolderWeave")
    .inner_size(1080., 720.)
    .min_inner_size(720., 520.)
    .disable_drag_drop_handler()
    .build();
    if built.is_err() {
        window.state::<Desktop>().destroy_window(&label);
        return Err(WorkspaceError::StorageError.into());
    }
    Ok(())
}
fn parse_byte_range(header: &str, total_len: u64) -> Option<(u64, u64)> {
    let spec = header.trim().strip_prefix("bytes=")?;
    let first = spec.split(',').next()?.trim();
    let (start_s, end_s) = first.split_once('-')?;
    if total_len == 0 {
        return None;
    }
    if start_s.is_empty() {
        let suffix = end_s.trim().parse::<u64>().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total_len.saturating_sub(suffix);
        return Some((start, total_len - 1));
    }
    let start = start_s.trim().parse::<u64>().ok()?;
    if start >= total_len {
        return None;
    }
    let end = if end_s.trim().is_empty() {
        total_len - 1
    } else {
        end_s.trim().parse::<u64>().ok()?.min(total_len - 1)
    };
    if end < start {
        return None;
    }
    Some((start, end))
}

fn handle_preview_protocol(
    app: &tauri::AppHandle,
    request: tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let make_err = |status: u16, msg: &str| {
        tauri::http::Response::builder()
            .status(status)
            .header("Content-Type", "text/plain; charset=utf-8")
            .body(msg.as_bytes().to_vec())
            .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()))
    };
    let token = request.uri().path().trim_start_matches('/');
    if token.is_empty() || token.contains('/') || token.contains("..") {
        return make_err(400, "invalid preview token");
    }
    let host = app.state::<Desktop>();
    let Some((mut file, mime)) = host.resolve_preview_token(token) else {
        return make_err(404, "preview token expired");
    };
    let Ok(meta) = file.metadata() else {
        return make_err(404, "file unavailable");
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return make_err(403, "forbidden");
    }
    let total_len = meta.len();

    if let Some(range_val) = request.headers().get("range").and_then(|v| v.to_str().ok()) {
        let Some((start, requested_end)) = parse_byte_range(range_val, total_len) else {
            return tauri::http::Response::builder()
                .status(416)
                .header("Content-Range", format!("bytes */{total_len}"))
                .body(Vec::new())
                .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()));
        };
        // 单次分片上限 8 MiB，确保大视频流畅拖动且不占爆内存
        const MAX_CHUNK: u64 = 8 * 1024 * 1024;
        let end = requested_end
            .min(start.saturating_add(MAX_CHUNK - 1))
            .min(total_len - 1);
        let chunk_len = (end - start + 1) as usize;
        if file.seek(SeekFrom::Start(start)).is_err() {
            return make_err(500, "seek failed");
        }
        let mut buf = vec![0u8; chunk_len];
        if file.read_exact(&mut buf).is_err() {
            return make_err(500, "read failed");
        }
        if host.resolve_preview_token(token).is_none() {
            return make_err(404, "preview token expired");
        }
        return tauri::http::Response::builder()
            .status(206)
            .header("Content-Type", mime)
            .header("Accept-Ranges", "bytes")
            .header("Content-Range", format!("bytes {start}-{end}/{total_len}"))
            .header("Content-Length", chunk_len.to_string())
            .header("Content-Disposition", "inline")
            .header("Cache-Control", "no-store")
            .body(buf)
            .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()));
    }

    const MAX_FULL_GET: u64 = 64 * 1024 * 1024;
    if total_len > MAX_FULL_GET {
        return make_err(413, "file requires range streaming");
    }
    let mut buf = Vec::with_capacity(total_len as usize);
    if file.read_to_end(&mut buf).is_err() {
        return make_err(500, "read failed");
    }
    if host.resolve_preview_token(token).is_none() {
        return make_err(404, "preview token expired");
    }
    tauri::http::Response::builder()
        .status(200)
        .header("Content-Type", mime)
        .header("Accept-Ranges", "bytes")
        .header("Content-Length", buf.len().to_string())
        .header("Content-Disposition", "inline")
        .header("Cache-Control", "no-store")
        .body(buf)
        .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()))
}

#[cfg(all(target_os = "macos", test))]
#[test]
fn office_worker_entry() {
    if std::env::var_os("FW_OFFICE_CHILD").is_some() {
        weave_preview::office::worker_with_filter(weave_app::diagnostics::restricted_template_text);
    }
}

fn main() {
    #[cfg(target_os = "macos")]
    if std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new("--offline-preview-worker"))
    {
        weave_preview::office::worker_with_filter(weave_app::diagnostics::restricted_template_text);
    }
    let builder = tauri::Builder::default().plugin(tauri_plugin_updater::Builder::new().build());
    #[cfg(any(target_os = "macos", windows))]
    let builder = builder.manage(space_commands::Pending::default());
    #[cfg(windows)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _| {
        for path in args.into_iter().skip(1) {
            space_commands::enqueue(app, path.into());
        }
    }));
    builder
        .register_uri_scheme_protocol("fwpreview", |ctx, request| {
            handle_preview_protocol(ctx.app_handle(), request)
        })
        .setup(|app| {
            #[cfg(windows)]
            for path in std::env::args_os().skip(1) {
                space_commands::enqueue(app.handle(), path.into());
            }
            let root = app.path().app_local_data_dir()?;
            app.manage(updater_commands::PendingUpdate::new(root.clone()));
            app.manage(Desktop::new(root));
            app.manage(TrayAppState::default());
            app.manage(std::sync::Mutex::new(knowledge_exit::Gate::default()));
            setup_tray(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let host = window.state::<Desktop>();
                let active = host.has_active_tasks(window.label());
                if active || host.is_dirty(window.label()) {
                    api.prevent_close();
                    knowledge_exit::blocked(window.app_handle());
                    if let Some(view) = window.get_webview_window(window.label()) {
                        let event = if active {
                            "folderweave-tasks-close-blocked"
                        } else {
                            "folderweave-close-blocked"
                        };
                        let _ = view.eval(format!("window.dispatchEvent(new Event('{event}'))"));
                    }
                } else if window.label() == "main"
                    && !window
                        .state::<TrayAppState>()
                        .allow_exit
                        .load(Ordering::SeqCst)
                {
                    api.prevent_close();
                    if let Some(view) = window.get_webview_window(window.label()) {
                        let _ = view.eval(
                            "window.dispatchEvent(new Event('folderweave-window-close-requested'))",
                        );
                    }
                } else if window.label() != "main"
                    && !knowledge_exit::close_allowed(window.app_handle(), window.label())
                {
                    api.prevent_close();
                }
            }
            if matches!(event, tauri::WindowEvent::Destroyed) {
                knowledge_exit::unregister(window.app_handle(),window.label());
                window.state::<Desktop>().destroy_window(window.label());
            }
        })
        .invoke_handler(tauri::generate_handler![
            handshake,
            identity_commands::identity_preview,
            identity_commands::identity_apply,
            task_commands::tasks_list,
            task_commands::tasks_start,
            task_commands::tasks_control,
            task_commands::tasks_set_mode,
            task_commands::tasks_exit,
            tasks_request_close,
            tasks_request_quit,
            window_hide_to_tray,
            app_quit_now,
            inbox_commands::inbox_current,
            inbox_commands::inbox_sources,
            inbox_commands::inbox_apply,
            smart_commands::smart_current,
            smart_commands::smart_apply,
            graph_commands::directory_links,
            graph_commands::graph_search,
            graph_commands::graph_search_cancel,
            graph_commands::graph_current,
            graph_commands::graph_cancel,
            graph_commands::graph_targets,
            graph_commands::graph_thumbnail,
            graph_commands::graph_apply,
            graph_commands::graph_locate,
            search_commands::search_read,
            search_commands::search_control,
            search_commands::search_cancel,
            overview_commands::overview_current,
            overview_commands::overview_update,
            overview_commands::overview_create,
            preview_commands::preview_prefs_read,
            preview_commands::preview_prefs_save,
            preview_commands::preview_components_list,
            preview_commands::preview_cache_status,
            preview_commands::preview_cache_clear,
            preview_commands::preview_copy_target,
            preview_commands::upgrade_plan,
            preview_commands::upgrade_apply,
            safety_commands::safety_snapshot_policy_read,
            safety_commands::safety_snapshot_policy_save,
            safety_commands::safety_snapshot_restore_as_new,
            safety_commands::safety_health_check,
            safety_commands::safety_output_guard_check,
            safety_commands::safety_trash_summary,
            safety_commands::safety_history_summary,
            knowledge_commands::knowledge_library_list,
            knowledge_commands::knowledge_library_register,
            knowledge_commands::knowledge_page_read,
            knowledge_commands::knowledge_version_restore,
            knowledge_commands::knowledge_external_markdown_status,
            knowledge_commands::knowledge_external_markdown_toggle_edit,
            knowledge_commands::knowledge_bundle_export,
            suite_commands::platform_prefs_read,
            suite_commands::platform_prefs_save,
            suite_commands::platform_appearance_patch,
            suite_commands::diagnostics_preview_generate,
            suite_commands::delivery_state_read,
            suite_commands::delivery_state_save,
            updater_commands::updater_config,
            updater_commands::updater_check,
            updater_commands::updater_install,
            updater_commands::updater_clear_pending,
            updater_commands::updater_source_mode_read,
            updater_commands::updater_source_mode_save,
            updater_commands::updater_relaunch,
            hub_commands::hub_state_read,
            hub_commands::hub_project_create,
            hub_commands::hub_project_update,
            hub_commands::hub_schedule_preview,
            hub_commands::hub_schedule_apply,
            hub_commands::hub_project_relation,
            hub_commands::hub_project_public,
            hub_commands::hub_project_delete,
            hub_commands::hub_project_restore,
            hub_commands::hub_project_touch,
            hub_commands::hub_project_link_folder,
            hub_commands::hub_pick_parent_folder,
            hub_commands::hub_project_create_folder,
            hub_commands::hub_project_unlink_folder,
            hub_commands::hub_project_open_folder,
            hub_commands::hub_target_resolve,
            hub_commands::hub_excerpt_pin,
            hub_commands::hub_excerpt_read,
            hub_commands::hub_excerpt_image,
            hub_commands::hub_excerpt_pdf_page,
            hub_commands::hub_todo_targets,
            hub_commands::hub_canvas_targets,
            hub_commands::hub_batch_rename_rules,
            hub_commands::hub_delivery_preview,
            hub_commands::hub_delivery_apply,
            hub_commands::hub_delivery_history,
            hub_commands::hub_delivery_compare,
            hub_commands::hub_delivery_check,
            hub_commands::hub_transfer_preview,
            hub_commands::hub_transfer_history,
            hub_commands::hub_transfer_apply,
            hub_commands::hub_inbox_read,
            hub_commands::hub_inbox_watch,
            hub_commands::hub_inbox_edit,
            hub_commands::hub_versions_read,
            hub_commands::hub_versions_progress,
            hub_commands::hub_versions_cancel,
            hub_commands::hub_versions_edit,
            hub_commands::hub_reference_candidates,
            hub_commands::hub_reference_entries,
            hub_commands::hub_canvas_image_read,
            hub_commands::hub_search,
            hub_commands::hub_search_resolve,
            hub_commands::hub_search_cancel,
            hub_commands::hub_folder_page,
            hub_commands::hub_project_folder_entries,
            hub_commands::hub_project_folder_reveal,
            hub_commands::hub_external_action,
            hub_commands::hub_external_copy_text,
            hub_commands::hub_project_file_preview,
            hub_commands::hub_project_folder_summary,
            hub_commands::hub_project_canvas_meta_save,
            hub_commands::hub_project_folder_create_item,
            hub_commands::hub_project_item_copy_text,
            hub_commands::hub_project_item_move,
            hub_commands::hub_project_item_trash,
            hub_commands::hub_project_folder_save_template,
            hub_commands::hub_contact_upsert,
            hub_commands::hub_contact_assign,
            hub_commands::hub_contact_unassign,
            hub_commands::hub_contact_delete,
            hub_commands::hub_contact_reviews,
            hub_commands::hub_contact_read,
            hub_commands::hub_contacts_import_preview,
            hub_commands::hub_contacts_import,
            hub_commands::hub_project_template_prepare,
            hub_commands::hub_project_template_preview,
            hub_commands::hub_project_template_export,
            hub_commands::hub_project_template_apply,
            hub_commands::hub_activity_today,
            hub_commands::hub_activity_read,
            hub_commands::hub_activity_report_preview,
            hub_commands::hub_activity_report_export,
            hub_commands::hub_annual_review_register,
            hub_commands::hub_handoff_preview,
            hub_commands::hub_handoff_receipt_preview,
            hub_commands::hub_handoff_import_preview,
            hub_commands::hub_handoff_history,
            hub_commands::hub_handoff_apply,
            hub_commands::hub_handoff_abandon,
            hub_commands::hub_handoff_export,
            hub_commands::hub_handoff_attachment_export,
            hub_commands::hub_annual_ledger_preview,
            hub_commands::hub_annual_ledger_export,
            hub_commands::hub_process_report_preview,
            hub_commands::hub_process_report_export,
            hub_commands::hub_canvas_share_preview,
            hub_commands::hub_canvas_share_export,
            hub_commands::hub_activity_add,
            hub_commands::hub_activity_review_read,
            hub_commands::hub_word_template_preview,
            hub_commands::hub_word_template_export,
            hub_commands::hub_contacts_export_preview,
            hub_commands::hub_contacts_export,
            hub_commands::hub_todo_detail,
            hub_commands::hub_todo_upsert,
            hub_commands::hub_todo_delete,
            hub_commands::hub_note_upsert,
            hub_commands::hub_note_delete,
            hub_commands::hub_note_to_todo,
            hub_commands::hub_knowledge_draft_save,
            hub_commands::hub_knowledge_draft_read,
            hub_commands::hub_knowledge_draft_clear,
            hub_commands::hub_knowledge_attachment,
            hub_commands::hub_knowledge_reading_copy,
            hub_commands::hub_markdown_directory,
            hub_commands::hub_markdown_document,
            knowledge_exit::hub_knowledge_editor,
            knowledge_exit::hub_knowledge_flushed,
            hub_commands::hub_knowledge_upsert,
            hub_commands::hub_knowledge_trash,
            hub_commands::hub_knowledge_delete,
            hub_commands::hub_knowledge_restore_version,
            hub_commands::hub_library_type_upsert,
            hub_commands::hub_standards_preview,
            hub_commands::hub_standards_apply,
            hub_commands::hub_standard_impact,
            hub_commands::hub_standard_replace,
            hub_commands::hub_standard_reminders,
            hub_commands::hub_library_pick,
            hub_commands::hub_library_import_preview,
            hub_commands::hub_library_import_apply,
            hub_commands::hub_library_sources,
            hub_commands::hub_library_item_upsert,
            hub_commands::hub_library_item_delete,
            hub_commands::hub_library_attach_file,
            hub_commands::hub_seed_samples,
            hub_commands::hub_prefs_save,
            hub_commands::hub_backup_create,
            hub_commands::hub_backup_restore,
            hub_commands::hub_package_export,
            hub_commands::hub_package_import,
            hub_commands::hub_import_legacy_project,
            hub_commands::hub_export_csv,
            pro_preview_commands::pro_preview_document_read,
            pro_preview_commands::pro_preview_cad_inspect,
            pro_preview_commands::pro_preview_album_summary,
            pro_preview_commands::pro_preview_annotations_list,
            pro_preview_commands::pro_preview_annotation_save,
            pro_preview_commands::pro_preview_ocr_status,
            pro_preview_commands::pro_preview_ocr_settings_update,
            pro_preview_commands::pro_preview_compare,
            pro_preview_commands::pro_preview_convert_offline,
            work_commands::work_canvas_export_offline,
            work_commands::work_template_extract,
            work_commands::work_items_list,
            work_commands::work_todo_upgrade,
            work_commands::work_progress_summary,
            work_calendar_commands::work_calendar_read,
            work_calendar_commands::work_calendar_holiday_apply,
            work_calendar_commands::work_calendar_save,
            work_calendar_commands::work_calendar_import_preview,
            work_calendar_commands::work_calendar_import_apply,
            work_calendar_commands::work_calendar_export,
            work_calendar_commands::work_calendar_reminders,
            work_commands::work_calendar_settings_read,
            work_commands::work_calendar_settings_save,
            work_commands::work_review_session_read,
            work_commands::work_review_comment_transition,
            catalog_commands::overview_thumbnail,
            document_commands::versions_read,
            document_commands::versions_edit,
            document_commands::snapshots_read,
            document_commands::snapshots_capture,
            document_commands::snapshots_verify,
            document_commands::rename_history,
            document_commands::rename_preview,
            document_commands::rename_undo_preview,
            document_commands::rename_execute,
            file_review_commands::file_review,
            file_review_commands::file_compare,
            file_review_commands::file_reconnect,
            catalog_commands::catalog_read,
            catalog_commands::catalog_cancel,
            catalog_commands::metadata_current,
            catalog_commands::metadata_apply,
            #[cfg(any(target_os = "macos", windows))]
            space_commands::space_file_open,
            #[cfg(any(target_os = "macos", windows))]
            space_commands::space_file_save,
            #[cfg(any(target_os = "macos", windows))]
            space_commands::space_file_reconnect,
            #[cfg(any(target_os = "macos", windows))]
            space_commands::space_file_pending,
            workspace_current,
            workspace_create,
            workspace_switch,
            workspace_mode,
            folder_pick,
            folder_navigate,
            folder_close,
            organization_current,
            organization_save,
            sharing_status,
            sharing_acquire,
            sharing_release,
            project_current,
            project_save,
            migration_preview,
            migration_apply,
            ignore_current,
            ignore_save,
            layout_current,
            layout_save,
            layout_restore,
            layout_resolve,
            window_dirty,
            window_initial,
            window_detach
        ])
        .build(tauri::generate_context!())
        .expect("织档无法启动")
        .run(|_app, _event| {
            if let tauri::RunEvent::ExitRequested { api, code, .. } = &_event {
                // 重启不能由 prevent_exit 拦截，调用 request_restart 前已完成同一套核验。
                if *code == Some(tauri::RESTART_EXIT_CODE) {
                    return;
                }
                let host = _app.state::<Desktop>();
                let views = _app.webview_windows();
                if let Some(view) = views.values().find(|view| host.is_dirty(view.label())) {
                    _app.state::<TrayAppState>()
                        .allow_exit
                        .store(false, Ordering::SeqCst);
                    api.prevent_exit();
                    knowledge_exit::blocked(_app);
                    let _ = view.show();
                    let _ = view.set_focus();
                    let _ = view.eval("window.dispatchEvent(new Event('folderweave-close-blocked'))");
                } else if let Some(view) =
                    views.values().find(|view| host.has_active_tasks(view.label()))
                {
                    _app.state::<TrayAppState>()
                        .allow_exit
                        .store(false, Ordering::SeqCst);
                    api.prevent_exit();
                    knowledge_exit::blocked(_app);
                    if let Ok(token) = host.prompt_quit(view.label()) {
                        let _ = view.show();
                        let _ = view.set_focus();
                        let _ = view.eval(format!(
                            "window.dispatchEvent(new CustomEvent('folderweave-tasks-quit-blocked',{{detail:'{token}'}}))"
                        ));
                    }
                } else if !knowledge_exit::quit_allowed(_app) {
                    api.prevent_exit();
                } else {
                    _app.state::<TrayAppState>().allow_exit.store(true, Ordering::SeqCst);
                }
            }
            if matches!(_event, tauri::RunEvent::Exit) {
                _app.state::<Desktop>().stop_tasks();
            }
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen {
                has_visible_windows: false,
                ..
            } = _event
            {
                let _ = show_main_window(_app);
            }
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = _event {
                for url in urls {
                    if url.scheme() == "file" && url.host_str().is_none() {
                        if let Ok(path) = url.to_file_path() {
                            space_commands::enqueue(_app, path)
                        }
                    }
                }
            }
        });
}
