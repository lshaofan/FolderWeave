//! H05/H06/H10/H11/H14 离线交换、专属格式与便携运行模块。
//!
//! - `packages`: 整目录搬迁、`.fwproject` 完整包、共同基线增量包生成与留底幂等导入（H05/H06/H14）；
//! - `formats`: 7 种专属扩展名注册表、版本兼容与损坏包拒绝校验（H11）；
//! - `portable`: Windows 便携迁移、盘符重映射、拔盘停写与 macOS 独立迁移重授权策略（H10）。

pub mod formats;
pub mod packages;
pub mod portable;

use crate::project::ProjectError;
use sha2::{Digest, Sha256};

pub use formats::{
    check_extension_conflict, ensure_format_writable, exclusive_format_registry, extract_extension,
    find_format_spec, inspect_exclusive_package, inspect_exclusive_package_with_max_version,
    is_exclusive_extension, ExclusiveFormatSpec, ExtensionConflictReport, FormatAccessMode,
    FormatInspection, EXCLUSIVE_FORMATS,
};
pub use packages::{
    apply_incremental_import, generate_incremental_package, generate_incremental_package_with_hook,
    pack_full_project_package, pack_full_project_package_with_hook, preview_incremental_import,
    relocate_full_package, BaselineFileRecord, ConflictKind, ConflictRecord, DeletedFileRecord,
    ExchangeError, FullPackageBundle, FullPackageManifest, ImportOutcome, ImportPreview,
    IncrementalFileChange, IncrementalPackageBundle, IncrementalPackageManifest, PackSourceItem,
    PackageFileEntry, PackageKind, PackageOrigin, RelocationResult, TargetProjectState,
    CONFLICT_POLICY_KEEP_BOTH, FORMAT_PROJECT_PACKAGE, PACKAGE_SCHEMA_VERSION,
};
pub use portable::{
    ensure_portable_writable, execute_portable_write_guard, plan_portable_migration,
    remap_windows_drive_path, DriveLetterMapping, MigrationDirection, PlatformKind, PortableAsset,
    PortableAssetKind, PortableConfig, PortableError, PortableMigrationItem, PortableMigrationPlan,
    StorageMode,
};

/// 计算字节切片的小写十六进制 SHA-256 摘要。
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

/// 校验归档/包内相对路径，严格拦截绝对路径、盘符、`..`、`.`、反斜杠、控制字符与非法尾部字符。
pub(crate) fn validate_relative_path(path: &str) -> Result<Vec<&str>, ProjectError> {
    if path.is_empty()
        || path.starts_with('/')
        || path.starts_with('\\')
        || path.ends_with('/')
        || path.contains('\\')
        || path.contains('\0')
    {
        return Err(ProjectError::InvalidName);
    }
    let bytes = path.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(ProjectError::InvalidName);
    }

    let mut segments = Vec::new();
    for segment in path.split('/') {
        if segment.is_empty()
            || segment == "."
            || segment == ".."
            || segment.ends_with(' ')
            || segment.ends_with('.')
            || segment
                .chars()
                .any(|c| c.is_control() || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        {
            return Err(ProjectError::InvalidName);
        }
        segments.push(segment);
    }

    if segments.is_empty() || segments.len() > 32 {
        return Err(ProjectError::InvalidName);
    }
    Ok(segments)
}
