//! J03 预留能力边界接口与 J04 本地运行红线核验（Q112、Q118、Q119、Q137、Q143、Q146）。
//!
//! 严格遵循冻结契约 `folderweave.platform-release.v1`：
//! - 本地 AI 适配：默认关闭、严禁在线模型调用与静默下载、无运行时仍可正常浏览与交换；
//! - 地理边界：支持校验并存储 WGS-84 经纬度与 `.geojson`/`.gpx`/`.kml` 引用、严禁在线底图、默认隐藏并在导出时剥离 GPS；
//! - 移动伴侣交换：仅允许相对路径与不透明 ID、严禁桌面绝对路径混入、严禁移动端代码混入桌面端、无伴侣设备完全独立可用；
//! - 本地运行红线：零主动联网、零遥测、零局域网发现、Git 永久只读、默认整理模式不改原件、C06 生产重命名阻断。

use serde::{Deserialize, Serialize};
use std::fmt;

pub const RESERVED_API_CONTRACT: &str = "folderweave.platform-release.v1";

// ============================================================================
// J03-A: Local AI Adapter
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeState {
    NotInstalledBrowseAvailable,
    InstalledDisabled,
    InstalledReady,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LocalAiError {
    PolicyViolation,
    AdapterDisabled,
    RuntimeNotInstalled,
}

impl fmt::Display for LocalAiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::PolicyViolation => "违反本地 AI 红线：禁止在线模型调用或静默下载模型",
            Self::AdapterDisabled => "本地 AI 适配器默认关闭，启用前须由用户主动开启",
            Self::RuntimeNotInstalled => "未安装本地 AI 运行时，普通浏览与交换不受影响",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for LocalAiError {}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalAiAdapterConfig {
    pub enabled: bool,
    pub online_model_call_allowed: bool,
    pub silent_model_download_allowed: bool,
    pub works_without_runtime: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_model_dir: Option<String>,
}

impl Default for LocalAiAdapterConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            online_model_call_allowed: false,
            silent_model_download_allowed: false,
            works_without_runtime: true,
            local_model_dir: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalAiStatus {
    pub enabled: bool,
    pub runtime_installed: bool,
    pub runtime_state: RuntimeState,
    pub browsing_available: bool,
    pub exchange_available: bool,
    pub online_model_call_allowed: bool,
    pub silent_model_download_allowed: bool,
    pub works_without_runtime: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalInferenceRequest {
    pub endpoint: String,
    pub auto_download_model: bool,
    pub prompt: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalInferenceResponse {
    pub executed_locally: bool,
    pub endpoint: String,
    pub output: String,
}

fn is_online_endpoint(endpoint: &str) -> bool {
    let lower = endpoint.trim().to_ascii_lowercase();
    if lower.is_empty() || lower.starts_with("local://") || lower == "in-process" {
        return false;
    }
    lower.contains("://")
        || lower.starts_with("http:")
        || lower.starts_with("https:")
        || lower.contains("openai.")
        || lower.contains("googleapis.")
        || lower.contains("anthropic.")
        || lower.contains("huggingface.")
        || lower.contains(':')
}

impl LocalAiAdapterConfig {
    /// 查询本地 AI 状态：即便未安装本地运行时，浏览与交换仍保持完全可用。
    pub fn status(&self, runtime_installed: bool) -> LocalAiStatus {
        let runtime_state = if !runtime_installed {
            RuntimeState::NotInstalledBrowseAvailable
        } else if !self.enabled {
            RuntimeState::InstalledDisabled
        } else {
            RuntimeState::InstalledReady
        };

        LocalAiStatus {
            enabled: self.enabled,
            runtime_installed,
            runtime_state,
            browsing_available: true,
            exchange_available: true,
            online_model_call_allowed: false,
            silent_model_download_allowed: false,
            works_without_runtime: true,
        }
    }

    /// 请求本地推理：任何在线端点或自动/静默下载标记立即返回 `PolicyViolation`。
    pub fn request_inference(
        &self,
        req: &LocalInferenceRequest,
        runtime_installed: bool,
    ) -> Result<LocalInferenceResponse, LocalAiError> {
        if self.online_model_call_allowed
            || self.silent_model_download_allowed
            || req.auto_download_model
            || is_online_endpoint(&req.endpoint)
        {
            return Err(LocalAiError::PolicyViolation);
        }
        if !self.enabled {
            return Err(LocalAiError::AdapterDisabled);
        }
        if !runtime_installed {
            return Err(LocalAiError::RuntimeNotInstalled);
        }

        let endpoint = if req.endpoint.trim().is_empty() {
            "local://in-process".to_owned()
        } else {
            req.endpoint.trim().to_owned()
        };

        Ok(LocalInferenceResponse {
            executed_locally: true,
            endpoint,
            output: format!("local-adapter-ready:{}", req.prompt.chars().count()),
        })
    }
}

// ============================================================================
// J03-B: Geographic Boundary
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeoFileKind {
    GeoJson,
    Gpx,
    Kml,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GeoError {
    NonFiniteCoordinate,
    InvalidLatitude,
    InvalidLongitude,
    UnsupportedGeoFormat,
    OnlineBasemapForbidden,
    InvalidRelativePath,
}

impl fmt::Display for GeoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::NonFiniteCoordinate => "经纬度必须为有限数值",
            Self::InvalidLatitude => "纬度超出 WGS-84 合法区间 [-90, 90]",
            Self::InvalidLongitude => "经度超出 WGS-84 合法区间 [-180, 180]",
            Self::UnsupportedGeoFormat => "仅支持通用地理文件格式（.geojson / .gpx / .kml）",
            Self::OnlineBasemapForbidden => "地理边界红线禁止加载在线底图或远程瓦片服务",
            Self::InvalidRelativePath => "地理文件引用必须使用安全相对路径",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for GeoError {}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeoCoordinate {
    pub lat: f64,
    pub lon: f64,
}

impl GeoCoordinate {
    pub fn new(lat: f64, lon: f64) -> Result<Self, GeoError> {
        if !lat.is_finite() || !lon.is_finite() {
            return Err(GeoError::NonFiniteCoordinate);
        }
        if !(-90.0..=90.0).contains(&lat) {
            return Err(GeoError::InvalidLatitude);
        }
        if !(-180.0..=180.0).contains(&lon) {
            return Err(GeoError::InvalidLongitude);
        }
        Ok(Self { lat, lon })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeoBoundaryPolicy {
    pub save_coordinates_allowed: bool,
    pub online_basemap_allowed: bool,
    pub gps_hidden_by_default: bool,
}

impl Default for GeoBoundaryPolicy {
    fn default() -> Self {
        Self {
            save_coordinates_allowed: true,
            online_basemap_allowed: false,
            gps_hidden_by_default: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeoFileRecord {
    pub record_id: String,
    pub relative_path: String,
    pub kind: GeoFileKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coordinate: Option<GeoCoordinate>,
    pub online_basemap_allowed: bool,
    pub gps_hidden_by_default: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeoExportView {
    pub record_id: String,
    pub relative_path: String,
    pub kind: GeoFileKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coordinate: Option<GeoCoordinate>,
    pub gps_stripped: bool,
}

fn detect_geo_file_kind(path: &str) -> Result<GeoFileKind, GeoError> {
    let lower = path.trim().to_ascii_lowercase();
    if lower.ends_with(".geojson") {
        Ok(GeoFileKind::GeoJson)
    } else if lower.ends_with(".gpx") {
        Ok(GeoFileKind::Gpx)
    } else if lower.ends_with(".kml") {
        Ok(GeoFileKind::Kml)
    } else {
        Err(GeoError::UnsupportedGeoFormat)
    }
}

fn has_desktop_absolute_path(raw: &str) -> bool {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    let bytes = trimmed.as_bytes();
    let has_win_drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/');

    has_win_drive
        || trimmed.starts_with('/')
        || trimmed.starts_with("\\\\")
        || trimmed.starts_with('\\')
        || lower.starts_with("file://")
        || lower.contains("/users/")
        || lower.contains("/volumes/")
        || lower.contains("/home/")
        || lower.contains(":\\")
}

fn has_path_traversal(raw: &str) -> bool {
    raw.split(['/', '\\']).any(|seg| seg == "..")
}

impl GeoFileRecord {
    pub fn new(
        record_id: impl Into<String>,
        relative_path: impl Into<String>,
        coordinate: Option<GeoCoordinate>,
    ) -> Result<Self, GeoError> {
        let record_id = record_id.into().trim().to_owned();
        let relative_path = relative_path.into().trim().to_owned();
        if record_id.is_empty()
            || relative_path.is_empty()
            || has_desktop_absolute_path(&relative_path)
            || has_path_traversal(&relative_path)
        {
            return Err(GeoError::InvalidRelativePath);
        }
        let kind = detect_geo_file_kind(&relative_path)?;
        Ok(Self {
            record_id,
            relative_path,
            kind,
            coordinate,
            online_basemap_allowed: false,
            gps_hidden_by_default: true,
        })
    }

    /// 任何在线底图或瓦片请求恒定拒绝。
    pub fn request_online_basemap(&self, _tile_url: &str) -> Result<(), GeoError> {
        Err(GeoError::OnlineBasemapForbidden)
    }

    /// 导出地理记录：默认剥离 GPS 坐标，仅在显式取消隐藏（`explicitly_unmask_gps == true`）时输出。
    pub fn export(&self, explicitly_unmask_gps: bool) -> GeoExportView {
        if explicitly_unmask_gps {
            GeoExportView {
                record_id: self.record_id.clone(),
                relative_path: self.relative_path.clone(),
                kind: self.kind,
                coordinate: self.coordinate,
                gps_stripped: false,
            }
        } else {
            GeoExportView {
                record_id: self.record_id.clone(),
                relative_path: self.relative_path.clone(),
                kind: self.kind,
                coordinate: None,
                gps_stripped: self.coordinate.is_some(),
            }
        }
    }
}

// ============================================================================
// J03-C: Mobile Companion Exchange
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MobileExchangeError {
    EmptyIdentifier,
    EmptyRelativePath,
    DesktopPathForbidden,
    PathTraversalForbidden,
    MobileCodeMixedForbidden,
}

impl fmt::Display for MobileExchangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::EmptyIdentifier => "移动伴侣交换包缺少项目或记录不透明标识",
            Self::EmptyRelativePath => "移动伴侣交换包缺少相对路径引用",
            Self::DesktopPathForbidden => "移动伴侣交换包严禁携带任何桌面端绝对路径",
            Self::PathTraversalForbidden => "移动伴侣交换包禁止包含上级目录穿越片段",
            Self::MobileCodeMixedForbidden => "桌面端核心严禁混入移动端实现代码",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for MobileExchangeError {}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileCompanionPacket {
    pub project_id: String,
    pub record_id: String,
    pub relative_path: String,
    pub desktop_path_in_exchange_allowed: bool,
    pub mobile_code_mixed_into_desktop: bool,
    pub works_without_companion: bool,
}

impl MobileCompanionPacket {
    pub fn new(
        project_id: impl Into<String>,
        record_id: impl Into<String>,
        relative_path: impl Into<String>,
    ) -> Result<Self, MobileExchangeError> {
        let packet = Self {
            project_id: project_id.into().trim().to_owned(),
            record_id: record_id.into().trim().to_owned(),
            relative_path: relative_path.into().trim().to_owned(),
            desktop_path_in_exchange_allowed: false,
            mobile_code_mixed_into_desktop: false,
            works_without_companion: true,
        };
        packet.validate()?;
        Ok(packet)
    }

    pub fn validate(&self) -> Result<(), MobileExchangeError> {
        if self.mobile_code_mixed_into_desktop {
            return Err(MobileExchangeError::MobileCodeMixedForbidden);
        }
        if self.desktop_path_in_exchange_allowed {
            return Err(MobileExchangeError::DesktopPathForbidden);
        }
        if self.project_id.is_empty()
            || self.record_id.is_empty()
            || self.project_id.chars().any(char::is_control)
            || self.record_id.chars().any(char::is_control)
        {
            return Err(MobileExchangeError::EmptyIdentifier);
        }
        if has_desktop_absolute_path(&self.project_id) || has_desktop_absolute_path(&self.record_id)
        {
            return Err(MobileExchangeError::DesktopPathForbidden);
        }
        if self.relative_path.is_empty() || self.relative_path.chars().any(char::is_control) {
            return Err(MobileExchangeError::EmptyRelativePath);
        }
        if has_desktop_absolute_path(&self.relative_path) {
            return Err(MobileExchangeError::DesktopPathForbidden);
        }
        if has_path_traversal(&self.relative_path) {
            return Err(MobileExchangeError::PathTraversalForbidden);
        }
        Ok(())
    }
}

// ============================================================================
// J04: Local Red-Line Policy Verification
// ============================================================================

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedLinePolicy {
    pub zero_active_networking: bool,
    pub zero_telemetry: bool,
    pub zero_lan_discovery: bool,
    pub git_permanently_read_only: bool,
    pub default_organize_does_not_modify_originals: bool,
    pub c06_plan_b_snapshot_guard_required: bool,
}

impl Default for RedLinePolicy {
    fn default() -> Self {
        Self {
            zero_active_networking: true,
            zero_telemetry: true,
            zero_lan_discovery: true,
            git_permanently_read_only: true,
            default_organize_does_not_modify_originals: true,
            c06_plan_b_snapshot_guard_required: true,
        }
    }
}

impl RedLinePolicy {
    pub fn all_enforced(&self) -> bool {
        self.zero_active_networking
            && self.zero_telemetry
            && self.zero_lan_discovery
            && self.git_permanently_read_only
            && self.default_organize_does_not_modify_originals
            && self.c06_plan_b_snapshot_guard_required
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn reserved_api_and_red_lines_match_release_contract_fixture() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../tests/platform-release-v1.json")).unwrap();
        assert_eq!(fixture["contract"], RESERVED_API_CONTRACT);

        // Local AI contract alignment
        let ai = LocalAiAdapterConfig::default();
        assert_eq!(
            ai.enabled,
            fixture["reservedCapabilities"]["localAi"]["defaultEnabled"]
                .as_bool()
                .unwrap()
        );
        assert_eq!(
            ai.online_model_call_allowed,
            fixture["reservedCapabilities"]["localAi"]["onlineModelCallAllowed"]
                .as_bool()
                .unwrap()
        );
        assert_eq!(
            ai.silent_model_download_allowed,
            fixture["reservedCapabilities"]["localAi"]["silentModelDownloadAllowed"]
                .as_bool()
                .unwrap()
        );
        assert_eq!(
            ai.works_without_runtime,
            fixture["reservedCapabilities"]["localAi"]["worksWithoutRuntime"]
                .as_bool()
                .unwrap()
        );

        // Geography contract alignment
        let geo_policy = GeoBoundaryPolicy::default();
        assert_eq!(
            geo_policy.save_coordinates_allowed,
            fixture["reservedCapabilities"]["geography"]["saveCoordinatesAllowed"]
                .as_bool()
                .unwrap()
        );
        assert_eq!(
            geo_policy.online_basemap_allowed,
            fixture["reservedCapabilities"]["geography"]["onlineBasemapAllowed"]
                .as_bool()
                .unwrap()
        );
        assert_eq!(
            geo_policy.gps_hidden_by_default,
            fixture["reservedCapabilities"]["geography"]["gpsHiddenByDefault"]
                .as_bool()
                .unwrap()
        );

        // Mobile companion contract alignment
        let pkt = MobileCompanionPacket::new("proj-1", "rec-1", "assets/site.jpg").unwrap();
        assert_eq!(
            pkt.desktop_path_in_exchange_allowed,
            fixture["reservedCapabilities"]["mobileCompanion"]["desktopPathInExchangeAllowed"]
                .as_bool()
                .unwrap()
        );
        assert_eq!(
            pkt.mobile_code_mixed_into_desktop,
            fixture["reservedCapabilities"]["mobileCompanion"]["mobileCodeMixedIntoDesktop"]
                .as_bool()
                .unwrap()
        );
        assert_eq!(
            pkt.works_without_companion,
            fixture["reservedCapabilities"]["mobileCompanion"]["worksWithoutCompanion"]
                .as_bool()
                .unwrap()
        );

        // J04 Red lines exact JSON equality
        let red_lines = RedLinePolicy::default();
        assert!(red_lines.all_enforced());
        assert_eq!(
            serde_json::to_value(&red_lines).unwrap(),
            fixture["redLines"]
        );
    }

    #[test]
    fn j03_local_ai_blocks_online_and_silent_download_and_works_without_runtime() {
        let config = LocalAiAdapterConfig::default();
        assert!(!config.enabled);
        assert!(!config.online_model_call_allowed);
        assert!(!config.silent_model_download_allowed);
        assert!(config.works_without_runtime);

        // Without runtime, browsing and exchange remain available
        let status = config.status(false);
        assert_eq!(
            status.runtime_state,
            RuntimeState::NotInstalledBrowseAvailable
        );
        assert!(status.browsing_available);
        assert!(status.exchange_available);

        // Online endpoint -> PolicyViolation
        let online_req = LocalInferenceRequest {
            endpoint: "https://api.openai.com/v1/chat/completions".into(),
            auto_download_model: false,
            prompt: "summarize".into(),
        };
        assert_eq!(
            config.request_inference(&online_req, true),
            Err(LocalAiError::PolicyViolation)
        );

        // Silent/auto model download -> PolicyViolation
        let download_req = LocalInferenceRequest {
            endpoint: "local://in-process".into(),
            auto_download_model: true,
            prompt: "summarize".into(),
        };
        assert_eq!(
            config.request_inference(&download_req, true),
            Err(LocalAiError::PolicyViolation)
        );

        // Default disabled rejects local inference until explicitly enabled
        let local_req = LocalInferenceRequest {
            endpoint: "local://in-process".into(),
            auto_download_model: false,
            prompt: "hello".into(),
        };
        assert_eq!(
            config.request_inference(&local_req, true),
            Err(LocalAiError::AdapterDisabled)
        );

        // Explicitly enabled with local runtime succeeds strictly locally
        let mut enabled_cfg = config;
        enabled_cfg.enabled = true;
        assert_eq!(
            enabled_cfg.request_inference(&local_req, false),
            Err(LocalAiError::RuntimeNotInstalled)
        );
        let resp = enabled_cfg.request_inference(&local_req, true).unwrap();
        assert!(resp.executed_locally);
    }

    #[test]
    fn j03_geography_validates_wgs84_blocks_basemap_and_strips_gps_by_default() {
        assert_eq!(
            GeoCoordinate::new(90.01, 120.0),
            Err(GeoError::InvalidLatitude)
        );
        assert_eq!(
            GeoCoordinate::new(-90.01, 120.0),
            Err(GeoError::InvalidLatitude)
        );
        assert_eq!(
            GeoCoordinate::new(31.2, 180.01),
            Err(GeoError::InvalidLongitude)
        );
        assert_eq!(
            GeoCoordinate::new(f64::NAN, 120.0),
            Err(GeoError::NonFiniteCoordinate)
        );

        let coord = GeoCoordinate::new(31.2304, 121.4737).unwrap();

        // Supported geo file formats: .geojson, .gpx, .kml
        let geojson = GeoFileRecord::new("geo-1", "maps/site-a03.geojson", Some(coord)).unwrap();
        assert_eq!(geojson.kind, GeoFileKind::GeoJson);
        assert!(!geojson.online_basemap_allowed);
        assert!(geojson.gps_hidden_by_default);

        let gpx = GeoFileRecord::new("geo-2", "tracks/survey.GPX", Some(coord)).unwrap();
        assert_eq!(gpx.kind, GeoFileKind::Gpx);
        let kml = GeoFileRecord::new("geo-3", "layers/boundary.kml", None).unwrap();
        assert_eq!(kml.kind, GeoFileKind::Kml);

        // Unsupported format & desktop path rejected
        assert_eq!(
            GeoFileRecord::new("geo-4", "maps/data.shp", Some(coord)),
            Err(GeoError::UnsupportedGeoFormat)
        );
        assert_eq!(
            GeoFileRecord::new("geo-5", "/Users/alice/site.geojson", Some(coord)),
            Err(GeoError::InvalidRelativePath)
        );

        // Online basemap always forbidden
        assert_eq!(
            geojson.request_online_basemap("https://tile.openstreetmap.org/1/1/1.png"),
            Err(GeoError::OnlineBasemapForbidden)
        );

        // GPS stripped by default on export unless explicitly unmasked
        let default_export = geojson.export(false);
        assert_eq!(default_export.coordinate, None);
        assert!(default_export.gps_stripped);

        let unmasked_export = geojson.export(true);
        assert_eq!(unmasked_export.coordinate, Some(coord));
        assert!(!unmasked_export.gps_stripped);
    }

    #[test]
    fn j03_mobile_companion_rejects_desktop_paths_and_mixed_code() {
        let valid = MobileCompanionPacket::new(
            "proj-9b1deb4d",
            "rec-20261220-01",
            "assets/field-notes/site-a03.jpg",
        )
        .unwrap();
        assert!(!valid.mobile_code_mixed_into_desktop);
        assert!(valid.works_without_companion);

        let forbidden_paths = [
            "C:\\Users\\alice\\project\\a.jpg",
            "D:/Work/site.jpg",
            "/Users/alice/project/a.jpg",
            "/Volumes/StudioNAS/site.jpg",
            "\\\\server\\share\\site.jpg",
            "/etc/passwd",
            "file:///Users/alice/a.jpg",
        ];
        for bad in forbidden_paths {
            assert_eq!(
                MobileCompanionPacket::new("proj-1", "rec-1", bad),
                Err(MobileExchangeError::DesktopPathForbidden),
                "expected DesktopPathForbidden for {bad}"
            );
        }

        assert_eq!(
            MobileCompanionPacket::new("proj-1", "rec-1", "../escape/a.jpg"),
            Err(MobileExchangeError::PathTraversalForbidden)
        );
        assert_eq!(
            MobileCompanionPacket::new("/Users/alice/proj", "rec-1", "assets/a.jpg"),
            Err(MobileExchangeError::DesktopPathForbidden)
        );

        let mut mixed = valid.clone();
        mixed.mobile_code_mixed_into_desktop = true;
        assert_eq!(
            mixed.validate(),
            Err(MobileExchangeError::MobileCodeMixedForbidden)
        );
    }

    #[test]
    fn j04_local_red_line_policy_rejects_any_relaxed_flag() {
        let base = RedLinePolicy::default();
        assert!(base.all_enforced());

        let mut relaxed = base.clone();
        relaxed.zero_active_networking = false;
        assert!(!relaxed.all_enforced());

        let mut relaxed = base.clone();
        relaxed.zero_telemetry = false;
        assert!(!relaxed.all_enforced());

        let mut relaxed = base.clone();
        relaxed.zero_lan_discovery = false;
        assert!(!relaxed.all_enforced());

        let mut relaxed = base.clone();
        relaxed.git_permanently_read_only = false;
        assert!(!relaxed.all_enforced());

        let mut relaxed = base.clone();
        relaxed.default_organize_does_not_modify_originals = false;
        assert!(!relaxed.all_enforced());

        let mut relaxed = base;
        relaxed.c06_plan_b_snapshot_guard_required = false;
        assert!(!relaxed.all_enforced());
    }
}
