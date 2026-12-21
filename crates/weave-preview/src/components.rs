//! D01 官方离线组件校验、原子安装与隔离进程调度边界（Q111、Q47、Q48）。
//! 主进程永不 `dlopen` 或直接执行组件二进制，任何动作执行前必须通过隔离边界核验。

use crate::hash::{is_valid_sha256_hex, sha256_reader, unique_token, Sha256};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// 组件清单结构版本。
pub const COMPONENT_MANIFEST_VERSION: u32 = 1;
/// 隔离协议版本。
pub const COMPONENT_PROTOCOL_VERSION: u32 = 1;
/// 组件列表视图契约版本（对齐 `tests/preview-upgrade-v1.json`）。
pub const COMPONENT_LIST_VERSION: u32 = 1;
/// 离线组件包清单文件名。
pub const MANIFEST_FILE_NAME: &str = "manifest.json";
/// 清单文件大小上限（1 MiB），防止畸形清单耗尽内存。
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const TMP_INSTALL_PREFIX: &str = ".tmp-install-";
const TMP_REMOVE_PREFIX: &str = ".tmp-remove-";

/// 允许安装的官方离线组件开源许可白名单。
pub const ALLOWED_LICENSES: &[&str] = &[
    "GPL-3.0-or-later",
    "MIT",
    "Apache-2.0",
    "BSD-3-Clause",
    "MPL-2.0",
    "LGPL-3.0-or-later",
];

/// 返回当前运行目标对应的平台标识。
pub fn current_platform() -> &'static str {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "macos-arm64"
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "macos-x64"
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "windows-x64"
    }
    #[cfg(not(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "x86_64"),
    )))]
    {
        "unsupported"
    }
}

/// 检测当前宿主是否具备已验证的隔离进程沙箱能力。
pub fn host_sandbox_available() -> bool {
    #[cfg(target_os = "macos")]
    {
        Path::new("/usr/bin/sandbox-exec").is_file()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// 官方离线组件校验、安装与调度边界的结构化错误码。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ComponentError {
    InvalidManifest { reason: String },
    NewerProtocol { found: u32, supported: u32 },
    WrongPlatform { expected: String, found: String },
    UnsupportedLicense { license: String },
    MissingPayload { path: String },
    CorruptedPayload { path: String, reason: String },
    PathTraversal { path: String },
    AlreadyInstalled { id: String },
    NotFound { id: String },
    IsolationRequired { id: String, action: String },
    StorageError { reason: String },
}

impl fmt::Display for ComponentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidManifest { reason } => write!(f, "invalid component manifest: {reason}"),
            Self::NewerProtocol { found, supported } => {
                write!(
                    f,
                    "component requires newer protocol {found} (supported: {supported})"
                )
            }
            Self::WrongPlatform { expected, found } => {
                write!(
                    f,
                    "component platform mismatch: expected {expected}, found {found}"
                )
            }
            Self::UnsupportedLicense { license } => {
                write!(f, "unsupported component license: {license}")
            }
            Self::MissingPayload { path } => write!(f, "missing component payload: {path}"),
            Self::CorruptedPayload { path, reason } => {
                write!(f, "corrupted component payload {path}: {reason}")
            }
            Self::PathTraversal { path } => write!(f, "unsafe path rejected: {path}"),
            Self::AlreadyInstalled { id } => write!(f, "component already installed: {id}"),
            Self::NotFound { id } => write!(f, "component or action not found: {id}"),
            Self::IsolationRequired { id, action } => {
                write!(
                    f,
                    "isolated sandbox process required to run {id} action {action}"
                )
            }
            Self::StorageError { reason } => write!(f, "component storage error: {reason}"),
        }
    }
}

impl std::error::Error for ComponentError {}

/// 清单声明的单个载荷文件校验记录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManifestFile {
    pub path: String,
    pub sha256: String,
    pub size: u64,
}

/// 官方离线组件包的 `manifest.json` 结构。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ComponentManifest {
    pub version: u32,
    pub id: String,
    pub name: String,
    pub component_version: String,
    pub protocol_version: u32,
    pub platform: String,
    pub license: String,
    pub formats: Vec<String>,
    pub actions: Vec<String>,
    pub entrypoint: String,
    pub files: Vec<ManifestFile>,
}

/// 已通过完整性校验的组件摘要视图（字段严格对齐 `tests/preview-upgrade-v1.json`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstalledComponent {
    pub id: String,
    pub name: String,
    pub component_version: String,
    pub protocol_version: u32,
    pub platform: String,
    pub license: String,
    pub formats: Vec<String>,
    pub actions: Vec<String>,
    pub verified: bool,
}

/// 已安装离线组件列表视图（字段严格对齐 `tests/preview-upgrade-v1.json` 的 `componentList`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ComponentListView {
    pub version: u32,
    pub platform: String,
    pub protocol_version: u32,
    pub components: Vec<InstalledComponent>,
}

impl ComponentManifest {
    fn to_installed(&self, verified: bool) -> InstalledComponent {
        InstalledComponent {
            id: self.id.clone(),
            name: self.name.clone(),
            component_version: self.component_version.clone(),
            protocol_version: self.protocol_version,
            platform: self.platform.clone(),
            license: self.license.clone(),
            formats: self.formats.clone(),
            actions: self.actions.clone(),
            verified,
        }
    }
}

/// 校验离线组件包目录的清单、协议版本、目标平台、开源许可、路径安全、载荷哈希与多余文件。
pub fn inspect_package(
    package_dir: &Path,
    expected_platform: &str,
) -> Result<InstalledComponent, ComponentError> {
    let (_, installed, _) = inspect_package_internal(package_dir, expected_platform)?;
    Ok(installed)
}

/// 校验并原子安装离线组件包到 `<install_root>/<id>`。
/// 先暂存至 `.tmp-install-<uuid>` 并流式二次校验 SHA-256，失败自动清理暂存目录，不留半装状态。
pub fn install_package(
    package_dir: &Path,
    install_root: &Path,
    expected_platform: &str,
) -> Result<InstalledComponent, ComponentError> {
    install_package_with_hook(package_dir, install_root, expected_platform, |_| Ok(()))
}

fn install_package_with_hook<F>(
    package_dir: &Path,
    install_root: &Path,
    expected_platform: &str,
    after_copy_hook: F,
) -> Result<InstalledComponent, ComponentError>
where
    F: FnOnce(&Path) -> Result<(), ComponentError>,
{
    let (manifest, installed, manifest_bytes) =
        inspect_package_internal(package_dir, expected_platform)?;

    ensure_safe_dir(install_root)?;

    let target_dir = install_root.join(&manifest.id);
    if path_exists_no_follow(&target_dir)? {
        return Err(ComponentError::AlreadyInstalled {
            id: manifest.id.clone(),
        });
    }

    let staging_name = format!("{TMP_INSTALL_PREFIX}{}", unique_token());
    let staging_dir = install_root.join(&staging_name);
    fs::create_dir(&staging_dir).map_err(|e| storage_err("create staging directory", e))?;
    let mut guard = StagingDirGuard::new(staging_dir.clone());

    for file in &manifest.files {
        let src_path = join_validated_rel(package_dir, &file.path)?;
        ensure_regular_no_symlink(package_dir, &file.path)?;

        let dst_path = join_validated_rel(&staging_dir, &file.path)?;
        if let Some(parent) = dst_path.parent() {
            fs::create_dir_all(parent).map_err(|e| storage_err("create staging parent dir", e))?;
        }

        copy_and_verify_file(&src_path, &dst_path, file)?;
    }

    let staging_manifest = staging_dir.join(MANIFEST_FILE_NAME);
    write_new_synced(&staging_manifest, &manifest_bytes)?;

    after_copy_hook(&staging_dir)?;

    // 发布前再次排他检查目标位置，避免覆盖已有安装。
    if path_exists_no_follow(&target_dir)? {
        return Err(ComponentError::AlreadyInstalled {
            id: manifest.id.clone(),
        });
    }

    fs::rename(&staging_dir, &target_dir).map_err(|e| {
        if path_exists_no_follow(&target_dir).unwrap_or(false) {
            ComponentError::AlreadyInstalled {
                id: manifest.id.clone(),
            }
        } else {
            storage_err("publish staged component", e)
        }
    })?;
    guard.disarm();

    Ok(installed)
}

/// 核验组件调度边界：主进程永不直接执行组件代码，必须同时满足沙箱可用、组件已校验、
/// 协议与许可合法且声明支持目标动作。无沙箱时直接拒绝，禁止回退主进程。
pub fn verify_dispatch_boundary(
    component: &InstalledComponent,
    action: &str,
    sandbox_available: bool,
) -> Result<(), ComponentError> {
    if !sandbox_available {
        return Err(ComponentError::IsolationRequired {
            id: component.id.clone(),
            action: action.to_string(),
        });
    }
    if !component.verified {
        return Err(ComponentError::CorruptedPayload {
            path: component.id.clone(),
            reason: "component has not passed integrity verification".into(),
        });
    }
    if component.protocol_version > COMPONENT_PROTOCOL_VERSION {
        return Err(ComponentError::NewerProtocol {
            found: component.protocol_version,
            supported: COMPONENT_PROTOCOL_VERSION,
        });
    }
    if component.protocol_version != COMPONENT_PROTOCOL_VERSION {
        return Err(ComponentError::InvalidManifest {
            reason: format!(
                "unsupported component protocol version {}",
                component.protocol_version
            ),
        });
    }
    if !ALLOWED_LICENSES.contains(&component.license.as_str()) {
        return Err(ComponentError::UnsupportedLicense {
            license: component.license.clone(),
        });
    }
    if action.is_empty() || !component.actions.iter().any(|item| item == action) {
        return Err(ComponentError::NotFound {
            id: action.to_string(),
        });
    }
    Ok(())
}

/// 列出并重新校验 `<install_root>` 中已安装的官方离线组件。
/// 临时目录与被篡改/损坏/错平台目录均被拒绝加载，不会出现在返回列表中。
pub fn list_installed(
    install_root: &Path,
    expected_platform: &str,
) -> Result<ComponentListView, ComponentError> {
    let mut components = Vec::new();

    match fs::symlink_metadata(install_root) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(ComponentError::PathTraversal { path: ".".into() });
            }
            if !meta.is_dir() {
                return Err(ComponentError::StorageError {
                    reason: "install root is not a directory".into(),
                });
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Ok(ComponentListView {
                version: COMPONENT_LIST_VERSION,
                platform: expected_platform.to_string(),
                protocol_version: COMPONENT_PROTOCOL_VERSION,
                components,
            });
        }
        Err(err) => return Err(storage_err("stat install root", err)),
    }

    let entries = fs::read_dir(install_root).map_err(|e| storage_err("read install root", e))?;
    for entry_res in entries {
        let entry = entry_res.map_err(|e| storage_err("iterate install root", e))?;
        let name = match entry.file_name().into_string() {
            Ok(name) => name,
            Err(_) => continue,
        };
        if name.starts_with(TMP_INSTALL_PREFIX) || name.starts_with(TMP_REMOVE_PREFIX) {
            continue;
        }
        if !is_valid_component_id(&name) {
            continue;
        }
        let path = entry.path();
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() || !meta.is_dir() {
            continue;
        }
        if let Ok(installed) = inspect_package(&path, expected_platform) {
            // 防止安装目录被重命名冒充其他组件 ID。
            if installed.id == name {
                components.push(installed);
            }
        }
    }

    components.sort_by(|a, b| a.id.cmp(&b.id));

    Ok(ComponentListView {
        version: COMPONENT_LIST_VERSION,
        platform: expected_platform.to_string(),
        protocol_version: COMPONENT_PROTOCOL_VERSION,
        components,
    })
}

/// 校验单个已安装组件并返回精确错误码。
pub fn inspect_installed(
    install_root: &Path,
    id: &str,
    expected_platform: &str,
) -> Result<InstalledComponent, ComponentError> {
    validate_component_id_for_lookup(id)?;
    check_root_not_symlink(install_root)?;

    let target_dir = install_root.join(id);
    if !path_exists_no_follow(&target_dir)? {
        return Err(ComponentError::NotFound { id: id.to_string() });
    }
    let installed = inspect_package(&target_dir, expected_platform)?;
    if installed.id != id {
        return Err(ComponentError::InvalidManifest {
            reason: "installed directory name does not match manifest id".into(),
        });
    }
    Ok(installed)
}

/// 卸载指定 ID 的已安装离线组件。先移入临时目录再清理，不跨越符号链接。
pub fn remove_component(install_root: &Path, id: &str) -> Result<(), ComponentError> {
    validate_component_id_for_lookup(id)?;
    check_root_not_symlink(install_root)?;

    let target_dir = install_root.join(id);
    let meta = match fs::symlink_metadata(&target_dir) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Err(ComponentError::NotFound { id: id.to_string() });
        }
        Err(err) => return Err(storage_err("stat component directory", err)),
    };
    if meta.file_type().is_symlink() {
        return Err(ComponentError::PathTraversal {
            path: id.to_string(),
        });
    }
    if !meta.is_dir() {
        return Err(ComponentError::StorageError {
            reason: "component entry is not a directory".into(),
        });
    }

    let trash_dir = install_root.join(format!("{TMP_REMOVE_PREFIX}{}", unique_token()));
    fs::rename(&target_dir, &trash_dir).map_err(|e| storage_err("stage component removal", e))?;
    fs::remove_dir_all(&trash_dir).map_err(|e| storage_err("remove component directory", e))?;
    Ok(())
}

fn inspect_package_internal(
    package_dir: &Path,
    expected_platform: &str,
) -> Result<(ComponentManifest, InstalledComponent, Vec<u8>), ComponentError> {
    let dir_meta = fs::symlink_metadata(package_dir).map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            ComponentError::MissingPayload {
                path: MANIFEST_FILE_NAME.into(),
            }
        } else {
            storage_err("stat package directory", err)
        }
    })?;
    if dir_meta.file_type().is_symlink() {
        return Err(ComponentError::PathTraversal { path: ".".into() });
    }
    if !dir_meta.is_dir() {
        return Err(ComponentError::InvalidManifest {
            reason: "package path is not a directory".into(),
        });
    }

    let manifest_path = package_dir.join(MANIFEST_FILE_NAME);
    let manifest_meta = fs::symlink_metadata(&manifest_path).map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            ComponentError::MissingPayload {
                path: MANIFEST_FILE_NAME.into(),
            }
        } else {
            storage_err("stat manifest.json", err)
        }
    })?;
    if manifest_meta.file_type().is_symlink() {
        return Err(ComponentError::PathTraversal {
            path: MANIFEST_FILE_NAME.into(),
        });
    }
    if !manifest_meta.is_file() {
        return Err(ComponentError::InvalidManifest {
            reason: "manifest.json is not a regular file".into(),
        });
    }
    if manifest_meta.len() > MAX_MANIFEST_BYTES {
        return Err(ComponentError::InvalidManifest {
            reason: "manifest.json exceeds size limit".into(),
        });
    }

    let manifest_bytes =
        fs::read(&manifest_path).map_err(|e| storage_err("read manifest.json", e))?;
    let manifest = parse_and_validate_manifest(&manifest_bytes, expected_platform)?;

    // 1. 先全量遍历包目录（不跟随符号链接），拦截符号链接、特殊文件与未声明文件。
    let mut discovered_files = HashSet::new();
    let mut empty_dirs = Vec::new();
    walk_package_tree(
        package_dir,
        package_dir,
        &mut discovered_files,
        &mut empty_dirs,
    )?;

    // 2. 逐个流式校验清单声明的载荷文件。
    let mut declared_paths = HashSet::with_capacity(manifest.files.len());
    for file in &manifest.files {
        declared_paths.insert(file.path.clone());
        let payload_path = join_validated_rel(package_dir, &file.path)?;
        ensure_regular_no_symlink(package_dir, &file.path)?;
        let mut reader = File::open(&payload_path).map_err(|err| {
            if err.kind() == io::ErrorKind::NotFound {
                ComponentError::MissingPayload {
                    path: file.path.clone(),
                }
            } else {
                storage_err("open payload file", err)
            }
        })?;
        let (actual_sha256, actual_size) =
            sha256_reader(&mut reader).map_err(|e| storage_err("hash payload file", e))?;
        if actual_size != file.size {
            return Err(ComponentError::CorruptedPayload {
                path: file.path.clone(),
                reason: format!("size mismatch: expected {}, got {actual_size}", file.size),
            });
        }
        if actual_sha256 != file.sha256 {
            return Err(ComponentError::CorruptedPayload {
                path: file.path.clone(),
                reason: "sha256 mismatch".into(),
            });
        }
    }

    // 3. 禁止包内夹带未在清单声明的任何文件或空目录。
    let mut extra_files: Vec<String> = discovered_files
        .into_iter()
        .filter(|rel| rel != MANIFEST_FILE_NAME && !declared_paths.contains(rel))
        .collect();
    extra_files.sort();
    if let Some(extra) = extra_files.into_iter().next() {
        return Err(ComponentError::CorruptedPayload {
            path: extra,
            reason: "undeclared file in package".into(),
        });
    }
    empty_dirs.sort();
    if let Some(empty_dir) = empty_dirs.into_iter().next() {
        return Err(ComponentError::CorruptedPayload {
            path: empty_dir,
            reason: "undeclared empty directory in package".into(),
        });
    }

    let installed = manifest.to_installed(true);
    Ok((manifest, installed, manifest_bytes))
}

fn parse_and_validate_manifest(
    bytes: &[u8],
    expected_platform: &str,
) -> Result<ComponentManifest, ComponentError> {
    // 第一阶段轻量解析 JSON 头部，保证高版本清单即便带新字段也能准确返回 NewerProtocol。
    let raw: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|e| ComponentError::InvalidManifest {
            reason: format!("malformed json: {e}"),
        })?;
    let obj = raw
        .as_object()
        .ok_or_else(|| ComponentError::InvalidManifest {
            reason: "manifest root must be a json object".into(),
        })?;

    if let Some(version_val) = obj.get("version").and_then(|v| v.as_u64()) {
        if version_val > COMPONENT_MANIFEST_VERSION as u64 {
            return Err(ComponentError::NewerProtocol {
                found: u32::try_from(version_val).unwrap_or(u32::MAX),
                supported: COMPONENT_MANIFEST_VERSION,
            });
        }
    }
    if let Some(proto_val) = obj.get("protocolVersion").and_then(|v| v.as_u64()) {
        if proto_val > COMPONENT_PROTOCOL_VERSION as u64 {
            return Err(ComponentError::NewerProtocol {
                found: u32::try_from(proto_val).unwrap_or(u32::MAX),
                supported: COMPONENT_PROTOCOL_VERSION,
            });
        }
    }

    let manifest: ComponentManifest =
        serde_json::from_value(raw).map_err(|e| ComponentError::InvalidManifest {
            reason: format!("invalid manifest fields: {e}"),
        })?;

    if manifest.version > COMPONENT_MANIFEST_VERSION {
        return Err(ComponentError::NewerProtocol {
            found: manifest.version,
            supported: COMPONENT_MANIFEST_VERSION,
        });
    }
    if manifest.version != COMPONENT_MANIFEST_VERSION {
        return Err(ComponentError::InvalidManifest {
            reason: format!("unsupported manifest version {}", manifest.version),
        });
    }
    if manifest.protocol_version > COMPONENT_PROTOCOL_VERSION {
        return Err(ComponentError::NewerProtocol {
            found: manifest.protocol_version,
            supported: COMPONENT_PROTOCOL_VERSION,
        });
    }
    if manifest.protocol_version != COMPONENT_PROTOCOL_VERSION {
        return Err(ComponentError::InvalidManifest {
            reason: format!("unsupported protocol version {}", manifest.protocol_version),
        });
    }

    if !is_valid_component_id(&manifest.id) {
        return Err(ComponentError::InvalidManifest {
            reason: "component id must be 1..=64 ASCII letters, digits, '-' or '_'".into(),
        });
    }

    let name_chars = manifest.name.chars().count();
    if name_chars == 0
        || name_chars > 80
        || manifest.name.trim() != manifest.name
        || manifest.name.chars().any(char::is_control)
    {
        return Err(ComponentError::InvalidManifest {
            reason: "component name must be 1..=80 non-control characters".into(),
        });
    }

    if manifest.component_version.is_empty()
        || manifest.component_version.len() > 64
        || manifest
            .component_version
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(ComponentError::InvalidManifest {
            reason: "invalid componentVersion".into(),
        });
    }

    if expected_platform.is_empty()
        || expected_platform == "unsupported"
        || manifest.platform != expected_platform
    {
        return Err(ComponentError::WrongPlatform {
            expected: expected_platform.to_string(),
            found: manifest.platform,
        });
    }

    if !ALLOWED_LICENSES.contains(&manifest.license.as_str()) {
        return Err(ComponentError::UnsupportedLicense {
            license: manifest.license,
        });
    }

    validate_non_empty_tokens(&manifest.formats, "formats", 32, true)?;
    validate_non_empty_tokens(&manifest.actions, "actions", 64, false)?;

    validate_relative_path(&manifest.entrypoint)?;

    if manifest.files.is_empty() {
        return Err(ComponentError::InvalidManifest {
            reason: "files list must not be empty".into(),
        });
    }

    let mut seen_lower = HashSet::with_capacity(manifest.files.len());
    let mut entrypoint_found = false;
    for file in &manifest.files {
        validate_relative_path(&file.path)?;
        if file.path.eq_ignore_ascii_case(MANIFEST_FILE_NAME) {
            return Err(ComponentError::InvalidManifest {
                reason: "manifest.json must not appear in files list".into(),
            });
        }
        let lowered = file.path.to_ascii_lowercase();
        if !seen_lower.insert(lowered) {
            return Err(ComponentError::InvalidManifest {
                reason: format!("duplicate file path in manifest: {}", file.path),
            });
        }
        if !is_valid_sha256_hex(&file.sha256) {
            return Err(ComponentError::InvalidManifest {
                reason: format!("invalid sha256 digest for {}", file.path),
            });
        }
        if file.path == manifest.entrypoint {
            entrypoint_found = true;
        }
    }

    if !entrypoint_found {
        return Err(ComponentError::InvalidManifest {
            reason: "entrypoint must be declared in files list".into(),
        });
    }

    Ok(manifest)
}

fn validate_non_empty_tokens(
    items: &[String],
    field: &str,
    max_len: usize,
    lowercase_only: bool,
) -> Result<(), ComponentError> {
    if items.is_empty() {
        return Err(ComponentError::InvalidManifest {
            reason: format!("{field} must not be empty"),
        });
    }
    let mut seen = HashSet::with_capacity(items.len());
    for item in items {
        let valid_chars = item.bytes().all(|b| {
            if lowercase_only {
                matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_')
            } else {
                matches!(b, b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_')
            }
        });
        if item.is_empty() || item.len() > max_len || !valid_chars {
            return Err(ComponentError::InvalidManifest {
                reason: format!("invalid entry in {field}: {item}"),
            });
        }
        if !seen.insert(item.as_str()) {
            return Err(ComponentError::InvalidManifest {
                reason: format!("duplicate entry in {field}: {item}"),
            });
        }
    }
    Ok(())
}

fn is_valid_component_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_'))
}

fn validate_component_id_for_lookup(id: &str) -> Result<(), ComponentError> {
    if id.contains("..") || id.contains('/') || id.contains('\\') || id.contains(':') {
        return Err(ComponentError::PathTraversal {
            path: id.to_string(),
        });
    }
    if !is_valid_component_id(id) {
        return Err(ComponentError::InvalidManifest {
            reason: "invalid component id".into(),
        });
    }
    Ok(())
}

fn validate_relative_path(path: &str) -> Result<(), ComponentError> {
    if path.is_empty()
        || path.starts_with('/')
        || path.starts_with('\\')
        || path.contains('\\')
        || path.contains(':')
        || path.chars().any(char::is_control)
    {
        return Err(ComponentError::PathTraversal {
            path: path.to_string(),
        });
    }
    for segment in path.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(ComponentError::PathTraversal {
                path: path.to_string(),
            });
        }
    }
    Ok(())
}

fn join_validated_rel(base: &Path, rel: &str) -> Result<PathBuf, ComponentError> {
    validate_relative_path(rel)?;
    let mut out = base.to_path_buf();
    for segment in rel.split('/') {
        out.push(segment);
    }
    Ok(out)
}

fn ensure_regular_no_symlink(base: &Path, rel: &str) -> Result<(), ComponentError> {
    validate_relative_path(rel)?;
    let mut current = base.to_path_buf();
    let segments: Vec<&str> = rel.split('/').collect();
    for (idx, segment) in segments.iter().enumerate() {
        current.push(segment);
        let meta = match fs::symlink_metadata(&current) {
            Ok(meta) => meta,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                return Err(ComponentError::MissingPayload {
                    path: rel.to_string(),
                });
            }
            Err(err) => return Err(storage_err("stat payload path", err)),
        };
        if meta.file_type().is_symlink() {
            return Err(ComponentError::PathTraversal {
                path: rel.to_string(),
            });
        }
        let is_last = idx + 1 == segments.len();
        if is_last {
            if !meta.is_file() {
                return Err(ComponentError::CorruptedPayload {
                    path: rel.to_string(),
                    reason: "payload path is not a regular file".into(),
                });
            }
        } else if !meta.is_dir() {
            return Err(ComponentError::CorruptedPayload {
                path: rel.to_string(),
                reason: "payload parent path is not a directory".into(),
            });
        }
    }
    Ok(())
}

fn walk_package_tree(
    root: &Path,
    dir: &Path,
    files: &mut HashSet<String>,
    empty_dirs: &mut Vec<String>,
) -> Result<(), ComponentError> {
    let entries = fs::read_dir(dir).map_err(|e| storage_err("read package directory", e))?;
    let mut child_count = 0usize;
    for entry_res in entries {
        let entry = entry_res.map_err(|e| storage_err("iterate package directory", e))?;
        child_count += 1;
        let path = entry.path();
        let rel = normalize_rel_path(root, &path)?;
        let meta = fs::symlink_metadata(&path).map_err(|e| storage_err("stat package entry", e))?;
        if meta.file_type().is_symlink() {
            return Err(ComponentError::PathTraversal { path: rel });
        }
        if meta.is_dir() {
            walk_package_tree(root, &path, files, empty_dirs)?;
        } else if meta.is_file() {
            files.insert(rel);
        } else {
            return Err(ComponentError::CorruptedPayload {
                path: rel,
                reason: "unsupported special file in package".into(),
            });
        }
    }
    if child_count == 0 && dir != root {
        let rel = normalize_rel_path(root, dir)?;
        empty_dirs.push(rel);
    }
    Ok(())
}

fn normalize_rel_path(root: &Path, path: &Path) -> Result<String, ComponentError> {
    let rel = path
        .strip_prefix(root)
        .map_err(|_| ComponentError::PathTraversal {
            path: "outside-root".into(),
        })?;
    let mut parts = Vec::new();
    for comp in rel.components() {
        let piece = comp
            .as_os_str()
            .to_str()
            .ok_or_else(|| ComponentError::InvalidManifest {
                reason: "non-utf8 path in package".into(),
            })?;
        parts.push(piece);
    }
    Ok(parts.join("/"))
}

fn copy_and_verify_file(
    src_path: &Path,
    dst_path: &Path,
    expected: &ManifestFile,
) -> Result<(), ComponentError> {
    let mut src = File::open(src_path).map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            ComponentError::MissingPayload {
                path: expected.path.clone(),
            }
        } else {
            storage_err("open source payload", err)
        }
    })?;
    let mut dst = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dst_path)
        .map_err(|e| storage_err("create staged payload", e))?;

    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut written = 0u64;
    loop {
        let n = src
            .read(&mut buf)
            .map_err(|e| storage_err("read source payload", e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        dst.write_all(&buf[..n])
            .map_err(|e| storage_err("write staged payload", e))?;
        written =
            written
                .checked_add(n as u64)
                .ok_or_else(|| ComponentError::CorruptedPayload {
                    path: expected.path.clone(),
                    reason: "file size overflow".into(),
                })?;
    }
    dst.sync_all()
        .map_err(|e| storage_err("sync staged payload", e))?;

    let actual_sha256 = hasher.finalize_hex();
    if written != expected.size {
        return Err(ComponentError::CorruptedPayload {
            path: expected.path.clone(),
            reason: format!("size mismatch during install: expected {}", expected.size),
        });
    }
    if actual_sha256 != expected.sha256 {
        return Err(ComponentError::CorruptedPayload {
            path: expected.path.clone(),
            reason: "sha256 mismatch during install".into(),
        });
    }
    Ok(())
}

fn write_new_synced(path: &Path, data: &[u8]) -> Result<(), ComponentError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| storage_err("create staged manifest", e))?;
    file.write_all(data)
        .map_err(|e| storage_err("write staged manifest", e))?;
    file.sync_all()
        .map_err(|e| storage_err("sync staged manifest", e))?;
    Ok(())
}

fn check_root_not_symlink(install_root: &Path) -> Result<(), ComponentError> {
    match fs::symlink_metadata(install_root) {
        Ok(meta) if meta.file_type().is_symlink() => {
            Err(ComponentError::PathTraversal { path: ".".into() })
        }
        Ok(_) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(storage_err("stat install root", err)),
    }
}

fn ensure_safe_dir(dir: &Path) -> Result<(), ComponentError> {
    match fs::symlink_metadata(dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(ComponentError::PathTraversal { path: ".".into() });
            }
            if !meta.is_dir() {
                return Err(ComponentError::StorageError {
                    reason: "install root is not a directory".into(),
                });
            }
            Ok(())
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            fs::create_dir_all(dir).map_err(|e| storage_err("create install root", e))
        }
        Err(err) => Err(storage_err("stat install root", err)),
    }
}

fn path_exists_no_follow(path: &Path) -> Result<bool, ComponentError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(storage_err("stat target path", err)),
    }
}

fn storage_err(context: &str, err: io::Error) -> ComponentError {
    ComponentError::StorageError {
        reason: format!("{context}: {}", err.kind()),
    }
}

/// 暂存目录守卫：未解除武装前在 Drop 时自动清理，保证安装中断不留半装状态。
struct StagingDirGuard {
    path: Option<PathBuf>,
}

impl StagingDirGuard {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for StagingDirGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_dir_all(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::sha256_hex;
    use tempfile::TempDir;

    fn build_valid_package(platform: &str) -> (TempDir, ComponentManifest) {
        let dir = TempDir::new().unwrap();
        let bin_dir = dir.path().join("bin");
        fs::create_dir_all(&bin_dir).unwrap();
        let payload = b"synthetic-offline-pdf-worker-v1";
        let payload_rel = "bin/fw-pdf-worker";
        fs::write(dir.path().join(payload_rel), payload).unwrap();

        let manifest = ComponentManifest {
            version: COMPONENT_MANIFEST_VERSION,
            id: "fw-pdf-engine".into(),
            name: "织档 PDF 离线组件".into(),
            component_version: "1.0.0".into(),
            protocol_version: COMPONENT_PROTOCOL_VERSION,
            platform: platform.into(),
            license: "GPL-3.0-or-later".into(),
            formats: vec!["pdf".into()],
            actions: vec!["renderPage".into(), "extractText".into()],
            entrypoint: payload_rel.into(),
            files: vec![ManifestFile {
                path: payload_rel.into(),
                sha256: sha256_hex(payload),
                size: payload.len() as u64,
            }],
        };
        write_manifest(dir.path(), &manifest);
        (dir, manifest)
    }

    fn write_manifest(dir: &Path, manifest: &ComponentManifest) {
        let json = serde_json::to_vec_pretty(manifest).unwrap();
        fs::write(dir.join(MANIFEST_FILE_NAME), json).unwrap();
    }

    #[test]
    fn valid_offline_package_inspects_installs_lists_and_removes() {
        let (pkg, _) = build_valid_package("macos-arm64");
        let install_root = TempDir::new().unwrap();

        let inspected = inspect_package(pkg.path(), "macos-arm64").unwrap();
        assert!(inspected.verified);
        assert_eq!(inspected.id, "fw-pdf-engine");
        assert_eq!(inspected.actions, vec!["renderPage", "extractText"]);

        let installed = install_package(pkg.path(), install_root.path(), "macos-arm64").unwrap();
        assert_eq!(installed, inspected);

        // 重复安装同一 ID 必须拒绝。
        let dup = install_package(pkg.path(), install_root.path(), "macos-arm64");
        assert_eq!(
            dup,
            Err(ComponentError::AlreadyInstalled {
                id: "fw-pdf-engine".into()
            })
        );

        let list = list_installed(install_root.path(), "macos-arm64").unwrap();
        assert_eq!(list.version, 1);
        assert_eq!(list.platform, "macos-arm64");
        assert_eq!(list.protocol_version, 1);
        assert_eq!(list.components, vec![installed]);

        remove_component(install_root.path(), "fw-pdf-engine").unwrap();
        let after_remove = list_installed(install_root.path(), "macos-arm64").unwrap();
        assert!(after_remove.components.is_empty());
        assert_eq!(
            remove_component(install_root.path(), "fw-pdf-engine"),
            Err(ComponentError::NotFound {
                id: "fw-pdf-engine".into()
            })
        );
    }

    #[test]
    fn rejects_missing_payload() {
        let (pkg, _) = build_valid_package("macos-arm64");
        fs::remove_file(pkg.path().join("bin/fw-pdf-worker")).unwrap();

        let err = inspect_package(pkg.path(), "macos-arm64").unwrap_err();
        assert_eq!(
            err,
            ComponentError::MissingPayload {
                path: "bin/fw-pdf-worker".into()
            }
        );
    }

    #[test]
    fn rejects_corrupted_sha256_and_size_mismatch() {
        let (pkg, _) = build_valid_package("macos-arm64");
        // 同长度篡改触发 SHA-256 校验失败。
        let tampered = b"TAMPERED-offline-pdf-worker-v1X";
        assert_eq!(tampered.len(), b"synthetic-offline-pdf-worker-v1".len());
        fs::write(pkg.path().join("bin/fw-pdf-worker"), tampered).unwrap();

        let err = inspect_package(pkg.path(), "macos-arm64").unwrap_err();
        assert!(matches!(
            err,
            ComponentError::CorruptedPayload { ref path, .. } if path == "bin/fw-pdf-worker"
        ));

        // 截断触发字节数校验失败。
        fs::write(pkg.path().join("bin/fw-pdf-worker"), b"short").unwrap();
        let err = inspect_package(pkg.path(), "macos-arm64").unwrap_err();
        assert!(matches!(
            err,
            ComponentError::CorruptedPayload { ref path, ref reason }
                if path == "bin/fw-pdf-worker" && reason.contains("size mismatch")
        ));
    }

    #[test]
    fn rejects_wrong_platform() {
        let (pkg, _) = build_valid_package("windows-x64");
        let err = inspect_package(pkg.path(), "macos-arm64").unwrap_err();
        assert_eq!(
            err,
            ComponentError::WrongPlatform {
                expected: "macos-arm64".into(),
                found: "windows-x64".into(),
            }
        );
    }

    #[test]
    fn rejects_newer_protocol_and_manifest_version_even_with_future_fields() {
        let (pkg, _) = build_valid_package("macos-arm64");
        let future_json = serde_json::json!({
            "version": 1,
            "id": "fw-pdf-engine",
            "name": "织档 PDF 离线组件",
            "componentVersion": "2.0.0",
            "protocolVersion": 2,
            "platform": "macos-arm64",
            "license": "MIT",
            "formats": ["pdf"],
            "actions": ["renderPage"],
            "entrypoint": "bin/fw-pdf-worker",
            "files": [],
            "futureExperimentalField": true
        });
        fs::write(
            pkg.path().join(MANIFEST_FILE_NAME),
            serde_json::to_vec(&future_json).unwrap(),
        )
        .unwrap();

        let err = inspect_package(pkg.path(), "macos-arm64").unwrap_err();
        assert_eq!(
            err,
            ComponentError::NewerProtocol {
                found: 2,
                supported: 1
            }
        );

        let future_manifest_v = serde_json::json!({
            "version": 3,
            "protocolVersion": 1
        });
        fs::write(
            pkg.path().join(MANIFEST_FILE_NAME),
            serde_json::to_vec(&future_manifest_v).unwrap(),
        )
        .unwrap();
        let err = inspect_package(pkg.path(), "macos-arm64").unwrap_err();
        assert_eq!(
            err,
            ComponentError::NewerProtocol {
                found: 3,
                supported: 1
            }
        );
    }

    #[test]
    fn rejects_unsupported_or_empty_license() {
        let (pkg, mut manifest) = build_valid_package("macos-arm64");
        manifest.license = "Proprietary-All-Rights-Reserved".into();
        write_manifest(pkg.path(), &manifest);
        assert_eq!(
            inspect_package(pkg.path(), "macos-arm64"),
            Err(ComponentError::UnsupportedLicense {
                license: "Proprietary-All-Rights-Reserved".into()
            })
        );

        manifest.license = String::new();
        write_manifest(pkg.path(), &manifest);
        assert_eq!(
            inspect_package(pkg.path(), "macos-arm64"),
            Err(ComponentError::UnsupportedLicense {
                license: String::new()
            })
        );
    }

    #[test]
    fn rejects_path_traversal_and_undeclared_extra_files() {
        for bad_path in [
            "../escape.bin",
            "/etc/passwd",
            "C:/windows/system32/cmd.exe",
            "bin\\worker.exe",
            "bin/../worker",
        ] {
            let (pkg, mut manifest) = build_valid_package("macos-arm64");
            manifest.entrypoint = bad_path.into();
            manifest.files[0].path = bad_path.into();
            write_manifest(pkg.path(), &manifest);
            assert_eq!(
                inspect_package(pkg.path(), "macos-arm64"),
                Err(ComponentError::PathTraversal {
                    path: bad_path.into()
                }),
                "path {bad_path} must be rejected"
            );
        }

        // 夹带未声明载荷文件必须拒绝。
        let (pkg, _) = build_valid_package("macos-arm64");
        fs::write(pkg.path().join("bin/sneaky-extra.dylib"), b"evil").unwrap();
        let err = inspect_package(pkg.path(), "macos-arm64").unwrap_err();
        assert!(matches!(
            err,
            ComponentError::CorruptedPayload { ref path, ref reason }
                if path == "bin/sneaky-extra.dylib" && reason.contains("undeclared")
        ));

        // 空文件列表和 entrypoint 不在 files 中均拒绝。
        let (pkg, mut manifest) = build_valid_package("macos-arm64");
        manifest.files.clear();
        write_manifest(pkg.path(), &manifest);
        assert!(matches!(
            inspect_package(pkg.path(), "macos-arm64"),
            Err(ComponentError::InvalidManifest { .. })
        ));

        let (pkg, mut manifest) = build_valid_package("macos-arm64");
        manifest.entrypoint = "bin/other-worker".into();
        write_manifest(pkg.path(), &manifest);
        assert!(matches!(
            inspect_package(pkg.path(), "macos-arm64"),
            Err(ComponentError::InvalidManifest { .. })
        ));
    }

    #[test]
    fn validates_id_name_error_codes_and_remove_traversal() {
        let (pkg, mut manifest) = build_valid_package("macos-arm64");
        manifest.id = "bad id/name".into();
        write_manifest(pkg.path(), &manifest);
        assert!(matches!(
            inspect_package(pkg.path(), "macos-arm64"),
            Err(ComponentError::InvalidManifest { .. })
        ));

        let (pkg, mut manifest) = build_valid_package("macos-arm64");
        manifest.name = "bad\nname".into();
        write_manifest(pkg.path(), &manifest);
        assert!(matches!(
            inspect_package(pkg.path(), "macos-arm64"),
            Err(ComponentError::InvalidManifest { .. })
        ));

        let install_root = TempDir::new().unwrap();
        assert_eq!(
            remove_component(install_root.path(), "../escape"),
            Err(ComponentError::PathTraversal {
                path: "../escape".into()
            })
        );

        let serialized = serde_json::to_value(ComponentError::IsolationRequired {
            id: "fw-pdf-engine".into(),
            action: "renderPage".into(),
        })
        .unwrap();
        assert_eq!(serialized["code"], "ISOLATION_REQUIRED");
        assert!(matches!(
            current_platform(),
            "macos-arm64" | "macos-x64" | "windows-x64" | "unsupported"
        ));
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinks_inside_package() {
        use std::os::unix::fs::symlink;

        let (pkg, _) = build_valid_package("macos-arm64");
        let outside = TempDir::new().unwrap();
        let secret = outside.path().join("secret.txt");
        fs::write(&secret, b"top-secret").unwrap();
        symlink(&secret, pkg.path().join("bin/link")).unwrap();

        let err = inspect_package(pkg.path(), "macos-arm64").unwrap_err();
        assert_eq!(
            err,
            ComponentError::PathTraversal {
                path: "bin/link".into()
            }
        );
    }

    #[test]
    fn interrupted_install_leaves_no_partial_state_or_staging_dir() {
        let (pkg, _) = build_valid_package("macos-arm64");
        let install_root = TempDir::new().unwrap();

        let err =
            install_package_with_hook(pkg.path(), install_root.path(), "macos-arm64", |staging| {
                // 验证此时暂存目录已写入文件，随后模拟中断失败。
                assert!(staging.join("bin/fw-pdf-worker").is_file());
                assert!(staging.join(MANIFEST_FILE_NAME).is_file());
                Err(ComponentError::StorageError {
                    reason: "simulated power loss during install".into(),
                })
            })
            .unwrap_err();

        assert!(matches!(err, ComponentError::StorageError { .. }));
        assert!(!install_root.path().join("fw-pdf-engine").exists());
        assert_eq!(fs::read_dir(install_root.path()).unwrap().count(), 0);
        assert!(list_installed(install_root.path(), "macos-arm64")
            .unwrap()
            .components
            .is_empty());
    }

    #[test]
    fn dispatch_boundary_refuses_without_sandbox_and_never_falls_back_to_main_process() {
        let (pkg, _) = build_valid_package("macos-arm64");
        let installed = inspect_package(pkg.path(), "macos-arm64").unwrap();

        // 无沙箱时直接返回 IsolationRequired，禁止回退主进程。
        let no_sandbox = verify_dispatch_boundary(&installed, "renderPage", false);
        assert_eq!(
            no_sandbox,
            Err(ComponentError::IsolationRequired {
                id: "fw-pdf-engine".into(),
                action: "renderPage".into(),
            })
        );

        // 沙箱就绪且动作已声明时放行。
        assert_eq!(
            verify_dispatch_boundary(&installed, "renderPage", true),
            Ok(())
        );

        // 未声明的动作必须拒绝。
        assert_eq!(
            verify_dispatch_boundary(&installed, "execShell", true),
            Err(ComponentError::NotFound {
                id: "execShell".into()
            })
        );

        // 未通过校验的组件必须拒绝。
        let mut unverified = installed.clone();
        unverified.verified = false;
        assert!(matches!(
            verify_dispatch_boundary(&unverified, "renderPage", true),
            Err(ComponentError::CorruptedPayload { .. })
        ));
    }

    #[test]
    fn tampered_installed_component_is_refused_by_list_and_inspect() {
        let (pkg, _) = build_valid_package("macos-arm64");
        let install_root = TempDir::new().unwrap();
        install_package(pkg.path(), install_root.path(), "macos-arm64").unwrap();

        // 篡改已安装组件载荷。
        fs::write(
            install_root.path().join("fw-pdf-engine/bin/fw-pdf-worker"),
            b"tampered-after-install",
        )
        .unwrap();

        // list_installed 不得加载或暴露被篡改组件。
        let list = list_installed(install_root.path(), "macos-arm64").unwrap();
        assert!(list.components.is_empty());

        // inspect_installed 返回精确的 CorruptedPayload 错误。
        let err =
            inspect_installed(install_root.path(), "fw-pdf-engine", "macos-arm64").unwrap_err();
        assert!(matches!(err, ComponentError::CorruptedPayload { .. }));
    }

    #[test]
    fn aligns_bidirectionally_with_preview_upgrade_v1_contract() {
        let raw = include_str!("../../../tests/preview-upgrade-v1.json");
        let doc: serde_json::Value = serde_json::from_str(raw).unwrap();
        let fixture = doc.get("componentList").unwrap().clone();

        let parsed: ComponentListView = serde_json::from_value(fixture.clone()).unwrap();
        assert_eq!(parsed.version, 1);
        assert_eq!(parsed.platform, "macos-arm64");
        assert_eq!(parsed.protocol_version, 1);
        assert_eq!(parsed.components.len(), 1);
        assert_eq!(parsed.components[0].id, "fw-pdf-engine");
        assert!(parsed.components[0].verified);

        let reserialized = serde_json::to_value(&parsed).unwrap();
        assert_eq!(reserialized, fixture);

        // 用真实安装流程产出的列表与契约逐字段一致。
        let (pkg, _) = build_valid_package("macos-arm64");
        let install_root = TempDir::new().unwrap();
        install_package(pkg.path(), install_root.path(), "macos-arm64").unwrap();
        let live_list = list_installed(install_root.path(), "macos-arm64").unwrap();
        assert_eq!(serde_json::to_value(&live_list).unwrap(), fixture);
    }
}
