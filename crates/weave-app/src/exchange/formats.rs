//! H11 七种专属格式注册表与校验器（Q105、Q122）。
//!
//! 覆盖 `.fwspace`、`.fwproject`、`.fwcanvas`、`.fwtemplate`、`.fwbackup`、`.fwtheme`、`.fwplugin`：
//! - 绝不抢占通用文件关联（`hijack_generic_associations == false`）；
//! - 损坏/截断/格式不匹配包干净拒绝，不加载半残状态；
//! - 已知低版本标记顺序迁移路径；未知高版本只读拒写（`ReadOnlyRejectWrite`）。

use crate::archive::{extract_selected_entries, list_zip_entries, ArchiveLimits};
use crate::project::ProjectError;
use serde::{Deserialize, Serialize};
use std::fs;

/// 单个专属格式的声明规格。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExclusiveFormatSpec {
    pub extension: &'static str,
    pub format_id: &'static str,
    pub current_schema_version: u32,
    pub hijack_generic_associations: bool,
}

/// 织档全部七种专属格式注册表（顺序与 `tests/delivery-crypto-v1.json` 保持一致）。
pub const EXCLUSIVE_FORMATS: [ExclusiveFormatSpec; 7] = [
    ExclusiveFormatSpec {
        extension: ".fwspace",
        format_id: "folderweave.space",
        current_schema_version: 1,
        hijack_generic_associations: false,
    },
    ExclusiveFormatSpec {
        extension: ".fwproject",
        format_id: "folderweave.project",
        current_schema_version: 1,
        hijack_generic_associations: false,
    },
    ExclusiveFormatSpec {
        extension: ".fwcanvas",
        format_id: "folderweave.canvas",
        current_schema_version: 1,
        hijack_generic_associations: false,
    },
    ExclusiveFormatSpec {
        extension: ".fwtemplate",
        format_id: "folderweave.template",
        current_schema_version: 1,
        hijack_generic_associations: false,
    },
    ExclusiveFormatSpec {
        extension: ".fwbackup",
        format_id: "folderweave.backup",
        current_schema_version: 1,
        hijack_generic_associations: false,
    },
    ExclusiveFormatSpec {
        extension: ".fwtheme",
        format_id: "folderweave.theme",
        current_schema_version: 1,
        hijack_generic_associations: false,
    },
    ExclusiveFormatSpec {
        extension: ".fwplugin",
        format_id: "folderweave.plugin",
        current_schema_version: 1,
        hijack_generic_associations: false,
    },
];

/// 返回全部七种专属格式定义。
pub fn exclusive_format_registry() -> &'static [ExclusiveFormatSpec] {
    &EXCLUSIVE_FORMATS
}

/// 专属格式包的读写访问策略。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FormatAccessMode {
    ReadWrite,
    ReadOnlyRejectWrite,
}

/// 专属格式校验与版本探测结果。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatInspection {
    pub extension: String,
    pub format_id: String,
    pub detected_version: u32,
    pub supported_max_version: u32,
    pub access_mode: FormatAccessMode,
    pub requires_sequential_migration: bool,
    pub migration_steps: Vec<u32>,
    pub hijack_generic_associations: bool,
    pub can_read: bool,
    pub can_write: bool,
}

/// 扩展名冲突预检结果（双击关联登记前检查）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionConflictReport {
    pub extension: String,
    pub is_exclusive: bool,
    pub hijack_generic_associations: bool,
    pub conflict_detected: bool,
    pub conflicting_handlers: Vec<String>,
    pub registration_allowed: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FormatHeader {
    format: String,
    #[serde(alias = "version")]
    schema_version: u32,
}

/// 从路径或扩展名字符串中提取标准化的小写扩展名（带前导 `.`）。
pub fn extract_extension(path_or_ext: &str) -> Option<String> {
    let trimmed = path_or_ext.trim();
    if trimmed.is_empty() {
        return None;
    }
    let filename = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    let dot_idx = filename.rfind('.')?;
    let ext = &filename[dot_idx..];
    if ext.len() <= 1 {
        return None;
    }
    Some(ext.to_ascii_lowercase())
}

/// 判断给定路径或扩展名是否属于七种织档专属格式之一。
/// 对 `.pdf`、`.docx`、`.md` 等通用格式一律返回 `false`。
pub fn is_exclusive_extension(path_or_ext: &str) -> bool {
    find_format_spec(path_or_ext).is_some()
}

/// 按路径或扩展名查找专属格式规格。
pub fn find_format_spec(path_or_ext: &str) -> Option<&'static ExclusiveFormatSpec> {
    let ext = extract_extension(path_or_ext)?;
    EXCLUSIVE_FORMATS.iter().find(|spec| spec.extension == ext)
}

/// 检查目标扩展名登记是否存在冲突：
/// 通用扩展名直接拒绝登记，绝不抢占通用文件关联。
pub fn check_extension_conflict(
    path_or_ext: &str,
    existing_system_handlers: &[&str],
) -> ExtensionConflictReport {
    let extension = extract_extension(path_or_ext).unwrap_or_default();
    let exclusive = is_exclusive_extension(&extension);
    let conflicting_handlers: Vec<String> = existing_system_handlers
        .iter()
        .map(|h| h.trim())
        .filter(|h| !h.is_empty() && !h.eq_ignore_ascii_case("folderweave"))
        .map(ToOwned::to_owned)
        .collect();
    let conflict_detected = !conflicting_handlers.is_empty();

    ExtensionConflictReport {
        extension,
        is_exclusive: exclusive,
        hijack_generic_associations: false,
        conflict_detected,
        conflicting_handlers,
        // 仅允许为七种专属扩展名登记；非专属扩展名绝不抢占。
        registration_allowed: exclusive,
    }
}

fn extract_manifest_bytes(raw_bytes: &[u8]) -> Result<Vec<u8>, ProjectError> {
    if raw_bytes.is_empty() {
        return Err(ProjectError::InvalidProject);
    }
    // 支持标准 ZIP 封装（如 `.fwproject` / `.fwbackup`），从中安全提取 `manifest.json`。
    if raw_bytes.starts_with(b"PK\x03\x04") {
        let limits = ArchiveLimits::default();
        let entries = list_zip_entries(raw_bytes)?;
        let manifest_name = if entries
            .iter()
            .any(|e| e.name == "manifest.json" && !e.is_dir)
        {
            "manifest.json"
        } else {
            return Err(ProjectError::InvalidProject);
        };
        let tmp_dir = tempfile::tempdir().map_err(|_| ProjectError::StorageError)?;
        let extracted =
            extract_selected_entries(raw_bytes, &[manifest_name], tmp_dir.path(), &limits)?;
        let manifest_path = extracted.first().ok_or(ProjectError::InvalidProject)?;
        return fs::read(manifest_path).map_err(|_| ProjectError::InvalidProject);
    }
    Ok(raw_bytes.to_vec())
}

/// 校验并探测专属格式包的头部、格式标识与版本兼容模式。
///
/// - 通用扩展名（`.pdf` / `.docx` / `.md` 等）返回 `Err(ProjectError::InvalidName)`；
/// - 损坏、截断、非 JSON 或 `format` 字段与扩展名不匹配返回 `Err(ProjectError::InvalidProject)`；
/// - `schemaVersion <= current` 返回 `FormatAccessMode::ReadWrite`（若 `< current` 标记顺序迁移步骤）；
/// - `schemaVersion > current` 返回 `FormatAccessMode::ReadOnlyRejectWrite`（只读拒写）。
pub fn inspect_exclusive_package(
    path_or_ext: &str,
    raw_bytes: &[u8],
) -> Result<FormatInspection, ProjectError> {
    let spec = find_format_spec(path_or_ext).ok_or(ProjectError::InvalidName)?;
    inspect_exclusive_package_with_max_version(path_or_ext, raw_bytes, spec.current_schema_version)
}

/// 允许调用方指定当前宿主支持的最高版本（用于测试旧版本顺序迁移与未知高版本拒写）。
pub fn inspect_exclusive_package_with_max_version(
    path_or_ext: &str,
    raw_bytes: &[u8],
    supported_max_version: u32,
) -> Result<FormatInspection, ProjectError> {
    let spec = find_format_spec(path_or_ext).ok_or(ProjectError::InvalidName)?;
    if supported_max_version == 0 {
        return Err(ProjectError::InvalidProject);
    }

    let manifest_bytes = extract_manifest_bytes(raw_bytes)?;
    // 严格校验为完整合法的 JSON 对象，拒绝损坏或截断内容。
    let parsed_value: serde_json::Value =
        serde_json::from_slice(&manifest_bytes).map_err(|_| ProjectError::InvalidProject)?;
    if !parsed_value.is_object() {
        return Err(ProjectError::InvalidProject);
    }

    let header: FormatHeader =
        serde_json::from_value(parsed_value).map_err(|_| ProjectError::InvalidProject)?;
    if header.format != spec.format_id || header.schema_version == 0 {
        return Err(ProjectError::InvalidProject);
    }

    if header.schema_version > supported_max_version {
        return Ok(FormatInspection {
            extension: spec.extension.to_owned(),
            format_id: spec.format_id.to_owned(),
            detected_version: header.schema_version,
            supported_max_version,
            access_mode: FormatAccessMode::ReadOnlyRejectWrite,
            requires_sequential_migration: false,
            migration_steps: Vec::new(),
            hijack_generic_associations: false,
            can_read: true,
            can_write: false,
        });
    }

    let requires_sequential_migration = header.schema_version < supported_max_version;
    let migration_steps = if requires_sequential_migration {
        ((header.schema_version + 1)..=supported_max_version).collect()
    } else {
        Vec::new()
    };

    Ok(FormatInspection {
        extension: spec.extension.to_owned(),
        format_id: spec.format_id.to_owned(),
        detected_version: header.schema_version,
        supported_max_version,
        access_mode: FormatAccessMode::ReadWrite,
        requires_sequential_migration,
        migration_steps,
        hijack_generic_associations: false,
        can_read: true,
        can_write: true,
    })
}

/// 写入前门禁：未知高版本强制拒绝写入（返回 `ProjectError::NewerFormat`）。
pub fn ensure_format_writable(inspection: &FormatInspection) -> Result<(), ProjectError> {
    if inspection.access_mode == FormatAccessMode::ReadOnlyRejectWrite || !inspection.can_write {
        return Err(ProjectError::NewerFormat);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::build_zip_bytes;
    use serde_json::{json, Value};

    #[test]
    fn registry_matches_delivery_crypto_v1_contract() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../../tests/delivery-crypto-v1.json"))
                .unwrap();
        let expected_exts: Vec<&str> = fixture["exclusiveFormats"]["extensions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        let actual_exts: Vec<&str> = exclusive_format_registry()
            .iter()
            .map(|spec| spec.extension)
            .collect();
        assert_eq!(actual_exts, expected_exts);
        assert_eq!(actual_exts.len(), 7);
        assert!(exclusive_format_registry()
            .iter()
            .all(|spec| !spec.hijack_generic_associations));
        assert_eq!(
            fixture["exclusiveFormats"]["hijackGenericAssociations"],
            Value::Bool(false)
        );
    }

    #[test]
    fn rejects_generic_extensions_and_never_hijacks_associations() {
        for generic in [
            ".pdf",
            "report.docx",
            "notes.md",
            "plan.dwg",
            "image.png",
            "data.json",
        ] {
            assert!(
                !is_exclusive_extension(generic),
                "unexpectedly matched {generic}"
            );
            let report = check_extension_conflict(generic, &["Preview.app"]);
            assert!(!report.is_exclusive);
            assert!(!report.hijack_generic_associations);
            assert!(!report.registration_allowed);

            let bytes = br#"{"format":"folderweave.project","schemaVersion":1}"#;
            assert_eq!(
                inspect_exclusive_package(generic, bytes).unwrap_err(),
                ProjectError::InvalidName
            );
        }
    }

    #[test]
    fn validates_all_seven_formats_and_blocks_unknown_future_versions() {
        for spec in exclusive_format_registry() {
            // 1. 当前版本 -> ReadWrite
            let current_json = serde_json::to_vec(&json!({
                "format": spec.format_id,
                "schemaVersion": spec.current_schema_version,
            }))
            .unwrap();
            let path = format!("sample{}", spec.extension);
            let ok = inspect_exclusive_package(&path, &current_json).unwrap();
            assert_eq!(ok.access_mode, FormatAccessMode::ReadWrite);
            assert!(ok.can_read && ok.can_write);
            assert!(!ok.requires_sequential_migration);
            assert!(!ok.hijack_generic_associations);
            ensure_format_writable(&ok).unwrap();

            // 2. 未知高版本 -> ReadOnlyRejectWrite，写入门禁返回 NewerFormat
            let future_json = serde_json::to_vec(&json!({
                "format": spec.format_id,
                "schemaVersion": spec.current_schema_version + 1,
            }))
            .unwrap();
            let future = inspect_exclusive_package(&path, &future_json).unwrap();
            assert_eq!(future.access_mode, FormatAccessMode::ReadOnlyRejectWrite);
            assert!(future.can_read);
            assert!(!future.can_write);
            assert_eq!(
                ensure_format_writable(&future).unwrap_err(),
                ProjectError::NewerFormat
            );

            // 3. 损坏/截断包 -> 干净拒绝
            assert_eq!(
                inspect_exclusive_package(&path, b"{corrupted").unwrap_err(),
                ProjectError::InvalidProject
            );
            assert_eq!(
                inspect_exclusive_package(&path, b"").unwrap_err(),
                ProjectError::InvalidProject
            );
        }
    }

    #[test]
    fn supports_sequential_migration_plan_and_zip_wrapped_fwproject() {
        let v1 = serde_json::to_vec(&json!({
            "format": "folderweave.project",
            "schemaVersion": 1,
        }))
        .unwrap();
        let zip_bytes = build_zip_bytes(&[("manifest.json", v1.as_slice())]).unwrap();

        let inspection =
            inspect_exclusive_package_with_max_version("archive.fwproject", &zip_bytes, 3).unwrap();
        assert_eq!(inspection.access_mode, FormatAccessMode::ReadWrite);
        assert!(inspection.requires_sequential_migration);
        assert_eq!(inspection.migration_steps, vec![2, 3]);

        // 格式标识与扩展名不匹配 -> 拒绝
        let wrong_id = serde_json::to_vec(&json!({
            "format": "folderweave.theme",
            "schemaVersion": 1,
        }))
        .unwrap();
        assert_eq!(
            inspect_exclusive_package("mismatch.fwproject", &wrong_id).unwrap_err(),
            ProjectError::InvalidProject
        );
    }

    #[test]
    fn reports_extension_conflict_for_exclusive_format() {
        let report = check_extension_conflict(".fwspace", &["OtherApp.exe", "FolderWeave"]);
        assert!(report.is_exclusive);
        assert!(report.conflict_detected);
        assert_eq!(report.conflicting_handlers, vec!["OtherApp.exe"]);
        assert!(!report.hijack_generic_associations);
        assert!(report.registration_allowed);
    }

    #[test]
    fn h04_backup_output_validates_in_h11_exclusive_inspector() {
        use crate::backup::{create_backup, BackupKind, BackupPolicy, CreateBackupRequest};
        let dir = tempfile::tempdir().unwrap();
        let proj = dir.path().join("project");
        let mgmt = proj.join(".folderweave");
        let dest = dir.path().join("backups");
        std::fs::create_dir_all(&mgmt).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(mgmt.join("manifest.json"), br#"{"version":1}"#).unwrap();

        let policy = BackupPolicy::default();
        let receipt = create_backup(
            &CreateBackupRequest {
                project_id: "proj-h11-interop",
                project_topic: "Interop",
                project_root: &proj,
                management_dir: &mgmt,
                dest_dir: &dest,
                file_name: "interop.fwbackup",
                kind: BackupKind::Manual,
                pinned: false,
                created_at_day: "2026-12-20",
                created_at_ms: 1_700_000_000_000,
                project_encrypted: false,
                policy: &policy,
                max_available_bytes: Some(10 * 1024 * 1024),
            },
            None,
        )
        .unwrap();

        let bytes = std::fs::read(&receipt.file_path).unwrap();
        let inspected =
            inspect_exclusive_package(receipt.file_path.to_str().unwrap(), &bytes).unwrap();
        assert_eq!(inspected.extension, ".fwbackup");
        assert_eq!(inspected.format_id, "folderweave.backup");
        assert_eq!(inspected.detected_version, 1);
        assert_eq!(inspected.access_mode, FormatAccessMode::ReadWrite);
    }
}
