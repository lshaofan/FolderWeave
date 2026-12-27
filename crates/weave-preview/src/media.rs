//! D11 图片相册与 EXIF/GPS 隐私保护、D12 本地影音容器头探测与时间码区间校验（Q47、Q142）。
//! 纯离线二进制头解析：默认隐藏 GPS 坐标（`show_gps: false`），绝无联网、人脸识别或在线地理编码。

mod duration;
pub use crate::PreviewFormatError;
pub use duration::checked_duration_ms;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// 相册摘要视图契约版本（对齐 `tests/pro-preview-v1.json#albumSummary`）。
pub const ALBUM_SUMMARY_VERSION: u32 = 1;

/// EXIF GPS 经纬度坐标（仅在 `show_gps: true` 时对外展示）。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GpsCoordinates {
    pub latitude: f64,
    pub longitude: f64,
}

/// 真实二进制解析出的图片元数据。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageMetadata {
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub captured_at: Option<String>,
    pub orientation: Option<u16>,
    pub has_gps: bool,
    pub gps: Option<GpsCoordinates>,
}

/// 相册分组维度：按拍摄日期（年月）或按目录路径分组。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AlbumGroupBy {
    Date,
    Folder,
}

/// 输入相册的原始图片条目。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumItem {
    pub id: String,
    pub file_name: String,
    pub folder: String,
    pub captured_at: Option<String>,
    pub width: u32,
    pub height: u32,
    pub gps: Option<GpsCoordinates>,
}

/// 经过隐私策略过滤后的相册展示条目（`show_gps: false` 时 `gps` 必为 `None`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumDisplayItem {
    pub id: String,
    pub file_name: String,
    pub folder: String,
    pub group_label: String,
    pub captured_at: Option<String>,
    pub width: u32,
    pub height: u32,
    pub has_gps_metadata: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gps: Option<GpsCoordinates>,
}

/// 相册分组计数（严格对齐 `tests/pro-preview-v1.json#albumSummary.groups`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AlbumGroup {
    pub label: String,
    pub count: usize,
}

/// 相册汇总视图（严格对齐 `tests/pro-preview-v1.json#albumSummary`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AlbumSummary {
    pub version: u32,
    pub show_gps: bool,
    pub total_images: usize,
    pub groups: Vec<AlbumGroup>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<AlbumDisplayItem>,
}

/// 影音类型分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MediaKind {
    Audio,
    Video,
}

/// 本地影音容器头探测信息。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaHeaderInfo {
    pub kind: MediaKind,
    pub container: String,
    pub brand: Option<String>,
    pub sample_rate_hz: Option<u32>,
    pub channels: Option<u16>,
    pub bits_per_sample: Option<u16>,
    pub duration_seconds: Option<f64>,
    pub duration_ms: Option<u64>,
}

/// 经过边界校验的时间码区间（毫秒）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TimecodeRange {
    pub start_ms: u64,
    pub end_ms: u64,
}

// ============================================================================
// D11: PNG / JPEG (+ EXIF/GPS) / GIF / WebP 真实二进制头解析
// ============================================================================

/// 离线解析 PNG / JPEG / GIF / WebP 二进制头与 EXIF（拍摄时间、方向、GPS）。
pub fn inspect_image_header(bytes: &[u8]) -> Result<ImageMetadata, PreviewFormatError> {
    if bytes.len() >= 8 && bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return parse_png_header(bytes);
    }
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        return parse_jpeg_header(bytes, false);
    }
    if bytes.len() >= 6 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return parse_gif_header(bytes);
    }
    if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        return parse_webp_header(bytes);
    }
    Err(PreviewFormatError::InvalidHeader {
        format: "image".to_string(),
        reason: "unrecognized image magic bytes (expected PNG/JPEG/GIF/WebP)".to_string(),
    })
}

fn parse_png_header(bytes: &[u8]) -> Result<ImageMetadata, PreviewFormatError> {
    if bytes.len() < 24 {
        return Err(PreviewFormatError::TruncatedOrCorrupted {
            format: "png".to_string(),
            reason: "PNG file shorter than IHDR header".to_string(),
        });
    }
    let chunk_len = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    if chunk_len < 13 || &bytes[12..16] != b"IHDR" {
        return Err(PreviewFormatError::InvalidHeader {
            format: "png".to_string(),
            reason: "missing or invalid PNG IHDR chunk".to_string(),
        });
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if width == 0 || height == 0 {
        return Err(PreviewFormatError::TruncatedOrCorrupted {
            format: "png".to_string(),
            reason: "PNG dimensions must be non-zero".to_string(),
        });
    }
    Ok(ImageMetadata {
        format: "png".to_string(),
        width,
        height,
        captured_at: None,
        orientation: None,
        has_gps: false,
        gps: None,
    })
}

fn parse_gif_header(bytes: &[u8]) -> Result<ImageMetadata, PreviewFormatError> {
    if bytes.len() < 10 {
        return Err(PreviewFormatError::TruncatedOrCorrupted {
            format: "gif".to_string(),
            reason: "GIF logical screen descriptor truncated".to_string(),
        });
    }
    let width = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
    let height = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
    if width == 0 || height == 0 {
        return Err(PreviewFormatError::TruncatedOrCorrupted {
            format: "gif".to_string(),
            reason: "GIF dimensions must be non-zero".to_string(),
        });
    }
    Ok(ImageMetadata {
        format: "gif".to_string(),
        width,
        height,
        captured_at: None,
        orientation: None,
        has_gps: false,
        gps: None,
    })
}

fn parse_webp_header(bytes: &[u8]) -> Result<ImageMetadata, PreviewFormatError> {
    if bytes.len() < 20 {
        return Err(PreviewFormatError::TruncatedOrCorrupted {
            format: "webp".to_string(),
            reason: "WebP header truncated".to_string(),
        });
    }
    let chunk = &bytes[12..16];
    let (width, height) = match chunk {
        b"VP8X" => {
            if bytes.len() < 30 {
                return Err(PreviewFormatError::TruncatedOrCorrupted {
                    format: "webp".to_string(),
                    reason: "VP8X chunk truncated".to_string(),
                });
            }
            let w = 1 + (bytes[24] as u32 | ((bytes[25] as u32) << 8) | ((bytes[26] as u32) << 16));
            let h = 1 + (bytes[27] as u32 | ((bytes[28] as u32) << 8) | ((bytes[29] as u32) << 16));
            (w, h)
        }
        b"VP8L" => {
            if bytes.len() < 25 || bytes[20] != 0x2F {
                return Err(PreviewFormatError::TruncatedOrCorrupted {
                    format: "webp".to_string(),
                    reason: "VP8L signature invalid or truncated".to_string(),
                });
            }
            let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
            let w = (bits & 0x3FFF) + 1;
            let h = ((bits >> 14) & 0x3FFF) + 1;
            (w, h)
        }
        b"VP8 " => {
            if bytes.len() < 30 || bytes[23..26] != [0x9D, 0x01, 0x2A] {
                return Err(PreviewFormatError::TruncatedOrCorrupted {
                    format: "webp".to_string(),
                    reason: "VP8 frame header invalid or truncated".to_string(),
                });
            }
            let w = (u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3FFF) as u32;
            let h = (u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3FFF) as u32;
            (w, h)
        }
        _ => {
            return Err(PreviewFormatError::UnsupportedFormat {
                format: "webp".to_string(),
                reason: "unsupported WebP chunk type".to_string(),
            });
        }
    };
    if width == 0 || height == 0 {
        return Err(PreviewFormatError::TruncatedOrCorrupted {
            format: "webp".to_string(),
            reason: "WebP dimensions must be non-zero".to_string(),
        });
    }
    Ok(ImageMetadata {
        format: "webp".to_string(),
        width,
        height,
        captured_at: None,
        orientation: None,
        has_gps: false,
        gps: None,
    })
}

/// 批量改名只接受 JPEG ExifIFD 的原始拍摄日。不解析 GPS，不回退到 IFD0 修改时间。
pub fn jpeg_original_date(bytes: &[u8]) -> Option<String> {
    if !bytes.starts_with(&[0xff, 0xd8]) || bytes.len() > 512 * 1024 {
        return None;
    }
    let value = parse_jpeg_header(bytes, true).ok()?.captured_at?;
    let b = value.as_bytes();
    if b.len() != 19
        || !b.iter().enumerate().all(|(i, v)| match i {
            4 | 7 | 13 | 16 => *v == b':',
            10 => *v == b' ',
            _ => v.is_ascii_digit(),
        })
    {
        return None;
    }
    let year = value[..4].parse::<u16>().ok()?;
    let month = value[5..7].parse::<u8>().ok()?;
    let day = value[8..10].parse::<u8>().ok()?;
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let end = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    (year > 0
        && (1..=end).contains(&day)
        && &value[11..13] < "24"
        && &value[14..16] < "60"
        && &value[17..19] < "60")
        .then(|| value[..10].replace(':', "-"))
}

fn parse_jpeg_header(
    bytes: &[u8],
    original_only: bool,
) -> Result<ImageMetadata, PreviewFormatError> {
    let mut pos = 2usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut exif = ExifFields::default();

    while pos < bytes.len() {
        while pos < bytes.len() && bytes[pos] != 0xFF {
            pos += 1;
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        let marker = bytes[pos];
        pos += 1;

        // EOI 或 SOS 结束段头扫描
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        // 无长度字段的独立标记（RST0..RST7 / TEM）
        if (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
            continue;
        }
        if pos + 2 > bytes.len() {
            return Err(PreviewFormatError::TruncatedOrCorrupted {
                format: "jpeg".to_string(),
                reason: "truncated JPEG segment length".to_string(),
            });
        }
        let seg_len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > bytes.len() {
            return Err(PreviewFormatError::TruncatedOrCorrupted {
                format: "jpeg".to_string(),
                reason: "invalid or truncated JPEG segment payload".to_string(),
            });
        }
        let payload = &bytes[pos + 2..pos + seg_len];

        // SOF0 / SOF1 / SOF2 / SOF3
        if matches!(marker, 0xC0..=0xC3) {
            if payload.len() < 5 {
                return Err(PreviewFormatError::TruncatedOrCorrupted {
                    format: "jpeg".to_string(),
                    reason: "truncated JPEG SOF segment".to_string(),
                });
            }
            height = u16::from_be_bytes([payload[1], payload[2]]) as u32;
            width = u16::from_be_bytes([payload[3], payload[4]]) as u32;
        } else if marker == 0xE1 && payload.starts_with(b"Exif\0\0") {
            parse_tiff_exif(&payload[6..], &mut exif, original_only);
        }

        pos += seg_len;
    }

    if width == 0 || height == 0 {
        return Err(PreviewFormatError::TruncatedOrCorrupted {
            format: "jpeg".to_string(),
            reason: "JPEG missing valid SOF0/SOF2 dimensions".to_string(),
        });
    }

    Ok(ImageMetadata {
        format: "jpeg".to_string(),
        width,
        height,
        captured_at: exif.captured_at,
        orientation: exif.orientation,
        has_gps: exif.has_gps,
        gps: exif.gps,
    })
}

#[derive(Default)]
struct ExifFields {
    captured_at: Option<String>,
    orientation: Option<u16>,
    has_gps: bool,
    gps: Option<GpsCoordinates>,
}

fn parse_tiff_exif(tiff: &[u8], out: &mut ExifFields, original_only: bool) {
    if tiff.len() < 8 {
        return;
    }
    let little_endian = match &tiff[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return,
    };
    let magic = read_u16(tiff, 2, little_endian);
    if magic != Some(42) {
        return;
    }
    let Some(ifd0_offset) = read_u32(tiff, 4, little_endian).map(|v| v as usize) else {
        return;
    };

    let mut exif_ifd_offset = None;
    let mut gps_ifd_offset = None;
    let mut fallback_datetime = None;

    for entry in parse_ifd_entries(tiff, ifd0_offset, little_endian) {
        if original_only && entry.tag != 0x8769 {
            continue;
        }
        match entry.tag {
            0x0112 => {
                // Orientation
                if let Some(val) = entry.read_u16_value(tiff, little_endian) {
                    out.orientation = Some(val);
                }
            }
            0x0132 => {
                // DateTime
                if let Some(dt) = entry.read_ascii_value(tiff) {
                    fallback_datetime = Some(dt);
                }
            }
            0x8769 => {
                if original_only && (entry.field_type != 4 || entry.count != 1) {
                    continue;
                }
                // ExifIFDPointer
                exif_ifd_offset = entry.read_u32_value(little_endian).map(|v| v as usize);
            }
            0x8825 => {
                // GPSInfoIFDPointer
                gps_ifd_offset = entry.read_u32_value(little_endian).map(|v| v as usize);
                out.has_gps = true;
            }
            _ => {}
        }
    }

    if let Some(offset) = exif_ifd_offset {
        for entry in parse_ifd_entries(tiff, offset, little_endian) {
            if entry.tag == 0x9003 {
                if original_only && entry.count != 20 {
                    continue;
                }
                if let Some(dt) = entry.read_ascii_value(tiff) {
                    out.captured_at = Some(dt);
                }
            }
        }
    }
    if original_only {
        return;
    }
    if out.captured_at.is_none() {
        out.captured_at = fallback_datetime;
    }

    if let Some(offset) = gps_ifd_offset {
        let mut lat_ref = None;
        let mut lon_ref = None;
        let mut lat_dms = None;
        let mut lon_dms = None;

        for entry in parse_ifd_entries(tiff, offset, little_endian) {
            match entry.tag {
                0x0001 => lat_ref = entry.read_ascii_value(tiff),
                0x0002 => lat_dms = entry.read_three_rationals(tiff, little_endian),
                0x0003 => lon_ref = entry.read_ascii_value(tiff),
                0x0004 => lon_dms = entry.read_three_rationals(tiff, little_endian),
                _ => {}
            }
        }

        if let (Some(lat), Some(lon)) = (lat_dms, lon_dms) {
            let mut latitude = lat[0] + lat[1] / 60.0 + lat[2] / 3600.0;
            let mut longitude = lon[0] + lon[1] / 60.0 + lon[2] / 3600.0;
            if lat_ref.as_deref() == Some("S") {
                latitude = -latitude;
            }
            if lon_ref.as_deref() == Some("W") {
                longitude = -longitude;
            }
            out.has_gps = true;
            out.gps = Some(GpsCoordinates {
                latitude,
                longitude,
            });
        }
    }
}

struct IfdEntry {
    tag: u16,
    field_type: u16,
    count: u32,
    value_bytes: [u8; 4],
}

impl IfdEntry {
    fn read_u16_value(&self, tiff: &[u8], le: bool) -> Option<u16> {
        if self.field_type == 3 && self.count >= 1 {
            if le {
                Some(u16::from_le_bytes([
                    self.value_bytes[0],
                    self.value_bytes[1],
                ]))
            } else {
                Some(u16::from_be_bytes([
                    self.value_bytes[0],
                    self.value_bytes[1],
                ]))
            }
        } else {
            let off = self.read_u32_value(le)? as usize;
            read_u16(tiff, off, le)
        }
    }

    fn read_u32_value(&self, le: bool) -> Option<u32> {
        Some(if le {
            u32::from_le_bytes(self.value_bytes)
        } else {
            u32::from_be_bytes(self.value_bytes)
        })
    }

    fn read_ascii_value(&self, tiff: &[u8]) -> Option<String> {
        if self.field_type != 2 || self.count == 0 {
            return None;
        }
        let len = self.count as usize;
        let slice = if len <= 4 {
            &self.value_bytes[..len]
        } else {
            let le_off = u32::from_le_bytes(self.value_bytes) as usize;
            let be_off = u32::from_be_bytes(self.value_bytes) as usize;
            let off = if &tiff[0..2] == b"II" { le_off } else { be_off };
            tiff.get(off..off.checked_add(len)?)?
        };
        let trimmed = slice
            .iter()
            .copied()
            .take_while(|&b| b != 0)
            .collect::<Vec<_>>();
        String::from_utf8(trimmed)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    fn read_three_rationals(&self, tiff: &[u8], le: bool) -> Option<[f64; 3]> {
        if self.field_type != 5 || self.count < 3 {
            return None;
        }
        let offset = self.read_u32_value(le)? as usize;
        let mut vals = [0.0_f64; 3];
        for (idx, slot) in vals.iter_mut().enumerate() {
            let base = offset.checked_add(idx * 8)?;
            let num = read_u32(tiff, base, le)? as f64;
            let den = read_u32(tiff, base + 4, le)? as f64;
            if den == 0.0 {
                return None;
            }
            *slot = num / den;
        }
        Some(vals)
    }
}

fn parse_ifd_entries(tiff: &[u8], offset: usize, le: bool) -> Vec<IfdEntry> {
    let Some(count) = read_u16(tiff, offset, le).map(|v| v as usize) else {
        return Vec::new();
    };
    let mut entries = Vec::with_capacity(count.min(64));
    let mut cursor = offset + 2;
    for _ in 0..count.min(256) {
        if cursor + 12 > tiff.len() {
            break;
        }
        let Some(tag) = read_u16(tiff, cursor, le) else {
            break;
        };
        let Some(field_type) = read_u16(tiff, cursor + 2, le) else {
            break;
        };
        let Some(val_count) = read_u32(tiff, cursor + 4, le) else {
            break;
        };
        let value_bytes = [
            tiff[cursor + 8],
            tiff[cursor + 9],
            tiff[cursor + 10],
            tiff[cursor + 11],
        ];
        entries.push(IfdEntry {
            tag,
            field_type,
            count: val_count,
            value_bytes,
        });
        cursor += 12;
    }
    entries
}

fn read_u16(bytes: &[u8], offset: usize, le: bool) -> Option<u16> {
    let slice = bytes.get(offset..offset + 2)?;
    Some(if le {
        u16::from_le_bytes([slice[0], slice[1]])
    } else {
        u16::from_be_bytes([slice[0], slice[1]])
    })
}

fn read_u32(bytes: &[u8], offset: usize, le: bool) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(if le {
        u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]])
    } else {
        u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]])
    })
}

// ============================================================================
// D11: 本地相册构建与 GPS 默认隐藏（Q142）
// ============================================================================

/// 使用默认隐私设置（`show_gps: false`）构建本地相册分组摘要。
pub fn build_album_default(items: &[AlbumItem], group_by: AlbumGroupBy) -> AlbumSummary {
    build_album(items, group_by, false)
}

/// 按日期（年月）或目录构建本地相册汇总。
/// 当 `show_gps` 为 `false`（默认）时，所有展示条目的 GPS 经纬度坐标均被隐藏（置为 `None`）。
pub fn build_album(items: &[AlbumItem], group_by: AlbumGroupBy, show_gps: bool) -> AlbumSummary {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut display_items = Vec::with_capacity(items.len());

    for item in items {
        let label = match group_by {
            AlbumGroupBy::Date => extract_year_month(item.captured_at.as_deref()),
            AlbumGroupBy::Folder => normalize_folder_label(&item.folder),
        };
        *counts.entry(label.clone()).or_insert(0) += 1;

        let has_gps_metadata = item.gps.is_some();
        display_items.push(AlbumDisplayItem {
            id: item.id.clone(),
            file_name: item.file_name.clone(),
            folder: item.folder.clone(),
            group_label: label,
            captured_at: item.captured_at.clone(),
            width: item.width,
            height: item.height,
            has_gps_metadata,
            gps: if show_gps { item.gps } else { None },
        });
    }

    let mut groups: Vec<AlbumGroup> = counts
        .into_iter()
        .map(|(label, count)| AlbumGroup { label, count })
        .collect();
    if group_by == AlbumGroupBy::Date {
        // 日期分组按最新年月倒序展示，未知日期置底
        groups.sort_by(|a, b| match (a.label.as_str(), b.label.as_str()) {
            ("未知日期", "未知日期") => std::cmp::Ordering::Equal,
            ("未知日期", _) => std::cmp::Ordering::Greater,
            (_, "未知日期") => std::cmp::Ordering::Less,
            (la, lb) => lb.cmp(la),
        });
    }

    AlbumSummary {
        version: ALBUM_SUMMARY_VERSION,
        show_gps,
        total_images: items.len(),
        groups,
        items: display_items,
    }
}

fn extract_year_month(captured_at: Option<&str>) -> String {
    let Some(raw) = captured_at.map(str::trim).filter(|s| s.len() >= 7) else {
        return "未知日期".to_string();
    };
    let bytes = raw.as_bytes();
    if bytes[0..4].iter().all(u8::is_ascii_digit)
        && matches!(bytes[4], b'-' | b':' | b'/')
        && bytes[5..7].iter().all(u8::is_ascii_digit)
    {
        format!("{}-{}", &raw[0..4], &raw[5..7])
    } else {
        "未知日期".to_string()
    }
}

fn normalize_folder_label(folder: &str) -> String {
    let trimmed = folder.trim().trim_matches('/');
    if trimmed.is_empty() {
        "根目录".to_string()
    } else {
        trimmed.to_string()
    }
}

// ============================================================================
// D12: 本地影音容器头探测与时间码区间验证
// ============================================================================

/// 离线探测 WAV / MP4 / MOV / WebM / MKV / MP3 容器头信息。
pub fn inspect_media_header(
    bytes: &[u8],
    ext: &str,
) -> Result<MediaHeaderInfo, PreviewFormatError> {
    let normalized_ext = ext.trim().trim_start_matches('.').to_ascii_lowercase();

    // 1. WAV (RIFF / WAVE)
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        return parse_wav_header(bytes);
    }

    // 2. MP4 / MOV (ISO BMFF ftyp box)
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        return parse_isobmff_header(bytes, &normalized_ext);
    }

    // 3. WebM / MKV (EBML 0x1A 0x45 0xDF 0xA3)
    if bytes.len() >= 4 && bytes[0..4] == [0x1A, 0x45, 0xDF, 0xA3] {
        return parse_ebml_header(bytes, &normalized_ext);
    }

    // 4. MP3 (ID3v2 或 MPEG 音频帧同步字)
    if (bytes.len() >= 10 && &bytes[0..3] == b"ID3") || is_mp3_frame_sync(bytes, 0) {
        return parse_mp3_header(bytes);
    }

    Err(PreviewFormatError::InvalidHeader {
        format: if normalized_ext.is_empty() {
            "media".to_string()
        } else {
            normalized_ext
        },
        reason: "unrecognized audio/video container header".to_string(),
    })
}

fn parse_wav_header(bytes: &[u8]) -> Result<MediaHeaderInfo, PreviewFormatError> {
    let mut pos = 12usize;
    let mut sample_rate = None;
    let mut channels = None;
    let mut bits_per_sample = None;
    let mut byte_rate = None;
    let mut data_size = None;

    while pos + 8 <= bytes.len() {
        let chunk_id = &bytes[pos..pos + 4];
        let chunk_size = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        let payload_start = pos + 8;
        let payload_end = payload_start.saturating_add(chunk_size);

        if chunk_id == b"fmt " {
            if chunk_size < 16 || payload_end > bytes.len() {
                return Err(PreviewFormatError::TruncatedOrCorrupted {
                    format: "wav".to_string(),
                    reason: "WAV fmt chunk truncated".to_string(),
                });
            }
            let fmt = &bytes[payload_start..payload_end];
            channels = Some(u16::from_le_bytes([fmt[2], fmt[3]]));
            sample_rate = Some(u32::from_le_bytes([fmt[4], fmt[5], fmt[6], fmt[7]]));
            byte_rate = Some(u32::from_le_bytes([fmt[8], fmt[9], fmt[10], fmt[11]]));
            bits_per_sample = Some(u16::from_le_bytes([fmt[14], fmt[15]]));
        } else if chunk_id == b"data" {
            data_size = Some(chunk_size as u64);
        }

        // RIFF 子块按偶数字节对齐
        let padded = chunk_size + (chunk_size % 2);
        let Some(next) = payload_start.checked_add(padded) else {
            break;
        };
        if next <= pos {
            break;
        }
        pos = next;
    }

    let Some(sr) = sample_rate.filter(|&v| v > 0) else {
        return Err(PreviewFormatError::TruncatedOrCorrupted {
            format: "wav".to_string(),
            reason: "WAV missing valid fmt sample rate".to_string(),
        });
    };
    let Some(br) = byte_rate.filter(|&v| v > 0) else {
        return Err(PreviewFormatError::TruncatedOrCorrupted {
            format: "wav".to_string(),
            reason: "WAV missing valid fmt byte rate".to_string(),
        });
    };
    let Some(dsize) = data_size else {
        return Err(PreviewFormatError::TruncatedOrCorrupted {
            format: "wav".to_string(),
            reason: "WAV missing data chunk".to_string(),
        });
    };

    let duration_seconds = dsize as f64 / br as f64;
    let duration_ms = (duration_seconds * 1000.0).round() as u64;

    Ok(MediaHeaderInfo {
        kind: MediaKind::Audio,
        container: "wav".to_string(),
        brand: Some("WAVE".to_string()),
        sample_rate_hz: Some(sr),
        channels,
        bits_per_sample,
        duration_seconds: Some(duration_seconds),
        duration_ms: Some(duration_ms),
    })
}

fn parse_isobmff_header(bytes: &[u8], ext: &str) -> Result<MediaHeaderInfo, PreviewFormatError> {
    let box_size = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    if box_size < 12 || box_size > bytes.len() {
        return Err(PreviewFormatError::TruncatedOrCorrupted {
            format: "mp4".to_string(),
            reason: "ISO BMFF ftyp box size invalid or truncated".to_string(),
        });
    }
    let major_brand = String::from_utf8_lossy(&bytes[8..12]).trim().to_string();
    let container = if major_brand.starts_with("qt") || ext == "mov" {
        "mov"
    } else {
        "mp4"
    };

    let duration_seconds = extract_mp4_mvhd_duration(bytes);
    let duration_ms = duration_seconds.map(|s| (s * 1000.0).round() as u64);

    Ok(MediaHeaderInfo {
        kind: MediaKind::Video,
        container: container.to_string(),
        brand: Some(major_brand),
        sample_rate_hz: None,
        channels: None,
        bits_per_sample: None,
        duration_seconds,
        duration_ms,
    })
}

fn extract_mp4_mvhd_duration(bytes: &[u8]) -> Option<f64> {
    let mut pos = 0usize;
    while pos + 8 <= bytes.len() {
        let size = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
            as usize;
        if size < 8 || pos + size > bytes.len() {
            break;
        }
        if &bytes[pos + 4..pos + 8] == b"moov" {
            let moov = &bytes[pos + 8..pos + size];
            let mut inner = 0usize;
            while inner + 8 <= moov.len() {
                let isize = u32::from_be_bytes([
                    moov[inner],
                    moov[inner + 1],
                    moov[inner + 2],
                    moov[inner + 3],
                ]) as usize;
                if isize < 8 || inner + isize > moov.len() {
                    break;
                }
                if &moov[inner + 4..inner + 8] == b"mvhd" {
                    let body = &moov[inner + 8..inner + isize];
                    if body.is_empty() {
                        return None;
                    }
                    let version = body[0];
                    if version == 0 && body.len() >= 20 {
                        let timescale =
                            u32::from_be_bytes([body[12], body[13], body[14], body[15]]);
                        let duration = u32::from_be_bytes([body[16], body[17], body[18], body[19]]);
                        if timescale > 0 {
                            return Some(duration as f64 / timescale as f64);
                        }
                    } else if version == 1 && body.len() >= 32 {
                        let timescale =
                            u32::from_be_bytes([body[20], body[21], body[22], body[23]]);
                        let duration = u64::from_be_bytes([
                            body[24], body[25], body[26], body[27], body[28], body[29], body[30],
                            body[31],
                        ]);
                        if timescale > 0 {
                            return Some(duration as f64 / timescale as f64);
                        }
                    }
                }
                inner += isize;
            }
        }
        pos += size;
    }
    None
}

fn parse_ebml_header(bytes: &[u8], ext: &str) -> Result<MediaHeaderInfo, PreviewFormatError> {
    if bytes.len() < 8 {
        return Err(PreviewFormatError::TruncatedOrCorrupted {
            format: "webm".to_string(),
            reason: "EBML header truncated".to_string(),
        });
    }
    let header_slice = &bytes[..bytes.len().min(128)];
    let brand = if header_slice.windows(4).any(|w| w == b"webm") {
        "webm"
    } else if header_slice.windows(8).any(|w| w == b"matroska") || ext == "mkv" {
        "matroska"
    } else {
        "webm"
    };
    let container = if brand == "matroska" || ext == "mkv" {
        "mkv"
    } else {
        "webm"
    };

    Ok(MediaHeaderInfo {
        kind: MediaKind::Video,
        container: container.to_string(),
        brand: Some(brand.to_string()),
        sample_rate_hz: None,
        channels: None,
        bits_per_sample: None,
        duration_seconds: None,
        duration_ms: None,
    })
}

fn is_mp3_frame_sync(bytes: &[u8], offset: usize) -> bool {
    bytes.len() >= offset + 4
        && bytes[offset] == 0xFF
        && (bytes[offset + 1] & 0xE0) == 0xE0
        && (bytes[offset + 1] & 0x06) != 0x00
}

fn parse_mp3_header(bytes: &[u8]) -> Result<MediaHeaderInfo, PreviewFormatError> {
    let mut frame_offset = 0usize;
    let mut brand = "MPEG".to_string();

    if bytes.len() >= 10 && &bytes[0..3] == b"ID3" {
        brand = format!("ID3v2.{}", bytes[3]);
        // Synchsafe 28-bit tag size
        let tag_size = (((bytes[6] & 0x7F) as usize) << 21)
            | (((bytes[7] & 0x7F) as usize) << 14)
            | (((bytes[8] & 0x7F) as usize) << 7)
            | ((bytes[9] & 0x7F) as usize);
        frame_offset = 10usize.saturating_add(tag_size);
    }

    let sample_rate_hz = if is_mp3_frame_sync(bytes, frame_offset) {
        let version_bits = (bytes[frame_offset + 1] >> 3) & 0x03;
        let sr_idx = ((bytes[frame_offset + 2] >> 2) & 0x03) as usize;
        match (version_bits, sr_idx) {
            (3, 0) => Some(44_100), // MPEG 1
            (3, 1) => Some(48_000),
            (3, 2) => Some(32_000),
            (2, 0) => Some(22_050), // MPEG 2
            (2, 1) => Some(24_000),
            (2, 2) => Some(16_000),
            (0, 0) => Some(11_025), // MPEG 2.5
            (0, 1) => Some(12_000),
            (0, 2) => Some(8_000),
            _ => None,
        }
    } else {
        None
    };

    Ok(MediaHeaderInfo {
        kind: MediaKind::Audio,
        container: "mp3".to_string(),
        brand: Some(brand),
        sample_rate_hz,
        channels: None,
        bits_per_sample: None,
        duration_seconds: None,
        duration_ms: None,
    })
}

/// 校验本地影音标注或片段播放的时间码区间（要求 `start_ms < end_ms` 且不超过总时长）。
pub fn validate_timecode_range(
    start_ms: u64,
    end_ms: u64,
    duration_ms: Option<u64>,
) -> Result<TimecodeRange, PreviewFormatError> {
    if start_ms >= end_ms {
        return Err(PreviewFormatError::InvalidTimeRange {
            start_ms,
            end_ms,
            duration_ms,
        });
    }
    if let Some(dur) = duration_ms {
        if end_ms > dur {
            return Err(PreviewFormatError::InvalidTimeRange {
                start_ms,
                end_ms,
                duration_ms,
            });
        }
    }
    Ok(TimecodeRange { start_ms, end_ms })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn build_png_header(width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        out.extend_from_slice(&13u32.to_be_bytes());
        out.extend_from_slice(b"IHDR");
        out.extend_from_slice(&width.to_be_bytes());
        out.extend_from_slice(&height.to_be_bytes());
        out.extend_from_slice(&[8, 6, 0, 0, 0]); // bit depth, color type, etc.
        out.extend_from_slice(&[0, 0, 0, 0]); // dummy CRC
        out
    }

    #[test]
    fn rename_date_only_uses_valid_original_not_datetime_or_gps() {
        let date = |value: &[u8]| {
            let mut bytes = b"\xff\xd8\xff\xe1\x00HExif\0\0II*\0\x08\0\0\0\x01\0\x69\x87\x04\0\x01\0\0\0\x1a\0\0\0\0\0\0\0\x01\0\x03\x90\x02\0\x14\0\0\0\x2c\0\0\0\0\0\0\0".to_vec();
            bytes.extend_from_slice(value);
            bytes.extend_from_slice(b"\xff\xc0\0\x0b\x08\0\x08\0\x08\x01\x01\x11\0\xff\xd9");
            jpeg_original_date(&bytes)
        };
        assert_eq!(
            date(b"2024:02:29 00:15:59\0").as_deref(),
            Some("2024-02-29")
        );
        assert_eq!(date(b"2025:02:29 00:15:59\0"), None);
        assert_eq!(date(b"2024:04:31 00:15:59\0"), None);
        assert_eq!(date(b"2024:02:29 24:15:59\0"), None);
        assert_eq!(
            jpeg_original_date(&build_jpeg_with_exif_gps(320, 240)),
            None
        );
    }

    fn build_jpeg_with_exif_gps(width: u16, height: u16) -> Vec<u8> {
        // 构造真实小端 TIFF EXIF：IFD0 (Orientation + DateTime + GPSInfoIFDPointer) + GPS IFD
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"II"); // little-endian
        tiff.extend_from_slice(&42u16.to_le_bytes());
        tiff.extend_from_slice(&8u32.to_le_bytes()); // IFD0 offset = 8

        // IFD0 at offset 8: 3 entries => 2 + 3*12 + 4 = 42 bytes => ends at offset 50
        let datetime_offset = 50u32;
        let datetime_bytes = b"2026:12:20 09:30:00\0"; // 20 bytes => ends at 70
        let gps_ifd_offset = 70u32;

        tiff.extend_from_slice(&3u16.to_le_bytes());
        // Entry 1: Orientation (0x0112), SHORT (3), count 1, value 6
        tiff.extend_from_slice(&0x0112u16.to_le_bytes());
        tiff.extend_from_slice(&3u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&[6, 0, 0, 0]);
        // Entry 2: DateTime (0x0132), ASCII (2), count 20, offset 50
        tiff.extend_from_slice(&0x0132u16.to_le_bytes());
        tiff.extend_from_slice(&2u16.to_le_bytes());
        tiff.extend_from_slice(&(datetime_bytes.len() as u32).to_le_bytes());
        tiff.extend_from_slice(&datetime_offset.to_le_bytes());
        // Entry 3: GPSInfoIFDPointer (0x8825), LONG (4), count 1, offset 70
        tiff.extend_from_slice(&0x8825u16.to_le_bytes());
        tiff.extend_from_slice(&4u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&gps_ifd_offset.to_le_bytes());
        // Next IFD = 0
        tiff.extend_from_slice(&0u32.to_le_bytes());
        assert_eq!(tiff.len(), datetime_offset as usize);
        tiff.extend_from_slice(datetime_bytes);
        assert_eq!(tiff.len(), gps_ifd_offset as usize);

        // GPS IFD at offset 70: 4 entries => 2 + 4*12 + 4 = 54 bytes => ends at 124
        let lat_offset = 124u32;
        let lon_offset = 148u32;
        tiff.extend_from_slice(&4u16.to_le_bytes());
        // 0x0001 GPSLatitudeRef = "N\0"
        tiff.extend_from_slice(&0x0001u16.to_le_bytes());
        tiff.extend_from_slice(&2u16.to_le_bytes());
        tiff.extend_from_slice(&2u32.to_le_bytes());
        tiff.extend_from_slice(&[b'N', 0, 0, 0]);
        // 0x0002 GPSLatitude = 31° 13' 48" (31.23)
        tiff.extend_from_slice(&0x0002u16.to_le_bytes());
        tiff.extend_from_slice(&5u16.to_le_bytes());
        tiff.extend_from_slice(&3u32.to_le_bytes());
        tiff.extend_from_slice(&lat_offset.to_le_bytes());
        // 0x0003 GPSLongitudeRef = "E\0"
        tiff.extend_from_slice(&0x0003u16.to_le_bytes());
        tiff.extend_from_slice(&2u16.to_le_bytes());
        tiff.extend_from_slice(&2u32.to_le_bytes());
        tiff.extend_from_slice(&[b'E', 0, 0, 0]);
        // 0x0004 GPSLongitude = 121° 28' 12" (121.47)
        tiff.extend_from_slice(&0x0004u16.to_le_bytes());
        tiff.extend_from_slice(&5u16.to_le_bytes());
        tiff.extend_from_slice(&3u32.to_le_bytes());
        tiff.extend_from_slice(&lon_offset.to_le_bytes());
        tiff.extend_from_slice(&0u32.to_le_bytes());

        assert_eq!(tiff.len(), lat_offset as usize);
        for (n, d) in [(31u32, 1u32), (13, 1), (48, 1)] {
            tiff.extend_from_slice(&n.to_le_bytes());
            tiff.extend_from_slice(&d.to_le_bytes());
        }
        assert_eq!(tiff.len(), lon_offset as usize);
        for (n, d) in [(121u32, 1u32), (28, 1), (12, 1)] {
            tiff.extend_from_slice(&n.to_le_bytes());
            tiff.extend_from_slice(&d.to_le_bytes());
        }

        let mut app1_payload = b"Exif\0\0".to_vec();
        app1_payload.extend_from_slice(&tiff);

        let mut jpeg = vec![0xFF, 0xD8];
        // APP1 segment
        jpeg.extend_from_slice(&[0xFF, 0xE1]);
        jpeg.extend_from_slice(&((app1_payload.len() + 2) as u16).to_be_bytes());
        jpeg.extend_from_slice(&app1_payload);
        // SOF0 segment
        jpeg.extend_from_slice(&[0xFF, 0xC0]);
        jpeg.extend_from_slice(&11u16.to_be_bytes());
        jpeg.push(8); // precision
        jpeg.extend_from_slice(&height.to_be_bytes());
        jpeg.extend_from_slice(&width.to_be_bytes());
        jpeg.extend_from_slice(&[1, 1, 0x11, 0]); // 1 component
                                                  // EOI
        jpeg.extend_from_slice(&[0xFF, 0xD9]);
        jpeg
    }

    fn build_wav(sample_rate: u32, channels: u16, bits: u16, duration_secs: u32) -> Vec<u8> {
        let byte_rate = sample_rate * channels as u32 * (bits as u32 / 8);
        let block_align = channels * (bits / 8);
        let data_bytes = byte_rate * duration_secs;
        let riff_size = 36 + data_bytes;

        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&riff_size.to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&channels.to_le_bytes());
        wav.extend_from_slice(&sample_rate.to_le_bytes());
        wav.extend_from_slice(&byte_rate.to_le_bytes());
        wav.extend_from_slice(&block_align.to_le_bytes());
        wav.extend_from_slice(&bits.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_bytes.to_le_bytes());
        wav
    }

    #[test]
    fn album_summary_aligns_bidirectionally_with_pro_preview_v1_contract() {
        let fixture_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/pro-preview-v1.json");
        let raw = std::fs::read_to_string(&fixture_path).expect("read pro-preview-v1.json");
        let root: serde_json::Value = serde_json::from_str(&raw).expect("parse fixture json");
        let expected = &root["albumSummary"];

        let parsed: AlbumSummary =
            serde_json::from_value(expected.clone()).expect("deserialize AlbumSummary");
        assert_eq!(parsed.version, ALBUM_SUMMARY_VERSION);
        assert!(!parsed.show_gps);
        assert_eq!(parsed.total_images, 2);
        assert_eq!(parsed.groups[0].label, "2026-12");
        assert_eq!(parsed.groups[0].count, 2);

        let reserialized = serde_json::to_value(&parsed).expect("serialize AlbumSummary");
        assert_eq!(&reserialized, expected);
    }

    #[test]
    fn parses_png_jpeg_exif_gps_gif_and_webp_binary_headers() {
        let png = inspect_image_header(&build_png_header(1920, 1080)).expect("parse png");
        assert_eq!(png.format, "png");
        assert_eq!((png.width, png.height), (1920, 1080));
        assert!(!png.has_gps);

        let jpeg = inspect_image_header(&build_jpeg_with_exif_gps(4032, 3024)).expect("parse jpeg");
        assert_eq!(jpeg.format, "jpeg");
        assert_eq!((jpeg.width, jpeg.height), (4032, 3024));
        assert_eq!(jpeg.orientation, Some(6));
        assert_eq!(jpeg.captured_at.as_deref(), Some("2026:12:20 09:30:00"));
        assert!(jpeg.has_gps);
        let gps = jpeg.gps.expect("parsed exif gps");
        assert!((gps.latitude - 31.23).abs() < 1e-4);
        assert!((gps.longitude - 121.47).abs() < 1e-4);

        let mut gif = b"GIF89a".to_vec();
        gif.extend_from_slice(&320u16.to_le_bytes());
        gif.extend_from_slice(&240u16.to_le_bytes());
        let parsed_gif = inspect_image_header(&gif).expect("parse gif");
        assert_eq!(parsed_gif.format, "gif");
        assert_eq!((parsed_gif.width, parsed_gif.height), (320, 240));

        // WebP VP8X: 800x600 => stored as 799, 599
        let mut webp = b"RIFF".to_vec();
        webp.extend_from_slice(&22u32.to_le_bytes());
        webp.extend_from_slice(b"WEBP");
        webp.extend_from_slice(b"VP8X");
        webp.extend_from_slice(&10u32.to_le_bytes());
        webp.extend_from_slice(&[0u8; 4]);
        webp.extend_from_slice(&[799u32 as u8, (799u32 >> 8) as u8, 0]);
        webp.extend_from_slice(&[599u32 as u8, (599u32 >> 8) as u8, 0]);
        let parsed_webp = inspect_image_header(&webp).expect("parse webp");
        assert_eq!(parsed_webp.format, "webp");
        assert_eq!((parsed_webp.width, parsed_webp.height), (800, 600));
    }

    #[test]
    fn album_hides_gps_by_default_and_reveals_only_when_explicitly_enabled() {
        let gps = Some(GpsCoordinates {
            latitude: 31.23,
            longitude: 121.47,
        });
        let items = vec![
            AlbumItem {
                id: "img-1".to_string(),
                file_name: "site-a.jpg".to_string(),
                folder: "现场照片/外立面".to_string(),
                captured_at: Some("2026:12:20 09:30:00".to_string()),
                width: 4032,
                height: 3024,
                gps,
            },
            AlbumItem {
                id: "img-2".to_string(),
                file_name: "site-b.png".to_string(),
                folder: "现场照片/外立面".to_string(),
                captured_at: Some("2026-12-21 15:00:00".to_string()),
                width: 1920,
                height: 1080,
                gps: None,
            },
        ];

        let hidden = build_album_default(&items, AlbumGroupBy::Date);
        assert!(!hidden.show_gps);
        assert_eq!(hidden.total_images, 2);
        assert_eq!(
            hidden.groups,
            vec![AlbumGroup {
                label: "2026-12".to_string(),
                count: 2,
            }]
        );
        assert!(hidden.items[0].has_gps_metadata);
        assert!(hidden.items[0].gps.is_none());
        let serialized_hidden = serde_json::to_string(&hidden).unwrap();
        assert!(!serialized_hidden.contains("31.23"));
        assert!(!serialized_hidden.contains("121.47"));

        let revealed = build_album(&items, AlbumGroupBy::Folder, true);
        assert!(revealed.show_gps);
        assert_eq!(revealed.groups[0].label, "现场照片/外立面");
        assert_eq!(revealed.items[0].gps, gps);
        assert!(revealed.items[1].gps.is_none());
    }

    #[test]
    fn verified_pcm_duration_requires_complete_sample_frames() {
        let mut wav = build_wav(48_000, 2, 16, 1);
        let check = |bytes: &[u8]| checked_duration_ms(&mut std::io::Cursor::new(bytes), || true);
        assert_eq!(check(&wav), None);
        wav.resize(44 + 48_000 * 4, 0);
        assert_eq!(check(&wav), Some(1000));
        wav[28] = 1;
        assert_eq!(check(&wav), None);
    }
    #[test]
    fn probes_wav_mp4_webm_mp3_headers_and_validates_timecodes() {
        let wav = build_wav(48_000, 2, 16, 5);
        let wav_info = inspect_media_header(&wav, "wav").expect("inspect wav");
        assert_eq!(wav_info.kind, MediaKind::Audio);
        assert_eq!(wav_info.container, "wav");
        assert_eq!(wav_info.sample_rate_hz, Some(48_000));
        assert_eq!(wav_info.channels, Some(2));
        assert_eq!(wav_info.bits_per_sample, Some(16));
        assert!((wav_info.duration_seconds.unwrap() - 5.0).abs() < 1e-9);
        assert_eq!(wav_info.duration_ms, Some(5_000));

        // 有效与越界时间码校验
        let range = validate_timecode_range(1_000, 4_500, wav_info.duration_ms).expect("valid tc");
        assert_eq!(
            range,
            TimecodeRange {
                start_ms: 1_000,
                end_ms: 4_500
            }
        );
        assert!(matches!(
            validate_timecode_range(3_000, 3_000, wav_info.duration_ms).unwrap_err(),
            PreviewFormatError::InvalidTimeRange { .. }
        ));
        assert!(matches!(
            validate_timecode_range(1_000, 6_000, wav_info.duration_ms).unwrap_err(),
            PreviewFormatError::InvalidTimeRange { .. }
        ));

        // MP4 ftyp
        let mut mp4 = Vec::new();
        mp4.extend_from_slice(&20u32.to_be_bytes());
        mp4.extend_from_slice(b"ftyp");
        mp4.extend_from_slice(b"isom");
        mp4.extend_from_slice(&512u32.to_be_bytes());
        mp4.extend_from_slice(b"mp41");
        let mp4_info = inspect_media_header(&mp4, "mp4").expect("inspect mp4");
        assert_eq!(mp4_info.container, "mp4");
        assert_eq!(mp4_info.brand.as_deref(), Some("isom"));

        // WebM EBML
        let mut webm = vec![0x1A, 0x45, 0xDF, 0xA3, 0x9F, 0x42, 0x82, 0x84];
        webm.extend_from_slice(b"webm");
        let webm_info = inspect_media_header(&webm, "webm").expect("inspect webm");
        assert_eq!(webm_info.container, "webm");

        // MP3 ID3 + MPEG1 44.1kHz frame
        let mut mp3 = vec![b'I', b'D', b'3', 3, 0, 0, 0, 0, 0, 0];
        mp3.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00]); // MPEG1 Layer3 44100Hz
        let mp3_info = inspect_media_header(&mp3, "mp3").expect("inspect mp3");
        assert_eq!(mp3_info.container, "mp3");
        assert_eq!(mp3_info.sample_rate_hz, Some(44_100));

        // 截断或损坏图片与影音容器返回结构化错误
        assert!(matches!(
            inspect_image_header(b"\x89PNG\r\n\x1a\nshort").unwrap_err(),
            PreviewFormatError::TruncatedOrCorrupted { .. }
        ));
        assert!(matches!(
            inspect_image_header(b"not-an-image").unwrap_err(),
            PreviewFormatError::InvalidHeader { .. }
        ));
        assert!(matches!(
            inspect_media_header(b"RIFF\x00\x00\x00\x00WAVE", "wav").unwrap_err(),
            PreviewFormatError::TruncatedOrCorrupted { .. }
        ));
    }
}
