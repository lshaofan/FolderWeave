use super::*;
use session::workbench_hub::{
    activity, canvas_share, contacts, handoff, knowledge, library_import, project_template,
    reports, sanitize_csv_filename, standards,
    targets::{collection, delivery, excerpt, transfer},
    todo_details, word_template, HubBackupRecord, HubCsvExportResult, HubKnowledgeUpsertInput,
    HubLibraryItemUpsertInput, HubLibraryTypeUpsertInput, HubNoteUpsertInput,
    HubPackageExportOptions, HubPackageExportResult, HubPackageImportResult, HubParentPick,
    HubPrefs, HubProjectCreateInput, HubProjectUpdateInput, HubState, HubTodoUpsertInput,
    HubWriteGuard,
};

enum Notice {
    Roots,
    Public,
}
// 正常提交只通知其他已授权窗口。已撤权但工作台未发布时，来源窗口也必须丢弃缓存。
fn publish_change<T, V>(
    notice: Notice,
    result: DesktopResult<T>,
    origin: &str,
    views: impl IntoIterator<Item = (String, V)>,
    mut emit: impl FnMut(V, &str),
) -> DesktopResult<T> {
    let include_origin = matches!(notice, Notice::Roots)
        && matches!(
            &result,
            Err(session::Error::Query {
                code: "ROOTS_REVOKED"
            })
        );
    if result.is_err() && !include_origin {
        return result;
    }
    for (label, view) in views {
        if include_origin || label != origin {
            emit(
                view,
                match notice {
                    Notice::Roots => {
                        "window.dispatchEvent(new Event('folderweave-hub-roots-changed'))"
                    }
                    Notice::Public => {
                        "window.dispatchEvent(new Event('folderweave-hub-public-changed'))"
                    }
                },
            );
        }
    }
    result
}

async fn change_roots<T: Send + 'static>(
    window: &WebviewWindow,
    op: impl FnOnce() -> DesktopResult<T> + Send + 'static,
) -> DesktopResult<T> {
    change_and_notify(window, Notice::Roots, op).await
}
async fn change_and_notify<T: Send + 'static>(
    window: &WebviewWindow,
    notice: Notice,
    op: impl FnOnce() -> DesktopResult<T> + Send + 'static,
) -> DesktopResult<T> {
    emit_change(window, notice, blocking(op).await)
}

async fn save_visibility(
    window: &WebviewWindow,
    op: impl FnOnce() -> DesktopResult<(HubState, bool)> + Send + 'static,
) -> DesktopResult<HubState> {
    let (state, changed) = blocking(op).await?;
    if changed {
        emit_change(window, Notice::Public, Ok(state))
    } else {
        Ok(state)
    }
}

fn emit_change<T>(
    window: &WebviewWindow,
    notice: Notice,
    result: DesktopResult<T>,
) -> DesktopResult<T> {
    publish_change(
        notice,
        result,
        window.label(),
        window.webview_windows(),
        |view, script| {
            if authorized(&view).is_ok() {
                let _ = view.eval(script);
            }
        },
    )
}

#[tauri::command]
pub async fn hub_excerpt_pin(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: excerpt::Input,
    guard: HubWriteGuard,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_excerpt_pin(&session, input, guard)).await
}

#[tauri::command]
pub async fn hub_excerpt_image(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: excerpt::image::Query,
) -> DesktopResult<excerpt::image::Reply> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_excerpt_image(&session, query)).await
}

#[tauri::command]
pub async fn hub_excerpt_pdf_page(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: excerpt::pdf::PageQuery,
) -> DesktopResult<excerpt::pdf::Page> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_excerpt_pdf_page(&session, query)).await
}

#[tauri::command]
pub async fn hub_excerpt_read(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: excerpt::Query,
) -> DesktopResult<excerpt::Reply> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_excerpt_read(&session, query)).await
}

#[tauri::command]
pub async fn hub_target_resolve(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: session::workbench_hub::targets::HubTargetQuery,
) -> DesktopResult<session::workbench_hub::targets::HubTarget> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_target_resolve(&session, query)).await
}

fn notify_inbox(app: &tauri::AppHandle, exclude: Option<&str>) {
    for (label, view) in app.webview_windows() {
        if Some(label.as_str()) != exclude && authorized(&view).is_ok() {
            let _ = view.eval("window.dispatchEvent(new Event('folderweave-hub-inbox-changed'))");
        }
    }
}

#[tauri::command]
pub async fn hub_batch_rename_rules(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: transfer::rules::Query,
) -> DesktopResult<transfer::rules::Reply> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_batch_rename_rules(&session, query)).await
}

#[tauri::command]
pub async fn hub_delivery_preview(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: delivery::Query,
) -> DesktopResult<delivery::Preview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_delivery_preview(&session, query)).await
}
#[tauri::command]
pub async fn hub_delivery_history(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: delivery::List,
) -> DesktopResult<Vec<delivery::Summary>> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_delivery_history(&session, query)).await
}
#[tauri::command]
pub async fn hub_delivery_check(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: delivery::Check,
) -> DesktopResult<delivery::Report> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_delivery_check(&session, query)).await
}
#[tauri::command]
pub async fn hub_delivery_apply(
    window: WebviewWindow,
    version: u32,
    session: String,
    preview_id: String,
    confirmed: bool,
    risk_acknowledged: Option<bool>,
    guard: HubWriteGuard,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || {
        host.hub_delivery_apply(
            &session,
            &preview_id,
            confirmed,
            risk_acknowledged.unwrap_or(false),
            guard,
        )
    })
    .await
}
#[tauri::command]
pub async fn hub_transfer_preview(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: transfer::Query,
) -> DesktopResult<transfer::Preview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_transfer_preview(&session, query)).await
}
#[tauri::command]
pub async fn hub_transfer_history(
    window: WebviewWindow,
    version: u32,
    session: String,
    space_id: String,
) -> DesktopResult<Vec<transfer::History>> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_transfer_history(&session, &space_id)).await
}
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn hub_transfer_apply(
    window: WebviewWindow,
    version: u32,
    session: String,
    guard: HubWriteGuard,
    preview_id: String,
    confirmed: bool,
    apfs_acknowledged: Option<bool>,
    initialize_private_project: Option<bool>,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let result = blocking(move || {
        host.apply_transfer_confirmed(
            &session,
            guard,
            &preview_id,
            confirmed,
            apfs_acknowledged.unwrap_or(false),
            initialize_private_project.unwrap_or(false),
        )
    })
    .await;
    if result.is_ok()
        || matches!(
            result,
            Err(session::Error::Query {
                code: "TRANSFER_PENDING"
            })
        )
    {
        notify_inbox(window.app_handle(), None);
        for view in window.webview_windows().into_values() {
            if authorized(&view).is_ok() {
                let _ =
                    view.eval("window.dispatchEvent(new Event('folderweave-hub-roots-changed'))");
            }
        }
    }
    result
}

#[tauri::command]
pub async fn hub_inbox_read(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: collection::Query,
) -> DesktopResult<collection::View> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_inbox_read(&session, query)).await
}
#[tauri::command]
pub async fn hub_inbox_edit(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: collection::Input,
    guard: HubWriteGuard,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let state = blocking(move || host.hub_inbox_edit(&session, input, guard)).await?;
    notify_inbox(window.app_handle(), Some(window.label()));
    Ok(state)
}
#[tauri::command]
pub async fn hub_inbox_watch(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
    folder_id: String,
    enabled: bool,
    guard: HubWriteGuard,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let app = window.app_handle().clone();
    let state = blocking(move || {
        host.hub_inbox_watch(
            &session,
            collection::Request {
                project_id,
                folder_id,
                enabled,
            },
            guard,
            std::sync::Arc::new(move || notify_inbox(&app, None)),
        )
    })
    .await?;
    notify_inbox(window.app_handle(), Some(window.label()));
    Ok(state)
}

#[tauri::command]
pub async fn hub_versions_read(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: session::workbench_hub::targets::versions::Query,
) -> DesktopResult<session::workbench_hub::targets::versions::View> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_versions_read_with(&session,query,|progress|{
        if let Ok(detail)=serde_json::to_string(&progress) {
            let _=window.eval(format!("window.dispatchEvent(new CustomEvent('folderweave-versions-progress',{{detail:{detail}}}))"));
        }
    })).await
}

#[tauri::command]
pub async fn hub_versions_progress(
    window: WebviewWindow,
    version: u32,
    session: String,
    job_id: String,
) -> DesktopResult<Option<session::workbench_hub::targets::versions::Progress>> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_versions_progress(&session, &job_id)).await
}

#[tauri::command]
pub async fn hub_versions_cancel(
    window: WebviewWindow,
    version: u32,
    session: String,
    job_id: String,
) -> DesktopResult<bool> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_versions_cancel(&session, &job_id)).await
}

#[tauri::command]
pub async fn hub_versions_edit(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: session::workbench_hub::targets::versions::Input,
    guard: HubWriteGuard,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    change_and_notify(&window, Notice::Public, move || {
        host.hub_versions_edit(&session, input, guard)
    })
    .await
}

#[tauri::command]
pub async fn hub_reference_candidates(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: session::workbench_hub::targets::references::CandidatesQuery,
) -> DesktopResult<session::workbench_hub::targets::references::CandidatesReply> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_reference_candidates(&session, query)).await
}

#[tauri::command]
pub async fn hub_reference_entries(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: session::workbench_hub::targets::references::EntriesQuery,
) -> DesktopResult<session::workbench_hub::targets::references::EntriesReply> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_reference_entries(&session, query)).await
}

#[tauri::command]
pub async fn hub_canvas_targets(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: session::workbench_hub::targets::TodoTargetsQuery,
) -> DesktopResult<session::workbench_hub::targets::CanvasTargets> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_canvas_targets(&session, query)).await
}

#[tauri::command]
pub async fn hub_todo_targets(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: session::workbench_hub::targets::TodoTargetsQuery,
) -> DesktopResult<session::workbench_hub::targets::TodoTargets> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_todo_targets(&session, query)).await
}

#[tauri::command]
pub async fn hub_state_read(
    window: WebviewWindow,
    version: u32,
    session: String,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_state_read(&session)).await
}

#[tauri::command]
pub async fn hub_project_create(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: HubProjectCreateInput,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_project_create(&session, input)).await
}

#[tauri::command]
pub async fn hub_project_public(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: session::workbench_hub::targets::versions::public::Read,
) -> DesktopResult<session::workbench_hub::targets::versions::public::Reply> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_project_public(&session, query)).await
}

#[tauri::command]
pub async fn hub_schedule_preview(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: session::workbench_hub::schedule::Query,
) -> DesktopResult<session::workbench_hub::schedule::Preview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_schedule_preview(&session, query)).await
}

#[tauri::command]
pub async fn hub_schedule_apply(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: session::workbench_hub::schedule::Input,
    guard: HubWriteGuard,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_schedule_apply(&session, input, guard)).await
}

#[tauri::command]
pub async fn hub_project_relation(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: session::workbench_hub::projects::Relation,
    guard: HubWriteGuard,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    change_and_notify(&window, Notice::Public, move || {
        host.hub_project_relation(&session, input, guard)
    })
    .await
}

#[tauri::command]
pub async fn hub_project_update(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
    input: HubProjectUpdateInput,
    guard: Option<HubWriteGuard>,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || {
        host.project_update(
            &session,
            &project_id,
            input,
            guard.ok_or(weave_app::workspace::WorkspaceError::StaleRevision)?,
        )
    })
    .await
}

#[tauri::command]
pub async fn hub_project_delete(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
    guard: Option<HubWriteGuard>,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    change_roots(&window, move || {
        host.project_remove(
            &session,
            &project_id,
            guard.ok_or(weave_app::workspace::WorkspaceError::StaleRevision)?,
        )
    })
    .await
}

#[tauri::command]
pub async fn hub_project_restore(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
    guard: Option<HubWriteGuard>,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    change_roots(&window, move || {
        host.hub_project_restore(
            &session,
            &project_id,
            guard.ok_or(weave_app::workspace::WorkspaceError::StaleRevision)?,
        )
    })
    .await
}

#[tauri::command]
pub async fn hub_project_touch(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_project_touch(&session, &project_id)).await
}

#[tauri::command]
pub async fn hub_project_link_folder(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
    kind: Option<String>,
) -> DesktopResult<Option<HubState>> {
    require_v1(version)?;
    let host = authorized(&window)?;
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        host.hub_require_writable_project(&session, &project_id)?;
        let selected = rfd::AsyncFileDialog::new()
            .set_parent(&window)
            .pick_folder()
            .await;
        let Some(handle) = selected else {
            return Ok(None);
        };
        let path = handle.path().to_path_buf();
        change_roots(&window, move || {
            host.hub_project_link_folder_path(&session, &project_id, &path, kind.as_deref())
                .map(Some)
        })
        .await
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (host, session, project_id, kind);
        Err(weave_app::browser::BrowseError::AccessDenied.into())
    }
}

#[tauri::command]
pub async fn hub_pick_parent_folder(
    window: WebviewWindow,
    version: u32,
    session: String,
) -> DesktopResult<Option<HubParentPick>> {
    require_v1(version)?;
    let host = authorized(&window)?;
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        let _ = host.hub_require_writable(&session)?;
        let selected = rfd::AsyncFileDialog::new()
            .set_parent(&window)
            .pick_folder()
            .await;
        let Some(handle) = selected else {
            return Ok(None);
        };
        let path = handle.path().to_path_buf();
        blocking(move || host.hub_register_parent_pick(&session, path).map(Some)).await
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (host, session);
        Err(weave_app::browser::BrowseError::AccessDenied.into())
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn hub_project_create_folder(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
    parent_token: String,
    folder_name: String,
    subfolders: Option<Vec<String>>,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let subfolders = subfolders.unwrap_or_default();
    change_roots(&window, move || {
        host.hub_project_create_folder(
            &session,
            &project_id,
            &parent_token,
            &folder_name,
            subfolders,
        )
    })
    .await
}

#[tauri::command]
pub async fn hub_project_unlink_folder(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
    folder_id: String,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    change_roots(&window, move || {
        host.hub_project_unlink_folder(&session, &project_id, &folder_id)
    })
    .await
}

#[tauri::command]
pub async fn hub_project_open_folder(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
    folder_id: String,
) -> DesktopResult<Page> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_project_open_folder(&session, &project_id, &folder_id)).await
}

#[tauri::command]
pub async fn hub_contact_upsert(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: contacts::ContactInput,
    guard: HubWriteGuard,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_contact_upsert(&session, input, guard)).await
}

#[tauri::command]
pub async fn hub_contact_assign(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: contacts::AssignmentInput,
    guard: HubWriteGuard,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_contact_assign(&session, input, guard)).await
}

#[tauri::command]
pub async fn hub_contact_unassign(
    window: WebviewWindow,
    version: u32,
    session: String,
    assignment_id: String,
    guard: HubWriteGuard,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_contact_unassign(&session, &assignment_id, guard)).await
}

#[tauri::command]
pub async fn hub_contact_delete(
    window: WebviewWindow,
    version: u32,
    session: String,
    contact_id: String,
    guard: HubWriteGuard,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_contact_delete(&session, &contact_id, guard)).await
}

#[tauri::command]
pub async fn hub_contact_reviews(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: contacts::ReviewsQuery,
) -> DesktopResult<Vec<contacts::SavedReview>> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_contact_reviews(&session, query)).await
}

#[tauri::command]
pub async fn hub_contact_read(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: contacts::ContactQuery,
) -> DesktopResult<contacts::ContactDetail> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_contact_read(&session, query)).await
}

#[tauri::command]
pub async fn hub_contacts_import_preview(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: contacts::PreviewQuery,
) -> DesktopResult<contacts::ImportPreview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_contacts_import_preview(&session, query)).await
}

#[tauri::command]
pub async fn hub_contacts_import(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: contacts::ImportInput,
    guard: HubWriteGuard,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_contacts_import(&session, input, guard)).await
}

#[tauri::command]
pub async fn hub_project_template_prepare(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: project_template::Prepare,
) -> DesktopResult<project_template::Summary> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_project_template_prepare(&session, query)).await
}

#[tauri::command]
pub async fn hub_project_template_preview(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: project_template::Query,
) -> DesktopResult<project_template::Preview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_project_template_preview(&session, query)).await
}

#[tauri::command]
pub async fn hub_project_template_apply(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: project_template::Input,
    guard: HubWriteGuard,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_project_template_apply(&session, input, guard)).await
}

#[tauri::command]
pub async fn hub_project_template_export(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: project_template::Export,
    guard: HubWriteGuard,
) -> DesktopResult<project_template::Reply> {
    require_v1(version)?;
    let host = authorized(&window)?;
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        if let Some(reply) = host.hub_project_template_check(&session, &input, &guard)? {
            return Ok(reply);
        }
        let chosen = rfd::AsyncFileDialog::new()
            .set_parent(&window)
            .add_filter("织档项目模板", &["fwtemplate"])
            .set_file_name("项目模板.fwtemplate")
            .save_file()
            .await;
        let Some(file) = chosen else {
            return Err(session::Error::Query { code: "CANCELLED" });
        };
        let path = file.path().to_path_buf();
        blocking(move || host.hub_project_template_export_to(&session, &input, &guard, &path)).await
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (host, session, input, guard);
        Err(weave_app::browser::BrowseError::AccessDenied.into())
    }
}

#[tauri::command]
pub async fn hub_activity_read(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: activity::Query,
) -> DesktopResult<activity::View> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_activity_read(&session, query)).await
}
#[tauri::command]
pub async fn hub_activity_today(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: activity::Query,
) -> DesktopResult<activity::Today> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_activity_today(&session, query)).await
}
#[tauri::command]
pub async fn hub_activity_review_read(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: activity::ReviewQuery,
) -> DesktopResult<activity::Review> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_activity_review_read(&session, query)).await
}

#[tauri::command]
pub async fn hub_activity_add(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: activity::Input,
    guard: HubWriteGuard,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_activity_add(&session, input, guard)).await
}
#[tauri::command]
pub async fn hub_activity_report_preview(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: activity::ReportQuery,
) -> DesktopResult<activity::Preview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_activity_report_preview(&session, query)).await
}
#[tauri::command]
pub async fn hub_activity_report_export(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: activity::Export,
    guard: HubWriteGuard,
) -> DesktopResult<reports::Saved> {
    require_v1(version)?;
    let host = authorized(&window)?;
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        let (suggested, extension) =
            match host.hub_activity_report_check(&session, &input, &guard)? {
                Ok(choice) => choice,
                Err(saved) => return Ok(saved),
            };
        let chosen = rfd::AsyncFileDialog::new()
            .set_parent(&window)
            .add_filter("Report", &[extension])
            .set_file_name(suggested)
            .save_file()
            .await;
        let Some(file) = chosen else {
            return Err(session::Error::Query { code: "CANCELLED" });
        };
        let path = file.path().to_path_buf();
        blocking(move || host.hub_activity_report_export_to(&session, &input, &guard, &path)).await
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (host, session, input, guard);
        Err(session::Error::Query {
            code: "REPORT_UNAVAILABLE",
        })
    }
}
#[tauri::command]
pub async fn hub_annual_review_register(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: reports::ledger::Registration,
    guard: HubWriteGuard,
) -> DesktopResult<reports::ledger::Registered> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_annual_review_register(&session, input, guard)).await
}
#[tauri::command]
pub async fn hub_handoff_preview(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: handoff::Query,
) -> DesktopResult<handoff::Preview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_handoff_preview(&session, query)).await
}
#[tauri::command]
pub async fn hub_handoff_receipt_preview(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: handoff::ReceiptQuery,
) -> DesktopResult<handoff::Preview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_handoff_receipt_preview(&session, query)).await
}
#[tauri::command]
pub async fn hub_handoff_import_preview(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: handoff::ImportQuery,
) -> DesktopResult<handoff::Preview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_handoff_import_preview(&session, query)).await
}
#[tauri::command]
pub async fn hub_handoff_history(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: handoff::HistoryQuery,
) -> DesktopResult<handoff::History> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_handoff_history(&session, query)).await
}
#[tauri::command]
pub async fn hub_handoff_apply(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: handoff::Apply,
    guard: HubWriteGuard,
) -> DesktopResult<handoff::Applied> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_handoff_apply(&session, input, guard)).await
}
#[tauri::command]
pub async fn hub_handoff_abandon(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: handoff::Abandon,
    guard: HubWriteGuard,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_handoff_abandon(&session, input, guard)).await
}
#[tauri::command]
pub async fn hub_handoff_export(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: handoff::Export,
    guard: HubWriteGuard,
) -> DesktopResult<handoff::Saved> {
    require_v1(version)?;
    let host = authorized(&window)?;
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        let suggested = match host.hub_handoff_export_check(&session, &input, &guard)? {
            Ok(name) => name,
            Err(saved) => return Ok(saved),
        };
        let extension = suggested
            .rsplit_once('.')
            .ok_or(session::Error::Query {
                code: "INVALID_INPUT",
            })?
            .1
            .to_owned();
        let chosen = rfd::AsyncFileDialog::new()
            .set_parent(&window)
            .add_filter("交接", &[&extension])
            .set_file_name(suggested)
            .save_file()
            .await;
        let Some(file) = chosen else {
            return Err(session::Error::Query { code: "CANCELLED" });
        };
        let path = file.path().to_path_buf();
        blocking(move || host.hub_handoff_export_to(&session, &input, &guard, &path)).await
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (host, session, input, guard);
        Err(session::Error::Query {
            code: "UNSUPPORTED_PLATFORM",
        })
    }
}
#[tauri::command]
pub async fn hub_handoff_attachment_export(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: handoff::AttachmentExport,
    guard: HubWriteGuard,
) -> DesktopResult<handoff::Saved> {
    require_v1(version)?;
    let host = authorized(&window)?;
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        let suggested = match host.hub_handoff_attachment_export_check(&session, &input, &guard)? {
            Ok(name) => name,
            Err(saved) => return Ok(saved),
        };
        let extension = suggested
            .rsplit_once('.')
            .ok_or(session::Error::Query {
                code: "INVALID_INPUT",
            })?
            .1
            .to_owned();
        let chosen = rfd::AsyncFileDialog::new()
            .set_parent(&window)
            .add_filter("交接", &[&extension])
            .set_file_name(suggested)
            .save_file()
            .await;
        let Some(file) = chosen else {
            return Err(session::Error::Query { code: "CANCELLED" });
        };
        let path = file.path().to_path_buf();
        blocking(move || host.hub_handoff_attachment_export_to(&session, &input, &guard, &path))
            .await
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (host, session, input, guard);
        Err(session::Error::Query {
            code: "UNSUPPORTED_PLATFORM",
        })
    }
}
#[tauri::command]
pub async fn hub_annual_ledger_preview(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: reports::ledger::Query,
) -> DesktopResult<reports::ledger::Preview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_annual_ledger_preview(&session, query)).await
}
#[tauri::command]
pub async fn hub_annual_ledger_export(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: reports::ledger::Export,
    guard: HubWriteGuard,
) -> DesktopResult<reports::Saved> {
    require_v1(version)?;
    let host = authorized(&window)?;
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        let (suggested, extension) = match host.hub_annual_ledger_check(&session, &input, &guard)? {
            Ok(choice) => choice,
            Err(saved) => return Ok(saved),
        };
        let chosen = rfd::AsyncFileDialog::new()
            .set_parent(&window)
            .add_filter("Excel", &[extension])
            .set_file_name(suggested)
            .save_file()
            .await;
        let Some(file) = chosen else {
            return Err(session::Error::Query { code: "CANCELLED" });
        };
        let path = file.path().to_path_buf();
        blocking(move || host.hub_annual_ledger_export_to(&session, &input, &guard, &path)).await
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (host, session, input, guard);
        Err(session::Error::Query {
            code: "REPORT_UNAVAILABLE",
        })
    }
}
#[tauri::command]
pub async fn hub_process_report_preview(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: delivery::process::Query,
) -> DesktopResult<delivery::process::Preview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_process_report_preview(&session, query)).await
}
#[tauri::command]
pub async fn hub_process_report_export(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: delivery::process::Export,
    guard: HubWriteGuard,
) -> DesktopResult<reports::Saved> {
    require_v1(version)?;
    let host = authorized(&window)?;
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        let (suggested, extension) =
            match host.hub_process_report_check(&session, &input, &guard)? {
                Ok(choice) => choice,
                Err(saved) => return Ok(saved),
            };
        let chosen = rfd::AsyncFileDialog::new()
            .set_parent(&window)
            .add_filter("Report", &[extension])
            .set_file_name(suggested)
            .save_file()
            .await;
        let Some(file) = chosen else {
            return Err(session::Error::Query { code: "CANCELLED" });
        };
        let path = file.path().to_path_buf();
        blocking(move || host.hub_process_report_export_to(&session, &input, &guard, &path)).await
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (host, session, input, guard);
        Err(session::Error::Query {
            code: "REPORT_UNAVAILABLE",
        })
    }
}
#[tauri::command]
pub async fn hub_canvas_share_preview(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: canvas_share::Query,
) -> DesktopResult<canvas_share::Preview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_canvas_share_preview(&session, query)).await
}
#[tauri::command]
pub async fn hub_canvas_share_export(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: canvas_share::Export,
    guard: HubWriteGuard,
) -> DesktopResult<reports::Saved> {
    require_v1(version)?;
    let host = authorized(&window)?;
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        let (suggested, extension) = match host.hub_canvas_share_check(&session, &input, &guard)? {
            Ok(choice) => choice,
            Err(saved) => return Ok(saved),
        };
        let chosen = rfd::AsyncFileDialog::new()
            .set_parent(&window)
            .add_filter("HTML", &[extension])
            .set_file_name(suggested)
            .save_file()
            .await;
        let Some(file) = chosen else {
            return Err(session::Error::Query { code: "CANCELLED" });
        };
        let path = file.path().to_path_buf();
        blocking(move || host.hub_canvas_share_export_to(&session, &input, &guard, &path)).await
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (host, session, input, guard);
        Err(session::Error::Query {
            code: "REPORT_UNAVAILABLE",
        })
    }
}
#[tauri::command]
pub async fn hub_word_template_preview(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: word_template::Query,
) -> DesktopResult<word_template::Preview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_word_template_preview(&session, query)).await
}

#[tauri::command]
pub async fn hub_word_template_export(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: word_template::Input,
    guard: HubWriteGuard,
) -> DesktopResult<word_template::Reply> {
    require_v1(version)?;
    let host = authorized(&window)?;
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        let suggested = match host.hub_word_template_check(&session, &input, &guard)? {
            Ok(name) => name,
            Err(reply) => return Ok(reply),
        };
        let chosen = rfd::AsyncFileDialog::new()
            .set_parent(&window)
            .add_filter("Word", &["docx"])
            .set_file_name(suggested)
            .save_file()
            .await;
        let Some(file) = chosen else {
            return Err(session::Error::Query { code: "CANCELLED" });
        };
        let path = file.path().to_path_buf();
        blocking(move || host.hub_word_template_export_to(&session, &input, &guard, &path)).await
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (host, session, input, guard);
        Err(weave_app::browser::BrowseError::AccessDenied.into())
    }
}

#[tauri::command]
pub async fn hub_contacts_export_preview(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: contacts::ExportQuery,
) -> DesktopResult<contacts::ExportPreview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_contacts_export_preview(&session, query)).await
}

#[tauri::command]
pub async fn hub_contacts_export(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: contacts::ExportQuery,
) -> DesktopResult<Option<contacts::ExportReply>> {
    require_v1(version)?;
    let host = authorized(&window)?;
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        host.hub_require_writable(&session)?;
        let ext = query.extension();
        let chosen = rfd::AsyncFileDialog::new()
            .set_parent(&window)
            .add_filter(if ext == "csv" { "CSV" } else { "vCard" }, &[ext])
            .set_file_name(format!("通讯录.{ext}"))
            .save_file()
            .await;
        let Some(file) = chosen else {
            return Ok(None);
        };
        let path = file.path().to_path_buf();
        blocking(move || {
            host.hub_contacts_export_to(&session, query, &path)
                .map(Some)
        })
        .await
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (host, session, query);
        Err(weave_app::browser::BrowseError::AccessDenied.into())
    }
}

#[tauri::command]
pub async fn hub_todo_detail(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: todo_details::Query,
) -> DesktopResult<todo_details::Detail> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_todo_detail(&session, query)).await
}

#[tauri::command]
pub async fn hub_todo_upsert(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: HubTodoUpsertInput,
    guard: HubWriteGuard,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_todo_upsert(&session, input, guard)).await
}

#[tauri::command]
pub async fn hub_todo_delete(
    window: WebviewWindow,
    version: u32,
    session: String,
    todo_id: String,
    guard: HubWriteGuard,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_todo_delete(&session, &todo_id, guard)).await
}

#[tauri::command]
pub async fn hub_note_upsert(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: HubNoteUpsertInput,
    guard: HubWriteGuard,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_note_upsert(&session, input, guard)).await
}

#[tauri::command]
pub async fn hub_note_delete(
    window: WebviewWindow,
    version: u32,
    session: String,
    note_id: String,
    guard: HubWriteGuard,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_note_delete(&session, &note_id, guard)).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn hub_note_to_todo(
    window: WebviewWindow,
    version: u32,
    session: String,
    note_id: String,
    project_id: Option<String>,
    due_date: Option<String>,
    priority: Option<String>,
    guard: Option<HubWriteGuard>,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || {
        host.hub_note_to_todo(
            &session,
            &note_id,
            project_id.as_deref(),
            due_date.as_deref(),
            priority.as_deref(),
            guard,
        )
    })
    .await
}

#[tauri::command]
pub async fn hub_knowledge_draft_save(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: knowledge::drafts::Save,
) -> DesktopResult<knowledge::drafts::Saved> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.knowledge_draft_save(&session, query)).await
}

#[tauri::command]
pub async fn hub_knowledge_draft_read(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: knowledge::drafts::Query,
) -> DesktopResult<knowledge::drafts::List> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.knowledge_draft_read(&session, query)).await
}

#[tauri::command]
pub async fn hub_knowledge_draft_clear(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: knowledge::drafts::Clear,
) -> DesktopResult<bool> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.knowledge_draft_clear(&session, query)).await
}

#[tauri::command]
pub async fn hub_knowledge_attachment(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: knowledge::assets::Query,
) -> DesktopResult<knowledge::assets::Attachment> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.knowledge_attachment(&session, query)).await
}

#[tauri::command]
pub async fn hub_knowledge_upsert(
    window: WebviewWindow,
    version: u32,
    session: String,
    guard: Option<HubWriteGuard>,
    input: HubKnowledgeUpsertInput,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || {
        host.knowledge_upsert(
            &session,
            input,
            guard.ok_or(weave_app::workspace::WorkspaceError::StaleRevision)?,
        )
    })
    .await
}

#[tauri::command]
pub async fn hub_knowledge_trash(
    window: WebviewWindow,
    version: u32,
    session: String,
    guard: Option<HubWriteGuard>,
    page_id: String,
    restore: Option<bool>,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let restore = restore.unwrap_or(false);
    blocking(move || {
        host.knowledge_trash(
            &session,
            &page_id,
            restore,
            guard.ok_or(weave_app::workspace::WorkspaceError::StaleRevision)?,
        )
    })
    .await
}

#[tauri::command]
pub async fn hub_knowledge_delete(
    window: WebviewWindow,
    version: u32,
    session: String,
    guard: Option<HubWriteGuard>,
    page_id: String,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || {
        host.knowledge_delete(
            &session,
            &page_id,
            guard.ok_or(weave_app::workspace::WorkspaceError::StaleRevision)?,
        )
    })
    .await
}

#[tauri::command]
pub async fn hub_knowledge_restore_version(
    window: WebviewWindow,
    version: u32,
    session: String,
    guard: Option<HubWriteGuard>,
    page_id: String,
    version_id: String,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || {
        host.knowledge_restore_version(
            &session,
            &page_id,
            &version_id,
            guard.ok_or(weave_app::workspace::WorkspaceError::StaleRevision)?,
        )
    })
    .await
}

#[tauri::command]
pub async fn hub_library_type_upsert(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: HubLibraryTypeUpsertInput,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_library_type_upsert(&session, input)).await
}

#[tauri::command]
pub async fn hub_library_item_upsert(
    window: WebviewWindow,
    version: u32,
    session: String,
    guard: HubWriteGuard,
    input: HubLibraryItemUpsertInput,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.library_item_upsert(&session, input, guard)).await
}

#[tauri::command]
pub async fn hub_library_item_delete(
    window: WebviewWindow,
    version: u32,
    session: String,
    guard: HubWriteGuard,
    item_id: String,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    change_roots(&window, move || {
        host.library_item_delete(&session, &item_id, guard)
    })
    .await
}

#[tauri::command]
pub async fn hub_library_attach_file(
    window: WebviewWindow,
    version: u32,
    session: String,
    item_id: String,
    storage_mode: Option<String>,
) -> DesktopResult<Option<HubState>> {
    require_v1(version)?;
    let host = authorized(&window)?;
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        host.hub_require_writable_library_item(&session, &item_id)?;
        let selected = rfd::AsyncFileDialog::new()
            .set_parent(&window)
            .pick_file()
            .await;
        let Some(handle) = selected else {
            return Ok(None);
        };
        let path = handle.path().to_path_buf();
        blocking(move || {
            host.hub_library_attach_file_path(&session, &item_id, &path, storage_mode.as_deref())
                .map(Some)
        })
        .await
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (host, session, item_id, storage_mode);
        Err(weave_app::browser::BrowseError::AccessDenied.into())
    }
}

#[tauri::command]
pub async fn hub_seed_samples(
    window: WebviewWindow,
    version: u32,
    session: String,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_seed_samples(&session)).await
}

#[tauri::command]
pub async fn hub_prefs_save(
    window: WebviewWindow,
    version: u32,
    session: String,
    prefs: HubPrefs,
    guard: HubWriteGuard,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    save_visibility(&window, move || {
        host.save_display_preferences(&session, prefs, guard)
    })
    .await
}

#[tauri::command]
pub async fn hub_backup_create(
    window: WebviewWindow,
    version: u32,
    session: String,
    label: Option<String>,
) -> DesktopResult<HubBackupRecord> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_backup_create(&session, label.as_deref())).await
}

#[tauri::command]
pub async fn hub_backup_restore(
    window: WebviewWindow,
    version: u32,
    session: String,
    backup_id: String,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    change_roots(&window, move || {
        host.hub_backup_restore(&session, &backup_id)
    })
    .await
}

#[tauri::command]
pub async fn hub_package_export(
    window: WebviewWindow,
    version: u32,
    session: String,
    options: Option<HubPackageExportOptions>,
    passphrase: Option<String>,
) -> DesktopResult<Option<HubPackageExportResult>> {
    require_v1(version)?;
    let host = authorized(&window)?;
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        host.hub_require_session(&session)?;
        let selected = rfd::AsyncFileDialog::new()
            .set_parent(&window)
            .pick_folder()
            .await;
        let Some(handle) = selected else {
            return Ok(None);
        };
        let path = handle.path().to_path_buf();
        let mut resolved_options = options.unwrap_or_default();
        if resolved_options.passphrase.is_none() {
            resolved_options.passphrase = passphrase;
        }
        blocking(move || {
            host.hub_package_export_to(&session, &path, &resolved_options)
                .map(Some)
        })
        .await
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (host, session, options, passphrase);
        Err(weave_app::browser::BrowseError::AccessDenied.into())
    }
}

#[tauri::command]
pub async fn hub_package_import(
    window: WebviewWindow,
    version: u32,
    session: String,
    passphrase: Option<String>,
) -> DesktopResult<Option<HubPackageImportResult>> {
    require_v1(version)?;
    let host = authorized(&window)?;
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        let _ = host.hub_require_writable(&session)?;
        let selected = rfd::AsyncFileDialog::new()
            .set_parent(&window)
            .pick_folder()
            .await;
        let Some(handle) = selected else {
            return Ok(None);
        };
        let path = handle.path().to_path_buf();
        change_roots(&window, move || {
            host.hub_package_import_from(&session, &path, passphrase.as_deref())
                .map(Some)
        })
        .await
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (host, session, passphrase);
        Err(weave_app::browser::BrowseError::AccessDenied.into())
    }
}

#[tauri::command]
pub async fn hub_import_legacy_project(
    window: WebviewWindow,
    version: u32,
    session: String,
) -> DesktopResult<Option<HubState>> {
    require_v1(version)?;
    let host = authorized(&window)?;
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        let _ = host.hub_require_writable(&session)?;
        let selected = rfd::AsyncFileDialog::new()
            .set_parent(&window)
            .pick_folder()
            .await;
        let Some(handle) = selected else {
            return Ok(None);
        };
        let path = handle.path().to_path_buf();
        change_roots(&window, move || {
            host.hub_import_legacy_project_from(&session, &path)
                .map(Some)
        })
        .await
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (host, session);
        Err(weave_app::browser::BrowseError::AccessDenied.into())
    }
}

#[tauri::command]
pub async fn hub_export_csv(
    window: WebviewWindow,
    version: u32,
    session: String,
    default_name: String,
    content: String,
) -> DesktopResult<Option<HubCsvExportResult>> {
    require_v1(version)?;
    let host = authorized(&window)?;
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        host.hub_require_session(&session)?;
        let safe_name = sanitize_csv_filename(&default_name);
        let selected = rfd::AsyncFileDialog::new()
            .set_parent(&window)
            .add_filter("CSV", &["csv"])
            .set_file_name(&safe_name)
            .save_file()
            .await;
        let Some(handle) = selected else {
            return Ok(None);
        };
        let path = handle.path().to_path_buf();
        blocking(move || host.hub_export_csv_to(&session, &path, &content).map(Some)).await
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (host, session, default_name, content);
        Err(weave_app::browser::BrowseError::AccessDenied.into())
    }
}

#[tauri::command]
pub async fn hub_search(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: session::workbench_hub::targets::unified::Query,
) -> DesktopResult<session::workbench_hub::targets::unified::View> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || {
        host.hub_search(
            &session,
            query,
            std::sync::Arc::new(move || {
                let _ = window
                    .eval("window.dispatchEvent(new Event('folderweave-hub-search-changed'))");
            }),
        )
    })
    .await
}

#[tauri::command]
pub async fn hub_search_resolve(
    window: WebviewWindow,
    version: u32,
    session: String,
    job_id: String,
    generation: String,
    hit_id: String,
) -> DesktopResult<session::workbench_hub::targets::unified::Hit> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_search_resolve(&session, &job_id, &generation, &hit_id)).await
}

#[tauri::command]
pub async fn hub_search_cancel(
    window: WebviewWindow,
    version: u32,
    session: String,
    job_id: String,
) -> DesktopResult<bool> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_search_cancel(&session, &job_id)).await
}

#[tauri::command]
pub async fn hub_folder_page(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: session::workbench_hub::targets::pages::Query,
) -> DesktopResult<session::workbench_hub::targets::pages::View> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_folder_page(&session, query)).await
}

#[tauri::command(rename_all = "camelCase")]
#[allow(clippy::too_many_arguments)]
pub async fn hub_project_folder_entries(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
    folder_id: String,
    rel_path: Option<Vec<String>>,
    show_hidden: Option<bool>,
    include_name: Option<String>,
) -> DesktopResult<crate::session::workbench_hub::HubFolderEntriesReply> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let rel = rel_path.unwrap_or_default();
    let hidden = show_hidden.unwrap_or(false);
    blocking(move || {
        host.hub_project_folder_entries(
            &session,
            &project_id,
            &folder_id,
            rel,
            hidden,
            include_name.as_deref(),
        )
    })
    .await
}

#[tauri::command]
pub async fn hub_project_folder_reveal(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
    folder_id: String,
    rel_path: Option<Vec<String>>,
    action: Option<String>,
) -> DesktopResult<()> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let rel = rel_path.unwrap_or_default();
    let act = action
        .filter(|a| matches!(a.as_str(), "open" | "reveal"))
        .ok_or(session::Error::Query {
            code: "INVALID_INPUT",
        })?;
    blocking(move || {
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        {
            host.hub_project_folder_reveal(&window, &session, &project_id, &folder_id, rel, &act)
        }
        #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
        {
            host.hub_project_folder_reveal(&session, &project_id, &folder_id, rel, &act)
        }
    })
    .await
}

#[tauri::command]
pub async fn hub_project_file_preview(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
    folder_id: String,
    rel_path: Vec<String>,
    proof: Option<session::workbench_hub::targets::external::PreviewProof>,
) -> DesktopResult<crate::session::workbench_hub::HubFilePreviewReply> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || match proof {
        Some(proof) => host.hub_project_file_preview_checked(
            &session,
            &project_id,
            &folder_id,
            rel_path,
            Some(proof),
        ),
        None => host.hub_project_file_preview(&session, &project_id, &folder_id, rel_path),
    })
    .await
}

#[tauri::command]
pub async fn hub_project_folder_summary(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
    folder_id: String,
    rel_path: Option<Vec<String>>,
    show_hidden: Option<bool>,
) -> DesktopResult<crate::session::workbench_hub::HubFolderSummaryReply> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let rel = rel_path.unwrap_or_default();
    let hidden = show_hidden.unwrap_or(false);
    blocking(move || {
        host.hub_project_folder_summary(&session, &project_id, &folder_id, rel, hidden)
    })
    .await
}

#[tauri::command]
pub async fn hub_canvas_image_read(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
    card_id: String,
    attachment_id: String,
) -> DesktopResult<String> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_canvas_image_read(&session, &project_id, &card_id, &attachment_id))
        .await
}

#[tauri::command]
pub async fn hub_project_canvas_meta_save(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
    canvas_meta: crate::session::workbench_hub::HubProjectCanvasMeta,
    guard: HubWriteGuard,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    save_visibility(&window, move || {
        host.save_canvas_visibility(&session, &project_id, canvas_meta, guard)
    })
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn hub_project_folder_create_item(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
    folder_id: String,
    parent_rel_path: Option<Vec<String>>,
    kind: String,
    name: String,
) -> DesktopResult<crate::session::workbench_hub::HubDirEntry> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let rel = parent_rel_path.unwrap_or_default();
    blocking(move || {
        host.hub_project_folder_create_item(&session, &project_id, &folder_id, rel, &kind, &name)
    })
    .await
}

#[tauri::command]
pub async fn hub_project_item_copy_text(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
    folder_id: String,
    rel_path: Option<Vec<String>>,
    mode: String,
) -> DesktopResult<String> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let rel = rel_path.unwrap_or_default();
    blocking(move || host.hub_project_item_copy_text(&session, &project_id, &folder_id, rel, &mode))
        .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn hub_project_item_move(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
    src_folder_id: String,
    src_rel_path: Vec<String>,
    dst_folder_id: String,
    dst_rel_path: Option<Vec<String>>,
) -> DesktopResult<()> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let dst_rel = dst_rel_path.unwrap_or_default();
    blocking(move || {
        host.hub_project_item_move(
            &session,
            &project_id,
            &src_folder_id,
            src_rel_path,
            &dst_folder_id,
            dst_rel,
        )
    })
    .await
}

#[tauri::command]
pub async fn hub_project_item_trash(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
    folder_id: String,
    rel_path: Vec<String>,
) -> DesktopResult<()> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_project_item_trash(&session, &project_id, &folder_id, rel_path)).await
}

#[tauri::command]
pub async fn hub_project_folder_save_template(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
    folder_id: String,
    rel_path: Option<Vec<String>>,
    template_name: String,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let rel = rel_path.unwrap_or_default();
    blocking(move || {
        host.hub_project_folder_save_template(
            &session,
            &project_id,
            &folder_id,
            rel,
            &template_name,
        )
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_changes_invalidate_peers_only_when_the_change_commits() {
        let mut received = vec![];
        let mut send = |result| {
            publish_change(
                Notice::Public,
                result,
                "origin",
                [("origin".into(), 0), ("peer".into(), 1)],
                |view, script| received.push((view, script.to_owned())),
            )
        };
        assert!(send(Err(WorkspaceError::StaleRevision.into())).is_err());
        send(Ok(())).unwrap();
        assert_eq!(
            received,
            [(
                1,
                "window.dispatchEvent(new Event('folderweave-hub-public-changed'))".to_owned()
            )]
        );
    }

    #[test]
    fn root_notices_after_partial_revocation_also_clear_the_origin() {
        let mut recipients = Vec::new();
        let result: DesktopResult<()> = publish_change(
            Notice::Roots,
            Err(session::Error::Query {
                code: "ROOTS_REVOKED",
            }),
            "origin",
            [("origin".into(), 0), ("peer".into(), 1)],
            |view, _| recipients.push(view),
        );
        assert!(matches!(
            result,
            Err(session::Error::Query {
                code: "ROOTS_REVOKED"
            })
        ));
        assert_eq!(recipients, [0, 1]);
    }

    #[test]
    fn root_notices_are_payload_free_only_after_commit_and_only_to_other_windows() {
        let mut received = vec![];
        let mut publish = |result| {
            publish_change(
                Notice::Roots,
                result,
                "origin",
                [("origin".into(), 0), ("peer".into(), 1)],
                |view, script| received.push((view, script.to_owned())),
            )
        };
        assert!(publish(Err(WorkspaceError::StorageError.into())).is_err());
        assert_eq!(publish(Ok(13)).unwrap(), 13);
        assert_eq!(
            received,
            [(
                1,
                "window.dispatchEvent(new Event('folderweave-hub-roots-changed'))".to_owned()
            )]
        );
    }
}

#[tauri::command]
pub async fn hub_external_action(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: session::workbench_hub::targets::external::Query,
) -> DesktopResult<session::workbench_hub::targets::HubTarget> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_external_action(&window, &session, query)).await
}

#[tauri::command]
pub async fn hub_external_copy_text(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: session::workbench_hub::targets::external::CopyQuery,
) -> DesktopResult<()> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_external_copy_text(&window, &session, query)).await
}

#[tauri::command]
pub async fn hub_library_pick(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: library_import::PickQuery,
) -> DesktopResult<Option<library_import::Pick>> {
    require_v1(version)?;
    let host = authorized(&window)?;
    host.hub_require_writable(&session)?;
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        if query.drop {
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            return blocking(move || {
                let Some(path) = library_import::drop::pick(window)? else {
                    return Ok(None);
                };
                host.hub_register_library_pick(&session, query, path)
                    .map(Some)
            })
            .await;
            #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
            return Err(session::Error::Query {
                code: "DROP_UNAVAILABLE",
            });
        }
        let Some(handle) = rfd::AsyncFileDialog::new()
            .set_parent(&window)
            .pick_folder()
            .await
        else {
            return Ok(None);
        };
        let path = handle.path().to_path_buf();
        blocking(move || {
            host.hub_register_library_pick(&session, query, path)
                .map(Some)
        })
        .await
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = query;
        Err(weave_app::browser::BrowseError::AccessDenied.into())
    }
}
#[tauri::command]
pub async fn hub_library_import_preview(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: library_import::Query,
) -> DesktopResult<library_import::Preview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_library_import_preview(&session, query)).await
}
#[tauri::command]
pub async fn hub_library_import_apply(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: library_import::Input,
    guard: HubWriteGuard,
) -> DesktopResult<library_import::Reply> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_library_import_apply(&session, input, guard)).await
}
#[tauri::command]
pub async fn hub_library_sources(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: library_import::SourcesQuery,
) -> DesktopResult<library_import::Sources> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_library_sources(&session, query)).await
}

#[tauri::command]
pub async fn hub_standards_preview(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: standards::PreviewQuery,
) -> DesktopResult<standards::Preview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_standards_preview(&session, query)).await
}

#[tauri::command]
pub async fn hub_standards_apply(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: standards::Confirm,
    guard: HubWriteGuard,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_standards_apply(&session, input, guard)).await
}

#[tauri::command]
pub async fn hub_standard_impact(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: standards::ImpactQuery,
) -> DesktopResult<standards::Impact> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_standard_impact(&session, query)).await
}

#[tauri::command]
pub async fn hub_standard_replace(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: standards::Replace,
    guard: HubWriteGuard,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_standard_replace(&session, input, guard)).await
}

#[tauri::command]
pub async fn hub_standard_reminders(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: standards::Query,
) -> DesktopResult<standards::Reminders> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_standard_reminders(&session, query)).await
}

#[tauri::command]
pub async fn hub_knowledge_reading_copy(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: knowledge::copies::Query,
) -> DesktopResult<Option<reports::Saved>> {
    require_v1(version)?;
    let host = authorized(&window)?;
    host.hub_require_session(&session)?;
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        let ext = query.extension();
        let Some(file) = rfd::AsyncFileDialog::new()
            .set_parent(&window)
            .add_filter("Knowledge", &[ext])
            .set_file_name(format!("织档-阅读副本.{ext}"))
            .save_file()
            .await
        else {
            return Ok(None);
        };
        let path = file.path().to_path_buf();
        blocking(move || {
            host.knowledge_reading_copy(&session, query, &path)
                .map(Some)
        })
        .await
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (host, session, query);
        Err(session::Error::Query {
            code: "UNSUPPORTED_PLATFORM",
        })
    }
}

#[tauri::command]
pub async fn hub_markdown_directory(
    window: WebviewWindow,
    version: u32,
    session: String,
) -> DesktopResult<Option<knowledge::external::Listing>> {
    require_v1(version)?;
    let host = authorized(&window)?;
    host.hub_require_session(&session)?;
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        let Some(folder) = rfd::AsyncFileDialog::new()
            .set_parent(&window)
            .pick_folder()
            .await
        else {
            return Ok(None);
        };
        let path = folder.path().to_path_buf();
        blocking(move || host.markdown_directory(&session, path).map(Some)).await
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (host, session);
        Err(session::Error::Query {
            code: "UNSUPPORTED_PLATFORM",
        })
    }
}
#[tauri::command]
pub async fn hub_markdown_document(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: knowledge::external::Request,
) -> DesktopResult<weave_app::knowledge::external_md::ExternalMarkdownDoc> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.markdown_document(&session, query)).await
}

#[tauri::command]
pub async fn hub_delivery_compare(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: delivery::Pair,
) -> DesktopResult<Vec<delivery::Difference>> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_delivery_compare(&session, query)).await
}
