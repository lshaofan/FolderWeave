use super::{check, AtomicBool, CatalogError};
use std::collections::HashMap;

pub(super) struct Pattern {
    len: usize,
    masks: HashMap<char, u64>,
}

impl Pattern {
    pub(super) fn new(text: &str) -> Option<Self> {
        let len = text.chars().count();
        if !(3..=48).contains(&len) || !text.chars().all(char::is_alphanumeric) {
            return None;
        }
        let mut masks = HashMap::new();
        for (index, ch) in text.chars().enumerate() {
            let mask = masks.entry(ch).or_insert(0);
            *mask |= 1 << index;
        }
        Some(Self { len, masks })
    }

    pub(super) fn find(
        &self,
        value: &str,
        cancelled: &AtomicBool,
    ) -> Result<Option<[usize; 2]>, CatalogError> {
        let end_mask = 1u64 << (self.len - 1);
        let mut states = States::default();
        for (index, ch) in value.chars().enumerate() {
            if index % 1024 == 0 {
                check(cancelled)?;
            }
            for ch in ch.to_lowercase() {
                if !ch.is_alphanumeric() {
                    states = States::default();
                    continue;
                }
                let mask = self.masks.get(&ch).copied().unwrap_or_default();
                states.advance(mask);
                let span = if states.same_len & end_mask != 0 {
                    self.len
                } else if states.extra & end_mask != 0 {
                    self.len + 1
                } else if states.missing & end_mask != 0 {
                    self.len - 1
                } else {
                    continue;
                };
                return Ok(Some([(index + 1).saturating_sub(span), index + 1]));
            }
        }
        Ok(None)
    }
}

#[derive(Default)]
struct States {
    exact: u64,
    same_len: u64,
    extra: u64,
    missing: u64,
    prior_exact: u64,
    prior_mask: u64,
}

impl States {
    fn advance(&mut self, mask: u64) {
        // 第 i 位表示查询前 i+1 个字符能以对应的编辑类型匹配到当前位置。
        let progress = (self.exact << 1) | 1;
        let exact = progress & mask;
        let swapped = ((self.prior_exact << 2) | 2) & self.prior_mask & (mask << 1);
        self.same_len = ((self.same_len << 1) & mask) | progress | swapped;
        self.extra = ((self.extra << 1) & mask) | self.exact;
        self.missing = (((self.missing << 1) | 2) & mask) | (exact << 1);
        self.prior_exact = self.exact;
        self.prior_mask = mask;
        self.exact = exact;
    }
}
