//! XML 只在有界归档内解析。禁止 DTD，关系仅可指向同一归档的静态部件。
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use quick_xml::{events::Event, Reader};
use std::{
    collections::BTreeMap,
    io::{Cursor, Read},
};

mod ofd;
mod sheets;
mod slides;
mod word;

#[derive(Default)]
struct Node {
    name: String,
    attrs: BTreeMap<String, String>,
    value: String,
    children: Vec<Node>,
}

impl Node {
    fn attr(&self, key: &str) -> &str {
        self.attrs.get(key).map(String::as_str).unwrap_or_default()
    }
    fn num(&self, k: &str) -> Option<f64> {
        self.attr(k).parse().ok().filter(|n: &f64| n.is_finite())
    }
    fn child(&self, k: &str) -> Option<&Self> {
        self.children.iter().find(|n| n.name == k)
    }
    fn first(&self, k: &str) -> Option<&Self> {
        if self.name == k {
            Some(self)
        } else {
            self.children.iter().find_map(|c| c.first(k))
        }
    }
    fn all<'a>(&'a self, name: &str) -> Vec<&'a Self> {
        fn collect<'a>(n: &'a Node, key: &str, v: &mut Vec<&'a Node>) {
            if n.name == key {
                v.push(n)
            } else {
                for c in &n.children {
                    collect(c, key, v);
                }
            }
        }
        let mut out = vec![];
        collect(self, name, &mut out);
        out
    }
    fn joined(&self, name: &str) -> String {
        self.all(name)
            .into_iter()
            .map(|n| n.value.as_str())
            .collect()
    }
    fn color(&self) -> String {
        self.first("srgbClr")
            .map(|n| n.attr("val"))
            .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(|s| format!("#{}", s.to_ascii_uppercase()))
            .unwrap_or_default()
    }
    fn table(&self) -> Vec<Vec<String>> {
        self.all("tr")
            .into_iter()
            .take(100)
            .map(|row| {
                row.all("tc")
                    .into_iter()
                    .take(32)
                    .map(|cell| cell.joined("t"))
                    .collect()
            })
            .collect()
    }
}
fn tree(data: &[u8]) -> Option<Node> {
    let mut reader = Reader::from_reader(data);
    reader.config_mut().expand_empty_elements = true;
    let mut stack = vec![Node::default()];
    let mut count = 0;
    loop {
        match reader.read_event().ok()? {
            Event::Start(e) => {
                count += 1;
                if count > 100000 || stack.len() > 64 {
                    return None;
                }
                let mut n = Node {
                    name: e.local_name().as_ref().into(),
                    ..Default::default()
                };
                for a in e.attributes() {
                    let a = a.ok()?;
                    if n.attrs.len() >= 128 {
                        return None;
                    }
                    let k = a.key.as_ref();
                    let k = if k.starts_with("r:") {
                        k
                    } else {
                        k.rsplit(':').next()?
                    };
                    n.attrs.insert(
                        k.into(),
                        quick_xml::escape::unescape(&a.value).ok()?.into_owned(),
                    );
                }
                stack.push(n);
            }
            Event::Text(e) => stack.last_mut()?.value.push_str(e.as_ref()),
            Event::CData(e) => stack.last_mut()?.value.push_str(e.as_ref()),
            Event::GeneralRef(e) => {
                let raw = format!("&{};", e.as_ref());
                stack
                    .last_mut()?
                    .value
                    .push_str(&quick_xml::escape::unescape(&raw).ok()?);
            }
            Event::DocType(_) => return None,
            Event::End(_) => {
                let n = stack.pop()?;
                stack.last_mut()?.children.push(n);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if stack.len() != 1 || stack[0].children.len() != 1 {
        return None;
    }
    stack.pop()?.children.pop()
}

fn internal(part: &str, target: &str) -> Option<String> {
    if target.is_empty() || target.contains([':', '\\', '?', '#', '\0']) || target.contains("//") {
        return None;
    }
    let mut path = vec![];
    if let Some((base, _)) = part.rsplit_once('/').filter(|_| !target.starts_with('/')) {
        path.extend(base.split('/'));
    }
    for piece in target.trim_start_matches('/').split('/') {
        match piece {
            ".." => {
                path.pop()?;
            }
            "" | "." => {}
            _ => path.push(piece),
        }
    }
    Some(path.join("/"))
}

type Links = BTreeMap<String, String>;
struct Package<'a> {
    zip: zip::ZipArchive<Cursor<&'a [u8]>>,
    left: usize,
    image_bytes: usize,
}
impl Package<'_> {
    fn read(&mut self, name: &str, limit: usize) -> Option<Vec<u8>> {
        let entry = self.zip.by_name(name).ok()?;
        let len = usize::try_from(entry.size()).ok()?;
        if len > limit {
            return None;
        }
        self.left = self.left.checked_sub(len)?;
        let mut out = Vec::with_capacity(len);
        entry.take(len as u64 + 1).read_to_end(&mut out).ok()?;
        (out.len() == len).then_some(out)
    }
    fn node(&mut self, name: &str) -> Option<Node> {
        tree(&self.read(name, 8 * 1024 * 1024)?)
    }
    fn links(&mut self, name: &str) -> Option<Links> {
        let (dir, file) = name.rsplit_once('/')?;
        let path = format!("{dir}/_rels/{file}.rels");
        let mut map = Links::new();
        if self.zip.index_for_name(&path).is_none() {
            return Some(map);
        }
        for rel in self.node(&path)?.all("Relationship") {
            if !matches!(rel.attr("TargetMode"), "" | "Internal") {
                continue;
            }
            if internal(name, rel.attr("Target"))
                .and_then(|path| map.insert(rel.attr("Id").into(), path))
                .is_some()
            {
                return None;
            }
        }
        Some(map)
    }
    fn picture(&mut self, name: &str) -> Option<String> {
        let bytes = self.read(name, (3 * 1024 * 1024).min(self.image_bytes))?;
        let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            "png"
        } else if bytes.starts_with(&[255, 216, 255]) {
            "jpeg"
        } else {
            return None;
        };
        let meta = crate::media::inspect_image_header(&bytes).ok()?;
        if u64::from(meta.width) * u64::from(meta.height) > 16_000_000 {
            return None;
        }
        self.image_bytes -= bytes.len();
        Some(format!(
            "data:image/{mime};base64,{}",
            STANDARD.encode(bytes)
        ))
    }
}
pub(super) fn positioned(
    kind: &str,
    [x, y, w, h]: [f64; 4],
    [width, height]: [f64; 2],
) -> Option<Element> {
    if !(width > 0.
        && height > 0.
        && w > 0.
        && h > 0.
        && x < width
        && y < height
        && x + w > 0.
        && y + h > 0.)
    {
        return None;
    }
    let norm = |x: f64, scale: f64| (x / scale * 10000.).round().clamp(0., 10000.) as u32;
    let (x0, y0) = (norm(x, width), norm(y, height));
    let (x1, y1) = (norm(x + w, width), norm(y + h, height));
    (x1 > x0 && y1 > y0).then(|| Element {
        kind: kind.into(),
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
        ..Default::default()
    })
}

pub(super) fn parse(ext: &str, bytes: &[u8]) -> Option<Document> {
    let zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    if zip.len() > 4096 {
        return None;
    }
    let mut p = Package {
        zip,
        left: 32 * 1024 * 1024,
        image_bytes: 8 * 1024 * 1024,
    };
    match ext {
        "docx" | "docm" | "dotx" | "wps" | "wpt" => word::parse(&mut p),
        "pptx" | "pptm" | "ppsx" | "dps" | "dpt" => slides::parse(&mut p),
        "xlsx" | "xlsm" | "xltx" | "et" | "ett" => sheets::parse(&mut p),
        "ofd" => ofd::parse(&mut p),
        _ => None,
    }
}
