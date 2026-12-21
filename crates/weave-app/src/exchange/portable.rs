//! H10 Windows 便携运行与跨平台迁移策略（Q145）。
//!
//! - 支持标准目录与自选便携目录之间迁移空间、设置、模板与组件，支持 Windows 盘符重映射（如 `D:\Work` -> `E:\Work`）；
//! - 硬红线 1：`copy_credentials_allowed` 恒为 `false`，严格剔除系统凭据、钥匙串、设备授权与安全书签；
//! - 硬红线 2：便携盘断开（`drive_connected == false`）立即阻断一切写入；
//! - 硬红线 3：macOS（`PlatformKind::MacOs`）独立迁移必须重新授权（`requires_reauthorization == true`）。

use crate::exchange::validate_relative_path;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

/// 宿主操作系统平台类别。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlatformKind {
    Windows,
    MacOs,
    Linux,
}

/// 运行数据目录模式。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StorageMode {
    Standard,
    Portable,
}

/// 便携迁移方向。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MigrationDirection {
    StandardToPortable,
    PortableToStandard,
    MacIndependentMigration,
}

/// 便携与迁移策略错误码。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PortableError {
    DriveDisconnected,
    CredentialsCopyForbidden,
    InvalidDriveMapping,
    InvalidPath,
    StorageError { message: String },
}

/// Windows 盘符重映射规则（如 `D:` -> `E:`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveLetterMapping {
    pub from_drive: String,
    pub to_drive: String,
}

impl DriveLetterMapping {
    pub fn new(from_drive: impl Into<String>, to_drive: impl Into<String>) -> Self {
        Self {
            from_drive: from_drive.into(),
            to_drive: to_drive.into(),
        }
    }
}

/// 便携运行配置。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableConfig {
    pub platform: PlatformKind,
    pub mode: StorageMode,
    pub standard_dir: String,
    pub portable_dir: String,
    pub drive_label: String,
    pub drive_connected: bool,
    /// 硬红线：恒为 `false`，禁止复制任何系统凭据或设备授权。
    pub copy_credentials_allowed: bool,
    /// macOS 独立迁移后是否需要重新授权目录。
    pub requires_reauthorization: bool,
}

impl PortableConfig {
    /// 构造默认安全的便携配置（永不复制凭据；macOS 默认要求重新授权）。
    pub fn new(
        platform: PlatformKind,
        mode: StorageMode,
        standard_dir: impl Into<String>,
        portable_dir: impl Into<String>,
        drive_label: impl Into<String>,
        drive_connected: bool,
    ) -> Self {
        Self {
            platform,
            mode,
            standard_dir: standard_dir.into(),
            portable_dir: portable_dir.into(),
            drive_label: drive_label.into(),
            drive_connected,
            copy_credentials_allowed: false,
            requires_reauthorization: platform == PlatformKind::MacOs,
        }
    }
}

/// 待迁移资产类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PortableAssetKind {
    Space,
    Setting,
    Template,
    Component,
    Credential,
    KeychainToken,
    DeviceGrant,
    SecurityBookmark,
}

impl PortableAssetKind {
    /// 是否属于禁止复制的本机凭据或系统设备授权资产。
    pub fn is_credential_or_grant(self) -> bool {
        matches!(
            self,
            Self::Credential | Self::KeychainToken | Self::DeviceGrant | Self::SecurityBookmark
        )
    }
}

/// 待规划迁移的单个条目。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableAsset {
    pub id: String,
    pub kind: PortableAssetKind,
    pub source_path: String,
    pub relative_target: String,
}

/// 通过安全过滤并完成盘符重映射后的迁移项。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableMigrationItem {
    pub id: String,
    pub kind: PortableAssetKind,
    pub source_path: String,
    pub remapped_target_path: String,
}

/// 便携迁移执行计划。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableMigrationPlan {
    pub direction: MigrationDirection,
    pub platform: PlatformKind,
    pub items_to_migrate: Vec<PortableMigrationItem>,
    pub excluded_credentials: Vec<String>,
    pub drive_mapping: Option<DriveLetterMapping>,
    pub copy_credentials_allowed: bool,
    pub requires_reauthorization: bool,
    pub write_allowed: bool,
}

fn normalize_drive_letter(raw: &str) -> Result<char, PortableError> {
    let trimmed = raw.trim();
    let mut chars = trimmed.chars();
    let Some(letter) = chars.next() else {
        return Err(PortableError::InvalidDriveMapping);
    };
    if !letter.is_ascii_alphabetic() {
        return Err(PortableError::InvalidDriveMapping);
    }
    match chars.as_str() {
        "" | ":" | ":\\" | ":/" => Ok(letter.to_ascii_uppercase()),
        _ => Err(PortableError::InvalidDriveMapping),
    }
}

/// 对 Windows 路径执行盘符重映射（如 `D:\Work\Alpha` -> `E:\Work\Alpha`）。
pub fn remap_windows_drive_path(
    path: &str,
    mapping: &DriveLetterMapping,
) -> Result<String, PortableError> {
    let from = normalize_drive_letter(&mapping.from_drive)?;
    let to = normalize_drive_letter(&mapping.to_drive)?;
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(PortableError::InvalidPath);
    }

    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[0] as char).to_ascii_uppercase() == from
    {
        let rest = &trimmed[2..];
        return Ok(format!("{to}:{rest}"));
    }
    Ok(trimmed.to_owned())
}

fn looks_like_credential_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [
        "credential",
        "keychain",
        "bookmark",
        "device-grant",
        "device_grant",
        "auth-token",
        "auth_token",
        ".keychain",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// 便携写操作门禁：
/// - 任何尝试打开 `copy_credentials_allowed` 的配置立即拒绝；
/// - 处于便携模式且外置盘断开（`drive_connected == false`）时立即停写。
pub fn ensure_portable_writable(config: &PortableConfig) -> Result<(), PortableError> {
    if config.copy_credentials_allowed {
        return Err(PortableError::CredentialsCopyForbidden);
    }
    if config.mode == StorageMode::Portable && !config.drive_connected {
        return Err(PortableError::DriveDisconnected);
    }
    Ok(())
}

/// 规划标准目录 <-> 便携目录（或 macOS 独立迁移）方案：
/// - 自动剔除一切凭据、钥匙串、设备授权与安全书签，记入 `excluded_credentials`；
/// - 拔盘状态直接返回 `PortableError::DriveDisconnected` 停止写入；
/// - 支持 Windows 盘符重映射；
/// - macOS 平台强制设置 `requires_reauthorization = true`。
pub fn plan_portable_migration(
    config: &PortableConfig,
    direction: MigrationDirection,
    assets: &[PortableAsset],
    drive_mapping: Option<&DriveLetterMapping>,
) -> Result<PortableMigrationPlan, PortableError> {
    if config.copy_credentials_allowed {
        return Err(PortableError::CredentialsCopyForbidden);
    }
    if !config.drive_connected {
        return Err(PortableError::DriveDisconnected);
    }

    let target_base = match direction {
        MigrationDirection::StandardToPortable => config.portable_dir.trim(),
        MigrationDirection::PortableToStandard | MigrationDirection::MacIndependentMigration => {
            config.standard_dir.trim()
        }
    };
    if target_base.is_empty() {
        return Err(PortableError::InvalidPath);
    }

    let remapped_base = if let Some(mapping) = drive_mapping {
        remap_windows_drive_path(target_base, mapping)?
    } else {
        target_base.to_owned()
    };

    let normalized_mapping = if let Some(mapping) = drive_mapping {
        let from = normalize_drive_letter(&mapping.from_drive)?;
        let to = normalize_drive_letter(&mapping.to_drive)?;
        Some(DriveLetterMapping::new(
            format!("{from}:"),
            format!("{to}:"),
        ))
    } else {
        None
    };

    let mut items_to_migrate = Vec::new();
    let mut excluded_credentials = Vec::new();

    for asset in assets {
        if asset.kind.is_credential_or_grant()
            || looks_like_credential_path(&asset.source_path)
            || looks_like_credential_path(&asset.relative_target)
        {
            excluded_credentials.push(asset.id.clone());
            continue;
        }

        validate_relative_path(&asset.relative_target).map_err(|_| PortableError::InvalidPath)?;

        let remapped_source = if let Some(mapping) = drive_mapping {
            remap_windows_drive_path(&asset.source_path, mapping)?
        } else {
            asset.source_path.clone()
        };

        let sep = if remapped_base.contains('\\') {
            '\\'
        } else {
            '/'
        };
        let clean_base = remapped_base.trim_end_matches(['/', '\\']);
        let clean_rel = if sep == '\\' {
            asset.relative_target.replace('/', "\\")
        } else {
            asset.relative_target.clone()
        };
        let remapped_target_path = format!("{clean_base}{sep}{clean_rel}");

        items_to_migrate.push(PortableMigrationItem {
            id: asset.id.clone(),
            kind: asset.kind,
            source_path: remapped_source,
            remapped_target_path,
        });
    }

    let requires_reauthorization = config.platform == PlatformKind::MacOs
        || direction == MigrationDirection::MacIndependentMigration;

    Ok(PortableMigrationPlan {
        direction,
        platform: config.platform,
        items_to_migrate,
        excluded_credentials,
        drive_mapping: normalized_mapping,
        copy_credentials_allowed: false,
        requires_reauthorization,
        write_allowed: true,
    })
}

/// 在便携写入门禁保护下执行排他文件写入：拔盘时零写入并立即报错 `DriveDisconnected`。
pub fn execute_portable_write_guard(
    config: &PortableConfig,
    target_dir: &Path,
    relative_file: &str,
    bytes: &[u8],
) -> Result<PathBuf, PortableError> {
    ensure_portable_writable(config)?;
    let segments = validate_relative_path(relative_file).map_err(|_| PortableError::InvalidPath)?;

    let mut current = target_dir.to_path_buf();
    if let Some((file_name, parents)) = segments.split_last() {
        for parent in parents {
            current.push(parent);
            fs::create_dir_all(&current).map_err(|e| PortableError::StorageError {
                message: e.to_string(),
            })?;
        }
        let target_path = current.join(file_name);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target_path)
            .map_err(|e| PortableError::StorageError {
                message: e.to_string(),
            })?;
        file.write_all(bytes)
            .and_then(|()| file.sync_all())
            .map_err(|e| PortableError::StorageError {
                message: e.to_string(),
            })?;
        Ok(target_path)
    } else {
        Err(PortableError::InvalidPath)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn portable_policy_matches_delivery_crypto_v1_contract() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../../tests/delivery-crypto-v1.json"))
                .unwrap();
        assert_eq!(
            fixture["portable"]["disconnectStopsWrites"],
            Value::Bool(true)
        );
        assert_eq!(
            fixture["portable"]["copyCredentialsAllowed"],
            Value::Bool(false)
        );
        assert_eq!(
            fixture["portable"]["macIndependentMigrationRequiresReauth"],
            Value::Bool(true)
        );
    }

    #[test]
    fn remaps_windows_drive_letters_and_strips_all_credentials() {
        let cfg = PortableConfig::new(
            PlatformKind::Windows,
            StorageMode::Portable,
            r"C:\Users\Alice\AppData\Roaming\FolderWeave",
            r"D:\Work\FolderWeavePortable",
            "FW-USB-01",
            true,
        );
        let assets = vec![
            PortableAsset {
                id: "space-1".into(),
                kind: PortableAssetKind::Space,
                source_path: r"D:\Work\Spaces\main.fwspace".into(),
                relative_target: "spaces/main.fwspace".into(),
            },
            PortableAsset {
                id: "setting-1".into(),
                kind: PortableAssetKind::Setting,
                source_path: r"D:\Work\settings.json".into(),
                relative_target: "config/settings.json".into(),
            },
            PortableAsset {
                id: "component-1".into(),
                kind: PortableAssetKind::Component,
                source_path: r"D:\Work\components\cad-viewer".into(),
                relative_target: "components/cad-viewer.json".into(),
            },
            PortableAsset {
                id: "cred-1".into(),
                kind: PortableAssetKind::Credential,
                source_path: r"D:\Work\os-cred.bin".into(),
                relative_target: "auth/os-cred.bin".into(),
            },
            PortableAsset {
                id: "keychain-1".into(),
                kind: PortableAssetKind::KeychainToken,
                source_path: r"D:\Work\keychain.dat".into(),
                relative_target: "auth/keychain.dat".into(),
            },
            PortableAsset {
                id: "grant-1".into(),
                kind: PortableAssetKind::DeviceGrant,
                source_path: r"D:\Work\device-grant.json".into(),
                relative_target: "auth/grant.json".into(),
            },
            PortableAsset {
                id: "bookmark-1".into(),
                kind: PortableAssetKind::SecurityBookmark,
                source_path: r"D:\Work\security.bookmark".into(),
                relative_target: "auth/security.bookmark".into(),
            },
            // 即便标为 Setting，文件名命中凭据特征也必须被剥离
            PortableAsset {
                id: "disguised-token".into(),
                kind: PortableAssetKind::Setting,
                source_path: r"D:\Work\auth_token.json".into(),
                relative_target: "config/auth_token.json".into(),
            },
        ];

        let mapping = DriveLetterMapping::new("D:", "E:");
        let plan = plan_portable_migration(
            &cfg,
            MigrationDirection::StandardToPortable,
            &assets,
            Some(&mapping),
        )
        .unwrap();

        assert!(!plan.copy_credentials_allowed);
        assert!(!plan.requires_reauthorization);
        assert_eq!(plan.items_to_migrate.len(), 3);
        assert_eq!(
            plan.items_to_migrate[0].source_path,
            r"E:\Work\Spaces\main.fwspace"
        );
        assert_eq!(
            plan.items_to_migrate[0].remapped_target_path,
            r"E:\Work\FolderWeavePortable\spaces\main.fwspace"
        );
        assert_eq!(
            plan.excluded_credentials,
            vec![
                "cred-1",
                "keychain-1",
                "grant-1",
                "bookmark-1",
                "disguised-token"
            ]
        );
    }

    #[test]
    fn disconnected_drive_immediately_halts_all_writes_with_zero_files_written() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = PortableConfig::new(
            PlatformKind::Windows,
            StorageMode::Portable,
            r"C:\Standard",
            r"E:\Portable",
            "FW-USB-01",
            false,
        );
        assert_eq!(
            ensure_portable_writable(&cfg).unwrap_err(),
            PortableError::DriveDisconnected
        );
        assert_eq!(
            execute_portable_write_guard(&cfg, dir.path(), "spaces/a.fwspace", b"hello")
                .unwrap_err(),
            PortableError::DriveDisconnected
        );
        assert!(!dir.path().join("spaces/a.fwspace").exists());
        assert_eq!(
            plan_portable_migration(&cfg, MigrationDirection::StandardToPortable, &[], None)
                .unwrap_err(),
            PortableError::DriveDisconnected
        );
    }

    #[test]
    fn macos_independent_migration_always_requires_reauthorization() {
        let cfg = PortableConfig::new(
            PlatformKind::MacOs,
            StorageMode::Standard,
            "/Users/alice/Library/Application Support/FolderWeave",
            "/Volumes/External/FolderWeave",
            "External",
            true,
        );
        let assets = vec![PortableAsset {
            id: "space-mac".into(),
            kind: PortableAssetKind::Space,
            source_path: "/Volumes/External/FolderWeave/spaces/design.fwspace".into(),
            relative_target: "spaces/design.fwspace".into(),
        }];
        let plan = plan_portable_migration(
            &cfg,
            MigrationDirection::MacIndependentMigration,
            &assets,
            None,
        )
        .unwrap();
        assert!(plan.requires_reauthorization);
        assert!(!plan.copy_credentials_allowed);
        assert_eq!(plan.items_to_migrate.len(), 1);
    }

    #[test]
    fn rejects_tampered_copy_credentials_flag() {
        let mut cfg = PortableConfig::new(
            PlatformKind::Windows,
            StorageMode::Portable,
            r"C:\Standard",
            r"E:\Portable",
            "FW-USB-01",
            true,
        );
        cfg.copy_credentials_allowed = true;
        assert_eq!(
            ensure_portable_writable(&cfg).unwrap_err(),
            PortableError::CredentialsCopyForbidden
        );
        assert_eq!(
            plan_portable_migration(&cfg, MigrationDirection::StandardToPortable, &[], None)
                .unwrap_err(),
            PortableError::CredentialsCopyForbidden
        );
    }
}
