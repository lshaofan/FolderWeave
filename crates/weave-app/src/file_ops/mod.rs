//! v0.3 文件操作安全引擎：统一回收站、排他新建与校验搬运、批量改名、本地规则、三类历史与共享卷边界。
//!
//! 所有磁盘写入严格遵循织档保护红线：
//! - 绝不覆盖已有目标文件（使用排他创建或排他链接语义）；
//! - 无法可靠恢复时禁止删除或回收原件；
//! - 跨卷搬运先流式复制并双向核验 SHA-256，校验失败立即清理残缺目标且保留原件；
//! - 批量改名与本地规则必须先预演、显式暴露冲突与失败，并在磁盘变更前满足二次确认与幂等约束。

pub mod batch_rename;
pub mod history;
pub mod rules;
pub mod transfer;
pub mod trash;

use crate::project::ProjectError;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

const STREAM_BUF_SIZE: usize = 64 * 1024;

const WINDOWS_RESERVED_STEMS: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

pub(crate) fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub(crate) fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex_lower(&hasher.finalize())
}

/// 校验单个目录或文件段名，拦截路径穿越、控制字符与跨平台非法名称。
pub fn validate_entry_name(name: &str) -> Result<(), ProjectError> {
    if name.is_empty() || name.len() > 255 || name == "." || name == ".." {
        return Err(ProjectError::InvalidName);
    }
    if name.ends_with(' ') || name.ends_with('.') {
        return Err(ProjectError::InvalidName);
    }
    if name.chars().any(|c| {
        c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
    }) {
        return Err(ProjectError::InvalidName);
    }
    let stem = name.split('.').next().unwrap_or(name);
    let upper = stem.to_ascii_uppercase();
    if WINDOWS_RESERVED_STEMS.contains(&upper.as_str()) {
        return Err(ProjectError::InvalidName);
    }
    Ok(())
}

/// 确保目标路径存在、为真实目录且非符号链接。
pub(crate) fn ensure_real_dir(dir: &Path) -> Result<(), ProjectError> {
    let meta = fs::symlink_metadata(dir)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(ProjectError::InvalidProject);
    }
    Ok(())
}

/// 逐段解析相对路径并拒绝任意层级符号链接，防止目录逃逸。
pub(crate) fn resolve_relative_path(
    root: &Path,
    rel_path: &[String],
) -> Result<PathBuf, ProjectError> {
    ensure_real_dir(root)?;
    if rel_path.is_empty() {
        return Err(ProjectError::InvalidName);
    }
    let mut current = root.to_path_buf();
    for segment in rel_path {
        validate_entry_name(segment)?;
        current.push(segment);
        match fs::symlink_metadata(&current) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(ProjectError::InvalidProject);
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
    }
    Ok(current)
}

/// 流式计算普通文件的 SHA-256 与字节大小；拒绝符号链接与读取中大小突变。
pub(crate) fn sha256_file(path: &Path) -> Result<(String, u64), ProjectError> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(ProjectError::InvalidProject);
    }
    let expected_len = meta.len();
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; STREAM_BUF_SIZE];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total = total.saturating_add(n as u64);
    }
    if total != expected_len {
        return Err(ProjectError::StorageChanged);
    }
    Ok((hex_lower(&hasher.finalize()), total))
}

/// 仅用于引擎自身元数据/日志文件的原子落盘（不用于覆盖用户原件）。
pub(crate) fn atomic_write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), ProjectError> {
    let parent = path.parent().ok_or(ProjectError::InvalidProject)?;
    ensure_real_dir(parent)?;
    let bytes = serde_json::to_vec_pretty(value).map_err(|_| ProjectError::StorageError)?;
    let tmp_name = format!(".fw-meta-{}.tmp", Uuid::new_v4());
    let tmp_path = parent.join(tmp_name);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp_path)?;
    if let Err(err) = file.write_all(&bytes).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&tmp_path);
        return Err(err.into());
    }
    drop(file);
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err.into());
    }
    Ok(())
}

/// 映射创建排他文件时的常见错误，保留 `AlreadyExists` 语义。
pub(crate) fn map_exclusive_io_error(err: io::Error) -> ProjectError {
    if err.kind() == io::ErrorKind::AlreadyExists {
        ProjectError::AlreadyExists
    } else {
        err.into()
    }
}

/// 在不覆盖已有目标的前提下执行单步文件重命名。
pub(crate) fn rename_file_exclusive(src: &Path, dst: &Path) -> Result<(), ProjectError> {
    let src_meta = fs::symlink_metadata(src)?;
    if src_meta.file_type().is_symlink() || !src_meta.is_file() {
        return Err(ProjectError::InvalidProject);
    }
    match fs::symlink_metadata(dst) {
        Ok(_) => return Err(ProjectError::AlreadyExists),
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(err.into()),
    }
    match fs::hard_link(src, dst) {
        Ok(()) => {
            if let Err(err) = fs::remove_file(src) {
                let _ = fs::remove_file(dst);
                return Err(err.into());
            }
            Ok(())
        }
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => Err(ProjectError::AlreadyExists),
        Err(err) if err.kind() == io::ErrorKind::Unsupported => {
            // 文件系统不支持硬链接时的兜底：再次确认目标不存在后再执行改名。
            if fs::symlink_metadata(dst).is_ok() {
                return Err(ProjectError::AlreadyExists);
            }
            fs::rename(src, dst).map_err(ProjectError::from)
        }
        Err(err) => Err(err.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_entry_names_across_platforms() {
        assert!(validate_entry_name("方案_v1.pdf").is_ok());
        assert!(validate_entry_name("a.txt").is_ok());
        assert!(validate_entry_name(".fw-hidden").is_ok());
        assert_eq!(validate_entry_name(""), Err(ProjectError::InvalidName));
        assert_eq!(validate_entry_name("."), Err(ProjectError::InvalidName));
        assert_eq!(validate_entry_name(".."), Err(ProjectError::InvalidName));
        assert_eq!(
            validate_entry_name("dir/file.txt"),
            Err(ProjectError::InvalidName)
        );
        assert_eq!(
            validate_entry_name("dir\\file.txt"),
            Err(ProjectError::InvalidName)
        );
        assert_eq!(
            validate_entry_name("CON.txt"),
            Err(ProjectError::InvalidName)
        );
        assert_eq!(
            validate_entry_name("trail "),
            Err(ProjectError::InvalidName)
        );
        assert_eq!(
            validate_entry_name("trail."),
            Err(ProjectError::InvalidName)
        );
        assert_eq!(
            validate_entry_name("bad\0name"),
            Err(ProjectError::InvalidName)
        );
    }
}
