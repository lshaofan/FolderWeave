//! I01–I03 平台偏好与桌面集成核心（Q103、Q104、Q109）。
//!
//! 严格遵循冻结契约 `folderweave.platform-release.v1`：
//! - I01 全局快捷键：默认关闭、冲突可检测且可恢复至前值或默认键、停用释放全部绑定、绝不记录无关按键；
//! - I02 系统右键菜单：默认关闭、仅支持 Windows Explorer 与 macOS Finder、拒绝权限绝不绕过、停用与卸载零残留、多选复用实例；
//! - I03 主题与密度：内置四套主题与三档密度、支持跟随系统/高对比度/减少动效/字号缩放/网格显示、JSON 重启持久化、`.fwtheme` 严格拒绝脚本与外链。

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::Path,
    sync::OnceLock,
};
use uuid::Uuid;

pub const PLATFORM_RELEASE_CONTRACT: &str = "folderweave.platform-release.v1";
pub const FWTHEME_FORMAT: &str = "folderweave.theme";
pub const FWTHEME_SCHEMA_VERSION: u32 = 1;
pub const FWTHEME_EXTENSION: &str = ".fwtheme";

const MAX_SHORTCUT_LEN: usize = 64;
const MAX_THEME_BYTES: usize = 256 * 1024;
const MAX_THEME_TOKENS: usize = 256;
const MAX_TOKEN_VALUE_LEN: usize = 128;
const MIN_FONT_SCALE: f32 = 0.75;
const MAX_FONT_SCALE: f32 = 2.0;

// ============================================================================
// I01: Global Shortcuts
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutAction {
    SummonWindow,
    QuickSearch,
    QuickTodo,
    QuickNote,
    Inbox,
}

impl ShortcutAction {
    pub const ALL: [Self; 5] = [
        Self::SummonWindow,
        Self::QuickSearch,
        Self::QuickTodo,
        Self::QuickNote,
        Self::Inbox,
    ];

    pub const fn default_combo(self) -> &'static str {
        match self {
            Self::SummonWindow => "Alt+Shift+W",
            Self::QuickSearch => "Alt+Shift+K",
            Self::QuickTodo => "Alt+Shift+T",
            Self::QuickNote => "Alt+Shift+N",
            Self::Inbox => "Alt+Shift+I",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ShortcutConflictKind {
    DuplicateBinding { conflicting_action: ShortcutAction },
    OsReserved,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ShortcutError {
    InvalidShortcut,
    ConflictDetected {
        action: ShortcutAction,
        combo: String,
        reason: ShortcutConflictKind,
    },
    UnrelatedKeyLoggingForbidden,
}

impl fmt::Display for ShortcutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidShortcut => f.write_str("快捷键组合格式无效，须包含修饰键与主键"),
            Self::ConflictDetected {
                action,
                combo,
                reason,
            } => write!(f, "快捷键冲突（{action:?} -> {combo}）: {reason:?}"),
            Self::UnrelatedKeyLoggingForbidden => {
                f.write_str("安全红线禁止记录未绑定的无关按键事件")
            }
        }
    }
}

impl std::error::Error for ShortcutError {}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutBinding {
    pub action: ShortcutAction,
    pub combo: String,
    pub default_combo: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_combo: Option<String>,
    pub registered: bool,
}

pub const DEFAULT_OS_RESERVED_COMBOS: [&str; 6] = [
    "Cmd+Tab",
    "Cmd+Q",
    "Alt+F4",
    "Ctrl+Alt+Delete",
    "Cmd+Space",
    "Win+L",
];

fn normalize_combo(raw: &str) -> String {
    raw.split('+')
        .map(|part| part.trim().to_ascii_lowercase())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("+")
}

fn validate_combo_syntax(raw: &str) -> Result<String, ShortcutError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_SHORTCUT_LEN
        || trimmed.chars().any(char::is_control)
    {
        return Err(ShortcutError::InvalidShortcut);
    }

    let parts: Vec<&str> = trimmed
        .split('+')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() < 2 {
        return Err(ShortcutError::InvalidShortcut);
    }

    let valid_modifier = |part: &str| {
        matches!(
            part.to_ascii_lowercase().as_str(),
            "ctrl"
                | "control"
                | "alt"
                | "option"
                | "shift"
                | "cmd"
                | "command"
                | "meta"
                | "win"
                | "super"
        )
    };
    let has_modifier = parts[..parts.len() - 1].iter().all(|p| valid_modifier(p));
    let key = parts[parts.len() - 1];
    let key_valid = !valid_modifier(key)
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/' | '.' | ','));

    if !has_modifier || !key_valid {
        return Err(ShortcutError::InvalidShortcut);
    }
    Ok(parts.join("+"))
}

/// I01 全局快捷键注册表。
///
/// 不变量：
/// - `default_enabled == false`（默认关闭，安装或启动后不抢占系统热键）；
/// - `log_unrelated_keys == false`（绝不监听或记录未注册的普通按键）；
/// - `disable()` 释放全部已绑定系统热键，`active_bindings().is_empty() == true`。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalShortcutRegistry {
    pub default_enabled: bool,
    pub enabled: bool,
    pub conflict_recoverable: bool,
    pub release_on_disable: bool,
    pub log_unrelated_keys: bool,
    os_reserved: Vec<String>,
    bindings: BTreeMap<ShortcutAction, ShortcutBinding>,
    active_system_hooks: BTreeMap<ShortcutAction, String>,
}

impl Default for GlobalShortcutRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl GlobalShortcutRegistry {
    pub fn new() -> Self {
        let mut bindings = BTreeMap::new();
        for action in ShortcutAction::ALL {
            let default_combo = action.default_combo().to_owned();
            bindings.insert(
                action,
                ShortcutBinding {
                    action,
                    combo: default_combo.clone(),
                    default_combo,
                    previous_combo: None,
                    registered: false,
                },
            );
        }
        Self {
            default_enabled: false,
            enabled: false,
            conflict_recoverable: true,
            release_on_disable: true,
            log_unrelated_keys: false,
            os_reserved: DEFAULT_OS_RESERVED_COMBOS
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            bindings,
            active_system_hooks: BTreeMap::new(),
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn bindings(&self) -> &BTreeMap<ShortcutAction, ShortcutBinding> {
        &self.bindings
    }

    /// 返回当前实际注册到操作系统的活动热键集合；停用状态恒为空。
    pub fn active_bindings(&self) -> &BTreeMap<ShortcutAction, String> {
        &self.active_system_hooks
    }

    /// 更新系统保留热键列表（用于平台适配或测试冲突检测）。
    pub fn set_os_reserved(&mut self, reserved: Vec<String>) {
        self.os_reserved = reserved;
    }

    fn detect_conflict(
        &self,
        action: ShortcutAction,
        candidate_combo: &str,
    ) -> Option<ShortcutError> {
        let normalized = normalize_combo(candidate_combo);
        if self
            .os_reserved
            .iter()
            .any(|reserved| normalize_combo(reserved) == normalized)
        {
            return Some(ShortcutError::ConflictDetected {
                action,
                combo: candidate_combo.to_owned(),
                reason: ShortcutConflictKind::OsReserved,
            });
        }
        for (other_action, binding) in &self.bindings {
            if *other_action != action && normalize_combo(&binding.combo) == normalized {
                return Some(ShortcutError::ConflictDetected {
                    action,
                    combo: candidate_combo.to_owned(),
                    reason: ShortcutConflictKind::DuplicateBinding {
                        conflicting_action: *other_action,
                    },
                });
            }
        }
        None
    }

    /// 注册或修改某动作的快捷键。
    ///
    /// - 当全局快捷键处于停用态时，仅保存配置并保持 `registered = false`，绝不绑定系统热键；
    /// - 检测到与系统保留键或其他动作重复时返回 `ConflictDetected`，保留原配置不受破坏。
    pub fn register_shortcut(
        &mut self,
        action: ShortcutAction,
        combo: &str,
    ) -> Result<(), ShortcutError> {
        let canonical = validate_combo_syntax(combo)?;
        if let Some(err) = self.detect_conflict(action, &canonical) {
            return Err(err);
        }

        if let Some(binding) = self.bindings.get_mut(&action) {
            let old_combo = binding.combo.clone();
            if normalize_combo(&old_combo) != normalize_combo(&canonical) {
                binding.previous_combo = Some(old_combo);
            }
            binding.combo = canonical.clone();
            if self.enabled {
                binding.registered = true;
                self.active_system_hooks.insert(action, canonical);
            } else {
                binding.registered = false;
                self.active_system_hooks.remove(&action);
            }
        }
        Ok(())
    }

    /// 暂存外部导入或历史配置中的待启用绑定（停用状态下允许写入以便 `enable()` 统一拦截并提示恢复）。
    pub fn stage_unverified_binding(
        &mut self,
        action: ShortcutAction,
        combo: &str,
    ) -> Result<(), ShortcutError> {
        let canonical = validate_combo_syntax(combo)?;
        if let Some(binding) = self.bindings.get_mut(&action) {
            binding.previous_combo = Some(binding.combo.clone());
            binding.combo = canonical;
            binding.registered = false;
        }
        self.active_system_hooks.remove(&action);
        Ok(())
    }

    /// 启用全局快捷键。启用前原子核查全部 5 项动作是否存在重复或系统保留冲突；
    /// 一旦发现冲突立即返回 `ConflictDetected` 且不留下半绑定状态。
    pub fn enable(&mut self) -> Result<(), ShortcutError> {
        if self.log_unrelated_keys {
            return Err(ShortcutError::UnrelatedKeyLoggingForbidden);
        }

        for action in ShortcutAction::ALL {
            let combo = self
                .bindings
                .get(&action)
                .map(|b| b.combo.clone())
                .ok_or(ShortcutError::InvalidShortcut)?;
            let canonical = validate_combo_syntax(&combo)?;
            if let Some(err) = self.detect_conflict(action, &canonical) {
                return Err(err);
            }
        }

        self.active_system_hooks.clear();
        for action in ShortcutAction::ALL {
            if let Some(binding) = self.bindings.get_mut(&action) {
                binding.registered = true;
                self.active_system_hooks
                    .insert(action, binding.combo.clone());
            }
        }
        self.enabled = true;
        Ok(())
    }

    /// 停用全局快捷键并彻底释放全部系统热键绑定。
    pub fn disable(&mut self) {
        self.enabled = false;
        self.active_system_hooks.clear();
        for binding in self.bindings.values_mut() {
            binding.registered = false;
        }
    }

    /// 冲突恢复：回退至上一次有效绑定（若无前值或前值仍冲突，则回退至出厂默认绑定）。
    pub fn recover_previous(&mut self, action: ShortcutAction) -> Result<String, ShortcutError> {
        let candidate = self
            .bindings
            .get(&action)
            .and_then(|b| b.previous_combo.clone())
            .unwrap_or_else(|| action.default_combo().to_owned());

        let chosen = if self.detect_conflict(action, &candidate).is_none() {
            candidate
        } else {
            action.default_combo().to_owned()
        };

        if let Some(err) = self.detect_conflict(action, &chosen) {
            return Err(err);
        }

        if let Some(binding) = self.bindings.get_mut(&action) {
            binding.combo = chosen.clone();
            if self.enabled {
                binding.registered = true;
                self.active_system_hooks.insert(action, chosen.clone());
            } else {
                binding.registered = false;
            }
        }
        Ok(chosen)
    }

    /// 冲突恢复：直接恢复为该动作的出厂默认快捷键。
    pub fn recover_default(&mut self, action: ShortcutAction) -> Result<String, ShortcutError> {
        let default_combo = action.default_combo().to_owned();
        if let Some(err) = self.detect_conflict(action, &default_combo) {
            return Err(err);
        }
        if let Some(binding) = self.bindings.get_mut(&action) {
            binding.previous_combo = Some(binding.combo.clone());
            binding.combo = default_combo.clone();
            if self.enabled {
                binding.registered = true;
                self.active_system_hooks
                    .insert(action, default_combo.clone());
            } else {
                binding.registered = false;
            }
        }
        Ok(default_combo)
    }

    /// 只读按键分发：仅匹配当前已激活的热键；任何无关按键直接返回 `None`，绝不记录或缓存。
    pub fn dispatch_key_event(&self, combo: &str) -> Option<ShortcutAction> {
        if !self.enabled {
            return None;
        }
        let normalized = normalize_combo(combo);
        self.active_system_hooks
            .iter()
            .find(|(_, bound)| normalize_combo(bound) == normalized)
            .map(|(action, _)| *action)
    }
}

// ============================================================================
// I02: System Context Menu
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ContextMenuPlatform {
    #[serde(rename = "windows_explorer")]
    WindowsExplorer,
    #[serde(rename = "macos_finder")]
    MacOsFinder,
}

impl ContextMenuPlatform {
    pub const ALL: [Self; 2] = [Self::WindowsExplorer, Self::MacOsFinder];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextMenuAction {
    Open,
    Preview,
    CollectToInbox,
}

impl ContextMenuAction {
    pub const ALL: [Self; 3] = [Self::Open, Self::Preview, Self::CollectToInbox];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ContextMenuError {
    PermissionDenied,
    PlatformNotEnabled,
    ActionNotRegistered,
    EmptySelection,
}

impl fmt::Display for ContextMenuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::PermissionDenied => "系统右键集成未获授权，已拒绝注册且未绕过权限限制",
            Self::PlatformNotEnabled => "当前平台的系统右键集成尚未启用",
            Self::ActionNotRegistered => "请求的系统右键动作未注册",
            Self::EmptySelection => "系统右键触发时未包含任何选中的目标条目",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for ContextMenuError {}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisteredContextMenuEntry {
    pub platform: ContextMenuPlatform,
    pub action: ContextMenuAction,
    pub reuse_instance: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextMenuInvocation {
    pub platform: ContextMenuPlatform,
    pub action: ContextMenuAction,
    pub selected_items: Vec<String>,
    pub target_instance_id: String,
    pub reused_existing_instance: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextMenuCleanupAudit {
    pub removed_entries: usize,
    pub remaining_entries: usize,
    pub zero_residue_verified: bool,
}

/// I02 系统右键菜单集成状态机。
///
/// 不变量：
/// - `default_enabled == false`；
/// - `reuse_instance == true`（多选调用复用已有桌面实例）；
/// - `bypass_denied_permission == false`（权限被拒直接返回 `PermissionDenied`）；
/// - `zero_residue_on_disable_or_uninstall == true`（停用或卸载清空全部注册项）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextMenuIntegration {
    pub default_enabled: bool,
    pub enabled: bool,
    pub reuse_instance: bool,
    pub bypass_denied_permission: bool,
    pub zero_residue_on_disable_or_uninstall: bool,
    active_instance_id: String,
    enabled_platforms: BTreeSet<ContextMenuPlatform>,
    entries: Vec<RegisteredContextMenuEntry>,
}

impl Default for ContextMenuIntegration {
    fn default() -> Self {
        Self::new("folderweave-primary-instance")
    }
}

impl ContextMenuIntegration {
    pub fn new(instance_id: impl Into<String>) -> Self {
        let id = instance_id.into();
        Self {
            default_enabled: false,
            enabled: false,
            reuse_instance: true,
            bypass_denied_permission: false,
            zero_residue_on_disable_or_uninstall: true,
            active_instance_id: if id.trim().is_empty() {
                "folderweave-primary-instance".to_owned()
            } else {
                id
            },
            enabled_platforms: BTreeSet::new(),
            entries: Vec::new(),
        }
    }

    pub fn registered_entries(&self) -> &[RegisteredContextMenuEntry] {
        &self.entries
    }

    pub fn is_platform_enabled(&self, platform: ContextMenuPlatform) -> bool {
        self.enabled_platforms.contains(&platform)
    }

    /// 主动启用指定平台的系统右键菜单。若 `permission_granted == false`，立即返回
    /// `Err(ContextMenuError::PermissionDenied)`，绝不绕过系统权限或写入残留项。
    pub fn enable_platform(
        &mut self,
        platform: ContextMenuPlatform,
        permission_granted: bool,
        actions: &[ContextMenuAction],
    ) -> Result<(), ContextMenuError> {
        if !permission_granted {
            return Err(ContextMenuError::PermissionDenied);
        }

        let target_actions: Vec<ContextMenuAction> = if actions.is_empty() {
            ContextMenuAction::ALL.to_vec()
        } else {
            let mut dedup = BTreeSet::new();
            for &act in actions {
                dedup.insert(act);
            }
            dedup.into_iter().collect()
        };

        self.entries.retain(|entry| entry.platform != platform);
        for action in target_actions {
            self.entries.push(RegisteredContextMenuEntry {
                platform,
                action,
                reuse_instance: self.reuse_instance,
            });
        }
        self.enabled_platforms.insert(platform);
        self.enabled = !self.entries.is_empty();
        Ok(())
    }

    /// 停用单个平台的系统右键并清除该平台的全部注册条目。
    pub fn disable_platform(&mut self, platform: ContextMenuPlatform) -> ContextMenuCleanupAudit {
        let before = self.entries.len();
        self.entries.retain(|entry| entry.platform != platform);
        self.enabled_platforms.remove(&platform);
        self.enabled = !self.entries.is_empty();
        let remaining = self.entries.len();
        let platform_residue = self.entries.iter().any(|e| e.platform == platform);
        ContextMenuCleanupAudit {
            removed_entries: before.saturating_sub(remaining),
            remaining_entries: remaining,
            zero_residue_verified: !platform_residue,
        }
    }

    /// 停用全部系统右键集成，清空所有注册条目，确保零残留。
    pub fn disable(&mut self) -> ContextMenuCleanupAudit {
        let removed = self.entries.len();
        self.entries.clear();
        self.enabled_platforms.clear();
        self.enabled = false;
        ContextMenuCleanupAudit {
            removed_entries: removed,
            remaining_entries: self.entries.len(),
            zero_residue_verified: self.entries.is_empty() && self.enabled_platforms.is_empty(),
        }
    }

    /// 卸载清理入口：释放全部系统菜单注册项并核验零残留。
    pub fn uninstall(&mut self) -> ContextMenuCleanupAudit {
        self.disable()
    }

    /// 处理来自 Explorer / Finder 的多选右键调用，严格复用现有桌面实例。
    pub fn invoke_selection(
        &self,
        platform: ContextMenuPlatform,
        action: ContextMenuAction,
        selected_items: Vec<String>,
        permission_granted: bool,
    ) -> Result<ContextMenuInvocation, ContextMenuError> {
        if !permission_granted {
            return Err(ContextMenuError::PermissionDenied);
        }
        if !self.enabled || !self.enabled_platforms.contains(&platform) {
            return Err(ContextMenuError::PlatformNotEnabled);
        }
        if !self
            .entries
            .iter()
            .any(|e| e.platform == platform && e.action == action)
        {
            return Err(ContextMenuError::ActionNotRegistered);
        }
        if selected_items.is_empty() || selected_items.iter().all(|s| s.trim().is_empty()) {
            return Err(ContextMenuError::EmptySelection);
        }

        Ok(ContextMenuInvocation {
            platform,
            action,
            selected_items,
            target_instance_id: self.active_instance_id.clone(),
            reused_existing_instance: self.reuse_instance,
        })
    }
}

// ============================================================================
// I03: Themes, Density & `.fwtheme` Package Validator
// ============================================================================

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ThemeId {
    #[default]
    SuBai,
    MoYe,
    ZhiMo,
    SongQing,
}

impl ThemeId {
    pub const ALL: [Self; 4] = [Self::SuBai, Self::MoYe, Self::ZhiMo, Self::SongQing];
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum DensityMode {
    Compact,
    #[default]
    Comfortable,
    Relaxed,
}

impl DensityMode {
    pub const ALL: [Self; 3] = [Self::Compact, Self::Comfortable, Self::Relaxed];
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ThemeError {
    InvalidJson,
    InvalidFontScale,
    InvalidAccentColor,
    IoError,
}

impl fmt::Display for ThemeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::InvalidJson => "主题偏好 JSON 解析失败",
            Self::InvalidFontScale => "字号缩放超出合法区间（0.75..=2.0）",
            Self::InvalidAccentColor => "强调色格式非法或包含不安全字符",
            Self::IoError => "主题偏好文件读写失败",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for ThemeError {}

impl From<io::Error> for ThemeError {
    fn from(_: io::Error) -> Self {
        Self::IoError
    }
}

/// I03 主题、密度与可访问性偏好（支持重启 JSON 往返持久化）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemePreferences {
    pub active_theme: ThemeId,
    pub follow_system: bool,
    pub density: DensityMode,
    pub accent_color: String,
    pub font_scale: f32,
    pub grid_visible: bool,
    pub high_contrast: bool,
    pub reduced_motion: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed_theme_name: Option<String>,
}

impl Default for ThemePreferences {
    fn default() -> Self {
        Self {
            active_theme: ThemeId::SuBai,
            follow_system: true,
            density: DensityMode::Comfortable,
            accent_color: "#2F6F5E".to_owned(),
            font_scale: 1.0,
            grid_visible: true,
            high_contrast: false,
            reduced_motion: false,
            installed_theme_name: None,
        }
    }
}

fn is_valid_hex_color(color: &str) -> bool {
    let trimmed = color.trim();
    if !trimmed.starts_with('#') {
        return false;
    }
    let hex = &trimmed[1..];
    matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

impl ThemePreferences {
    pub fn validate(&self) -> Result<(), ThemeError> {
        if !self.font_scale.is_finite()
            || !(MIN_FONT_SCALE..=MAX_FONT_SCALE).contains(&self.font_scale)
        {
            return Err(ThemeError::InvalidFontScale);
        }
        if !is_valid_hex_color(&self.accent_color) {
            return Err(ThemeError::InvalidAccentColor);
        }
        Ok(())
    }

    pub fn to_json_pretty(&self) -> Result<String, ThemeError> {
        self.validate()?;
        serde_json::to_string_pretty(self).map_err(|_| ThemeError::InvalidJson)
    }

    pub fn from_json(raw: &str) -> Result<Self, ThemeError> {
        let prefs: Self = serde_json::from_str(raw).map_err(|_| ThemeError::InvalidJson)?;
        prefs.validate()?;
        Ok(prefs)
    }

    /// 原子写入主题偏好 JSON，确保应用重启后完整保留。
    pub fn save_to_path(&self, path: &Path) -> Result<(), ThemeError> {
        let payload = self.to_json_pretty()?;
        let parent = path.parent().ok_or(ThemeError::IoError)?;
        fs::create_dir_all(parent)?;
        let tmp_name = format!(".theme-prefs-{}.tmp", Uuid::new_v4());
        let tmp_path = parent.join(tmp_name);
        {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp_path)?;
            file.write_all(payload.as_bytes())?;
            file.sync_all()?;
        }
        if let Err(err) = fs::rename(&tmp_path, path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(err.into());
        }
        Ok(())
    }

    pub fn load_from_path(path: &Path) -> Result<Self, ThemeError> {
        let raw = fs::read_to_string(path)?;
        Self::from_json(&raw)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ThemePackageError {
    InvalidExtension,
    PayloadTooLarge,
    InvalidJson,
    InvalidFormat,
    UnsupportedSchemaVersion { found: u32 },
    MissingTokens,
    TooManyTokens,
    InvalidTokenKey { key: String },
    UnsafeTokenValue { key: String },
    ForbiddenContent { pattern: String },
}

impl fmt::Display for ThemePackageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidExtension => f.write_str("主题包扩展名必须为 .fwtheme"),
            Self::PayloadTooLarge => f.write_str("主题包体积超出安全上限"),
            Self::InvalidJson => f.write_str("主题包 JSON 格式损坏"),
            Self::InvalidFormat => f.write_str("主题包 format 字段必须为 folderweave.theme"),
            Self::UnsupportedSchemaVersion { found } => {
                write!(f, "不支持的主题包 schemaVersion: {found}（仅支持版本 1）")
            }
            Self::MissingTokens => f.write_str("主题包缺少有效的语义 CSS 变量表"),
            Self::TooManyTokens => f.write_str("主题包变量数量超过允许上限"),
            Self::InvalidTokenKey { key } => write!(f, "非法的语义 CSS 变量名: {key}"),
            Self::UnsafeTokenValue { key } => write!(f, "非法的语义 CSS 变量值: {key}"),
            Self::ForbiddenContent { pattern } => {
                write!(f, "主题包包含被禁止的脚本或外链模式: {pattern}")
            }
        }
    }
}

impl std::error::Error for ThemePackageError {}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidatedThemePackage {
    pub format: String,
    pub schema_version: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_theme: Option<ThemeId>,
    pub tokens: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawFwThemePackage {
    format: String,
    schema_version: u32,
    name: String,
    #[serde(default)]
    base_theme: Option<ThemeId>,
    tokens: BTreeMap<String, String>,
}

fn forbidden_theme_rules() -> &'static [(&'static str, Regex)] {
    static RULES: OnceLock<Vec<(&'static str, Regex)>> = OnceLock::new();
    RULES.get_or_init(|| {
        vec![
            (
                "<script",
                Regex::new(r"(?i)<\s*/?\s*script\b").expect("valid script regex"),
            ),
            (
                "javascript:",
                Regex::new(r"(?i)javascript\s*:").expect("valid js uri regex"),
            ),
            (
                "http://",
                Regex::new(r"(?i)http://").expect("valid http regex"),
            ),
            (
                "https://",
                Regex::new(r"(?i)https://").expect("valid https regex"),
            ),
            (
                "url(",
                Regex::new(r"(?i)\burl\s*\(").expect("valid css url regex"),
            ),
            (
                "@import",
                Regex::new(r"(?i)@import\b").expect("valid import regex"),
            ),
            (
                "expression(",
                Regex::new(r"(?i)\bexpression\s*\(").expect("valid expression regex"),
            ),
            (
                "data:text/html",
                Regex::new(r"(?i)data\s*:\s*text/html").expect("valid data html regex"),
            ),
        ]
    })
}

fn token_key_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^--[a-z][a-z0-9-]{0,63}$").expect("valid token key regex"))
}

fn safe_token_value_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^(?:#[0-9a-fA-F]{3,8}|(?:rgba?|hsla?|oklch|oklab|lab|lch|color-mix|var)\([0-9a-zA-Z#%.,/\s-]+\)|[0-9]+(?:\.[0-9]+)?(?:px|rem|em|%|vw|vh)?|[a-zA-Z][a-zA-Z0-9-]{0,31})$",
        )
        .expect("valid token value regex")
    })
}

fn scan_forbidden_theme_text(text: &str) -> Result<(), ThemePackageError> {
    for (label, regex) in forbidden_theme_rules() {
        if regex.is_match(text) {
            return Err(ThemePackageError::ForbiddenContent {
                pattern: (*label).to_owned(),
            });
        }
    }
    Ok(())
}

/// 校验 `.fwtheme` 主题包 JSON 正文：
/// - 校验前与 JSON 解码后双重扫描，拦截 `<script`、`javascript:`、`http://`、`https://`、`url(`、`@import`、`expression(`、`data:text/html`（防 `\u003c` 编码绕过）；
/// - 要求 `format == "folderweave.theme"` 且 `schemaVersion == 1`；
/// - 仅接受安全的语义 CSS 自定义变量键值对。
pub fn validate_fwtheme_json(raw: &str) -> Result<ValidatedThemePackage, ThemePackageError> {
    if raw.len() > MAX_THEME_BYTES {
        return Err(ThemePackageError::PayloadTooLarge);
    }

    scan_forbidden_theme_text(raw)?;

    let parsed: RawFwThemePackage =
        serde_json::from_str(raw).map_err(|_| ThemePackageError::InvalidJson)?;

    scan_forbidden_theme_text(&parsed.format)?;
    scan_forbidden_theme_text(&parsed.name)?;

    if parsed.format != FWTHEME_FORMAT {
        return Err(ThemePackageError::InvalidFormat);
    }
    if parsed.schema_version != FWTHEME_SCHEMA_VERSION {
        return Err(ThemePackageError::UnsupportedSchemaVersion {
            found: parsed.schema_version,
        });
    }
    let name = parsed.name.trim().to_owned();
    if name.is_empty() || name.chars().any(char::is_control) {
        return Err(ThemePackageError::InvalidFormat);
    }

    if parsed.tokens.is_empty() {
        return Err(ThemePackageError::MissingTokens);
    }
    if parsed.tokens.len() > MAX_THEME_TOKENS {
        return Err(ThemePackageError::TooManyTokens);
    }

    let mut clean_tokens = BTreeMap::new();
    for (key, value) in parsed.tokens {
        scan_forbidden_theme_text(&key)?;
        scan_forbidden_theme_text(&value)?;

        if !token_key_regex().is_match(&key) {
            return Err(ThemePackageError::InvalidTokenKey { key });
        }
        let trimmed_value = value.trim();
        if trimmed_value.is_empty()
            || trimmed_value.len() > MAX_TOKEN_VALUE_LEN
            || trimmed_value.chars().any(char::is_control)
            || !safe_token_value_regex().is_match(trimmed_value)
        {
            return Err(ThemePackageError::UnsafeTokenValue { key });
        }
        clean_tokens.insert(key, trimmed_value.to_owned());
    }

    Ok(ValidatedThemePackage {
        format: parsed.format,
        schema_version: parsed.schema_version,
        name,
        base_theme: parsed.base_theme,
        tokens: clean_tokens,
    })
}

/// 校验带文件名的 `.fwtheme` 主题包（扩展名 + 正文双重核验）。
pub fn validate_fwtheme_file(
    file_name: &str,
    raw: &str,
) -> Result<ValidatedThemePackage, ThemePackageError> {
    if !file_name
        .trim()
        .to_ascii_lowercase()
        .ends_with(FWTHEME_EXTENSION)
    {
        return Err(ThemePackageError::InvalidExtension);
    }
    validate_fwtheme_json(raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use tempfile::tempdir;

    #[test]
    fn platform_suite_matches_release_contract_fixture() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../tests/platform-release-v1.json")).unwrap();
        assert_eq!(fixture["contract"], PLATFORM_RELEASE_CONTRACT);

        // I01 contract alignment
        let shortcuts = GlobalShortcutRegistry::new();
        assert_eq!(
            shortcuts.default_enabled,
            fixture["globalShortcuts"]["defaultEnabled"]
                .as_bool()
                .unwrap()
        );
        assert_eq!(
            shortcuts.log_unrelated_keys,
            fixture["globalShortcuts"]["logUnrelatedKeys"]
                .as_bool()
                .unwrap()
        );
        assert_eq!(
            shortcuts.conflict_recoverable,
            fixture["globalShortcuts"]["conflictRecoverable"]
                .as_bool()
                .unwrap()
        );
        assert_eq!(
            shortcuts.release_on_disable,
            fixture["globalShortcuts"]["releaseOnDisable"]
                .as_bool()
                .unwrap()
        );
        let actions_json = serde_json::to_value(ShortcutAction::ALL).unwrap();
        assert_eq!(actions_json, fixture["globalShortcuts"]["actions"]);

        // I02 contract alignment
        let menu = ContextMenuIntegration::default();
        assert_eq!(
            menu.default_enabled,
            fixture["contextMenu"]["defaultEnabled"].as_bool().unwrap()
        );
        assert_eq!(
            menu.reuse_instance,
            fixture["contextMenu"]["reuseInstance"].as_bool().unwrap()
        );
        assert_eq!(
            menu.bypass_denied_permission,
            fixture["contextMenu"]["bypassDeniedPermission"]
                .as_bool()
                .unwrap()
        );
        assert_eq!(
            menu.zero_residue_on_disable_or_uninstall,
            fixture["contextMenu"]["zeroResidueOnDisableOrUninstall"]
                .as_bool()
                .unwrap()
        );
        assert_eq!(
            serde_json::to_value(ContextMenuPlatform::ALL).unwrap(),
            fixture["contextMenu"]["platforms"]
        );
        assert_eq!(
            serde_json::to_value(ContextMenuAction::ALL).unwrap(),
            fixture["contextMenu"]["actions"]
        );

        // I03 contract alignment
        let prefs = ThemePreferences::default();
        assert_eq!(
            prefs.follow_system,
            fixture["themesAndDensity"]["followSystem"]
                .as_bool()
                .unwrap()
        );
        assert_eq!(
            serde_json::to_value(ThemeId::ALL).unwrap(),
            fixture["themesAndDensity"]["themes"]
        );
        assert_eq!(
            serde_json::to_value(DensityMode::ALL).unwrap(),
            fixture["themesAndDensity"]["densities"]
        );
        assert_eq!(
            FWTHEME_EXTENSION,
            fixture["themesAndDensity"]["themePackageExtension"]
                .as_str()
                .unwrap()
        );
    }

    #[test]
    fn i01_shortcuts_default_disabled_conflict_recoverable_and_clean_release() {
        let mut reg = GlobalShortcutRegistry::new();
        assert!(!reg.default_enabled);
        assert!(!reg.is_enabled());
        assert!(!reg.log_unrelated_keys);
        assert!(reg.active_bindings().is_empty());

        // Registering while disabled updates config without binding system hotkeys
        reg.register_shortcut(ShortcutAction::QuickSearch, "Ctrl+Shift+P")
            .unwrap();
        assert!(reg.active_bindings().is_empty());
        assert_eq!(reg.dispatch_key_event("Ctrl+Shift+P"), None);

        // Duplicate binding & OS-reserved conflicts fail cleanly
        let dup_err = reg
            .register_shortcut(ShortcutAction::QuickTodo, "Ctrl+Shift+P")
            .unwrap_err();
        assert!(matches!(
            dup_err,
            ShortcutError::ConflictDetected {
                action: ShortcutAction::QuickTodo,
                reason: ShortcutConflictKind::DuplicateBinding {
                    conflicting_action: ShortcutAction::QuickSearch
                },
                ..
            }
        ));

        let os_err = reg
            .register_shortcut(ShortcutAction::SummonWindow, "Cmd+Tab")
            .unwrap_err();
        assert!(matches!(
            os_err,
            ShortcutError::ConflictDetected {
                action: ShortcutAction::SummonWindow,
                reason: ShortcutConflictKind::OsReserved,
                ..
            }
        ));

        // Staged external conflict blocks enable atomically and recovers cleanly
        reg.stage_unverified_binding(ShortcutAction::QuickNote, "Alt+F4")
            .unwrap();
        assert!(matches!(
            reg.enable(),
            Err(ShortcutError::ConflictDetected {
                action: ShortcutAction::QuickNote,
                reason: ShortcutConflictKind::OsReserved,
                ..
            })
        ));
        assert!(reg.active_bindings().is_empty());

        let recovered = reg.recover_previous(ShortcutAction::QuickNote).unwrap();
        assert_eq!(recovered, ShortcutAction::QuickNote.default_combo());

        // Now enable binds all 5 canonical actions
        reg.enable().unwrap();
        assert_eq!(reg.active_bindings().len(), 5);
        assert_eq!(
            reg.dispatch_key_event("ctrl+shift+p"),
            Some(ShortcutAction::QuickSearch)
        );
        // Unrelated key is ignored and never stored
        assert_eq!(reg.dispatch_key_event("Ctrl+A"), None);
        assert_eq!(reg.active_bindings().len(), 5);

        // Recovering default restores original binding while active
        let restored = reg.recover_default(ShortcutAction::QuickSearch).unwrap();
        assert_eq!(restored, "Alt+Shift+K");
        assert_eq!(
            reg.dispatch_key_event("Alt+Shift+K"),
            Some(ShortcutAction::QuickSearch)
        );

        // Disable releases ALL system hooks cleanly
        reg.disable();
        assert!(!reg.is_enabled());
        assert!(reg.active_bindings().is_empty());
        assert!(reg.bindings().values().all(|b| !b.registered));
    }

    #[test]
    fn i02_context_menu_enforces_permission_reuse_and_zero_residue() {
        let mut menu = ContextMenuIntegration::new("inst-main-01");
        assert!(!menu.default_enabled);
        assert!(!menu.enabled);
        assert!(menu.reuse_instance);
        assert!(!menu.bypass_denied_permission);
        assert!(menu.zero_residue_on_disable_or_uninstall);
        assert!(menu.registered_entries().is_empty());

        // Denied permission MUST fail without registering anything
        let denied = menu.enable_platform(ContextMenuPlatform::MacOsFinder, false, &[]);
        assert_eq!(denied, Err(ContextMenuError::PermissionDenied));
        assert!(menu.registered_entries().is_empty());
        assert!(!menu.is_platform_enabled(ContextMenuPlatform::MacOsFinder));

        // Granting permission registers all 3 canonical actions on both platforms
        menu.enable_platform(ContextMenuPlatform::WindowsExplorer, true, &[])
            .unwrap();
        menu.enable_platform(ContextMenuPlatform::MacOsFinder, true, &[])
            .unwrap();
        assert_eq!(menu.registered_entries().len(), 6);

        // Multi-select invocation reuses the existing instance
        let inv = menu
            .invoke_selection(
                ContextMenuPlatform::MacOsFinder,
                ContextMenuAction::CollectToInbox,
                vec!["a.pdf".into(), "b.dwg".into()],
                true,
            )
            .unwrap();
        assert!(inv.reused_existing_instance);
        assert_eq!(inv.target_instance_id, "inst-main-01");
        assert_eq!(inv.selected_items.len(), 2);

        // Revoked permission during invocation is never bypassed
        assert_eq!(
            menu.invoke_selection(
                ContextMenuPlatform::MacOsFinder,
                ContextMenuAction::Open,
                vec!["a.pdf".into()],
                false,
            ),
            Err(ContextMenuError::PermissionDenied)
        );

        // Disable & uninstall leave zero residue
        let partial = menu.disable_platform(ContextMenuPlatform::WindowsExplorer);
        assert!(partial.zero_residue_verified);
        assert_eq!(partial.removed_entries, 3);
        assert_eq!(menu.registered_entries().len(), 3);

        let uninstall = menu.uninstall();
        assert!(uninstall.zero_residue_verified);
        assert_eq!(uninstall.remaining_entries, 0);
        assert!(menu.registered_entries().is_empty());
        assert!(!menu.enabled);
    }

    #[test]
    fn i03_theme_preferences_round_trip_and_fwtheme_security_validation() {
        let dir = tempdir().unwrap();
        let prefs_path = dir.path().join("theme-prefs.json");

        let mut prefs = ThemePreferences::default();
        assert_eq!(prefs.active_theme, ThemeId::SuBai);
        assert!(prefs.follow_system);
        assert_eq!(prefs.density, DensityMode::Comfortable);

        prefs.active_theme = ThemeId::SongQing;
        prefs.follow_system = false;
        prefs.density = DensityMode::Compact;
        prefs.accent_color = "#1F5E4B".to_owned();
        prefs.font_scale = 1.25;
        prefs.grid_visible = false;
        prefs.high_contrast = true;
        prefs.reduced_motion = true;
        prefs.installed_theme_name = Some("松青工作室".to_owned());

        prefs.save_to_path(&prefs_path).unwrap();
        let reloaded = ThemePreferences::load_from_path(&prefs_path).unwrap();
        assert_eq!(reloaded, prefs);

        // Valid .fwtheme package succeeds
        let valid_json = r##"{
            "format": "folderweave.theme",
            "schemaVersion": 1,
            "name": "松青工作室",
            "baseTheme": "song_qing",
            "tokens": {
                "--surface": "#F6F8F5",
                "--accent": "rgb(47, 111, 94)",
                "--radius-md": "8px",
                "--line": "GrayText"
            }
        }"##;
        let validated = validate_fwtheme_file("song-qing.fwtheme", valid_json).unwrap();
        assert_eq!(validated.tokens.len(), 4);
        assert_eq!(validated.base_theme, Some(ThemeId::SongQing));

        // Reject wrong extension
        assert_eq!(
            validate_fwtheme_file("song-qing.json", valid_json),
            Err(ThemePackageError::InvalidExtension)
        );

        // Reject future schemaVersion & corrupt JSON
        let future_json = r##"{
            "format": "folderweave.theme",
            "schemaVersion": 2,
            "name": "Future",
            "tokens": { "--surface": "#ffffff" }
        }"##;
        assert_eq!(
            validate_fwtheme_json(future_json),
            Err(ThemePackageError::UnsupportedSchemaVersion { found: 2 })
        );
        assert_eq!(
            validate_fwtheme_json("{not valid json"),
            Err(ThemePackageError::InvalidJson)
        );

        // Reject EVERY forbidden injection vector (including Unicode-escaped JSON!)
        let malicious_cases = [
            r#"{"format":"folderweave.theme","schemaVersion":1,"name":"x","tokens":{"--a":"<script>alert(1)</script>"}}"#,
            r#"{"format":"folderweave.theme","schemaVersion":1,"name":"x","tokens":{"--a":"\u003cscript>alert(1)\u003c/script>"}}"#,
            r#"{"format":"folderweave.theme","schemaVersion":1,"name":"x","tokens":{"--a":"javascript:alert(1)"}}"#,
            r#"{"format":"folderweave.theme","schemaVersion":1,"name":"x","tokens":{"--a":"http://evil.example/a.css"}}"#,
            r#"{"format":"folderweave.theme","schemaVersion":1,"name":"x","tokens":{"--a":"https://evil.example/a.png"}}"#,
            r#"{"format":"folderweave.theme","schemaVersion":1,"name":"x","tokens":{"--a":"url(local.png)"}}"#,
            r#"{"format":"folderweave.theme","schemaVersion":1,"name":"x","tokens":{"--a":"@import 'x.css'"}}"#,
            r#"{"format":"folderweave.theme","schemaVersion":1,"name":"x","tokens":{"--a":"expression(alert(1))"}}"#,
            r#"{"format":"folderweave.theme","schemaVersion":1,"name":"x","tokens":{"--a":"data:text/html,<svg/onload=alert(1)>"}}"#,
        ];

        for payload in malicious_cases {
            let err = validate_fwtheme_json(payload).unwrap_err();
            assert!(
                matches!(err, ThemePackageError::ForbiddenContent { .. }),
                "expected ForbiddenContent for payload {payload}, got {err:?}"
            );
        }

        // ThemePreferences validation rejects out-of-range font scale and unsafe accent color
        let bad_scale = ThemePreferences {
            font_scale: 3.5,
            ..Default::default()
        };
        assert_eq!(bad_scale.validate(), Err(ThemeError::InvalidFontScale));

        let bad_accent = ThemePreferences {
            accent_color: "url(https://evil.example)".into(),
            ..Default::default()
        };
        assert_eq!(bad_accent.validate(), Err(ThemeError::InvalidAccentColor));
    }

    #[test]
    fn i06_cross_platform_shortcut_syntax_and_duplicate_recovery() {
        let mut reg = GlobalShortcutRegistry::new();

        // Invalid syntax (missing modifier or missing key) rejected cleanly
        assert_eq!(
            reg.register_shortcut(ShortcutAction::Inbox, "K"),
            Err(ShortcutError::InvalidShortcut)
        );
        assert_eq!(
            reg.register_shortcut(ShortcutAction::Inbox, "Ctrl+Shift"),
            Err(ShortcutError::InvalidShortcut)
        );

        // macOS Command and Windows Ctrl modifiers normalize case-insensitively
        reg.register_shortcut(ShortcutAction::SummonWindow, "Cmd+Shift+1")
            .unwrap();
        reg.register_shortcut(ShortcutAction::Inbox, "Ctrl+Alt+9")
            .unwrap();
        reg.enable().unwrap();
        assert_eq!(
            reg.dispatch_key_event("  cmd + shift + 1 "),
            Some(ShortcutAction::SummonWindow)
        );
        assert_eq!(
            reg.dispatch_key_event("CTRL+ALT+9"),
            Some(ShortcutAction::Inbox)
        );
        reg.disable();

        // Staged duplicate between two actions blocks enable atomically and recovers to default
        reg.stage_unverified_binding(ShortcutAction::QuickTodo, "Ctrl+Alt+9")
            .unwrap();
        assert!(matches!(
            reg.enable(),
            Err(ShortcutError::ConflictDetected {
                reason: ShortcutConflictKind::DuplicateBinding { .. },
                ..
            })
        ));
        assert!(reg.active_bindings().is_empty());

        reg.recover_default(ShortcutAction::QuickTodo).unwrap();
        reg.enable().unwrap();
        assert_eq!(reg.active_bindings().len(), 5);
    }
}
