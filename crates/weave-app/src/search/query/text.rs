use super::fuzzy;
use super::{check, AtomicBool, CatalogError};
use pinyin::ToPinyinMulti;

pub(super) struct Term {
    text: String,
    simplified: String,
    pinyin: bool,
    fuzzy: Option<fuzzy::Pattern>,
}

impl Term {
    pub(super) fn new(text: String, quoted: bool) -> Self {
        let pinyin = !quoted
            && (2..=63).contains(&text.len())
            && text.bytes().all(|byte| byte.is_ascii_lowercase());
        let simplified = fast2s::convert(&text);
        let fuzzy = if quoted {
            None
        } else {
            fuzzy::Pattern::new(&simplified)
        };
        Self {
            text,
            simplified,
            pinyin,
            fuzzy,
        }
    }

    pub(super) fn literal(&self, source: &str, value: &str) -> Option<(u32, [usize; 2])> {
        let folded = value.to_lowercase();
        folded.find(&self.text).map(|offset| {
            let exact = folded == self.text
                || (source == "name"
                    && folded
                        .rsplit_once('.')
                        .is_some_and(|(stem, _)| stem == self.text));
            (
                if exact { 0 } else { 8 },
                original_range(value, offset, self.text.len()),
            )
        })
    }

    pub(super) fn fuzzy(
        &self,
        value: &str,
        cancelled: &AtomicBool,
    ) -> Result<Option<(u32, [usize; 2])>, CatalogError> {
        let Some(pattern) = &self.fuzzy else {
            return Ok(None);
        };
        Ok(pattern
            .find(&fast2s::convert(value), cancelled)?
            .map(|range| (40, range)))
    }

    pub(super) fn translated(
        &self,
        value: &str,
        cutoff: u32,
        cancelled: &AtomicBool,
    ) -> Result<Option<(u32, [usize; 2])>, CatalogError> {
        if value.is_ascii() {
            return Ok(None);
        }
        let simplified = fast2s::convert(value).to_lowercase();
        check(cancelled)?;
        if let Some(offset) = simplified.find(&self.simplified) {
            // 简繁表保留字符数。小写可能扩展字符，需进一步映射到原文。
            let start = simplified[..offset].chars().count();
            let end = start + self.simplified.chars().count();
            return Ok(Some((16, scalar_range(value, start, end))));
        }
        if self.pinyin {
            for (rank, initials) in [(24, false), (32, true)] {
                if rank >= cutoff {
                    break;
                }
                if let Some(range) = pinyin(value, &self.text, initials, cancelled)? {
                    return Ok(Some((rank, range)));
                }
            }
        }
        Ok(None)
    }
}

fn original_range(value: &str, offset: usize, len: usize) -> [usize; 2] {
    if value.is_ascii() {
        return [offset, offset + len];
    }
    let mut bytes = 0;
    let mut start = None;
    for (index, ch) in value.chars().enumerate() {
        bytes += ch.to_lowercase().map(char::len_utf8).sum::<usize>();
        if bytes > offset && start.is_none() {
            start = Some(index);
        }
        if bytes >= offset + len {
            return [start.unwrap_or(index), index + 1];
        }
    }
    [0, 0]
}

fn scalar_range(value: &str, start: usize, end: usize) -> [usize; 2] {
    let mut folded = 0;
    let mut first = None;
    for (index, ch) in value.chars().enumerate() {
        folded += ch.to_lowercase().count();
        if folded > start && first.is_none() {
            first = Some(index);
        }
        if folded >= end {
            return [first.unwrap_or(index), index + 1];
        }
    }
    [0, 0]
}

fn pinyin(
    value: &str,
    pattern: &str,
    initials: bool,
    cancelled: &AtomicBool,
) -> Result<Option<[usize; 2]>, CatalogError> {
    // 每个状态表示查询中已成功匹配的字节数，合并到达同一位置的读音。
    // 两个固定数组记录命中起点，不生成多音字的全排列。
    let mut previous_starts = [0; 64];
    let mut next_starts = [0; 64];
    let mut active = 0u64;
    for (index, ch) in value.chars().enumerate() {
        if index % 1024 == 0 {
            check(cancelled)?;
        }
        let Some(readings) = ch.to_pinyin_multi() else {
            active = 0;
            continue;
        };
        let mut states = active | 1;
        previous_starts[0] = index;
        active = 0;
        while states != 0 {
            let offset = states.trailing_zeros() as usize;
            states &= states - 1;
            for pronunciation in readings {
                let syllable = pronunciation.plain();
                let variant = if initials { &syllable[..1] } else { syllable };
                if !pattern[offset..].starts_with(variant) {
                    continue;
                }
                let end = offset + variant.len();
                if end == pattern.len() {
                    return Ok(Some([previous_starts[offset], index + 1]));
                }
                active |= 1 << end;
                next_starts[end] = previous_starts[offset];
            }
        }
        std::mem::swap(&mut previous_starts, &mut next_starts);
    }
    Ok(None)
}
