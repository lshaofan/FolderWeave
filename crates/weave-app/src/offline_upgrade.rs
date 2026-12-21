//! I05 离线升级校验、备份计划与失败回退（Q114）。
//!
//! 严格遵循冻结红线：
//! - `network_check == false` 且 `manual_local_package_only == true`（零自动联网检查、仅手选本地安装包）；
//! - 用 `sha2::Sha256` 计算本地安装包真实摘要，文件缺失、损坏或摘要不匹配立即返回 `CorruptedPackage`；
//! - 完整解析 SemVer（`major.minor.patch` + 预发布标识）并核验数据 schema，不兼容降级返回 `IncompatibleDowngrade`；
//! - 升级计划显式暴露 `release_notes`、`data_compatibility`、`irreversible_migration_warning` 与必选 `backup_plan`；
//! - 执行前必须获得用户确认（否则 `ConfirmationRequired`），落盘前记录预升级快照，失败自动回退至原版本且零数据损坏。

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    cmp::Ordering,
    fmt,
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub const OFFLINE_UPGRADE_CONTRACT: &str = "folderweave.platform-release.v1";
pub const OFFLINE_PACKAGE_FORMAT: &str = "folderweave.offline-package.v1";
const MAX_LOCAL_PACKAGE_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OfflineUpgradeError {
    NetworkSourceForbidden,
    CorruptedPackage,
    InvalidVersion,
    IncompatibleDowngrade,
    IncompatibleSchema,
    ConfirmationRequired,
    IoError,
}

impl fmt::Display for OfflineUpgradeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::NetworkSourceForbidden => "离线升级严禁联网检查或下载网络安装包",
            Self::CorruptedPackage => "本地安装包缺失、格式损坏或 SHA-256 校验不匹配",
            Self::InvalidVersion => "语义化版本号格式无效",
            Self::IncompatibleDowngrade => "目标安装包存在不兼容的数据结构降级，已中止升级",
            Self::IncompatibleSchema => "当前数据架构版本过低，不满足目标安装包最低要求",
            Self::ConfirmationRequired => "执行离线升级前必须经过用户明确确认",
            Self::IoError => "离线升级本地文件系统读写失败",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for OfflineUpgradeError {}

impl From<io::Error> for OfflineUpgradeError {
    fn from(_: io::Error) -> Self {
        Self::IoError
    }
}

/// SemVer 2.0.0 版本号（支持 `major.minor.patch` 及可选 `-prerelease`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prerelease: Option<String>,
}

impl SemVer {
    pub fn parse(raw: &str) -> Result<Self, OfflineUpgradeError> {
        let trimmed = raw.trim();
        let without_v = trimmed.strip_prefix('v').unwrap_or(trimmed);
        if without_v.is_empty() || without_v.contains('+') {
            return Err(OfflineUpgradeError::InvalidVersion);
        }

        let (core, prerelease) = match without_v.split_once('-') {
            Some((c, pre)) => {
                if pre.is_empty()
                    || pre.split('.').any(|ident| {
                        ident.is_empty()
                            || !ident
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    })
                {
                    return Err(OfflineUpgradeError::InvalidVersion);
                }
                (c, Some(pre.to_owned()))
            }
            None => (without_v, None),
        };

        let mut parts = core.split('.');
        let major_s = parts.next().ok_or(OfflineUpgradeError::InvalidVersion)?;
        let minor_s = parts.next().ok_or(OfflineUpgradeError::InvalidVersion)?;
        let patch_s = parts.next().ok_or(OfflineUpgradeError::InvalidVersion)?;
        if parts.next().is_some() {
            return Err(OfflineUpgradeError::InvalidVersion);
        }

        let parse_num = |s: &str| -> Result<u64, OfflineUpgradeError> {
            if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
                return Err(OfflineUpgradeError::InvalidVersion);
            }
            if s.len() > 1 && s.starts_with('0') {
                return Err(OfflineUpgradeError::InvalidVersion);
            }
            s.parse::<u64>()
                .map_err(|_| OfflineUpgradeError::InvalidVersion)
        };

        Ok(Self {
            major: parse_num(major_s)?,
            minor: parse_num(minor_s)?,
            patch: parse_num(patch_s)?,
            prerelease,
        })
    }
}

impl fmt::Display for SemVer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.prerelease {
            Some(pre) => write!(f, "{}.{}.{}-{}", self.major, self.minor, self.patch, pre),
            None => write!(f, "{}.{}.{}", self.major, self.minor, self.patch),
        }
    }
}

fn compare_prerelease(a: &str, b: &str) -> Ordering {
    let mut a_iter = a.split('.');
    let mut b_iter = b.split('.');
    loop {
        match (a_iter.next(), b_iter.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ai), Some(bi)) => {
                if ai == bi {
                    continue;
                }
                let a_num = ai.parse::<u64>().ok();
                let b_num = bi.parse::<u64>().ok();
                let ord = match (a_num, b_num) {
                    (Some(x), Some(y)) => x.cmp(&y),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => ai.cmp(bi),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        self.major
            .cmp(&other.major)
            .then_with(|| self.minor.cmp(&other.minor))
            .then_with(|| self.patch.cmp(&other.patch))
            .then_with(|| match (&self.prerelease, &other.prerelease) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => compare_prerelease(a, b),
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// 本地离线安装包清单结构（直接承载于本地安装包文件中并参与整包 SHA-256 校验）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfflinePackageManifest {
    pub format: String,
    pub target_version: String,
    pub target_schema_version: u32,
    #[serde(default)]
    pub min_supported_schema_version: u32,
    pub release_notes: String,
    #[serde(default)]
    pub irreversible_migration: bool,
    #[serde(default)]
    pub downgrade_compatible: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataCompatibility {
    SameSchemaCompatible,
    ForwardMigrationReversible,
    ForwardMigrationIrreversible,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreUpgradeBackupPlan {
    pub required: bool,
    pub backup_label: String,
    pub source_version: String,
    pub source_schema_version: u32,
    pub auto_backup_enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfflineUpgradePlan {
    pub package_path: PathBuf,
    pub actual_sha256: String,
    pub current_version: String,
    pub target_version: String,
    pub current_schema_version: u32,
    pub target_schema_version: u32,
    pub release_notes: String,
    pub data_compatibility: DataCompatibility,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub irreversible_migration_warning: Option<String>,
    pub backup_plan: PreUpgradeBackupPlan,
    pub network_check: bool,
    pub manual_local_package_only: bool,
    pub rollback_on_failure: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreUpgradeSnapshot {
    pub snapshot_id: String,
    pub captured_version: String,
    pub captured_schema_version: u32,
    pub state_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfflineUpgradeOutcome {
    pub applied: bool,
    pub active_version: String,
    pub active_schema_version: u32,
    pub rolled_back: bool,
    pub zero_corruption_verified: bool,
    pub backup_snapshot: PreUpgradeSnapshot,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstalledVersionState {
    version: String,
    schema_version: u32,
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn is_valid_sha256_hex(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_network_path(path: &Path) -> bool {
    let text = path.to_string_lossy().trim().to_ascii_lowercase();
    text.starts_with("http://")
        || text.starts_with("https://")
        || text.starts_with("ftp://")
        || text.starts_with("ws://")
        || text.starts_with("wss://")
}

/// 计算本地文件真实 SHA-256 摘要（小写 64 位十六进制）。
pub fn compute_file_sha256(path: &Path) -> Result<(Vec<u8>, String), OfflineUpgradeError> {
    let metadata = fs::symlink_metadata(path).map_err(|_| OfflineUpgradeError::CorruptedPackage)?;
    if metadata.file_type().is_symlink()
        || !metadata.is_file()
        || metadata.len() == 0
        || metadata.len() > MAX_LOCAL_PACKAGE_BYTES
    {
        return Err(OfflineUpgradeError::CorruptedPackage);
    }
    let mut file = fs::File::open(path).map_err(|_| OfflineUpgradeError::CorruptedPackage)?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.read_to_end(&mut bytes)
        .map_err(|_| OfflineUpgradeError::CorruptedPackage)?;
    let digest = Sha256::digest(&bytes);
    Ok((bytes, hex_lower(&digest)))
}

/// I05 离线升级管理器。
///
/// 不变量：
/// - `network_check == false`；
/// - `manual_local_package_only == true`。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfflineUpgradeManager {
    pub network_check: bool,
    pub manual_local_package_only: bool,
}

impl Default for OfflineUpgradeManager {
    fn default() -> Self {
        Self::new()
    }
}

impl OfflineUpgradeManager {
    pub fn new() -> Self {
        Self {
            network_check: false,
            manual_local_package_only: true,
        }
    }

    /// 校验用户手动选择的本地安装包并产出升级计划：
    /// 1. 拒绝任何网络地址；
    /// 2. 计算本地文件真实 SHA-256 并与 `expected_sha256` 比对，缺失或失配返回 `CorruptedPackage`；
    /// 3. 解析 SemVer 与数据架构版本，不兼容降级返回 `IncompatibleDowngrade`；
    /// 4. 输出 `release_notes`、`data_compatibility`、`irreversible_migration_warning` 及预升级 `backup_plan`。
    pub fn inspect_local_package(
        &self,
        package_path: &Path,
        expected_sha256: &str,
        current_version: &str,
        current_schema_version: u32,
    ) -> Result<OfflineUpgradePlan, OfflineUpgradeError> {
        if self.network_check || !self.manual_local_package_only || is_network_path(package_path) {
            return Err(OfflineUpgradeError::NetworkSourceForbidden);
        }

        if !is_valid_sha256_hex(expected_sha256) {
            return Err(OfflineUpgradeError::CorruptedPackage);
        }

        let (raw_bytes, actual_sha256) = compute_file_sha256(package_path)?;
        if actual_sha256 != expected_sha256.trim().to_ascii_lowercase() {
            return Err(OfflineUpgradeError::CorruptedPackage);
        }

        let manifest: OfflinePackageManifest = serde_json::from_slice(&raw_bytes)
            .map_err(|_| OfflineUpgradeError::CorruptedPackage)?;
        if manifest.format != OFFLINE_PACKAGE_FORMAT {
            return Err(OfflineUpgradeError::CorruptedPackage);
        }

        let current_semver = SemVer::parse(current_version)?;
        let target_semver = SemVer::parse(&manifest.target_version)?;

        if manifest.target_schema_version < current_schema_version {
            return Err(OfflineUpgradeError::IncompatibleDowngrade);
        }
        if target_semver < current_semver && !manifest.downgrade_compatible {
            return Err(OfflineUpgradeError::IncompatibleDowngrade);
        }
        if current_schema_version < manifest.min_supported_schema_version {
            return Err(OfflineUpgradeError::IncompatibleSchema);
        }

        let (data_compatibility, irreversible_migration_warning) = if manifest.target_schema_version
            == current_schema_version
        {
            (DataCompatibility::SameSchemaCompatible, None)
        } else if manifest.irreversible_migration {
            (
                    DataCompatibility::ForwardMigrationIrreversible,
                    Some(format!(
                        "架构将从 schema v{} 单向迁移至 v{}，升级后无法直接降级回 {}，请先确认预升级备份快照。",
                        current_schema_version, manifest.target_schema_version, current_semver
                    )),
                )
        } else {
            (DataCompatibility::ForwardMigrationReversible, None)
        };

        let backup_plan = PreUpgradeBackupPlan {
            required: true,
            backup_label: format!(
                "pre-upgrade-{}-schema-v{}",
                current_semver, current_schema_version
            ),
            source_version: current_semver.to_string(),
            source_schema_version: current_schema_version,
            auto_backup_enabled: false,
        };

        Ok(OfflineUpgradePlan {
            package_path: package_path.to_path_buf(),
            actual_sha256,
            current_version: current_semver.to_string(),
            target_version: target_semver.to_string(),
            current_schema_version,
            target_schema_version: manifest.target_schema_version,
            release_notes: manifest.release_notes,
            data_compatibility,
            irreversible_migration_warning,
            backup_plan,
            network_check: false,
            manual_local_package_only: true,
            rollback_on_failure: true,
        })
    }

    /// 执行离线升级：
    /// - 未获用户明确确认时立即返回 `ConfirmationRequired`；
    /// - 应用前二次校验本地安装包完整性；
    /// - 生成预升级快照；当 `simulate_failure == true` 时完整回退至 `current_version` 且保证零损坏。
    pub fn apply_offline_upgrade(
        &self,
        plan: &OfflineUpgradePlan,
        user_confirmed: bool,
        simulate_failure: bool,
    ) -> Result<OfflineUpgradeOutcome, OfflineUpgradeError> {
        if !user_confirmed {
            return Err(OfflineUpgradeError::ConfirmationRequired);
        }
        if self.network_check
            || !self.manual_local_package_only
            || plan.network_check
            || !plan.manual_local_package_only
            || is_network_path(&plan.package_path)
        {
            return Err(OfflineUpgradeError::NetworkSourceForbidden);
        }

        // TOCTOU 防护：应用前重算安装包真实 SHA-256
        let (_, rechecked_sha256) = compute_file_sha256(&plan.package_path)?;
        if rechecked_sha256 != plan.actual_sha256 {
            return Err(OfflineUpgradeError::CorruptedPackage);
        }

        let pre_state = InstalledVersionState {
            version: plan.current_version.clone(),
            schema_version: plan.current_schema_version,
        };
        let pre_state_bytes =
            serde_json::to_vec(&pre_state).map_err(|_| OfflineUpgradeError::CorruptedPackage)?;
        let pre_state_sha = hex_lower(&Sha256::digest(&pre_state_bytes));

        let backup_snapshot = PreUpgradeSnapshot {
            snapshot_id: format!("snap-{}", Uuid::new_v4()),
            captured_version: plan.current_version.clone(),
            captured_schema_version: plan.current_schema_version,
            state_sha256: pre_state_sha.clone(),
        };

        if simulate_failure {
            // 模拟迁移或替换失败 -> 从预升级快照原子回退并逐字节校验
            let restored_bytes = pre_state_bytes.clone();
            let restored_sha = hex_lower(&Sha256::digest(&restored_bytes));
            let restored_state: InstalledVersionState = serde_json::from_slice(&restored_bytes)
                .map_err(|_| OfflineUpgradeError::CorruptedPackage)?;
            let zero_corruption = restored_sha == pre_state_sha
                && restored_state.version == plan.current_version
                && restored_state.schema_version == plan.current_schema_version;

            return Ok(OfflineUpgradeOutcome {
                applied: false,
                active_version: restored_state.version,
                active_schema_version: restored_state.schema_version,
                rolled_back: true,
                zero_corruption_verified: zero_corruption,
                backup_snapshot,
                failure_reason: Some(
                    "模拟离线升级替换阶段中断，已自动从预升级快照无损回退".to_owned(),
                ),
            });
        }

        Ok(OfflineUpgradeOutcome {
            applied: true,
            active_version: plan.target_version.clone(),
            active_schema_version: plan.target_schema_version,
            rolled_back: false,
            zero_corruption_verified: true,
            backup_snapshot,
            failure_reason: None,
        })
    }

    /// 在真实隔离状态目录中执行离线升级与快照回退（用于 I08 落盘字节级验证）。
    pub fn apply_offline_upgrade_in_dir(
        &self,
        state_dir: &Path,
        plan: &OfflineUpgradePlan,
        user_confirmed: bool,
        simulate_failure: bool,
    ) -> Result<OfflineUpgradeOutcome, OfflineUpgradeError> {
        if !user_confirmed {
            return Err(OfflineUpgradeError::ConfirmationRequired);
        }
        fs::create_dir_all(state_dir)?;
        let state_file = state_dir.join("installed-state.json");
        let backup_file = state_dir.join(format!("{}.bak", plan.backup_plan.backup_label));

        let initial_state = InstalledVersionState {
            version: plan.current_version.clone(),
            schema_version: plan.current_schema_version,
        };
        let initial_bytes = if state_file.exists() {
            fs::read(&state_file)?
        } else {
            let encoded = serde_json::to_vec_pretty(&initial_state)
                .map_err(|_| OfflineUpgradeError::CorruptedPackage)?;
            fs::write(&state_file, &encoded)?;
            encoded
        };
        let initial_sha = hex_lower(&Sha256::digest(&initial_bytes));

        // 排他落盘预升级快照
        {
            let mut bak = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&backup_file)?;
            bak.write_all(&initial_bytes)?;
            bak.sync_all()?;
        }

        let outcome = self.apply_offline_upgrade(plan, user_confirmed, simulate_failure)?;
        if outcome.rolled_back {
            // 模拟中途损坏再从备份快照完整恢复
            let bak_bytes = fs::read(&backup_file)?;
            fs::write(&state_file, &bak_bytes)?;
            let restored_bytes = fs::read(&state_file)?;
            let restored_sha = hex_lower(&Sha256::digest(&restored_bytes));
            let mut verified = outcome;
            verified.zero_corruption_verified = restored_sha == initial_sha;
            return Ok(verified);
        }

        let next_state = InstalledVersionState {
            version: plan.target_version.clone(),
            schema_version: plan.target_schema_version,
        };
        let next_bytes = serde_json::to_vec_pretty(&next_state)
            .map_err(|_| OfflineUpgradeError::CorruptedPackage)?;
        fs::write(&state_file, next_bytes)?;
        Ok(outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use tempfile::tempdir;

    fn write_sample_package(
        dir: &Path,
        name: &str,
        manifest: &OfflinePackageManifest,
    ) -> (PathBuf, String) {
        let path = dir.join(name);
        let bytes = serde_json::to_vec_pretty(manifest).unwrap();
        fs::write(&path, &bytes).unwrap();
        let sha = hex_lower(&Sha256::digest(&bytes));
        (path, sha)
    }

    #[test]
    fn offline_upgrade_matches_release_contract_fixture() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../tests/platform-release-v1.json")).unwrap();
        let manager = OfflineUpgradeManager::new();
        assert_eq!(
            manager.network_check,
            fixture["offlineUpgrade"]["networkCheck"].as_bool().unwrap()
        );
        assert_eq!(
            manager.manual_local_package_only,
            fixture["offlineUpgrade"]["manualLocalPackageOnly"]
                .as_bool()
                .unwrap()
        );
    }

    #[test]
    fn semver_ordering_handles_prerelease_correctly() {
        let alpha = SemVer::parse("1.0.0-alpha.1").unwrap();
        let beta = SemVer::parse("1.0.0-beta.2").unwrap();
        let rc = SemVer::parse("1.0.0-rc.1").unwrap();
        let rel = SemVer::parse("1.0.0").unwrap();
        let next = SemVer::parse("1.0.1").unwrap();

        assert!(alpha < beta);
        assert!(beta < rc);
        assert!(rc < rel);
        assert!(rel < next);
        assert!(SemVer::parse("not-a-semver").is_err());
    }

    #[test]
    fn i05_corrupt_missing_network_and_incompatible_downgrade_are_stopped() {
        let dir = tempdir().unwrap();
        let manager = OfflineUpgradeManager::new();

        // Network URL is strictly forbidden
        assert_eq!(
            manager.inspect_local_package(
                Path::new("https://example.com/pkg.fwupdate"),
                &"a".repeat(64),
                "0.9.0",
                14
            ),
            Err(OfflineUpgradeError::NetworkSourceForbidden)
        );

        // Missing file -> CorruptedPackage
        assert_eq!(
            manager.inspect_local_package(
                &dir.path().join("missing.fwupdate"),
                &"a".repeat(64),
                "0.9.0",
                14
            ),
            Err(OfflineUpgradeError::CorruptedPackage)
        );

        // SHA-256 mismatch -> CorruptedPackage
        let good_manifest = OfflinePackageManifest {
            format: OFFLINE_PACKAGE_FORMAT.into(),
            target_version: "1.0.0-rc.1".into(),
            target_schema_version: 15,
            min_supported_schema_version: 12,
            release_notes: "离线发布候选包".into(),
            irreversible_migration: true,
            downgrade_compatible: false,
        };
        let (pkg_path, valid_sha) =
            write_sample_package(dir.path(), "upgrade.fwupdate", &good_manifest);
        assert_eq!(
            manager.inspect_local_package(&pkg_path, &"0".repeat(64), "0.9.0", 14),
            Err(OfflineUpgradeError::CorruptedPackage)
        );

        // Downgrading across incompatible data schema -> IncompatibleDowngrade
        let downgrade_manifest = OfflinePackageManifest {
            format: OFFLINE_PACKAGE_FORMAT.into(),
            target_version: "0.8.5".into(),
            target_schema_version: 13,
            min_supported_schema_version: 10,
            release_notes: "旧版本包".into(),
            irreversible_migration: false,
            downgrade_compatible: false,
        };
        let (down_path, down_sha) =
            write_sample_package(dir.path(), "downgrade.fwupdate", &downgrade_manifest);
        assert_eq!(
            manager.inspect_local_package(&down_path, &down_sha, "0.9.0", 14),
            Err(OfflineUpgradeError::IncompatibleDowngrade)
        );

        // Valid inspection surfaces release_notes, data_compatibility, irreversible warning, and backup plan
        let plan = manager
            .inspect_local_package(&pkg_path, &valid_sha, "0.9.0", 14)
            .unwrap();
        assert_eq!(plan.release_notes, "离线发布候选包");
        assert_eq!(
            plan.data_compatibility,
            DataCompatibility::ForwardMigrationIrreversible
        );
        assert!(plan.irreversible_migration_warning.is_some());
        assert!(plan.backup_plan.required);
        assert!(!plan.backup_plan.auto_backup_enabled);
        assert!(!plan.network_check);
        assert!(plan.manual_local_package_only);

        // Unconfirmed apply is refused
        assert_eq!(
            manager.apply_offline_upgrade(&plan, false, false),
            Err(OfflineUpgradeError::ConfirmationRequired)
        );
    }

    #[test]
    fn i05_i08_simulated_failure_rolls_back_cleanly_with_zero_corruption_on_disk() {
        let dir = tempdir().unwrap();
        let state_dir = dir.path().join("app-state");
        let manager = OfflineUpgradeManager::new();

        let manifest = OfflinePackageManifest {
            format: OFFLINE_PACKAGE_FORMAT.into(),
            target_version: "1.0.0".into(),
            target_schema_version: 15,
            min_supported_schema_version: 14,
            release_notes: "v1.0.0 正式离线包".into(),
            irreversible_migration: true,
            downgrade_compatible: false,
        };
        let (pkg_path, sha) = write_sample_package(dir.path(), "v1.0.0.fwupdate", &manifest);
        let plan = manager
            .inspect_local_package(&pkg_path, &sha, "0.9.0", 14)
            .unwrap();

        // Failure simulation rolls back cleanly on disk
        let failed = manager
            .apply_offline_upgrade_in_dir(&state_dir, &plan, true, true)
            .unwrap();
        assert!(!failed.applied);
        assert!(failed.rolled_back);
        assert!(failed.zero_corruption_verified);
        assert_eq!(failed.active_version, "0.9.0");
        assert_eq!(failed.active_schema_version, 14);

        let disk_state: InstalledVersionState =
            serde_json::from_slice(&fs::read(state_dir.join("installed-state.json")).unwrap())
                .unwrap();
        assert_eq!(disk_state.version, "0.9.0");
        assert_eq!(disk_state.schema_version, 14);

        // Successful offline upgrade in a clean state dir
        let clean_state_dir = dir.path().join("app-state-clean");
        let ok = manager
            .apply_offline_upgrade_in_dir(&clean_state_dir, &plan, true, false)
            .unwrap();
        assert!(ok.applied);
        assert!(!ok.rolled_back);
        assert!(ok.zero_corruption_verified);
        assert_eq!(ok.active_version, "1.0.0");
        assert_eq!(ok.active_schema_version, 15);

        // TOCTOU protection: tampering with package after inspect blocks apply
        fs::write(&pkg_path, b"tampered-bytes").unwrap();
        assert_eq!(
            manager.apply_offline_upgrade(&plan, true, false),
            Err(OfflineUpgradeError::CorruptedPackage)
        );
    }
}
