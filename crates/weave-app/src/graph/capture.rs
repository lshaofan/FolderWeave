//! 图内附件只在 IPC 边界使用 base64。文件和目录必须经已有的授权候选解析。
use super::{Node, NodeKind, Subject};
use crate::project::ProjectError::{self, CanvasLimit, InvalidProject};
use base64::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uuid::Uuid;

const MAX_IMAGE: usize = 6 * 1024 * 1024;
const MAX_TEXT: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CaptureFormat {
    File,
    Folder,
    Text,
    Link,
    Code,
    Rich,
    Png,
    Jpeg,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Capture {
    format: CaptureFormat,
    // 图结构只记录格式。大块内容由项目库按画布和节点身份一一装载。
    #[serde(skip)]
    pub bytes: Arc<[u8]>,
}

#[derive(Debug, Serialize)]
pub struct CaptureView {
    format: CaptureFormat,
    content: String,
}

impl CaptureFormat {
    /// 工作台与独立画布复用同一套主动粘贴格式、尺寸和内容限制。
    pub fn validated_content(self, content: String) -> Option<Arc<[u8]>> {
        let capture = self.node(content, None).ok()?.capture?;
        capture.valid(self.kind()).then_some(capture.bytes)
    }

    fn kind(self) -> NodeKind {
        match self {
            Self::File => NodeKind::FileReference,
            Self::Folder => NodeKind::FolderReference,
            Self::Text | Self::Code | Self::Rich => NodeKind::Text,
            Self::Link => NodeKind::WebLink,
            Self::Png | Self::Jpeg => NodeKind::Image,
        }
    }

    pub(super) fn node(
        self,
        content: String,
        subject: Option<Subject>,
    ) -> Result<Node, ProjectError> {
        let mut node = Node {
            id: Uuid::new_v4().to_string(),
            kind: self.kind(),
            style: None,
            subject,
            label: None,
            capture: None,
        };
        if matches!(self, Self::File | Self::Folder) {
            return Ok(node);
        }
        let (bytes, label) = match self {
            Self::Png | Self::Jpeg => {
                if content.len() > MAX_IMAGE / 3 * 4 {
                    return Err(CanvasLimit);
                }
                let bytes = BASE64_STANDARD
                    .decode(content)
                    .map_err(|_| InvalidProject)?;
                (
                    bytes,
                    if self == Self::Png { "PNG" } else { "JPEG" }.to_owned(),
                )
            }
            _ => {
                if content.len() > MAX_TEXT || (self == Self::Link && content.len() > 4096) {
                    return Err(CanvasLimit);
                }
                let label: String = content
                    .trim()
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(100)
                    .map(|c| if c.is_control() { ' ' } else { c })
                    .collect();
                (content.into_bytes(), label.trim().to_owned())
            }
        };
        node.label = Some(label);
        node.capture = Some(Capture {
            format: self,
            bytes: bytes.into(),
        });
        Ok(node)
    }
}

impl Capture {
    pub(crate) fn view(&self) -> CaptureView {
        let content = match self.format {
            CaptureFormat::Png | CaptureFormat::Jpeg => BASE64_STANDARD.encode(&self.bytes),
            _ => String::from_utf8_lossy(&self.bytes).into_owned(),
        };
        CaptureView {
            format: self.format,
            content,
        }
    }

    pub(super) fn valid(&self, kind: NodeKind) -> bool {
        if self.format.kind() != kind {
            return false;
        }
        match self.format {
            CaptureFormat::File | CaptureFormat::Folder => false,
            CaptureFormat::Png | CaptureFormat::Jpeg => {
                self.bytes.len() <= MAX_IMAGE
                    && dimensions(self.format, &self.bytes).is_some_and(|(w, h)| {
                        (1..=8192).contains(&w) && (1..=8192).contains(&h) && w * h <= 16_777_216
                    })
            }
            _ => {
                let Ok(value) = std::str::from_utf8(&self.bytes) else {
                    return false;
                };
                value.len() <= MAX_TEXT
                    && !value.trim().is_empty()
                    && !value
                        .chars()
                        .any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
                    && (self.format != CaptureFormat::Link
                        || (value.len() <= 4096
                            && !value.chars().any(char::is_whitespace)
                            && url::Url::parse(value).is_ok_and(|url| {
                                matches!(url.scheme(), "https" | "http") && url.has_host()
                            })))
            }
        }
    }
}

// 宿主只校验封装、尺寸与格式，不在写入路径解压图像。预览由 WebView 解码。
fn dimensions(format: CaptureFormat, bytes: &[u8]) -> Option<(u32, u32)> {
    if format == CaptureFormat::Png {
        let rest = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")?;
        let w = u32::from_be_bytes(rest.get(..4)?.try_into().ok()?);
        let h = u32::from_be_bytes(rest.get(4..8)?.try_into().ok()?);
        let mut rest = rest.get(17..)?;
        let mut data = false;
        while !rest.is_empty() {
            let size = u32::from_be_bytes(rest.get(..4)?.try_into().ok()?) as usize;
            let tag = rest.get(4..8)?;
            rest = rest.get(12 + size..)?;
            match tag {
                b"IDAT" if size > 0 => data = true,
                b"IEND" => return (size == 0 && data && rest.is_empty()).then_some((w, h)),
                b"IHDR" | b"acTL" => return None,
                _ => (),
            }
        }
        return None;
    }
    let mut rest = bytes
        .strip_prefix(&[0xff, 0xd8])?
        .strip_suffix(&[0xff, 0xd9])?;
    let mut frame = None;
    while let [0xff, marker, a, b, tail @ ..] = rest {
        let len = usize::from(u16::from_be_bytes([*a, *b])).checked_sub(2)?;
        let segment = tail.get(..len)?;
        rest = tail.get(len..)?;
        match marker {
            0xc0..=0xc2 if frame.is_none() => {
                let &[_, a, b, c, d, _, ..] = segment else {
                    return None;
                };
                frame = Some((
                    u16::from_be_bytes([c, d]).into(),
                    u16::from_be_bytes([a, b]).into(),
                ));
            }
            0xda if !segment.is_empty() && !rest.is_empty() => return frame,
            0xc4 | 0xdb | 0xdd | 0xe0..=0xef | 0xfe => (),
            _ => return None,
        }
    }
    None
}
