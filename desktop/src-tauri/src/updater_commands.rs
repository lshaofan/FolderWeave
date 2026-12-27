use serde::{Deserialize, Serialize};
use std::future::{poll_fn, Future};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::task::Waker;
use std::time::Duration;
use tauri::{AppHandle, State, WebviewWindow};
use tauri_plugin_updater::{Update, UpdaterExt};

pub const CNB_MANIFEST_URL: &str =
    "https://cnb.cool/code-bird/FolderWeave/-/releases/latest/download/latest-cn.json";
pub const GITHUB_MANIFEST_URL: &str =
    "https://github.com/lshaofan/FolderWeave/releases/latest/download/latest.json";

struct PendingSlot<T> {
    ticket: Arc<()>,
    mode: UpdateSourceMode,
    candidate: Option<T>,
    offline: bool,
    network_waker: Option<Waker>,
}

impl<T> Default for PendingSlot<T> {
    fn default() -> Self {
        Self {
            ticket: Arc::new(()),
            mode: UpdateSourceMode::Offline,
            candidate: None,
            offline: false,
            network_waker: None,
        }
    }
}

impl<T> PendingSlot<T> {
    fn read(&mut self, path: &Path) -> Result<Option<UpdateSourceMode>, String> {
        let result = match std::fs::symlink_metadata(path) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Ok(meta) if meta.is_file() && meta.len() <= 128 => std::fs::read(path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<UpdateSourceMode>(&bytes).ok())
                .map(Some)
                .ok_or("无法读取更新偏好，已禁止联网。"),
            _ => Err("无法读取更新偏好，已禁止联网。"),
        };
        if matches!(result, Err(_) | Ok(Some(UpdateSourceMode::Offline))) {
            self.block();
        }
        result
            .map(|value| {
                if self.offline {
                    Some(UpdateSourceMode::Offline)
                } else {
                    value
                }
            })
            .map_err(str::to_owned)
    }

    fn block(&mut self) {
        self.offline = true;
        self.begin(UpdateSourceMode::Offline);
    }

    fn save(&mut self, path: &Path, mode: UpdateSourceMode) -> Result<(), String> {
        // 先撤销网络许可，写入失败也不能恢复旧请求。只有明确保存成功可解除离线。
        self.block();
        crate::session::suite_prefs::atomic_write_json(path, &mode)
            .map_err(|_| "更新偏好未保存，已禁止联网。")?;
        self.offline = mode == UpdateSourceMode::Offline;
        Ok(())
    }

    fn authorize(&mut self, path: &Path, mode: UpdateSourceMode) -> Result<(), String> {
        let saved = self.read(path)?;
        if mode == UpdateSourceMode::Offline || saved == Some(UpdateSourceMode::Offline) {
            self.block();
            return Err("纯离线模式下不能联网更新。".into());
        }
        if saved.is_some_and(|source| source != mode) {
            return Err("更新来源已更改，请重新检查。".into());
        }
        Ok(())
    }

    fn start(&mut self, path: &Path, mode: UpdateSourceMode) -> Result<Arc<()>, String> {
        self.authorize(path, mode)?;
        Ok(self.begin(mode))
    }

    fn begin(&mut self, mode: UpdateSourceMode) -> Arc<()> {
        if let Some(waker) = self.network_waker.take() {
            waker.wake();
        }
        self.mode = mode;
        self.candidate = None;
        self.ticket = Arc::new(());
        self.ticket.clone()
    }

    fn current(&self, ticket: &Arc<()>) -> Result<(), String> {
        if self.mode == UpdateSourceMode::Offline || !Arc::ptr_eq(ticket, &self.ticket) {
            return Err("更新检查已取消。".into());
        }
        Ok(())
    }

    fn finish(&mut self, ticket: &Arc<()>, value: Option<T>) -> Result<(), String> {
        self.current(ticket)?;
        self.candidate = value;
        Ok(())
    }

    fn take(&mut self, mode: UpdateSourceMode) -> Result<T, String> {
        if mode == UpdateSourceMode::Offline {
            self.begin(mode);
            return Err("纯离线模式下不能安装更新。".into());
        }
        if self.mode != mode {
            return Err("更新来源已更改，请重新检查。".into());
        }
        self.candidate
            .take()
            .ok_or_else(|| "当前没有已验证的待安装更新，请先点击检查更新。".to_string())
    }
}

pub struct PendingUpdate(Mutex<PendingSlot<Update>>, PathBuf);

impl PendingUpdate {
    pub fn new(home: PathBuf) -> Self {
        Self(Mutex::default(), home.join("update-source.json"))
    }
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, PendingSlot<Update>>, String> {
        self.0
            .lock()
            .map_err(|_| "无法读取待安装更新状态".to_owned())
    }
}

// 仅包裹联网阶段。模式切换唤醒等待中的请求并丢弃其 Future，不能再尝试备用源。
async fn network<T, F: Future>(
    slot: &Mutex<PendingSlot<T>>,
    ticket: &Arc<()>,
    request: F,
) -> Result<F::Output, String> {
    let mut request = std::pin::pin!(request);
    poll_fn(|cx| {
        let mut active = slot
            .lock()
            .map_err(|_| "无法读取待安装更新状态".to_owned())?;
        active.current(ticket)?;
        active.network_waker = Some(cx.waker().clone());
        let result = request.as_mut().poll(cx);
        if result.is_ready() {
            active.network_waker = None;
        }
        result.map(Ok)
    })
    .await
}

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
pub fn updater_source_mode_read(
    pending: State<'_, PendingUpdate>,
) -> Result<Option<UpdateSourceMode>, String> {
    pending.lock()?.read(&pending.1)
}

#[tauri::command]
pub fn updater_source_mode_save(
    pending: State<'_, PendingUpdate>,
    mode: UpdateSourceMode,
) -> Result<(), String> {
    pending.lock()?.save(&pending.1, mode)
}

#[tauri::command]
pub fn updater_clear_pending(pending: State<'_, PendingUpdate>) -> Result<(), String> {
    pending.lock()?.block();
    Ok(())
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
        pending.lock()?.block();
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

    let ticket = pending.lock()?.start(&pending.1, mode)?;
    let mut attempted_sources = Vec::with_capacity(candidates.len());
    let mut errors = Vec::new();

    for (index, source) in candidates.iter().enumerate() {
        pending.lock()?.current(&ticket)?;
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

        match network(&pending.0, &ticket, updater.check()).await? {
            Ok(Some(update)) => {
                let latest_version = update.version.clone();
                let notes = update.body.clone();
                let pub_date = update.date.map(|dt| dt.to_string());
                pending.lock()?.finish(&ticket, Some(update))?;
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
                pending.lock()?.finish(&ticket, None)?;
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

    pending.lock()?.current(&ticket)?;
    Err(format!("检查更新失败：{}", errors.join("；")))
}

#[tauri::command]
pub async fn updater_install(
    window: WebviewWindow,
    mode: UpdateSourceMode,
    pending: State<'_, PendingUpdate>,
) -> Result<UpdateInstallResult, String> {
    let (update, ticket) = {
        let mut slot = pending.lock()?;
        slot.authorize(&pending.1, mode)?;
        (slot.take(mode)?, slot.ticket.clone())
    };

    let version = update.version.clone();
    let mut downloaded: u64 = 0;
    let window_for_progress = window.clone();
    let window_for_done = window.clone();

    let bytes = network(&pending.0, &ticket, update.download(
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
            || {},
        )).await?.map_err(|err| format!("下载或校验更新失败：{err}"))?;
    {
        let mut slot = pending.lock()?;
        slot.authorize(&pending.1, mode)?;
        slot.current(&ticket)?;
        // 下载和签名检查已经结束。此处提交安装，之后的离线切换不能中断安装器写入。
        slot.begin(UpdateSourceMode::Offline);
    }
    let _ = window_for_done.eval(
        "window.dispatchEvent(new CustomEvent('folderweave-update-progress',{detail:{stage:'installing'}}))",
    );
    update
        .install(bytes)
        .map_err(|err| format!("安装更新失败：{err}"))?;

    Ok(UpdateInstallResult {
        installed_version: version,
        restart_required: true,
    })
}

#[tauri::command]
pub fn updater_relaunch(app: AppHandle) -> crate::DesktopResult<()> {
    crate::knowledge_exit::restart(&app)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_offline_cancels_network_and_only_explicit_save_restores_access() {
        use UpdateSourceMode::*;
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("mode.json");
        let slot = Mutex::new(PendingSlot::<u8>::default());
        let ticket = slot.lock().unwrap().start(&path, Auto).unwrap();
        let mut pending = std::pin::pin!(network(&slot, &ticket, std::future::pending::<()>()));
        let mut cx = std::task::Context::from_waker(Waker::noop());
        assert!(pending.as_mut().poll(&mut cx).is_pending());
        slot.lock().unwrap().save(&path, Offline).unwrap();
        assert!(matches!(
            pending.as_mut().poll(&mut cx),
            std::task::Poll::Ready(Err(_))
        ));
        let mut reopened = PendingSlot::<u8>::default();
        assert_eq!(reopened.read(&path).unwrap(), Some(Offline));
        assert!(reopened.start(&path, Auto).is_err());
        reopened.save(&path, Cnb).unwrap();
        assert!(reopened.start(&path, Auto).is_err());
        assert!(reopened.start(&path, Cnb).is_ok());
    }

    #[test]
    fn offline_on_disk_blocks_late_checks_restarts_and_broken_settings() {
        use UpdateSourceMode::*;
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("mode.json");
        let mut slot = PendingSlot::<u8>::default();
        let old = slot.start(&path, Auto).unwrap();
        std::fs::write(&path, r#""offline""#).unwrap();
        assert!(slot.start(&path, Auto).is_err());
        assert!(slot.finish(&old, Some(1)).is_err());
        let mut reopened = PendingSlot::<u8>::default();
        assert!(reopened.start(&path, Github).is_err());
        std::fs::write(&path, b"bad").unwrap();
        assert!(reopened.start(&path, Auto).is_err());
    }

    #[test]
    fn switching_offline_invalidates_both_pending_and_late_updates() {
        use UpdateSourceMode::*;
        let mut slot = PendingSlot::default();
        let old = slot.begin(Auto);
        slot.finish(&old, Some(1)).unwrap();
        assert!(slot.take(Offline).is_err());
        assert!(slot.take(Auto).is_err());
        let checking = slot.begin(Cnb);
        slot.begin(Offline);
        assert!(slot.finish(&checking, Some(2)).is_err());
        assert!(slot.take(Cnb).is_err());
        let current = slot.begin(Github);
        slot.finish(&current, Some(3)).unwrap();
        assert!(slot.finish(&old, None).is_err());
        assert!(slot.take(Cnb).is_err());
        assert_eq!(slot.take(Github).unwrap(), 3);
        assert!(slot.take(Github).is_err());
    }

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
