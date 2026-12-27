//! 图纸及分层图片只读投影。外部输入不在桌面主进程解析。
use crate::cad::CadDocument;
use serde::{Deserialize, Serialize};
use std::io;
#[cfg(any(target_os = "macos", test))]
mod psd;
#[derive(Debug, Serialize, Deserialize)]
pub enum Preview {
    Drawing(CadDocument),
    Composite {
        width: u32,
        height: u32,
        data_url: String,
    },
}

#[cfg(any(target_os = "macos", test))]
pub(crate) fn parse(ext: &str, bytes: &[u8]) -> io::Result<Preview> {
    use io::ErrorKind;
    if ext == "psd" {
        return psd::decode(bytes);
    }
    if ext != "dxf" {
        return Err(ErrorKind::Unsupported.into());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| ErrorKind::InvalidData)?;
    if text.bytes().filter(|&c| c == b'\n').count() > 600_000 {
        return Err(ErrorKind::OutOfMemory.into());
    }
    let mut cad =
        crate::cad::parse_dxf(text.trim_start_matches('\u{feff}')).map_err(|e| match e {
            crate::PreviewFormatError::UnsupportedFormat { .. } => ErrorKind::InvalidInput,
            _ => ErrorKind::InvalidData,
        })?;
    if cad.entities.is_empty() {
        return Err(ErrorKind::InvalidData.into());
    }
    let line_count: usize = cad
        .entities
        .iter()
        .filter_map(|e| match e {
            crate::cad::CadEntity::Text { content, .. } => Some(content.split('\n').count()),
            _ => None,
        })
        .sum();
    if line_count > 50_000
        || cad.entities.len() > 50000
        || cad.layers.len() > 1024
        || cad.layers.iter().any(|l| l.name.len() > 512)
    {
        return Err(ErrorKind::OutOfMemory.into());
    }
    if !cad
        .entities
        .iter()
        .any(|e| e.space() == crate::cad::CadSpace::Model)
    {
        cad.set_space(crate::cad::CadSpace::Layout);
    }
    Ok(Preview::Drawing(cad))
}
#[cfg(target_os = "macos")]
pub fn isolated(
    ext: &str,
    bytes: &[u8],
    active: impl Fn() -> bool,
    test: bool,
) -> io::Result<Preview> {
    let mut result = crate::office::sandbox::exchange(ext, bytes, active, test)?;
    if let Preview::Drawing(document) = &mut result {
        document.format = ext.into();
    }
    Ok(result)
}
#[cfg(not(target_os = "macos"))]
pub fn isolated(
    _ext: &str,
    _bytes: &[u8],
    _active: impl Fn() -> bool,
    _test: bool,
) -> io::Result<Preview> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests;
