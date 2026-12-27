use unicode_normalization::UnicodeNormalization;

const DATA: &[u8] = include_bytes!("../../../data/unihan-pinyin-16.0.0.bin");
const PAGE_SIZE: usize = 256;
const HEADER_BYTES: usize = 4;
const PAGE_COUNT: usize = word(0);
const PAGES_START: usize = HEADER_BYTES + PAGE_COUNT * 2;
const POOL_START: usize = PAGES_START + word(2) * PAGE_SIZE * 2;

#[inline]
const fn word(byte_offset: usize) -> usize {
    u16::from_le_bytes([DATA[byte_offset], DATA[byte_offset + 1]]) as usize
}

pub(super) fn pattern(text: &str) -> Option<String> {
    let normalized: String = text
        .nfc()
        .map(|ch| match ch {
            'ü' => Some('v'),
            'a'..='z' => Some(ch),
            _ => None,
        })
        .collect::<Option<_>>()?;
    (2..=63).contains(&normalized.len()).then_some(normalized)
}

#[inline]
pub(super) fn readings(ch: char) -> Option<impl Iterator<Item = &'static [u8]> + Clone> {
    // 两级直接索引跳过空页。页号和读音偏移量均保留 0 表示无读音。
    let codepoint = ch as usize;
    let page = codepoint / PAGE_SIZE;
    if page >= PAGE_COUNT {
        return None;
    }
    let page_id = word(HEADER_BYTES + page * 2);
    if page_id == 0 {
        return None;
    }
    let slot = (page_id - 1) * PAGE_SIZE + codepoint % PAGE_SIZE;
    let offset = word(PAGES_START + slot * 2);
    if offset == 0 {
        return None;
    }
    let start = POOL_START + offset + 1;
    let size = DATA[start - 1] as usize;
    Some(DATA[start..start + size].split(|&byte| byte == b' '))
}
