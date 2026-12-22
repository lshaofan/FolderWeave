use super::*;
use session::workbench_hub::{
    sanitize_csv_filename, HubBackupRecord, HubCsvExportResult, HubKnowledgeUpsertInput,
    HubLibraryItemUpsertInput, HubLibraryTypeUpsertInput, HubNoteUpsertInput,
    HubPackageExportOptions, HubPackageExportResult, HubPackageImportResult, HubParentPick,
    HubPrefs, HubProjectCreateInput, HubProjectUpdateInput, HubState, HubTodoUpsertInput,
};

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
pub async fn hub_project_update(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
    input: HubProjectUpdateInput,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_project_update(&session, &project_id, input)).await
}

#[tauri::command]
pub async fn hub_project_delete(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_project_delete(&session, &project_id)).await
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
        blocking(move || {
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
    blocking(move || {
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
    blocking(move || host.hub_project_unlink_folder(&session, &project_id, &folder_id)).await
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
pub async fn hub_todo_upsert(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: HubTodoUpsertInput,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_todo_upsert(&session, input)).await
}

#[tauri::command]
pub async fn hub_todo_delete(
    window: WebviewWindow,
    version: u32,
    session: String,
    todo_id: String,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_todo_delete(&session, &todo_id)).await
}

#[tauri::command]
pub async fn hub_note_upsert(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: HubNoteUpsertInput,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_note_upsert(&session, input)).await
}

#[tauri::command]
pub async fn hub_note_delete(
    window: WebviewWindow,
    version: u32,
    session: String,
    note_id: String,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_note_delete(&session, &note_id)).await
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
        )
    })
    .await
}

#[tauri::command]
pub async fn hub_knowledge_upsert(
    window: WebviewWindow,
    version: u32,
    session: String,
    input: HubKnowledgeUpsertInput,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_knowledge_upsert(&session, input)).await
}

#[tauri::command]
pub async fn hub_knowledge_trash(
    window: WebviewWindow,
    version: u32,
    session: String,
    page_id: String,
    restore: Option<bool>,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let restore = restore.unwrap_or(false);
    blocking(move || host.hub_knowledge_trash(&session, &page_id, restore)).await
}

#[tauri::command]
pub async fn hub_knowledge_delete(
    window: WebviewWindow,
    version: u32,
    session: String,
    page_id: String,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_knowledge_delete(&session, &page_id)).await
}

#[tauri::command]
pub async fn hub_knowledge_restore_version(
    window: WebviewWindow,
    version: u32,
    session: String,
    page_id: String,
    version_id: String,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_knowledge_restore_version(&session, &page_id, &version_id)).await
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
    input: HubLibraryItemUpsertInput,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_library_item_upsert(&session, input)).await
}

#[tauri::command]
pub async fn hub_library_item_delete(
    window: WebviewWindow,
    version: u32,
    session: String,
    item_id: String,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_library_item_delete(&session, &item_id)).await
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
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_prefs_save(&session, prefs)).await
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
    blocking(move || host.hub_backup_restore(&session, &backup_id)).await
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
        blocking(move || {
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
        blocking(move || {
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
pub async fn hub_project_folder_entries(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
    folder_id: String,
    rel_path: Option<Vec<String>>,
    show_hidden: Option<bool>,
) -> DesktopResult<crate::session::workbench_hub::HubFolderEntriesReply> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let rel = rel_path.unwrap_or_default();
    let hidden = show_hidden.unwrap_or(false);
    blocking(move || {
        host.hub_project_folder_entries(&session, &project_id, &folder_id, rel, hidden)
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
    let act = action.unwrap_or_else(|| "open".to_owned());
    blocking(move || host.hub_project_folder_reveal(&session, &project_id, &folder_id, rel, &act))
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
) -> DesktopResult<crate::session::workbench_hub::HubFilePreviewReply> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_project_file_preview(&session, &project_id, &folder_id, rel_path))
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
pub async fn hub_project_canvas_meta_save(
    window: WebviewWindow,
    version: u32,
    session: String,
    project_id: String,
    canvas_meta: crate::session::workbench_hub::HubProjectCanvasMeta,
) -> DesktopResult<HubState> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.hub_project_canvas_meta_save(&session, &project_id, canvas_meta)).await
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
