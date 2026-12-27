//! 一段只扫描一次。按原文字符位置分配修改，格式节点和未绑定的文本保持原字节。
use super::{Failure, Field, Request, SIZE};
use quick_xml::{events::Event, Reader};
use std::{collections::BTreeMap, ops::Range};

fn automatic(key: &str) -> &str {
    match key {
        "项目名称" | "project.name" | "name" => "name",
        "编号" | "项目编号" | "project.code" | "code" => "code",
        "对接部门" | "project.department" | "department" => "department",
        "项目地点" | "地点" | "project.location" | "location" => "location",
        "开始日期" | "project.startDate" | "startDate" => "startDate",
        "截止日期" | "结束日期" | "project.dueDate" | "dueDate" => "dueDate",
        "进度" | "项目进度" | "project.progress" | "progress" => "progress",
        "项目类型" | "project.projectType" | "projectType" => "projectType",
        "备注" | "项目备注" | "project.notes" | "notes" => "notes",
        _ => "",
    }
}
#[derive(Default)]
pub(super) struct Report {
    pub fields: BTreeMap<String, Field>,
    total: usize,
    expanded: usize,
}
impl Report {
    fn fill<'a>(&mut self, q: &'a Request, key: &str) -> Result<Option<(&'a str, bool)>, Failure> {
        self.total += 1;
        if self.total > 4096
            || self.fields.len() >= 256 && !self.fields.contains_key(key)
            || key.chars().count() > 128
        {
            return Err(Failure::Limit);
        }
        if key.is_empty() || key.chars().any(char::is_control) {
            return Err(Failure::Invalid);
        }
        let name = q
            .mappings
            .get(key)
            .map_or_else(|| automatic(key), String::as_str);
        let binding = if name.is_empty() {
            None
        } else {
            Some(q.fields.get(name).ok_or(Failure::Mapping)?)
        };
        let sensitive = binding.is_some_and(|b| b.sensitive);
        let value = binding
            .and_then(|b| b.value.as_deref())
            .filter(|v| !v.is_empty());
        let status = match (binding, value, sensitive) {
            (None, ..) => "unknown",
            (_, Some(_), _) => "filled",
            (_, _, true) => "sensitive",
            _ => "missing",
        };
        let field = self.fields.entry(key.into()).or_insert_with(|| Field {
            key: key.into(),
            field: binding.map(|_| name.into()),
            value: value.map(Into::into),
            status: status.into(),
            sensitive,
            count: 0,
        });
        field.count += 1;
        if let Some(v) = value {
            if v.chars().any(|c| {
                c.is_control() && !matches!(c, '\t' | '\r' | '\n')
                    || matches!(c, '\u{fffe}' | '\u{ffff}')
            }) {
                return Err(Failure::Mapping);
            }
            self.expanded += v.len();
            if self.expanded > SIZE / 2 {
                return Err(Failure::Limit);
            }
        }
        Ok(value.map(|value| (value, sensitive)))
    }
}
#[derive(Default)]
struct Segment {
    line: String,
    // 纯文本偏移与对应 t 元素的内部 XML 字节区间。
    runs: Vec<(Range<usize>, Range<usize>)>,
}
struct Change {
    original: Range<usize>,
    escaped: String,
    confirmed: Vec<Range<usize>>,
}
impl Segment {
    fn flush(
        &mut self,
        q: &Request,
        report: &mut Report,
        changes: &mut Vec<Change>,
    ) -> Result<(), Failure> {
        let mut tokens = Vec::new();
        let mut offset = 0;
        while let Some(start) = self.line[offset..].find("{{") {
            let open = start + offset;
            let Some(close) = self.line[open + 2..].find("}}").map(|i| i + open + 2) else {
                break;
            };
            let key = self.line[open + 2..close].trim();
            if !key.contains(['{', '}']) {
                if let Some(value) = report.fill(q, key)? {
                    tokens.push((open..close + 2, value));
                }
            }
            offset = close + 2;
        }
        let mut index = 0;
        for (range, xml) in self.runs.drain(..) {
            let mut pos = range.start;
            let mut text = String::new();
            let mut confirmed = Vec::new();
            while let Some((hit, (value, sensitive))) = tokens.get(index) {
                if hit.start >= range.end {
                    break;
                }
                if hit.start >= pos {
                    text.push_str(&self.line[pos..hit.start]);
                    if *sensitive {
                        confirmed.push(text.len()..text.len() + value.len());
                    }
                    text.push_str(value);
                }
                pos = hit.end.min(range.end);
                if hit.end > range.end {
                    break;
                }
                index += 1;
            }
            if pos != range.start {
                text.push_str(&self.line[pos..range.end]);
                changes.push(Change {
                    original: xml,
                    escaped: quick_xml::escape::escape(&text).into_owned(),
                    confirmed,
                });
            }
        }
        self.line.clear();
        Ok(())
    }
}
pub(super) fn replace(
    source: &[u8],
    q: &Request,
    report: &mut Report,
    path: &str,
    restricted: super::PrivacyFilter,
) -> Result<Vec<u8>, Failure> {
    let mut reader = Reader::from_reader(source);
    reader.config_mut().expand_empty_elements = true;
    let mut t = None;
    let mut part = Segment::default();
    let mut changes = vec![];
    let mut paragraphs = 0usize;
    loop {
        let at = reader.buffer_position() as usize;
        match reader.read_event().map_err(|_| Failure::Invalid)? {
            Event::Start(e) if e.name().as_ref() == "w:t" && paragraphs > 0 => {
                if t.is_some() {
                    return Err(Failure::Invalid);
                }
                t = Some((reader.buffer_position() as usize, part.line.len()));
            }
            Event::Text(v) if t.is_some() => part.line.push_str(v.as_ref()),
            Event::CData(v) if t.is_some() => part.line.push_str(v.as_ref()),
            Event::GeneralRef(v) if t.is_some() => part.line.push_str(
                &quick_xml::escape::unescape(&format!("&{};", v.as_ref()))
                    .map_err(|_| Failure::Invalid)?,
            ),
            Event::End(e) if e.name().as_ref() == "w:t" && paragraphs > 0 => {
                let (from, char_start) = t.take().ok_or(Failure::Invalid)?;
                if char_start < part.line.len() {
                    part.runs.push((char_start..part.line.len(), from..at));
                }
            }
            Event::Start(e) | Event::Empty(e) => {
                if t.is_some() {
                    return Err(Failure::Invalid);
                }
                match e.name().as_ref() {
                    "w:p" => {
                        part.flush(q, report, &mut changes)?;
                        paragraphs += 1;
                    }
                    "w:tab" | "w:br" | "w:cr" | "w:drawing" | "w:hyperlink" | "w:sym" => {
                        part.flush(q, report, &mut changes)?
                    }
                    _ => {}
                }
            }
            Event::End(e) if e.name().as_ref() == "w:p" => {
                part.flush(q, report, &mut changes)?;
                paragraphs = paragraphs.checked_sub(1).ok_or(Failure::Invalid)?;
            }
            Event::Eof => break,
            _ => {}
        }
    }
    let mut output = Vec::new();
    let mut cursor = 0;
    let mut proofs = BTreeMap::new();
    for Change {
        original: range,
        escaped: value,
        confirmed,
    } in changes
    {
        if output.len() + range.start - cursor + value.len() > SIZE {
            return Err(Failure::Limit);
        }
        output.extend(&source[cursor..range.start]);
        if !confirmed.is_empty() {
            proofs.insert(output.len(), confirmed);
        }
        output.extend(value.as_bytes());
        cursor = range.end;
    }
    if output.len() + source.len() - cursor > SIZE {
        return Err(Failure::Limit);
    }
    output.extend(&source[cursor..]);
    super::privacy::sanitize(path, &output, restricted, &proofs)
}
