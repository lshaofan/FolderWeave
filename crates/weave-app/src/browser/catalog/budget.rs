//! 一个 v1 结果必须完整可交付。任一上限触发时拒绝整批，不让半份扫描进入持久记录。
use super::{CatalogError, Result};
use serde::Serialize;
use std::io::{self, Write};

const MAX_RECORDS: usize = 100_000;
const MAX_PATH_STORAGE: usize = 16 * 1024 * 1024;
pub(super) const IPC_LIMIT: usize = 16 * 1024 * 1024;
pub(crate) const SNAPSHOT_LIMIT: usize = 32 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Budget {
    items: usize,
    path_bytes: usize,
}

impl Budget {
    pub fn count(size: usize) -> Result<()> {
        if size > MAX_RECORDS {
            return Err(CatalogError::CatalogLimit);
        }
        Ok(())
    }

    pub fn visit(&mut self, path: &[String]) -> Result<()> {
        self.items += 1;
        Self::count(self.items)?;
        self.path_bytes +=
            std::mem::size_of_val(path) + path.iter().map(String::len).sum::<usize>();
        if self.path_bytes > MAX_PATH_STORAGE || path.len() > 128 {
            return Err(CatalogError::CatalogLimit);
        }
        Ok(())
    }
}

struct Bounded<W> {
    sink: W,
    remaining: usize,
}

impl<W: Write> Write for Bounded<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.remaining < bytes.len() {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.sink.write_all(bytes)?;
        self.remaining -= bytes.len();
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.sink.flush()
    }
}

pub(super) fn encode(value: &impl Serialize, sink: impl Write, limit: usize) -> Result<()> {
    serde_json::to_writer(
        Bounded {
            sink,
            remaining: limit,
        },
        value,
    )
    .map_err(|_| CatalogError::CatalogLimit)
}

pub(super) fn retain_history(
    records: &mut [super::Record],
    bindings: &crate::first_save::catalog::Bindings,
    mut limited: bool,
) {
    // 当前记录始终完整。每条只留最近八次改名，优先项目已引用和本轮刚变化的可见位置。
    let mut count = 512;
    let mut bytes = 256 * 1024usize;
    let mut changed = Vec::new();
    for row in records.iter_mut() {
        row.history_limited = false;
        if !row.renamed_from.is_empty() {
            changed.push(row);
        }
    }
    changed.sort_by_key(|r| {
        (
            r.hidden,
            !bindings.tracks(&r.entry.id),
            !r.renamed,
            r.entry.kind != "folder",
        )
    });
    for row in changed {
        let mut keep = 0;
        for path in row.renamed_from.iter().rev().take(8).take(count) {
            let size = path
                .iter()
                .map(|name| name.len() + std::mem::size_of::<String>())
                .sum::<usize>();
            let Some(left) = bytes.checked_sub(size) else {
                break;
            };
            bytes = left;
            keep += 1;
        }
        count -= keep;
        if keep < row.renamed_from.len() {
            limited = true;
            row.renamed_from.drain(..row.renamed_from.len() - keep);
        }
    }
    if let Some(first) = records.first_mut() {
        first.history_limited = limited;
    }
}
