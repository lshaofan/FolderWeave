//! 只提取 XML 中能还原的文字和属性，恢复实体后按文档顺序合并跨样式段落。
//! 不接受外部实体声明，也不向文件系统或网络解析引用。
use quick_xml::{escape::unescape, events::Event, Reader};

pub fn xml_export_text(xml: &str) -> Option<(String, String)> {
    if xml.len() > 16 * 1024 * 1024 {
        return None;
    }
    let mut reader = Reader::from_str(xml);
    reader.config_mut().expand_empty_elements = true;
    let mut text = String::new();
    let mut attrs = String::new();
    let (mut depth, mut roots) = (0usize, 0usize);
    for _ in 0..500_000 {
        match reader.read_event().ok()? {
            Event::Start(e) => {
                if depth == 0 {
                    roots += 1
                }
                depth += 1;
                if depth > 128 {
                    return None;
                }
                for (i, attr) in e.attributes().enumerate() {
                    if i >= 256 {
                        return None;
                    }
                    let a = attr.ok()?;
                    let value = unescape(&a.value).ok()?;
                    attrs.push_str(&value);
                    attrs.push('\n');
                }
            }
            Event::End(_) => depth = depth.checked_sub(1)?,
            Event::Text(v) => text.push_str(v.as_ref()),
            Event::GeneralRef(v) => text.push_str(&unescape(&format!("&{};", v.as_ref())).ok()?),
            Event::DocType(_) | Event::CData(_) | Event::Comment(_) => return None,
            Event::Eof => return (depth == 0 && roots == 1).then_some((text, attrs)),
            _ => (),
        }
    }
    None
}
