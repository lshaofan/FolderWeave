use super::*;
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, Copy)]
struct Atom<'a> {
    kind: u16,
    vi: u16,
    body: &'a [u8],
}
fn atom(v: &[u8], pos: usize) -> Option<Atom<'_>> {
    let n = uint(v, pos + 4)?;
    Some(Atom {
        kind: word(v, pos + 2)?,
        vi: word(v, pos)?,
        body: v.get(pos + 8..pos + 8 + n)?,
    })
}
fn records(mut v: &[u8]) -> Option<Vec<Atom<'_>>> {
    let mut out = vec![];
    while !v.is_empty() {
        if out.len() > 20000 {
            return None;
        }
        let r = atom(v, 0)?;
        v = &v[8 + r.body.len()..];
        out.push(r);
    }
    Some(out)
}
// 按当前修订的 Persist Directory 解引用，避免读到已删除或旧修订的幻灯片。
fn directory(v: &[u8], mut p: usize) -> Option<(usize, BTreeMap<usize, usize>)> {
    let mut offsets = BTreeMap::new();
    let mut doc = None;
    let mut seen = BTreeSet::new();
    while p != 0 {
        if !seen.insert(p) || seen.len() > 128 {
            return None;
        }
        let edit = atom(v, p)?;
        if edit.kind != 4085 {
            return None;
        }
        doc.get_or_insert(uint(edit.body, 16)?);
        let r = atom(v, uint(edit.body, 12)?)?;
        if !matches!(r.kind, 6001 | 6002) {
            return None;
        }
        let mut i = 0;
        while i < r.body.len() {
            let id = uint(r.body, i)?;
            i += 4;
            for j in 0..(id >> 20) {
                if offsets.len() > 32768 {
                    return None;
                }
                offsets
                    .entry((id & 0xfffff) + j)
                    .or_insert(uint(r.body, i)?);
                i += 4;
            }
        }
        p = uint(edit.body, 8)?;
    }
    Some((doc?, offsets))
}
fn text(r: Atom<'_>) -> Option<String> {
    match r.kind {
        4000 => Some(wide(r.body)),
        4008 => Some(r.body.iter().copied().map(char::from).collect()),
        _ => None,
    }
    .map(|s| s.replace(['\r', '\x0b'], "\n"))
}
fn shapes(v: &[u8], page: &mut Page, size: (usize, usize), depth: u8) -> Option<()> {
    if depth >= 16 {
        return None;
    }
    for r in records(v)? {
        if r.kind == 0xf004 {
            let rows = records(r.body)?;
            let mut lines = vec![];
            let mut title = false;
            for box_ in rows.iter().filter(|s| s.kind == 0xf00d) {
                let runs = records(box_.body)?;
                title |= runs
                    .iter()
                    .any(|r| r.kind == 3999 && matches!(uint(r.body, 0), Some(0 | 6)));
                lines.extend(runs.into_iter().filter_map(text));
            }
            let s = lines.join("\n");
            if s.trim().is_empty() {
                continue;
            }
            if !page.text.is_empty() {
                page.text.push('\n');
            }
            page.text.push_str(&s);
            if let Some(anchor) = rows.iter().find(|x| x.kind == 0xf010 && x.body.len() == 8) {
                let get = |i, d| Some((word(anchor.body, i)? as i16).max(0) as usize * 10000 / d);
                // OfficeArtClientAnchor 的短结构：top、left、right、bottom。
                let (y, x, right, bottom) = (
                    get(0, size.1)?,
                    get(2, size.0)?,
                    get(4, size.0)?,
                    get(6, size.1)?,
                );
                if right > x && bottom > y && right <= 10000 && bottom <= 10000 {
                    page.elements.push(Element {
                        kind: "text".into(),
                        x: x as u32,
                        y: y as u32,
                        width: (right - x) as u32,
                        height: (bottom - y) as u32,
                        text: s,
                        font_size: Some(if title { 36 } else { 22 }),
                        bold: Some(title),
                        align: if title { "center" } else { "left" }.into(),
                        ..Default::default()
                    });
                }
            }
        } else if r.vi & 15 == 15 && matches!(r.kind, 1036 | 0xf002 | 0xf003) {
            shapes(r.body, page, size, depth + 1)?;
        }
    }
    Some(())
}
pub(super) fn ppt(data: &[u8], current: &[u8]) -> Option<Document> {
    if uint(current, 12)? != 0xe391c05f {
        return None;
    }
    let (id, map) = directory(data, uint(current, 16)?)?;
    let doc = atom(data, *map.get(&id)?)?;
    if doc.kind != 1000 {
        return None;
    }
    let records_doc = records(doc.body)?;
    let dim = records_doc.iter().find(|x| x.kind == 1001)?.body;
    let size = (uint(dim, 0)?, uint(dim, 4)?);
    if size.0 == 0 || size.1 == 0 {
        return None;
    }
    let list = records_doc
        .iter()
        .find(|r| r.kind == 4080 && r.vi >> 4 == 0)?;
    let mut pages: Vec<Page> = vec![];
    let mut seen = BTreeSet::new();
    for r in records(list.body)? {
        if r.kind == 1011 {
            let off = *map.get(&uint(r.body, 0)?)?;
            if !seen.insert(off) || seen.len() >= 201 {
                return None;
            }
            let slide = atom(data, off)?;
            if slide.kind != 1006 {
                return None;
            }
            let mut page = Page {
                page: pages.len() + 1,
                width: 960,
                height: (960 * size.1 / size.0).clamp(100, 4096) as u32,
                ..Default::default()
            };
            shapes(slide.body, &mut page, size, 0)?;
            pages.push(page);
        } else if let Some(t) = text(r) {
            let page = pages.last_mut()?;
            if !page.text.contains(&t) {
                page.text.push('\n');
                page.text.push_str(&t);
            }
        }
    }
    for page in &mut pages {
        if page
            .elements
            .iter()
            .map(|e| e.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
            != page.text
        {
            page.elements.clear();
        }
    }
    Document::pages(pages)
}
