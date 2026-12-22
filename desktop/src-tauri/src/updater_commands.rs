use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, State, WebviewWindow};
use tauri_plugin_updater::{Update, UpdaterExt};

pub const CNB_MANIFEST_URL: &str =
    "https://cnb.cool/code-bird/FolderWeave/-/releases/latest/download/latest-cn.json";
pub const GITHUB_MANIFEST_URL: &str =
    "https://github.com/lshaofan/FolderWeave/releases/latest/download/latest.json";

#[derive(Default)]
pub struct PendingUpdate(Mutex<Option<Update>>);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateSourceMode {
    Auto,
    Cnb,
    Github,
    Offline,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdaterSourceInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub manifest_url: &'static str,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdaterConfigView {
    pub current_version: String,
    pub auto_check_on_startup: bool,
    pub signature_verified: bool,
    pub sources: Vec<UpdaterSourceInfo>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub status: &'static str,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub notes: Option<String>,
    pub pub_date: Option<String>,
    pub resolved_source: Option<&'static str>,
    pub fallback_used: bool,
    pub attempted_sources: Vec<&'static str>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInstallResult {
    pub installed_version: String,
    pub restart_required: bool,
}

pub fn resolve_candidate_sources(mode: UpdateSourceMode) -> Vec<UpdaterSourceInfo> {
    let cnb = UpdaterSourceInfo {
        id: "cnb",
        label: "CNB 国内高速源",
        manifest_url: CNB_MANIFEST_URL,
    };
    let github = UpdaterSourceInfo {
        id: "github",
        label: "GitHub 国际源",
        manifest_url: GITHUB_MANIFEST_URL,
    };
    match mode {
        UpdateSourceMode::Auto => vec![cnb, github],
        UpdateSourceMode::Cnb => vec![cnb],
        UpdateSourceMode::Github => vec![github],
        UpdateSourceMode::Offline => Vec::new(),
    }
}

#[tauri::command]
pub fn updater_config(app: AppHandle) -> UpdaterConfigView {
    UpdaterConfigView {
        current_version: app.package_info().version.to_string(),
        auto_check_on_startup: false,
        signature_verified: true,
        sources: resolve_candidate_sources(UpdateSourceMode::Auto),
    }
}

#[tauri::command]
pub async fn updater_check(
    app: AppHandle,
    pending: State<'_, PendingUpdate>,
    mode: UpdateSourceMode,
) -> Result<UpdateCheckResult, String> {
    let current_version = app.package_info().version.to_string();
    let candidates = resolve_candidate_sources(mode);
    if candidates.is_empty() {
        if let Ok(mut slot) = pending.0.lock() {
            *slot = None;
        }
        return Ok(UpdateCheckResult {
            status: "offline_blocked",
            current_version,
            latest_version: None,
            notes: None,
            pub_date: None,
            resolved_source: None,
            fallback_used: false,
            attempted_sources: Vec::new(),
        });
    }

    let mut attempted_sources = Vec::with_capacity(candidates.len());
    let mut errors = Vec::new();

    for (index, source) in candidates.iter().enumerate() {
        attempted_sources.push(source.id);
        let parsed_url = tauri::Url::parse(source.manifest_url)
            .map_err(|err| format!("无效更新源地址 ({}): {err}", source.id))?;
        let updater = match app
            .updater_builder()
            .timeout(Duration::from_secs(12))
            .endpoints(vec![parsed_url])
        {
            Ok(builder) => match builder.build() {
                Ok(instance) => instance,
                Err(err) => {
                    errors.push(format!("{}: {err}", source.label));
                    continue;
                }
            },
            Err(err) => {
                errors.push(format!("{}: {err}", source.label));
                continue;
            }
        };

        match updater.check().await {
            Ok(Some(update)) => {
                let latest_version = update.version.clone();
                let notes = update.body.clone();
                let pub_date = update.date.map(|dt| dt.to_string());
                if let Ok(mut slot) = pending.0.lock() {
                    *slot = Some(update);
                }
                return Ok(UpdateCheckResult {
                    status: "update_available",
                    current_version,
                    latest_version: Some(latest_version),
                    notes,
                    pub_date,
                    resolved_source: Some(source.id),
                    fallback_used: index > 0,
                    attempted_sources,
                });
            }
            Ok(None) => {
                if let Ok(mut slot) = pending.0.lock() {
                    *slot = None;
                }
                return Ok(UpdateCheckResult {
                    status: "up_to_date",
                    current_version,
                    latest_version: None,
                    notes: None,
                    pub_date: None,
                    resolved_source: Some(source.id),
                    fallback_used: index > 0,
                    attempted_sources,
                });
            }
            Err(err) => {
                errors.push(format!("{}: {err}", source.label));
            }
        }
    }

    Err(format!("检查更新失败：{}", errors.join("；")))
}

#[tauri::command]
pub async fn updater_install(
    window: WebviewWindow,
    pending: State<'_, PendingUpdate>,
) -> Result<UpdateInstallResult, String> {
    let update = {
        let mut slot = pending
            .0
            .lock()
            .map_err(|_| "无法读取待安装更新状态".to_string())?;
        slot.take()
            .ok_or_else(|| "当前没有已验证的待安装更新，请先点击检查更新。".to_string())?
    };

    let version = update.version.clone();
    let mut downloaded: u64 = 0;
    let window_for_progress = window.clone();
    let window_for_done = window.clone();

    update
        .download_and_install(
            move |chunk_length, content_length| {
                downloaded = downloaded.saturating_add(chunk_length as u64);
                let total_json = content_length
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "null".to_string());
                let script = format!(
                    "window.dispatchEvent(new CustomEvent('folderweave-update-progress',{{detail:{{downloaded:{downloaded},total:{total_json},stage:'downloading'}}}}))"
                );
                let _ = window_for_progress.eval(&script);
            },
            move || {
                let _ = window_for_done.eval(
                    "window.dispatchEvent(new CustomEvent('folderweave-update-progress',{detail:{stage:'installing'}}))",
                );
            },
        )
        .await
        .map_err(|err| format!("下载或校验安装更新失败：{err}"))?;

    Ok(UpdateInstallResult {
        installed_version: version,
        restart_required: true,
    })
}

#[tauri::command]
pub fn updater_relaunch(app: AppHandle) {
    app.restart();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_mode_prefers_cnb_and_falls_back_to_github() {
        let sources = resolve_candidate_sources(UpdateSourceMode::Auto);
        assert_eq!(sources.len(), 2);
        assert_eq!(sources[0].id, "cnb");
        assert_eq!(sources[0].manifest_url, CNB_MANIFEST_URL);
        assert_eq!(sources[1].id, "github");
        assert_eq!(sources[1].manifest_url, GITHUB_MANIFEST_URL);
    }

    #[test]
    fn single_source_and_offline_modes_respect_boundaries() {
        let cnb_only = resolve_candidate_sources(UpdateSourceMode::Cnb);
        assert_eq!(cnb_only.len(), 1);
        assert_eq!(cnb_only[0].id, "cnb");

        let github_only = resolve_candidate_sources(UpdateSourceMode::Github);
        assert_eq!(github_only.len(), 1);
        assert_eq!(github_only[0].id, "github");

        let offline = resolve_candidate_sources(UpdateSourceMode::Offline);
        assert!(offline.is_empty());
    }
}
