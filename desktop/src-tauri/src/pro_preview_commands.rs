use super::*;
use session::pro_preview::{
    WireAlbumSummary, WireAnnotationList, WireCadPoint, WireDiffReport, WireOcrIndexSettingsInput,
    WireOfflineConversionRequest, WireProAnnotation, WireSaveAnnotationInput,
};
use weave_app::pro_index::OcrIndexStatus;
use weave_preview::{
    cad::CadInspectView, compare_convert::ConversionResult, documents::DocumentPreview,
};

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn pro_preview_document_read(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    record_id: String,
    view_mode: Option<String>,
    format: Option<String>,
    page: Option<usize>,
    password: Option<String>,
) -> DesktopResult<DocumentPreview> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || {
        host.pro_preview_document_read(
            &session,
            &cursor,
            &record_id,
            view_mode.as_deref(),
            format.as_deref(),
            page,
            password.as_deref(),
        )
    })
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn pro_preview_cad_inspect(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    record_id: String,
    space: Option<String>,
    hidden_layers: Option<Vec<String>>,
    points: Option<Vec<WireCadPoint>>,
) -> DesktopResult<CadInspectView> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || {
        host.pro_preview_cad_inspect(
            &session,
            &cursor,
            &record_id,
            space.as_deref(),
            hidden_layers,
            points,
        )
    })
    .await
}

#[tauri::command]
pub async fn pro_preview_album_summary(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    show_gps: Option<bool>,
) -> DesktopResult<WireAlbumSummary> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.pro_preview_album_summary(&session, &cursor, show_gps.unwrap_or(false)))
        .await
}

#[tauri::command]
pub async fn pro_preview_annotations_list(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    record_id: Option<String>,
) -> DesktopResult<WireAnnotationList> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.pro_preview_annotations_list(&session, &cursor, record_id.as_deref()))
        .await
}

#[tauri::command]
pub async fn pro_preview_annotation_save(
    window: WebviewWindow,
    session: String,
    cursor: String,
    annotation: WireSaveAnnotationInput,
) -> DesktopResult<WireProAnnotation> {
    require_v1(annotation.version)?;
    let host = authorized(&window)?;
    blocking(move || host.pro_preview_annotation_save(&session, &cursor, annotation)).await
}

#[tauri::command]
pub async fn pro_preview_ocr_status(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
) -> DesktopResult<OcrIndexStatus> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.pro_preview_ocr_status(&session, &cursor)).await
}

#[tauri::command]
pub async fn pro_preview_ocr_settings_update(
    window: WebviewWindow,
    session: String,
    cursor: String,
    settings: WireOcrIndexSettingsInput,
) -> DesktopResult<OcrIndexStatus> {
    require_v1(settings.version)?;
    let host = authorized(&window)?;
    blocking(move || host.pro_preview_ocr_settings_update(&session, &cursor, settings)).await
}

#[tauri::command]
pub async fn pro_preview_compare(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    left_record_id: String,
    right_record_id: String,
    kind: Option<String>,
) -> DesktopResult<WireDiffReport> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || {
        host.pro_preview_compare(
            &session,
            &cursor,
            &left_record_id,
            &right_record_id,
            kind.as_deref(),
        )
    })
    .await
}

#[tauri::command]
pub async fn pro_preview_convert_offline(
    window: WebviewWindow,
    session: String,
    cursor: String,
    request: WireOfflineConversionRequest,
) -> DesktopResult<ConversionResult> {
    require_v1(request.version)?;
    let host = authorized(&window)?;
    blocking(move || host.pro_preview_convert_offline(&session, &cursor, request)).await
}
