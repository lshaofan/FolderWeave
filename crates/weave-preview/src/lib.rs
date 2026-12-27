//! 织档预览调度核心：A15 隔离解析验证、D01 官方离线组件校验安装、D03 预览缓存与取消控制，
//! 以及 v0.4 专业格式离线解析、二维 CAD 查看测量、图片相册与影音探测、文件对比与离线转换。

pub mod blank;
pub mod cache;
pub mod cad;
pub mod compare_convert;
pub mod components;
pub mod documents;
mod hash;
pub mod media;

use serde::{Deserialize, Serialize};
use std::fmt;

/// v0.4 专业格式解析、测量、对比与离线转换的统一结构化错误。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PreviewFormatError {
    InvalidHeader {
        format: String,
        reason: String,
    },
    TruncatedOrCorrupted {
        format: String,
        reason: String,
    },
    PasswordRequired {
        format: String,
    },
    InvalidPassword {
        format: String,
    },
    UnsupportedFormat {
        format: String,
        reason: String,
    },
    UnsafeContentRejected {
        format: String,
        reason: String,
    },
    InvalidSyntax {
        format: String,
        line: Option<usize>,
        reason: String,
    },
    InvalidGeometry {
        reason: String,
    },
    InvalidTimeRange {
        start_ms: u64,
        end_ms: u64,
        duration_ms: Option<u64>,
    },
    InvalidOutputName {
        name: String,
        reason: String,
    },
    OutputAlreadyExists {
        path: String,
    },
    IoError {
        reason: String,
    },
}

impl fmt::Display for PreviewFormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidHeader { format, reason } => {
                write!(f, "invalid {format} header: {reason}")
            }
            Self::TruncatedOrCorrupted { format, reason } => {
                write!(f, "truncated or corrupted {format}: {reason}")
            }
            Self::PasswordRequired { format } => {
                write!(f, "{format} document is encrypted and requires a password")
            }
            Self::InvalidPassword { format } => {
                write!(f, "invalid password for encrypted {format} document")
            }
            Self::UnsupportedFormat { format, reason } => {
                write!(f, "unsupported {format} format: {reason}")
            }
            Self::UnsafeContentRejected { format, reason } => {
                write!(f, "unsafe active content rejected in {format}: {reason}")
            }
            Self::InvalidSyntax {
                format,
                line,
                reason,
            } => match line {
                Some(line_no) => write!(f, "invalid {format} syntax at line {line_no}: {reason}"),
                None => write!(f, "invalid {format} syntax: {reason}"),
            },
            Self::InvalidGeometry { reason } => write!(f, "invalid geometry: {reason}"),
            Self::InvalidTimeRange {
                start_ms,
                end_ms,
                duration_ms,
            } => match duration_ms {
                Some(dur) => write!(
                    f,
                    "invalid timecode range {start_ms}ms..{end_ms}ms (duration {dur}ms)"
                ),
                None => write!(f, "invalid timecode range {start_ms}ms..{end_ms}ms"),
            },
            Self::InvalidOutputName { name, reason } => {
                write!(f, "invalid output file name '{name}': {reason}")
            }
            Self::OutputAlreadyExists { path } => {
                write!(f, "refusing to overwrite existing file: {path}")
            }
            Self::IoError { reason } => write!(f, "i/o error: {reason}"),
        }
    }
}

impl std::error::Error for PreviewFormatError {}

#[cfg(all(test, target_os = "macos"))]
mod isolation;

#[cfg(test)]
fn require_isolation() -> std::io::Result<()> {
    if cfg!(target_os = "macos") && std::path::Path::new("/usr/bin/sandbox-exec").is_file() {
        Ok(())
    } else {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

#[cfg(all(test, not(target_os = "macos")))]
#[test]
fn no_unrestricted_fallback() {
    assert_eq!(
        require_isolation().unwrap_err().kind(),
        std::io::ErrorKind::Unsupported
    );
}

pub mod office;
pub mod technical;

#[cfg(target_os = "macos")]
mod process;

#[cfg(all(test, target_os = "macos"))]
#[test]
fn office_worker_entry() {
    if std::env::var_os("FW_OFFICE_CHILD").is_some() {
        office::worker();
    }
}
pub mod word_template;
