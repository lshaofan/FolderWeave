//! Wave 7 & Wave 8 平台偏好、本地脱敏诊断与交付加密配置宿主会话接入。
//!
//! 严格遵循织档离线与安全红线：
//! - 按工作空间隔离并原子持久化于 `suite-state/{space_id}-platform-prefs.json` 与
//!   `suite-state/{space_id}-delivery-state.json`；
//! - 所有读写均通过 `self.active(session)?` 校验会话，写操作严格拦截 `AccessMode::ReadOnly`；
//! - 平台偏好经 `weave_app::platform_suite` 校验主题/密度/全局热键不变量；
//! - 诊断预览经 `weave_app::diagnostics::DiagnosticReportBuilder` 真实构建与脱敏，强制 `autoUpload = false`；
//! - 交付与加密配置经 `weave_app::crypto::EncryptionConfig` 与 `weave_app::backup::BackupPolicy` 强制校验
//!   `autoSendSupported == false`、`onlineRecoverySupported == false`、`dailyKeep >= 1`、`weeklyKeep >= 1`，
//!   并以 `deny_unknown_fields` 杜绝任何明文口令或密钥落盘。

use super::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::Write,
};
use weave_app::{
    backup::{BackupPolicy, DEFAULT_DAILY_KEEP, DEFAULT_WEEKLY_KEEP},
    crypto::EncryptionConfig,
    diagnostics::{
        export_diagnostic_report_exclusive, DiagnosticError, DiagnosticReportBuilder,
        DiagnosticSection, HealthStatus, RawDiagnosticError,
    },
    platform_suite::{DensityMode, GlobalShortcutRegistry, ThemeId, ThemePreferences},
    workspace::AccessMode,
};

const SUITE_PROTOCOL_VERSION: u32 = 1;

fn default_v1() -> u32 {
    SUITE_PROTOCOL_VERSION
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WirePlatformPrefs {
    #[serde(default = "default_v1")]
    pub version: u32,
    pub active_theme: ThemeId,
    pub follow_system: bool,
    pub density: DensityMode,
    pub high_contrast: bool,
    pub reduced_motion: bool,
    pub global_shortcuts_enabled: bool,
    pub context_menu_enabled: bool,
    pub local_ai_enabled: bool,
}

impl Default for WirePlatformPrefs {
    fn default() -> Self {
        Self {
            version: SUITE_PROTOCOL_VERSION,
            active_theme: ThemeId::SuBai,
            follow_system: true,
            density: DensityMode::Comfortable,
            high_contrast: false,
            reduced_motion: false,
            global_shortcuts_enabled: false,
            context_menu_enabled: false,
            local_ai_enabled: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireDiagnosticPreview {
    pub version: u32,
    pub auto_upload: bool,
    pub redacted_text: String,
    pub redacted_count: usize,
    pub verified_clean: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WireDeliveryState {
    #[serde(default = "default_v1")]
    pub version: u32,
    pub encryption_enabled: bool,
    pub app_lock_enabled: bool,
    pub auto_backup_enabled: bool,
    pub daily_keep: u32,
    pub weekly_keep: u32,
    pub frozen: bool,
    pub portable_enabled: bool,
    pub auto_send_supported: bool,
    pub online_recovery_supported: bool,
}

impl Default for WireDeliveryState {
    fn default() -> Self {
        Self {
            version: SUITE_PROTOCOL_VERSION,
            encryption_enabled: false,
            app_lock_enabled: false,
            auto_backup_enabled: false,
            daily_keep: DEFAULT_DAILY_KEEP,
            weekly_keep: DEFAULT_WEEKLY_KEEP,
            frozen: false,
            portable_enabled: false,
            auto_send_supported: false,
            online_recovery_supported: false,
        }
    }
}

fn sanitize_space_id(space_id: &str) -> String {
    let cleaned: String = space_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "default".to_owned()
    } else {
        cleaned
    }
}

pub(crate) fn atomic_write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let payload = serde_json::to_vec_pretty(value).map_err(|_| WorkspaceError::StorageError)?;
    let parent = path.parent().ok_or(WorkspaceError::StorageError)?;
    fs::create_dir_all(parent).map_err(|_| WorkspaceError::StorageError)?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("suite-state.json");
    let tmp_path = parent.join(format!(".{file_name}.{}.tmp", Uuid::new_v4()));
    {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
            .map_err(|_| WorkspaceError::StorageError)?;
        if file
            .write_all(&payload)
            .and_then(|()| file.sync_all())
            .is_err()
        {
            drop(file);
            let _ = fs::remove_file(&tmp_path);
            return Err(WorkspaceError::StorageError.into());
        }
    }
    if fs::rename(&tmp_path, path).is_err() {
        let _ = fs::remove_file(&tmp_path);
        return Err(WorkspaceError::StorageError.into());
    }
    Ok(())
}

fn validate_platform_prefs(prefs: &WirePlatformPrefs) -> Result<()> {
    weave_app::handshake(prefs.version).map_err(Error::Host)?;
    if !ThemeId::ALL.contains(&prefs.active_theme) || !DensityMode::ALL.contains(&prefs.density) {
        return Err(WorkspaceError::InvalidLayout.into());
    }
    let theme_prefs = ThemePreferences {
        active_theme: prefs.active_theme,
        follow_system: prefs.follow_system,
        density: prefs.density,
        high_contrast: prefs.high_contrast,
        reduced_motion: prefs.reduced_motion,
        ..ThemePreferences::default()
    };
    theme_prefs
        .validate()
        .map_err(|_| WorkspaceError::InvalidLayout)?;

    let mut shortcuts = GlobalShortcutRegistry::new();
    if prefs.global_shortcuts_enabled {
        shortcuts
            .enable()
            .map_err(|_| WorkspaceError::InvalidLayout)?;
    } else {
        shortcuts.disable();
    }
    Ok(())
}

fn validate_delivery_state(state: &WireDeliveryState) -> Result<()> {
    weave_app::handshake(state.version).map_err(Error::Host)?;
    if state.auto_send_supported || state.online_recovery_supported {
        return Err(Error::Query {
            code: "POLICY_VIOLATION",
        });
    }
    let enc_cfg = EncryptionConfig {
        encryption_enabled: state.encryption_enabled,
        app_lock_enabled: state.app_lock_enabled,
        online_recovery_supported: state.online_recovery_supported,
        ..EncryptionConfig::default()
    };
    enc_cfg.validate().map_err(|_| Error::Query {
        code: "POLICY_VIOLATION",
    })?;

    let backup_policy = BackupPolicy {
        auto_backup_enabled: state.auto_backup_enabled,
        daily_keep: state.daily_keep,
        weekly_keep: state.weekly_keep,
        ..BackupPolicy::default()
    };
    backup_policy.validate().map_err(|_| Error::Query {
        code: "INVALID_POLICY",
    })?;
    Ok(())
}

impl Desktop {
    fn platform_prefs_path(&self, space_id: &str) -> PathBuf {
        self.root.join("suite-state").join(format!(
            "{}-platform-prefs.json",
            sanitize_space_id(space_id)
        ))
    }

    fn delivery_state_path(&self, space_id: &str) -> PathBuf {
        self.root.join("suite-state").join(format!(
            "{}-delivery-state.json",
            sanitize_space_id(space_id)
        ))
    }

    pub fn platform_prefs_read(&self, session: &str) -> Result<WirePlatformPrefs> {
        let mut inner = self.active(session)?;
        let space_id = inner.store()?.current()?.active_id;
        self.load_platform_prefs(&space_id)
    }

    fn load_platform_prefs(&self, space_id: &str) -> Result<WirePlatformPrefs> {
        let path = self.platform_prefs_path(space_id);
        match fs::read_to_string(&path) {
            Ok(raw) => {
                #[derive(Deserialize)]
                struct Header {
                    version: u32,
                }
                let header: Header =
                    serde_json::from_str(&raw).map_err(|_| WorkspaceError::StorageError)?;
                if header.version > SUITE_PROTOCOL_VERSION {
                    return Err(WorkspaceError::NewerFormat.into());
                }
                let prefs: WirePlatformPrefs =
                    serde_json::from_str(&raw).map_err(|_| WorkspaceError::StorageError)?;
                validate_platform_prefs(&prefs)?;
                Ok(prefs)
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                Ok(WirePlatformPrefs::default())
            }
            Err(_) => Err(WorkspaceError::StorageError.into()),
        }
    }

    pub fn platform_prefs_save(
        &self,
        session: &str,
        prefs: WirePlatformPrefs,
    ) -> Result<WirePlatformPrefs> {
        let mut inner = self.active(session)?;
        let view = inner.store()?.current()?;
        if view.mode == AccessMode::ReadOnly {
            return Err(WorkspaceError::ReadOnly.into());
        }
        validate_platform_prefs(&prefs)?;
        let path = self.platform_prefs_path(&view.active_id);
        atomic_write_json(&path, &prefs)?;
        Ok(prefs)
    }

    /// 在同一会话锁内读取、合并和发布。只接受调用方明确提交的外观字段。
    pub fn platform_appearance_patch(
        &self,
        session: &str,
        patch: serde_json::Value,
    ) -> Result<WirePlatformPrefs> {
        use serde_json::Value::{Bool, Object, String};
        let mut inner = self.active(session)?;
        let view = inner.store()?.current()?;
        if view.mode == AccessMode::ReadOnly {
            return Err(WorkspaceError::ReadOnly.into());
        }
        let invalid = || Error::Query {
            code: "INVALID_INPUT",
        };
        let Object(fields) = patch else {
            return Err(invalid());
        };
        if fields.is_empty() {
            return Err(invalid());
        }
        let mut prefs = self.load_platform_prefs(&view.active_id)?;
        for (key, value) in fields {
            match (key.as_str(), value) {
                ("activeTheme", theme @ String(_)) => {
                    prefs.active_theme = serde_json::from_value(theme).map_err(|_| invalid())?
                }
                ("density", density @ String(_)) => {
                    prefs.density = serde_json::from_value(density).map_err(|_| invalid())?
                }
                ("followSystem", Bool(v)) => prefs.follow_system = v,
                ("highContrast", Bool(v)) => prefs.high_contrast = v,
                ("reducedMotion", Bool(v)) => prefs.reduced_motion = v,
                _ => return Err(invalid()),
            }
        }
        validate_platform_prefs(&prefs)?;
        atomic_write_json(&self.platform_prefs_path(&view.active_id), &prefs)?;
        Ok(prefs)
    }

    pub fn diagnostics_preview_generate(
        &self,
        session: &str,
        sample_note: Option<&str>,
    ) -> Result<WireDiagnosticPreview> {
        let mut inner = self.active(session)?;
        let view = inner.store()?.current()?;
        let effective_mode = inner.tasks.effective_mode_name().to_owned();
        let space_count = view.spaces.len().to_string();
        let workspace_mode = match view.mode {
            AccessMode::Organize => "organize",
            AccessMode::Manage => "manage",
            AccessMode::ReadOnly => "readOnly",
        };

        let mut env_metrics = BTreeMap::new();
        env_metrics.insert("os".to_owned(), std::env::consts::OS.to_owned());
        env_metrics.insert("arch".to_owned(), std::env::consts::ARCH.to_owned());
        env_metrics.insert("networkHandles".to_owned(), "0".to_owned());

        let mut preview_metrics = BTreeMap::new();
        preview_metrics.insert("offlineOnly".to_owned(), "true".to_owned());

        let mut db_metrics = BTreeMap::new();
        db_metrics.insert("spaceCount".to_owned(), space_count);
        db_metrics.insert("workspaceMode".to_owned(), workspace_mode.to_owned());

        let mut task_metrics = BTreeMap::new();
        task_metrics.insert("schedulerMode".to_owned(), effective_mode);

        let mut index_metrics = BTreeMap::new();
        index_metrics.insert("autoUpload".to_owned(), "false".to_owned());

        let mut builder = DiagnosticReportBuilder::new()
            .with_section(
                DiagnosticSection::Environment,
                HealthStatus::Healthy,
                "offline desktop runtime ready",
                env_metrics,
            )
            .with_section(
                DiagnosticSection::PreviewEngines,
                HealthStatus::Healthy,
                "sandboxed preview engines healthy",
                preview_metrics,
            )
            .with_section(
                DiagnosticSection::Database,
                HealthStatus::Healthy,
                "workspace metadata store verified",
                db_metrics,
            )
            .with_section(
                DiagnosticSection::Tasks,
                HealthStatus::Healthy,
                "background scheduler ready",
                task_metrics,
            )
            .with_section(
                DiagnosticSection::IndexHealth,
                HealthStatus::Healthy,
                "local index health verified",
                index_metrics,
            );

        if let Some(note) = sample_note.map(str::trim).filter(|s| !s.is_empty()) {
            builder = builder.add_error(RawDiagnosticError {
                section: DiagnosticSection::Environment,
                code: "DIAGNOSTIC_PREVIEW_NOTE".to_owned(),
                message: note.to_owned(),
                source_path: None,
                body_excerpt: None,
                file_content: None,
            });
        }

        let mut report = builder.build();
        let redacted_text = report
            .preview_and_confirm()
            .map_err(|_| WorkspaceError::StorageError)?;
        let redacted_count: usize = report.redaction_counts.values().sum();

        // 通过核心排他导出审计确认零残留与 autoUpload == false，并立即清理临时审计文件。
        struct FileCleanupGuard(PathBuf);
        impl Drop for FileCleanupGuard {
            fn drop(&mut self) {
                let _ = fs::remove_file(&self.0);
            }
        }
        let audit_path =
            std::env::temp_dir().join(format!("fw-diag-audit-{}.json", Uuid::new_v4()));
        let _cleanup = FileCleanupGuard(audit_path.clone());
        let audit =
            export_diagnostic_report_exclusive(&report, &audit_path).map_err(|err| match err {
                DiagnosticError::RedactionLeakDetected => Error::Query {
                    code: "REDACTION_LEAK_DETECTED",
                },
                DiagnosticError::AutoUploadForbidden => Error::Query {
                    code: "AUTO_UPLOAD_FORBIDDEN",
                },
                _ => Error::Workspace(WorkspaceError::StorageError),
            })?;

        Ok(WireDiagnosticPreview {
            version: SUITE_PROTOCOL_VERSION,
            auto_upload: audit.auto_upload,
            redacted_text,
            redacted_count,
            verified_clean: audit.verified_clean && audit.residual_sensitive_hits == 0,
        })
    }

    pub fn delivery_state_read(&self, session: &str) -> Result<WireDeliveryState> {
        let mut inner = self.active(session)?;
        let space_id = inner.store()?.current()?.active_id;
        let path = self.delivery_state_path(&space_id);
        match fs::read_to_string(&path) {
            Ok(raw) => {
                #[derive(Deserialize)]
                struct Header {
                    version: u32,
                }
                let header: Header =
                    serde_json::from_str(&raw).map_err(|_| WorkspaceError::StorageError)?;
                if header.version > SUITE_PROTOCOL_VERSION {
                    return Err(WorkspaceError::NewerFormat.into());
                }
                let state: WireDeliveryState =
                    serde_json::from_str(&raw).map_err(|_| WorkspaceError::StorageError)?;
                validate_delivery_state(&state)?;
                Ok(state)
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                Ok(WireDeliveryState::default())
            }
            Err(_) => Err(WorkspaceError::StorageError.into()),
        }
    }

    pub fn delivery_state_save(
        &self,
        session: &str,
        state: WireDeliveryState,
    ) -> Result<WireDeliveryState> {
        let mut inner = self.active(session)?;
        let view = inner.store()?.current()?;
        if view.mode == AccessMode::ReadOnly {
            return Err(WorkspaceError::ReadOnly.into());
        }
        validate_delivery_state(&state)?;
        let path = self.delivery_state_path(&view.active_id);
        atomic_write_json(&path, &state)?;
        Ok(state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn appearance_patch_merges_concurrent_windows_without_resetting_non_appearance_switches() {
        use serde_json::json;
        let home = tempdir().unwrap();
        let folder = tempdir().unwrap();
        let host = Desktop::new(home.path().to_owned());
        let a = host.current().unwrap();
        let s = &a.session;
        let page = host
            .selected(s, host.begin(s).unwrap(), Some(folder.path()))
            .unwrap()
            .unwrap();
        let label = host.detach(s, &page.cursor, None).unwrap();
        let peer = host.window(&label).unwrap();
        let original = WirePlatformPrefs {
            context_menu_enabled: true,
            global_shortcuts_enabled: true,
            local_ai_enabled: true,
            ..Default::default()
        };
        host.platform_prefs_save(s, original.clone()).unwrap();
        let gate = std::sync::Barrier::new(2);
        let save = |window: &Desktop, patch: serde_json::Value| {
            assert_eq!(window.platform_prefs_read(s).unwrap(), original);
            gate.wait();
            window.platform_appearance_patch(s, patch).unwrap()
        };
        let (theme, density) = std::thread::scope(|scope| {
            let other =
                scope.spawn(|| save(&peer, json!({"density":"compact","reducedMotion":true})));
            let main = save(
                &host,
                json!({"activeTheme":"song_qing","followSystem":false,"highContrast":true}),
            );
            (main, other.join().unwrap())
        });
        assert_eq!(theme.active_theme, ThemeId::SongQing);
        assert_eq!(density.density, DensityMode::Compact);
        let expected = WirePlatformPrefs {
            active_theme: ThemeId::SongQing,
            follow_system: false,
            density: DensityMode::Compact,
            high_contrast: true,
            reduced_motion: true,
            ..original
        };
        assert_eq!(host.platform_prefs_read(s).unwrap(), expected);
        host.destroy_window(&label);
        drop(peer);
        let b = host.change(|store| store.create(s, "另一空间")).unwrap();
        assert_eq!(
            host.platform_prefs_read(&b.session).unwrap(),
            WirePlatformPrefs::default()
        );
        host.change(|store| store.switch(&b.session, &a.active_id))
            .unwrap();
        drop(host);
        let reopened = Desktop::new(home.path().to_owned());
        assert_eq!(
            reopened
                .platform_prefs_read(&reopened.current().unwrap().session)
                .unwrap(),
            expected
        );
    }

    #[test]
    fn appearance_patch_rejects_invalid_fields_stale_sessions_and_damaged_settings() {
        use serde_json::json;
        let home = tempdir().unwrap();
        let host = Desktop::new(home.path().into());
        let active = host.current().unwrap();
        let s = &active.session;
        let path = host.platform_prefs_path(&active.active_id);
        for patch in [
            json!({}),
            json!([]),
            json!(null),
            json!({"activeTheme":"unknown"}),
            json!({"density":"large"}),
            json!({"followSystem":null}),
            json!({"highContrast":1}),
            json!({"reducedMotion":"true"}),
            json!({"version":1}),
            json!({"globalShortcutsEnabled":true}),
            json!({"contextMenuEnabled":true}),
            json!({"activeTheme":"mo_ye","localAiEnabled":false}),
            json!({"density":{"compact":null}}),
        ] {
            assert!(matches!(
                host.platform_appearance_patch(s, patch),
                Err(Error::Query {
                    code: "INVALID_INPUT"
                })
            ));
            assert!(!path.exists());
        }
        let patch = json!({"reducedMotion":false});
        host.platform_appearance_patch(s, patch.clone()).unwrap();
        for bytes in [br#"{"version":2}"#.as_slice(), b"damaged"] {
            fs::write(&path, bytes).unwrap();
            assert!(host.platform_appearance_patch(s, patch.clone()).is_err());
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
        let ro = host
            .change(|store| store.set_mode(s, AccessMode::ReadOnly))
            .unwrap();
        assert!(matches!(
            host.platform_appearance_patch(s, patch.clone()),
            Err(Error::Workspace(WorkspaceError::StaleSession))
        ));
        assert!(matches!(
            host.platform_appearance_patch(&ro.session, patch),
            Err(Error::Workspace(WorkspaceError::ReadOnly))
        ));
        assert_eq!(fs::read(&path).unwrap(), b"damaged");
    }

    #[test]
    fn suite_prefs_rejects_stale_session_and_readonly_writes() {
        let home = tempdir().unwrap();
        let host = Desktop::new(home.path().to_owned());
        let initial = host.current().unwrap();
        let stale_session = initial.session.clone();

        let ro_view = host
            .change(|store| store.set_mode(&stale_session, AccessMode::ReadOnly))
            .unwrap();

        // 过期会话全部拒绝
        assert!(matches!(
            host.platform_prefs_read(&stale_session),
            Err(Error::Workspace(WorkspaceError::StaleSession))
        ));
        assert!(matches!(
            host.delivery_state_read(&stale_session),
            Err(Error::Workspace(WorkspaceError::StaleSession))
        ));
        assert!(matches!(
            host.diagnostics_preview_generate(&stale_session, None),
            Err(Error::Workspace(WorkspaceError::StaleSession))
        ));

        // 只读模式下读与诊断预览正常，保存被拒
        let prefs = host.platform_prefs_read(&ro_view.session).unwrap();
        assert_eq!(prefs, WirePlatformPrefs::default());
        assert!(matches!(
            host.platform_prefs_save(&ro_view.session, prefs),
            Err(Error::Workspace(WorkspaceError::ReadOnly))
        ));

        let delivery = host.delivery_state_read(&ro_view.session).unwrap();
        assert_eq!(delivery, WireDeliveryState::default());
        assert!(matches!(
            host.delivery_state_save(&ro_view.session, delivery),
            Err(Error::Workspace(WorkspaceError::ReadOnly))
        ));

        let diag = host
            .diagnostics_preview_generate(&ro_view.session, None)
            .unwrap();
        assert_eq!(diag.version, 1);
        assert!(!diag.auto_upload);
        assert!(diag.verified_clean);
    }

    #[test]
    fn suite_prefs_and_delivery_state_persist_across_restart_and_isolate_spaces() {
        let home = tempdir().unwrap();

        let (space_a_id, saved_prefs, saved_delivery) = {
            let host = Desktop::new(home.path().to_owned());
            let view_a = host.current().unwrap();
            let space_a_id = view_a.active_id.clone();

            // 校验硬红线：严禁 autoSendSupported / onlineRecoverySupported / 0 份保留
            let bad_auto_send = WireDeliveryState {
                auto_send_supported: true,
                ..Default::default()
            };
            assert!(host
                .delivery_state_save(&view_a.session, bad_auto_send)
                .is_err());

            let bad_recovery = WireDeliveryState {
                online_recovery_supported: true,
                ..Default::default()
            };
            assert!(host
                .delivery_state_save(&view_a.session, bad_recovery)
                .is_err());

            let bad_daily = WireDeliveryState {
                daily_keep: 0,
                ..Default::default()
            };
            assert!(host
                .delivery_state_save(&view_a.session, bad_daily)
                .is_err());

            let bad_weekly = WireDeliveryState {
                weekly_keep: 0,
                ..Default::default()
            };
            assert!(host
                .delivery_state_save(&view_a.session, bad_weekly)
                .is_err());

            // 拒绝任何额外明文口令字段进入 WireDeliveryState
            let plaintext_attempt = serde_json::json!({
                "version": 1,
                "encryptionEnabled": true,
                "appLockEnabled": true,
                "autoBackupEnabled": false,
                "dailyKeep": 7,
                "weeklyKeep": 4,
                "frozen": false,
                "portableEnabled": false,
                "autoSendSupported": false,
                "onlineRecoverySupported": false,
                "passphrase": "plain-secret-must-be-rejected"
            });
            assert!(serde_json::from_value::<WireDeliveryState>(plaintext_attempt).is_err());

            let next_prefs = WirePlatformPrefs {
                version: 1,
                active_theme: ThemeId::SongQing,
                follow_system: false,
                density: DensityMode::Compact,
                high_contrast: true,
                reduced_motion: true,
                global_shortcuts_enabled: true,
                context_menu_enabled: true,
                local_ai_enabled: false,
            };
            let saved_prefs = host
                .platform_prefs_save(&view_a.session, next_prefs.clone())
                .unwrap();
            assert_eq!(saved_prefs, next_prefs);

            let next_delivery = WireDeliveryState {
                version: 1,
                encryption_enabled: true,
                app_lock_enabled: true,
                auto_backup_enabled: true,
                daily_keep: 14,
                weekly_keep: 8,
                frozen: true,
                portable_enabled: true,
                auto_send_supported: false,
                online_recovery_supported: false,
            };
            let saved_delivery = host
                .delivery_state_save(&view_a.session, next_delivery.clone())
                .unwrap();
            assert_eq!(saved_delivery, next_delivery);

            // 创建第二个空间 B，验证偏好与交付状态完全隔离
            let view_b = host
                .change(|store| store.create(&view_a.session, "空间B"))
                .unwrap();
            assert_ne!(view_b.active_id, space_a_id);
            assert_eq!(
                host.platform_prefs_read(&view_b.session).unwrap(),
                WirePlatformPrefs::default()
            );
            assert_eq!(
                host.delivery_state_read(&view_b.session).unwrap(),
                WireDeliveryState::default()
            );

            // 切回空间 A 并销毁宿主模拟重启
            let _ = host
                .change(|store| store.switch(&view_b.session, &space_a_id))
                .unwrap();

            (space_a_id, saved_prefs, saved_delivery)
        };

        let reopened = Desktop::new(home.path().to_owned());
        let view_after = reopened.current().unwrap();
        assert_eq!(view_after.active_id, space_a_id);
        assert_eq!(
            reopened.platform_prefs_read(&view_after.session).unwrap(),
            saved_prefs
        );
        assert_eq!(
            reopened.delivery_state_read(&view_after.session).unwrap(),
            saved_delivery
        );
    }

    #[test]
    fn diagnostics_preview_scrubs_paths_credentials_pii_and_body() {
        let home = tempdir().unwrap();
        let host = Desktop::new(home.path().to_owned());
        let view = host.current().unwrap();

        let sample = concat!(
            "failed path=/Users/linwei/Projects/Riverside/总平面图_v3.dwg ",
            "win=C:\\Users\\linwei\\Documents\\报价清单_2026.xlsx ",
            "file=消防审查回复表.pdf ",
            "contact=linwei.architect@example.com phone=+86 13800138000 ",
            "auth=Bearer eyJhbGciOiJIUzI1NiJ9.payload.sig ",
            "token=fwk_secret_9a8b7c6d5e99 ",
            "file_body=\"甲方内部核定单价 1280 元/平米，禁止外发\""
        );

        let preview = host
            .diagnostics_preview_generate(&view.session, Some(sample))
            .unwrap();
        assert_eq!(preview.version, 1);
        assert!(!preview.auto_upload);
        assert!(preview.verified_clean);
        assert!(preview.redacted_count >= 5);

        for forbidden in [
            "/Users/linwei",
            "C:\\Users\\linwei",
            "总平面图_v3.dwg",
            "报价清单_2026.xlsx",
            "消防审查回复表.pdf",
            "linwei.architect@example.com",
            "13800138000",
            "eyJhbGciOiJIUzI1NiJ9",
            "fwk_secret_9a8b7c6d5e99",
            "甲方内部核定单价",
        ] {
            assert!(
                !preview.redacted_text.contains(forbidden),
                "sensitive fragment leaked: {forbidden}"
            );
        }
    }
}
