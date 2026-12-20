use super::*;
use session::graph::Located;
use weave_app::graph::{Edit, Graph, Targets};

#[tauri::command]
pub async fn graph_current(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    canvas_id: String,
    subscription_id: Option<String>,
) -> DesktopResult<Graph> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let Some(subscription) = subscription_id else {
        return blocking(move || host.graph_current(&session, &cursor, &canvas_id)).await;
    };
    let app = window.app_handle().clone();
    let label = window.label().to_owned();
    blocking(move || {
        let detail = serde_json::json!({"subscriptionId":subscription});
        let event = format!(
            "window.dispatchEvent(new CustomEvent('folderweave-graph',{{detail:{detail}}}))"
        );
        host.graph_observe(&session, &cursor, &canvas_id, &subscription, move || {
            if let Some(view) = app.get_webview_window(&label) {
                let _ = view.eval(&event);
            }
        })
    })
    .await
}
#[tauri::command]
pub async fn graph_cancel(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    subscription_id: String,
) -> DesktopResult<()> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.graph_cancel(&session, &cursor, &subscription_id)).await
}
#[tauri::command]
pub async fn graph_targets(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    canvas_id: String,
    tab_id: String,
    subscription_id: String,
) -> DesktopResult<Targets> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || {
        host.graph_observe_targets(&session, &cursor, &canvas_id, &tab_id, &subscription_id)
    })
    .await
}
#[tauri::command]
pub async fn graph_locate(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    canvas_id: String,
    node_id: String,
) -> DesktopResult<Located> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.graph_navigate(&session, &cursor, &canvas_id, &node_id)).await
}
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn graph_apply(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    canvas_id: String,
    revision: String,
    generation: Option<String>,
    edit: Edit,
) -> DesktopResult<Option<Graph>> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let change = host.change_for(&session, &cursor, "project", false)?;
    blocking(move || {
        host.graph_apply(
            &session,
            &cursor,
            &canvas_id,
            &revision,
            generation.as_deref(),
            edit,
            || notify(&window, change),
        )
    })
    .await
}

#[derive(serde::Serialize)]
pub struct Thumbnail {
    version: u32,
    image: Option<String>,
}

impl From<Option<String>> for Thumbnail {
    fn from(image: Option<String>) -> Self {
        Self { version: 1, image }
    }
}

#[tauri::command]
pub async fn graph_thumbnail(
    window: WebviewWindow,
    version: u32,
    session: String,
    cursor: String,
    canvas_id: String,
    node_id: String,
    revision: String,
) -> DesktopResult<Thumbnail> {
    require_v1(version)?;
    let host = authorized(&window)?;
    blocking(move || host.graph_thumbnail(&session, &cursor, &canvas_id, &node_id, &revision))
        .await
        .map(Thumbnail::from)
}

use weave_app::first_save::graph::search::{DirectoryKind, Results, SavedTopic, Target};

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn graph_search(
    window: WebviewWindow,
    version: u32,
    session: String,
    query: String,
    backlinks: Option<Target>,
    exact: Option<Target>,
    saved: Option<Vec<SavedTopic>>,
    subscription_id: Option<String>,
) -> DesktopResult<Results> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let subscription = subscription_id
        .map(|token| search_subscription(window, token))
        .transpose()?;
    blocking(move || host.graph_search(&session, &query, backlinks, exact, saved, subscription))
        .await
}

type SearchSubscription = (uuid::Uuid, std::sync::Arc<dyn Fn() + Send + Sync>);

fn search_subscription(window: WebviewWindow, token: String) -> DesktopResult<SearchSubscription> {
    let id = uuid::Uuid::try_parse(&token).map_err(|_| WorkspaceError::StaleRevision)?;
    let detail = serde_json::json!({"subscriptionId":token});
    let script = format!(
        "window.dispatchEvent(new CustomEvent('folderweave-graph-search',{{detail:{detail}}}))"
    );
    Ok((
        id,
        std::sync::Arc::new(move || {
            let _ = window.eval(&script);
        }),
    ))
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn directory_links(
    window: WebviewWindow,
    version: u32,
    session: String,
    tab_id: String,
    record_id: String,
    revision: String,
    kind: DirectoryKind,
    subscription_id: String,
) -> DesktopResult<Results> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let subscription = search_subscription(window, subscription_id)?;
    blocking(move || {
        host.directory_links(&session, &tab_id, &record_id, &revision, kind, subscription)
    })
    .await
}

#[tauri::command]
pub async fn graph_search_cancel(
    window: WebviewWindow,
    version: u32,
    session: String,
    subscription_id: String,
) -> DesktopResult<()> {
    require_v1(version)?;
    let host = authorized(&window)?;
    let id = uuid::Uuid::try_parse(&subscription_id).map_err(|_| WorkspaceError::StaleRevision)?;
    blocking(move || host.graph_search_cancel(&session, id)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn graph_thumbnail_v1_wraps_both_the_image_and_absence() {
        for image in [None, Some("data:image/png;base64,AA==".to_owned())] {
            assert_eq!(
                json!(Thumbnail::from(image.clone())),
                json!({"version":1,"image":image})
            );
        }
        assert!(require_v1(2).is_err());
    }
}
