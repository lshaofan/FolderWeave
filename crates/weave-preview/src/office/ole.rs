//! Word 97、BIFF8 和 PowerPoint 的复合文件。按记录表读取，不能扫描可打印字符串，
//! 否则已删除的段落、隐藏工作表或演讲者备注也会混入当前预览。
use super::*;
use std::io::{Cursor, Read};
mod sheets;
mod slides;

fn word(v: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(v.get(i..i + 2)?.try_into().ok()?))
}
fn uint(v: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(v.get(i..i + 4)?.try_into().ok()?) as usize)
}
fn wide(v: &[u8]) -> String {
    char::decode_utf16(v.as_chunks::<2>().0.iter().copied().map(u16::from_le_bytes))
        .map(|x| x.unwrap_or('�'))
        .collect()
}
fn stream(cf: &mut cfb::CompoundFile<Cursor<&[u8]>>, name: &str) -> Option<Vec<u8>> {
    let f = cf.open_stream(name).ok()?;
    if f.len() > 20 * 1024 * 1024 {
        return None;
    }
    let mut v = vec![];
    f.take(20 * 1024 * 1024).read_to_end(&mut v).ok()?;
    Some(v)
}
pub(super) fn parse(ext: &str, bytes: &[u8]) -> Option<Document> {
    let mut cf = cfb::CompoundFile::open(Cursor::new(bytes)).ok()?;
    match ext {
        "doc" | "dot" | "wps" | "wpt" => {
            let data = stream(&mut cf, "WordDocument")?;
            let flags = word(&data, 10)?;
            if word(&data, 0)? != 0xa5ec || flags & 0x8100 != 0 {
                return None;
            }
            let table = stream(
                &mut cf,
                if flags & 0x200 != 0 {
                    "1Table"
                } else {
                    "0Table"
                },
            )?;
            doc(&data, &table)
        }
        "ppt" | "pps" | "pot" | "dps" | "dpt" => slides::ppt(
            &stream(&mut cf, "PowerPoint Document")?,
            &stream(&mut cf, "Current User")?,
        ),
        "xls" | "xlt" | "et" | "ett" => sheets::xls(&stream(&mut cf, "Workbook")?),
        _ => None,
    }
}

// FIB 的 ccpText 排除页眉、批注、脚注等子文档；CLX 仅指向当前修订使用的片段。
fn doc(data: &[u8], table: &[u8]) -> Option<Document> {
    let n = uint(data, 76)?;
    if n > 2_000_000 {
        return None;
    }
    let at = uint(data, 418)?;
    let mut clx = table.get(at..at + uint(data, 422)?)?;
    while clx.first() == Some(&1) {
        clx = clx.get(3 + word(clx, 1)? as usize..)?;
    }
    if clx.first() != Some(&2) {
        return None;
    }
    let len = uint(clx, 1)?;
    let count = len.checked_sub(4)? / 12;
    if count > 65536 || len != 12 * count + 4 {
        return None;
    }
    let pieces = clx.get(5..5 + len)?;
    let props = paragraphs(data, table)?;
    let mut runs = std::collections::BTreeMap::new();
    let layout = section(data, table).unwrap_or_default();
    let mut text = String::new();
    let mut field = vec![];
    if uint(pieces, 0)? != 0 || uint(pieces, 4 * count)? < n {
        return None;
    }
    for i in 0..count {
        let start = uint(pieces, 4 * i)?;
        if start >= n {
            break;
        }
        let size = uint(pieces, 4 * (i + 1))?.min(n).checked_sub(start)?;
        let fc = uint(pieces, (count + 1) * 4 + 8 * i + 2)?;
        let compressed = fc & 0x4000_0000 != 0;
        let offset = (fc & 0x3fff_ffff) / if compressed { 2 } else { 1 };
        let src = data.get(offset..offset + size * if compressed { 1 } else { 2 })?;
        let line = if compressed {
            src.iter().copied().map(char::from).collect()
        } else {
            wide(src)
        };
        let mut pos = offset;
        for ch in line.chars() {
            if let Some(style) = props.get(&pos) {
                if style.before && !text.is_empty() && !text.ends_with('\x0c') {
                    text.push('\x0c');
                }
                runs.insert(text.len(), *style);
            }
            pos += if compressed { 1 } else { ch.len_utf16() * 2 };
            match ch {
                '\x13' => field.push(false),
                '\x14' => *field.last_mut()? = true,
                '\x15' => {
                    field.pop()?;
                }
                _ if field.len() > 64 => return None,
                _ if field.contains(&false) => {}
                '\r' | '\x0b' => text.push('\n'),
                '\x0c' | '\x07' | '\t' => text.push(ch),
                _ if !ch.is_control() => text.push(ch),
                _ => {}
            }
        }
    }
    let mut pages = vec![];
    let mut base = 0;
    for body in text
        .trim_end_matches(['\n', '\x0c'])
        .split('\x0c')
        .take(201)
    {
        let mut page = Page {
            page: pages.len() + 1,
            text: body.replace('\x07', "\t").trim().into(),
            width: layout.w.round() as u32,
            height: layout.h.round() as u32,
            ..Default::default()
        };
        let mut y = layout.top;
        let mut offset = base;
        for line in body.split('\n') {
            let style = runs.get(&offset).copied().unwrap_or_default();
            let size = if style.heading { 24. } else { 16. };
            let h = ((line.chars().count() as f64 * size / layout.width())
                .ceil()
                .max(1.))
                * size
                * 1.5;
            if !line.trim().is_empty() && !line.contains('\x07') {
                if let Some(mut e) = super::xml::positioned(
                    "text",
                    [layout.left, y, layout.width(), h],
                    [layout.w, layout.h],
                ) {
                    e.text = line.into();
                    e.font_size = Some(size as u32);
                    e.bold = Some(style.heading);
                    e.align = style.align.into();
                    page.elements.push(e);
                }
            }
            y += h + style.after;
            offset += line.len() + 1;
        }
        if y > layout.h || body.contains('\x07') || runs.is_empty() {
            page.elements.clear();
        }
        base += body.len() + 1;
        pages.push(page);
    }
    if pages.len() > 200 {
        return None;
    }
    Document::pages(pages)
}

struct Layout {
    w: f64,
    h: f64,
    left: f64,
    right: f64,
    top: f64,
}
impl Layout {
    fn width(&self) -> f64 {
        self.w - self.left - self.right
    }
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            w: 794.,
            h: 1123.,
            left: 96.,
            right: 96.,
            top: 96.,
        }
    }
}
fn operand_size(code: u16, first: u8) -> usize {
    match code >> 13 {
        0 | 1 => 1,
        2 | 4 | 5 => 2,
        3 => 4,
        6 => 1 + usize::from(first),
        _ => 3,
    }
}
// 单节文档按 PlcfSed 中的 SEPX 恢复纸张与页边距。不能把多节边界猜成分页符。
fn section(data: &[u8], table: &[u8]) -> Option<Layout> {
    if uint(data, 206)? != 20 {
        return None;
    }
    let start = uint(table, uint(data, 202)? + 10)?;
    let mut bytes = data.get(start + 2..start + 2 + usize::from(word(data, start)?))?;
    let mut layout = Layout::default();
    while bytes.len() >= 3 {
        let code = word(bytes, 0)?;
        let len = operand_size(code, bytes[2]);
        if len == 2 {
            let value = f64::from(word(bytes, 2)?) / 15.;
            match code {
                0xb01f => layout.w = value,
                0xb020 => layout.h = value,
                0xb021 => layout.left = value,
                0xb022 => layout.right = value,
                0x9023 => layout.top = value,
                _ => {}
            }
        }
        bytes = bytes.get(2 + len..)?;
    }
    (layout.width() > 64. && layout.h - layout.top > 64.).then_some(layout)
}
#[derive(Clone, Copy, Default)]
struct Paragraph {
    before: bool,
    heading: bool,
    after: f64,
    align: &'static str,
}
// PAPX FKP 以流偏移记录段落属性，只有与当前 CLX 片段相交的属性参与布局。
fn paragraphs(data: &[u8], table: &[u8]) -> Option<std::collections::BTreeMap<usize, Paragraph>> {
    let mut pages = std::collections::BTreeMap::new();
    let off = uint(data, 258)?;
    let len = uint(data, 262)?;
    if len == 0 {
        return Some(pages);
    }
    let plc = table.get(off..off + len)?;
    let n = len.checked_sub(4)? / 8;
    if n > 32768 || n * 8 + 4 != len {
        return None;
    }
    for i in 0..n {
        let pos = uint(plc, 4 * (n + 1 + i))? * 512;
        let page = data.get(pos..pos + 512)?;
        let count = page[511] as usize;
        for j in 0..count {
            let start = usize::from(*page.get((count + 1) * 4 + j * 13)?) * 2;
            if start == 0 {
                continue;
            }
            let len = page[start] as usize;
            let (p, bytes) = if len == 0 {
                (start + 2, page[start + 1] as usize * 2)
            } else {
                (start + 1, 2 * len - 1)
            };
            let mut style = Paragraph {
                heading: matches!(word(page, p)?, 1..=9),
                align: "left",
                ..Default::default()
            };
            let mut props = page.get(p + 2..p + bytes)?;
            while props.len() >= 3 {
                let code = word(props, 0)?;
                match code {
                    0x2407 => style.before = props[2] == 1,
                    0x2403 | 0x2461 => {
                        style.align = match props[2] {
                            1 => "center",
                            2 => "right",
                            _ => "left",
                        }
                    }
                    0xa414 => style.after = f64::from(word(props, 2)?) / 15.,
                    _ => {}
                }
                let size = operand_size(code, props[2]);
                let Some(rest) = props.get(size + 2..) else {
                    break;
                };
                props = rest;
            }
            if pages.len() > 100_000 {
                return None;
            }
            pages.insert(uint(page, 4 * j)?, style);
        }
    }
    Some(pages)
}
