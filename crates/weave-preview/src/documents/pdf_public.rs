//! 外发时只检查静态字符串。预览可以跳过未知流，此处必须拒绝，包括字体重映射。
use super::{
    contains_pdf_name, find_pdf_keyword, parse_pdf_hex_string, parse_pdf_literal_string,
    parse_pdf_objects,
};

fn collect(bytes: &[u8], out: &mut String) -> Option<()> {
    let mut i = 0;
    while i < bytes.len() {
        let (value, next) = match bytes[i] {
            b'(' => parse_pdf_literal_string(bytes, i)?,
            b'<' if bytes.get(i + 1) == Some(&b'<') => {
                i += 2;
                continue;
            }
            b'<' => parse_pdf_hex_string(bytes, i)?,
            _ => {
                i += 1;
                continue;
            }
        };
        if out.len() + value.len() > 8 * 1024 * 1024 {
            return None;
        }
        out.push_str(&value);
        i = next;
    }
    Some(())
}

/// 解析所有直接对象中的文字及属性（包含十六进制字符串和转义形式）。
/// 无法确认文字编码、流过滤器或总量时，不提供可对外发送的文字投影。
pub fn pdf_export_text(
    data: &[u8],
    inflate: impl Fn(&[u8], usize) -> Option<Vec<u8>>,
) -> Option<String> {
    if data.len() > 4 * 1024 * 1024 || contains_pdf_name(data, b"/Encrypt") {
        return None;
    }
    let objects = parse_pdf_objects(data).ok()?;
    let mut out = String::new();
    let mut remaining = 8 * 1024 * 1024usize;
    if objects.len() > 8192 {
        return None;
    }
    if objects.is_empty() {
        if find_pdf_keyword(data, b"stream").is_some() {
            return None;
        }
        collect(data, &mut out)?;
    }
    for obj in objects {
        let dict = &obj.dict_bytes;
        if [
            b"/Type0".as_slice(),
            b"/ToUnicode",
            b"/Differences",
            b"/ObjStm",
            b"/DecodeParms",
        ]
        .iter()
        .any(|key| contains_pdf_name(dict, key))
        {
            return None;
        }
        collect(dict, &mut out)?;
        if let Some(bytes) = obj.stream_bytes {
            let decoded;
            let raw = if contains_pdf_name(dict, b"/Filter") {
                let filter = dict
                    .split(|b| {
                        b.is_ascii_whitespace()
                            || *b == b'['
                            || *b == b']'
                            || *b == b'/'
                            || *b == b'>'
                    })
                    .filter(|v| !v.is_empty())
                    .skip_while(|v| *v != b"Filter")
                    .nth(1)?;
                if !matches!(filter, b"FlateDecode" | b"Fl") {
                    return None;
                }
                decoded = inflate(&bytes, remaining)?;
                &decoded
            } else {
                &bytes
            };
            remaining = remaining.checked_sub(raw.len())?;
            if contains_pdf_name(dict, b"/Image") || contains_pdf_name(dict, b"/XRef") {
                return None;
            }
            collect(raw, &mut out)?;
            if contains_pdf_name(dict, b"/Metadata") {
                out.push_str(std::str::from_utf8(raw).ok()?);
            }
        }
    }
    Some(out)
}
