//! 只检查模板自身的静态内容，检查先于字段合并，不受“包含项目敏感字段”影响。
use super::{package::attribute, Failure};
use quick_xml::{
    events::{BytesStart, Event},
    Reader,
};
use std::{collections::BTreeMap, ops::Range};
use Failure::{Invalid, Unsafe};

pub(super) fn private_part(path: &str) -> bool {
    let lower = path.trim_start_matches('/').to_ascii_lowercase();
    lower.starts_with("docprops/") || lower.starts_with("customxml/")
}

fn remove_link(e: &BytesStart<'_>) -> Result<bool, Failure> {
    match e.local_name().as_ref() {
        "Override" => Ok(private_part(&attribute(e, "PartName")?)),
        "Relationship" => {
            let target = attribute(e, "Target")?;
            let ty = attribute(e, "Type")?;
            let kind = ty.rsplit('/').next().unwrap_or_default();
            if matches!(
                kind,
                "core-properties"
                    | "extended-properties"
                    | "custom-properties"
                    | "thumbnail"
                    | "customXml"
                    | "customXmlProps"
            ) {
                // 非标准的私有部件位置不猜测，也不允许它作为普通附件遗留在输出。
                if !private_part(target.trim_start_matches("../")) {
                    return Err(Unsafe);
                }
                return Ok(true);
            }
            if private_part(target.trim_start_matches("../")) {
                return Err(Unsafe);
            }
            Ok(false)
        }
        _ => Ok(false),
    }
}

pub(super) fn sanitize(
    path: &str,
    xml: &[u8],
    restricted: super::PrivacyFilter,
    proofs: &BTreeMap<usize, Vec<Range<usize>>>,
) -> Result<Vec<u8>, Failure> {
    let lower = path.to_ascii_lowercase();
    if lower.starts_with("word/comments") || lower == "word/people.xml" {
        return Err(Unsafe);
    }
    let links = lower.ends_with(".rels") || lower == "[content_types].xml";
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().expand_empty_elements = true;
    let mut text = String::new();
    let mut attrs = String::new();
    let mut in_text = false;
    let mut approved = Vec::new();
    let mut accounted = 0;
    let mut kept = Vec::new();
    let mut cursor = 0;
    let mut skip = None;
    loop {
        let start = reader.buffer_position() as usize;
        let event = reader.read_event().map_err(|_| Invalid)?;
        let end = reader.buffer_position() as usize;
        if let Some(from) = skip {
            if !matches!(event, Event::End(_)) {
                return Err(Invalid);
            }
            kept.extend_from_slice(&xml[cursor..from]);
            cursor = end;
            skip = None;
            continue;
        }
        match event {
            Event::Start(e) => {
                // 仅渲染器刚刚写出的 w:t 可以授予单个值的豁免，重解析后使用解码的字节偏移。
                if e.name().as_ref() == "w:t" {
                    in_text = true;
                    if let Some(spans) = proofs.get(&end) {
                        accounted += 1;
                        approved.extend(
                            spans
                                .iter()
                                .map(|s| text.len() + s.start..text.len() + s.end),
                        );
                    }
                }
                if links && remove_link(&e)? {
                    skip = Some(start);
                    continue;
                }
                if matches!(
                    e.local_name().as_ref(),
                    "comment"
                        | "comments"
                        | "commentRangeStart"
                        | "commentRangeEnd"
                        | "commentReference"
                        | "delText"
                        | "moveFromRangeStart"
                        | "person"
                        | "binData"
                ) {
                    return Err(Unsafe);
                }
                for a in e.attributes() {
                    let attr = a.map_err(|_| Invalid)?;
                    let key = attr.key.local_name();
                    if matches!(
                        key.as_ref(),
                        "author" | "initials" | "userId" | "providerId"
                    ) {
                        return Err(Unsafe);
                    }
                    if attr.key.as_ref().starts_with("xmlns:")
                        || attr.key.as_ref() == "xmlns"
                        || links && key.as_ref() == "TargetMode"
                    {
                        continue;
                    }
                    let v = quick_xml::escape::unescape(&attr.value).map_err(|_| Invalid)?;
                    attrs.push_str(&v);
                    attrs.push('\n');
                }
            }
            Event::Text(v) => {
                if in_text || !v.as_ref().trim().is_empty() {
                    text.push_str(v.as_ref());
                }
            }
            Event::CData(v) => text.push_str(v.as_ref()),
            Event::GeneralRef(v) => text.push_str(
                &quick_xml::escape::unescape(&format!("&{};", v.as_ref())).map_err(|_| Invalid)?,
            ),
            Event::End(e) if e.name().as_ref() == "w:t" => in_text = false,
            Event::End(e) if matches!(e.local_name().as_ref(), "p" | "tr") => text.push('\n'),
            Event::Comment(_) => {
                kept.extend_from_slice(&xml[cursor..start]);
                cursor = end;
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if accounted != proofs.len() || restricted(&text, &approved) || restricted(&attrs, &[]) {
        return Err(Unsafe);
    }
    kept.extend_from_slice(&xml[cursor..]);
    Ok(kept)
}

// PNG 只接受像素、调色板、物理尺寸及颜色信息。拒绝文本、EXIF、未知块与尾随数据。
fn png(mut b: &[u8]) -> Option<()> {
    b = b.strip_prefix(b"\x89PNG\r\n\x1a\n")?;
    let mut header = false;
    let mut data = false;
    while b.len() >= 12 {
        let len = u32::from_be_bytes(b[..4].try_into().ok()?) as usize;
        let kind = &b[4..8];
        b = b.get(len.checked_add(12)?..)?;
        match kind {
            b"IHDR" if !header && len == 13 => header = true,
            b"IDAT" if header => data = true,
            b"IEND" if len == 0 && data && b.is_empty() => return Some(()),
            b"PLTE" | b"tRNS" | b"sRGB" | b"cHRM" | b"gAMA" | b"pHYs" | b"sBIT" | b"bKGD"
                if header => {}
            _ => return None,
        }
    }
    None
}

// 检查所有扫描段（包括渐进 JPEG），拒绝 EXIF、XMP、IPTC、注释和内嵌缩略图。
fn jpeg(mut b: &[u8]) -> Option<()> {
    b = b.strip_prefix(b"\xff\xd8")?;
    let mut scan = false;
    loop {
        if scan {
            b = b.get(b.iter().position(|c| *c == 0xff)?..)?;
        }
        b = b.strip_prefix(&[0xff])?;
        while b.first() == Some(&0xff) {
            b = &b[1..];
        }
        let (&marker, buf) = b.split_first()?;
        b = buf;
        match marker {
            0x00 | 0xd0..=0xd7 if scan => continue,
            0xd9 if scan && b.is_empty() => return Some(()),
            0xc0..=0xc2 | 0xc4 | 0xda | 0xdb | 0xdd | 0xe0 | 0xee => {}
            _ => return None,
        }
        let size = u16::from_be_bytes(b.get(..2)?.try_into().ok()?) as usize;
        let payload = b.get(2..size)?;
        if marker == 0xe0
            && (payload.len() != 14 || !payload.starts_with(b"JFIF\0") || payload[12..] != [0, 0])
            || marker == 0xee && (payload.len() != 12 || !payload.starts_with(b"Adobe"))
        {
            return None;
        }
        b = b.get(size..)?;
        scan = marker == 0xda;
    }
}
pub(super) fn image(path: &str, b: &[u8]) -> Result<(), Failure> {
    if path.ends_with(".png") {
        png(b)
    } else {
        jpeg(b)
    }
    .ok_or(Unsafe)
}
