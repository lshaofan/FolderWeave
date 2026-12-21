use super::*;
use session::knowledge_hub::{
    WireExternalMarkdownStatus, WireKnowledgeExportOptions, WireKnowledgeExportResult,
    WireLibraryItemList, WireRegisterLibraryItemInput,
};
use weave_app::{
    knowledge::blocks::KnowledgePage,
    library::{LibraryItem, LibraryScope},
};

#[tauri::command]
pub async fn knowledge_library_list(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: Option<String>,
    scope: Option<LibraryScope>,
) -> DesktopResult<WireLibraryItemList> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let cursor = cursor.unwrap_or_default();
    blocking(move || host.knowledge_library_list(&session, &cursor, scope)).await
}

#[tauri::command]
pub async fn knowledge_library_register(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: Option<String>,
    item: WireRegisterLibraryItemInput,
) -> DesktopResult<LibraryItem> {
    require_v1(version)?;
    if let Some(item_version) = item.version {
        require_v1(item_version)?;
    }
    let host = authorized(&window)?;
    let cursor = cursor.unwrap_or_default();
    blocking(move || host.knowledge_library_register(&session, &cursor, item)).await
}

#[tauri::command]
pub async fn knowledge_page_read(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: Option<String>,
    page_id: Option<String>,
) -> DesktopResult<KnowledgePage> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let cursor = cursor.unwrap_or_default();
    blocking(move || host.knowledge_page_read(&session, &cursor, page_id.as_deref())).await
}

#[tauri::command]
pub async fn knowledge_version_restore(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: Option<String>,
    page_id: String,
    version_id: Option<String>,
    backup_current: Option<bool>,
) -> DesktopResult<KnowledgePage> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let cursor = cursor.unwrap_or_default();
    let backup = backup_current.unwrap_or(true);
    blocking(move || {
        host.knowledge_version_restore(&session, &cursor, &page_id, version_id.as_deref(), backup)
    })
    .await
}

#[tauri::command]
pub async fn knowledge_external_markdown_status(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: Option<String>,
) -> DesktopResult<WireExternalMarkdownStatus> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let cursor = cursor.unwrap_or_default();
    blocking(move || host.knowledge_external_markdown_status(&session, &cursor)).await
}

#[tauri::command]
pub async fn knowledge_external_markdown_toggle_edit(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: Option<String>,
    enabled: bool,
    acknowledge_conflict_check: Option<bool>,
) -> DesktopResult<WireExternalMarkdownStatus> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let cursor = cursor.unwrap_or_default();
    let acknowledged = acknowledge_conflict_check.unwrap_or(false);
    blocking(move || {
        host.knowledge_external_markdown_toggle_edit(&session, &cursor, enabled, acknowledged)
    })
    .await
}

#[tauri::command]
pub async fn knowledge_bundle_export(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: Option<String>,
    options: Option<WireKnowledgeExportOptions>,
) -> DesktopResult<WireKnowledgeExportResult> {
    require_v1(version)?;
    let options = options.unwrap_or_default();
    if let Some(opt_version) = options.version {
        require_v1(opt_version)?;
    }
    let host = authorized(&window)?;
    let cursor = cursor.unwrap_or_default();
    blocking(move || host.knowledge_bundle_export(&session, &cursor, options)).await
}
