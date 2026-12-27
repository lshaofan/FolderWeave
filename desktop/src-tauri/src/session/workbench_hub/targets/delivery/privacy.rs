//! 明确识别的隐私整件排除，不能了解的残留仍交给风险确认，不清洗原件。
use weave_app::{
    archive::{inspect_zip_members, ArchiveLimits},
    diagnostics::restricted_export_text,
};

fn restricted_text(text: &str) -> bool {
    if restricted_export_text(text) {
        return true;
    }
    if text.contains('<') && text.contains('>') {
        // 文字可能被 Office 拆到数个排版标签内。
        let mut inside = false;
        let plain: String = text
            .chars()
            .filter(|c| match c {
                '<' => {
                    inside = true;
                    false
                }
                '>' => {
                    inside = false;
                    false
                }
                _ => !inside,
            })
            .collect();
        return restricted_export_text(&plain);
    }
    false
}

pub(super) fn permitted(name: &str, data: &[u8], budget: &mut ArchiveLimits, depth: usize) -> bool {
    if depth > 0
        && (restricted_export_text(name)
            || name
                .split('/')
                .any(|n| super::source::sensitive(n) || (n.starts_with('.') && n != ".rels")))
    {
        return false;
    }
    if data.starts_with(b"PK\x03\x04") || data.starts_with(b"PK\x05\x06") {
        if depth >= 4 {
            return false;
        }
        // 压缩包注释及额外字段也可能携带隐私。
        if data
            .chunks(65536)
            .any(|b| restricted_export_text(&String::from_utf8_lossy(b)))
        {
            return false;
        }
        return inspect_zip_members(data, budget, |child, payload, remaining| {
            permitted(child, payload, remaining, depth + 1)
        })
        .unwrap_or(false);
    }
    if weave_preview::media::inspect_image_header(data).is_ok_and(|x| x.has_gps) {
        return false;
    }
    if let Ok(text) = std::str::from_utf8(data) {
        if restricted_text(text) {
            return false;
        }
        if !text.contains('\0') {
            return true;
        }
    }
    // 二进制格式的可辨别元数据按重叠窗口检查，避免对超大文件生成整份有损字符串。
    let little = data.starts_with(&[0xff, 0xfe]);
    let big = data.starts_with(&[0xfe, 0xff]);
    for start in (0..data.len()).step_by(64 * 1024) {
        let part = &data[start.saturating_sub(1024)..data.len().min(start + 64 * 1024)];
        if restricted_export_text(&String::from_utf8_lossy(part)) {
            return false;
        }
        if big || little || part.starts_with(b"<\0") || part.starts_with(b"\0<") {
            let u: Vec<_> = part
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| {
                    if big || part.starts_with(b"\0<") {
                        u16::from_be_bytes([pair[0], pair[1]])
                    } else {
                        u16::from_le_bytes([pair[0], pair[1]])
                    }
                })
                .collect();
            if restricted_text(&String::from_utf16_lossy(&u)) {
                return false;
            }
        }
    }
    true
}
