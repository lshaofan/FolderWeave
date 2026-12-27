//! 只接受有界的静态 Word 包；关系只在包内解析，从不请求外部资源。
use super::{privacy, text, Failure, Rendered, Request, SIZE};
use base64::{engine::general_purpose::STANDARD, Engine};
use quick_xml::{events::Event, Reader};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Cursor, Read, Write},
};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};
use Failure::{Invalid, Limit, Unsafe};

const WORD_NAMESPACE: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const DOC_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PACKAGE_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const MAIN_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
const MAIN: &str = "word/document.xml";
#[derive(Default)]
struct Manifest {
    document: bool,
    types: bool,
    root: bool,
    linked: BTreeMap<String, (String, String)>,
    used: BTreeSet<(String, String)>,
    requires_even: bool,
    even: Option<bool>,
}
pub(super) fn attribute(
    e: &quick_xml::events::BytesStart<'_>,
    name: &str,
) -> Result<String, Failure> {
    let mut result = None;
    for a in e.attributes() {
        let attr = a.map_err(|_| Invalid)?;
        if attr.key.as_ref() == name {
            result = Some(
                quick_xml::escape::unescape(&attr.value)
                    .map_err(|_| Invalid)?
                    .into_owned(),
            );
        }
    }
    Ok(result.unwrap_or_default())
}
fn check_attributes(e: &quick_xml::events::BytesStart<'_>) -> Result<(), Failure> {
    for (i, item) in e.attributes().enumerate() {
        if i >= 128 {
            return Err(Limit);
        }
        let a = item.map_err(|_| Invalid)?;
        let value = quick_xml::escape::unescape(&a.value).map_err(|_| Invalid)?;
        if a.key.as_ref() == "xmlns:w" && value != WORD_NAMESPACE
            || a.key.as_ref() == "xmlns:r" && value != DOC_REL
        {
            return Err(Invalid);
        }
        if matches!(
            e.local_name().as_ref(),
            "titlePg" | "evenAndOddHeaders" | "vanish"
        ) && a.key.local_name().as_ref() == "val"
            && a.key.as_ref() != "w:val"
        {
            return Err(Unsafe);
        }
        // 旧版 VML 和内联链接也可以绕开 .rels 直接指向文件或远端。
        if matches!(
            a.key.local_name().as_ref(),
            "src" | "href" | "link" | "dynsrc" | "lowsrc"
        ) && !value.starts_with('#')
            && !value.is_empty()
        {
            return Err(Unsafe);
        }
    }
    Ok(())
}
impl Manifest {
    fn check(&mut self, path: &str, bytes: &[u8]) -> Result<(), Failure> {
        let mut reader = Reader::from_reader(bytes);
        reader.config_mut().expand_empty_elements = true;
        let mut depth = 0usize;
        let mut roots = 0;
        let mut count = 0;
        let mut body_seen = false;
        let mut in_body = false;
        let mut section = None;
        let mut first = false;
        let mut title = None;
        let mut references = BTreeSet::new();
        let mut settings = false;
        let mut rel_depth = None;
        loop {
            match reader.read_event().map_err(|_| Invalid)? {
                Event::Start(e) => {
                    depth += 1;
                    count += 1;
                    if depth > 96 || count > 160000 {
                        return Err(Limit);
                    }
                    check_attributes(&e)?;
                    if path == MAIN && rel_depth.is_none() && attribute(&e, "xmlns:r")? == DOC_REL {
                        rel_depth = Some(depth);
                    }
                    if depth == 1 {
                        roots += 1;
                        let name = e.name();
                        settings = path == "word/settings.xml"
                            && name.as_ref() == "w:settings"
                            && attribute(&e, "xmlns:w")? == WORD_NAMESPACE;
                        let expected = if path == MAIN {
                            Some("w:document")
                        } else if path.starts_with("word/header") {
                            Some("w:hdr")
                        } else if path.starts_with("word/footer") {
                            Some("w:ftr")
                        } else {
                            None
                        };
                        if let Some(root) = expected {
                            if name.as_ref() != root || attribute(&e, "xmlns:w")? != WORD_NAMESPACE
                            {
                                return Err(Invalid);
                            }
                        }
                        if path == "[Content_Types].xml" && e.local_name().as_ref() != "Types"
                            || path.ends_with(".rels")
                                && (name.as_ref() != "Relationships"
                                    || attribute(&e, "xmlns")? != PACKAGE_REL)
                        {
                            return Err(Invalid);
                        }
                    }
                    if path == MAIN {
                        match e.name().as_ref() {
                            "w:body" if depth == 2 && !body_seen => {
                                body_seen = true;
                                in_body = true;
                                self.document = true;
                            }
                            "w:body" => return Err(Invalid),
                            "w:p" | "w:t" if !in_body => return Err(Invalid),
                            _ => {}
                        }
                    }
                    let local = e.local_name();
                    let tag = local.as_ref();
                    if matches!(
                        tag,
                        "object"
                            | "OLEObject"
                            | "altChunk"
                            | "control"
                            | "attachedTemplate"
                            | "dataBinding"
                            | "fldSimple"
                            | "instrText"
                            | "fldChar"
                            | "delInstrText"
                            | "del"
                            | "moveFrom"
                            | "webHidden"
                            | "specVanish"
                            | "subDoc"
                            | "mailMerge"
                            | "externalData"
                            | "customUI"
                            | "customXml"
                            | "AlternateContent"
                            | "sectPrChange"
                            | "pPrChange"
                            | "rPrChange"
                    ) {
                        return Err(Unsafe);
                    }
                    if tag == "vanish"
                        && !matches!(attribute(&e, "w:val")?.as_str(), "0" | "false" | "off")
                    {
                        return Err(Unsafe);
                    }
                    if path == "[Content_Types].xml" {
                        let mime = attribute(&e, "ContentType")?.to_ascii_lowercase();
                        if [
                            "macroenabled",
                            "vbaproject",
                            "activex",
                            "oleobject",
                            "vba",
                            "ms-word.template",
                        ]
                        .iter()
                        .any(|word| mime.contains(word))
                        {
                            return Err(Unsafe);
                        }
                        if attribute(&e, "PartName")? == "/word/document.xml" {
                            if self.types || mime != MAIN_TYPE {
                                return Err(Invalid);
                            }
                            self.types = true;
                        }
                    }
                    if tag == "Relationship" {
                        if depth != 2
                            || e.name().as_ref() != "Relationship"
                            || !path.ends_with(".rels")
                        {
                            return Err(Invalid);
                        }
                        let kind = attribute(&e, "Type")?;
                        let target = attribute(&e, "Target")?;
                        if !matches!(attribute(&e, "TargetMode")?.as_str(), "" | "Internal")
                            || target.is_empty()
                            || target.contains([':', '\\', '%', '?', '#'])
                            || target.starts_with("//")
                            || [
                                "vbaproject",
                                "activex",
                                "oleobject",
                                "attachedtemplate",
                                "afchunk",
                                "externallink",
                            ]
                            .iter()
                            .any(|key| kind.to_ascii_lowercase().contains(key))
                        {
                            return Err(Unsafe);
                        }
                        let (base, rel_type) = kind.rsplit_once('/').ok_or(Invalid)?;
                        if matches!(
                            rel_type,
                            "header" | "footer" | "settings" | "officeDocument"
                        ) && base != DOC_REL
                        {
                            return Err(Unsafe);
                        }
                        if path == "_rels/.rels" && rel_type == "officeDocument" {
                            if self.root || target.trim_start_matches('/') != MAIN {
                                return Err(Invalid);
                            }
                            self.root = true;
                        }
                        if path == "word/_rels/document.xml.rels" {
                            let id = attribute(&e, "Id")?;
                            let kind = rel_type.to_owned();
                            if id.is_empty() || self.linked.insert(id, (kind, target)).is_some() {
                                return Err(Invalid);
                            }
                        }
                    }
                    if settings
                        && depth == 2
                        && e.name().as_ref() == "w:evenAndOddHeaders"
                        && self.even.replace(on(&e)?).is_some()
                    {
                        return Err(Invalid);
                    }
                    if path == MAIN && e.name().as_ref() == "w:sectPr" {
                        if !in_body || section.replace(depth).is_some() {
                            return Err(Invalid);
                        }
                        first = false;
                        title = None;
                        references.clear();
                    }
                    if path == MAIN
                        && e.name().as_ref() == "w:titlePg"
                        && (section != Some(depth - 1) || title.replace(on(&e)?).is_some())
                    {
                        return Err(Invalid);
                    }
                    if path == MAIN && matches!(tag, "headerReference" | "footerReference") {
                        if rel_depth.is_none()
                            || section != Some(depth - 1)
                            || !matches!(
                                e.name().as_ref(),
                                "w:headerReference" | "w:footerReference"
                            )
                        {
                            return Err(Invalid);
                        }
                        let mode = attribute(&e, "w:type")?;
                        if !references.insert((tag.to_owned(), mode.clone())) {
                            return Err(Invalid);
                        }
                        match mode.as_str() {
                            "first" => first = true,
                            "even" => self.requires_even = true,
                            "default" => {}
                            _ => return Err(Invalid),
                        }

                        self.used.insert((
                            attribute(&e, "r:id")?,
                            tag.trim_end_matches("Reference").to_owned(),
                        ));
                    }
                }
                Event::End(e) => {
                    if rel_depth == Some(depth) {
                        rel_depth = None;
                    }
                    if section == Some(depth) {
                        if first && title != Some(true) {
                            return Err(Unsafe);
                        }
                        section = None;
                    }
                    if e.name().as_ref() == "w:body" {
                        in_body = false;
                    }
                    depth = depth.checked_sub(1).ok_or(Invalid)?;
                }
                Event::Text(v) if depth == 0 && !v.as_ref().trim().is_empty() => {
                    return Err(Invalid)
                }
                Event::GeneralRef(v) => {
                    quick_xml::escape::unescape(&format!("&{};", v.as_ref()))
                        .map_err(|_| Invalid)?;
                }
                Event::DocType(_) | Event::PI(_) => return Err(Unsafe),
                Event::Eof => break,
                _ => {}
            }
        }
        if depth != 0 || roots != 1 {
            return Err(Invalid);
        }
        Ok(())
    }
    fn parts(self) -> Result<BTreeSet<String>, Failure> {
        if !self.types || !self.document || !self.root {
            return Err(Invalid);
        }
        if self.requires_even {
            let mut settings = self.linked.values().filter(|(ty, _)| ty == "settings");
            if self.even != Some(true)
                || !settings.next().is_some_and(|(_, v)| {
                    matches!(v.as_str(), "settings.xml" | "/word/settings.xml")
                })
                || settings.next().is_some()
            {
                return Err(Unsafe);
            }
        }
        let mut out = BTreeSet::from([MAIN.into()]);
        for (id, kind) in self.used {
            let (ty, target) = self.linked.get(&id).ok_or(Invalid)?;
            let name = target.strip_prefix("/word/").unwrap_or(target);
            if ty != &kind
                || name.contains('/')
                || !name.starts_with(&kind)
                || !name.ends_with(".xml")
            {
                return Err(Invalid);
            }
            out.insert(format!("word/{name}"));
        }
        Ok(out)
    }
}

fn on(e: &quick_xml::events::BytesStart<'_>) -> Result<bool, Failure> {
    match attribute(e, "w:val")?.as_str() {
        "" | "true" | "1" | "on" => Ok(true),
        "false" | "0" | "off" => Ok(false),
        _ => Err(Invalid),
    }
}

pub(super) fn generate(
    input: Request,
    restricted: super::PrivacyFilter,
) -> Result<Rendered, Failure> {
    if input.template_base64.len() > SIZE.div_ceil(3) * 4 {
        return Err(Limit);
    }
    let bytes = STANDARD
        .decode(&input.template_base64)
        .map_err(|_| Invalid)?;
    if bytes.len() > SIZE {
        return Err(Limit);
    }
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| Invalid)?;
    if archive.offset() != 0 {
        return Err(Unsafe);
    }
    if archive.len() > 1024 {
        return Err(Limit);
    }
    let mut seen = BTreeSet::new();
    let mut package = BTreeMap::new();
    let mut manifest = Manifest::default();
    let mut remaining = 32 * 1024 * 1024usize;
    for i in 0..archive.len() {
        let file = archive.by_index(i).map_err(|_| Invalid)?;
        let name = file.name().to_owned();
        let lower = name.to_ascii_lowercase();
        if name.len() > 512
            || name.contains(['\\', ':', '%'])
            || name.chars().any(char::is_control)
            || file.is_symlink()
            || name
                .trim_end_matches('/')
                .split('/')
                .any(|p| matches!(p, "" | ".." | "."))
            || !seen.insert(lower.clone())
        {
            return Err(Unsafe);
        }
        if file.is_dir() {
            continue;
        }
        let xml = lower.ends_with(".xml") || lower.ends_with(".rels");
        if (!xml && ![".png", ".jpg", ".jpeg"].iter().any(|e| lower.ends_with(e)))
            || [
                "vbaproject",
                "activex/",
                "embeddings/",
                "_xmlsignatures/",
                "customui/",
            ]
            .iter()
            .any(|p| lower.contains(p))
        {
            return Err(Unsafe);
        }
        let expected = file.size();
        if expected > remaining.min(SIZE) as u64 {
            return Err(Limit);
        }
        let mut data = Vec::new();
        file.take(expected + 1)
            .read_to_end(&mut data)
            .map_err(|_| Invalid)?;
        if data.len() as u64 != expected {
            return Err(Invalid);
        }
        remaining -= data.len();
        if xml {
            manifest.check(&name, &data)?;
        }
        if privacy::private_part(&name) {
            continue;
        }
        if restricted(&name, &[]) {
            return Err(Unsafe);
        }
        if xml {
            data = privacy::sanitize(&name, &data, restricted, &BTreeMap::new())?;
        } else {
            privacy::image(&lower, &data)?;
        }
        package.insert(name, data);
    }
    let parts = manifest.parts()?;
    let mut report = text::Report::default();
    for part in parts {
        let data = package.get_mut(&part).ok_or(Invalid)?;
        *data = text::replace(data, &input, &mut report, &part, restricted)?;
    }
    if input
        .mappings
        .keys()
        .any(|k| !report.fields.contains_key(k))
    {
        return Err(Failure::Mapping);
    }
    let mut output = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in package {
        output
            .start_file(
                name,
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
            )
            .map_err(|_| Invalid)?;
        output.write_all(&data).map_err(|_| Invalid)?;
    }
    let bytes = output.finish().map_err(|_| Invalid)?.into_inner();
    if bytes.len() > SIZE {
        return Err(Limit);
    }
    Ok(Rendered {
        fields: report.fields.into_values().collect(),
        output: STANDARD.encode(bytes),
    })
}
