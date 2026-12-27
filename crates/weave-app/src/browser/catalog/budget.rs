//! 一个 v1 结果必须完整可交付。任一上限触发时拒绝整批，不让半份扫描进入持久记录。
use super::{CatalogError, Result};
use serde::Serialize;
use std::io::{self, Write};

const MAX_RECORDS: usize = 100_000;
const MAX_PATH_STORAGE: usize = 16 * 1024 * 1024;
pub(super) const IPC_LIMIT: usize = 16 * 1024 * 1024;
pub(crate) const SNAPSHOT_LIMIT: usize = 32 * 1024 * 1024;

#[derive(Clone, Copy, Default)]
pub(super) struct Budget {
    pub(super) items: usize,
    path_bytes: usize,
}

impl Budget {
    pub fn count(size: usize) -> Result<()> {
        if size > MAX_RECORDS {
            return Err(CatalogError::CatalogLimit);
        }
        Ok(())
    }

    pub(super) fn reserve_copy(
        &mut self,
        path: &[String],
        snapshot_bytes: usize,
    ) -> Result<super::Record> {
        self.visit(path)?;
        let record = super::Record::copy_bound(path.to_vec());
        // 非空数组新增一个逗号，空数组按同样的上界保留。
        encode(
            &record,
            io::sink(),
            SNAPSHOT_LIMIT
                .saturating_sub(snapshot_bytes)
                .saturating_sub(1),
        )?;
        Ok(record)
    }
    pub(super) fn remove(&mut self, path: &[String]) -> Result<()> {
        self.items = self
            .items
            .checked_sub(1)
            .ok_or(CatalogError::CatalogLimit)?;
        let bytes = std::mem::size_of_val(path) + path.iter().map(String::len).sum::<usize>();
        self.path_bytes = self
            .path_bytes
            .checked_sub(bytes)
            .ok_or(CatalogError::CatalogLimit)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rename_peak_follows_reverse_order_and_accounts_for_vault_only_once() {
        use super::super::{
            renames::rename_peak,
            Record,
            RenameHop::{ToFinal, ToVault},
        };
        let row = |id: &str, name: &str| {
            let mut r = Record::copy_bound(vec![name.to_owned()]);
            r.entry.id = id.to_owned();
            r.available = true;
            r
        };
        let disk = Budget {
            items: MAX_RECORDS,
            path_bytes: MAX_PATH_STORAGE,
        };
        let rows = [row("a", "a.txt"), row("b", "long-b.txt")];
        let plan = vec![
            (0, vec!["long-a.txt".to_string()]),
            (1, vec!["b.txt".to_string()]),
        ];
        assert_eq!(
            rename_peak(disk, &rows, &plan, &[ToFinal("a"), ToFinal("b")]),
            Err(CatalogError::CatalogLimit)
        );
        assert_eq!(
            rename_peak(disk, &rows, &plan, &[ToFinal("b"), ToFinal("a")]),
            Ok(0)
        );
        let reverse = [row("a", "long-a.txt"), row("b", "b.txt")];
        let back = vec![
            (0, rows[0].entry.path.clone()),
            (1, rows[1].entry.path.clone()),
        ];
        assert_eq!(
            rename_peak(disk, &reverse, &back, &[ToFinal("b"), ToFinal("a")]),
            Err(CatalogError::CatalogLimit)
        );
        // 循环首跳进入私有槽，其余部分可在同一上限内执行。恢复时枚举已不含该项。
        let swap = vec![
            (0, rows[1].entry.path.clone()),
            (1, rows[0].entry.path.clone()),
        ];
        let mut slot = rows;
        assert_eq!(
            rename_peak(
                disk,
                &slot,
                &swap,
                &[ToVault("a"), ToFinal("b"), ToFinal("a")]
            ),
            Ok(0)
        );
        let mut resumed = disk;
        resumed.remove(&slot[0].entry.path).unwrap();
        slot[0].available = false;
        assert_eq!(
            rename_peak(resumed, &slot, &swap, &[ToFinal("b"), ToFinal("a")]),
            Ok(0)
        );
        resumed.path_bytes += 1;
        assert_eq!(
            rename_peak(resumed, &slot, &swap, &[ToFinal("b"), ToFinal("a")]),
            Err(CatalogError::CatalogLimit)
        );
        let escaped = [row("a", "a.txt"), row("b", r"b\.txt")];
        let plan = vec![(0, vec![r"a\.txt".into()]), (1, vec!["b.txt".into()])];
        assert_eq!(
            rename_peak(
                Budget {
                    path_bytes: MAX_PATH_STORAGE - 1,
                    ..disk
                },
                &escaped,
                &plan,
                &[ToFinal("a"), ToFinal("b")]
            ),
            Ok(2)
        );
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    #[test]
    fn rename_capacity_counts_ignored_entries_at_each_hop_before_disk_changes() {
        use super::super::{
            test_fs_events, Browser, Catalog, RenameHop, RenameRecord, WorkspaceStore,
        };
        use crate::{browser::TransferDir, workspace::AccessMode};
        use std::fs;
        let home = tempfile::tempdir().unwrap();
        let mut store = WorkspaceStore::open(home.path()).unwrap();
        let initial = store.current().unwrap().session;
        let session = store
            .set_mode(&initial, AccessMode::Manage)
            .unwrap()
            .session;
        let root = tempfile::tempdir().unwrap();
        let long = "b".repeat(21) + ".txt";
        fs::write(root.path().join("a.txt"), b"a").unwrap();
        std::os::unix::fs::symlink(home.path(), root.path().join("ignored-link")).unwrap();
        let second = root.path().join(&long);
        test_fs_events::after_create_write(&second, || fs::write(&second, b"b").unwrap());
        let browser = Browser::open(root.path()).unwrap().0;
        let mut catalog = Catalog::default();
        let scan = catalog
            .begin(&browser, &mut store, &session)
            .unwrap()
            .run()
            .unwrap();
        let view = catalog
            .commit(scan, &browser, &mut store, &session)
            .unwrap();
        assert_eq!(view.records.len(), 2);
        assert_eq!(catalog.enumerated.items, 3);
        let dir = TransferDir::open(root.path(), &browser.root_key().unwrap(), &[]).unwrap();
        let a = dir.inspect("a.txt").unwrap();
        let b = dir.inspect(&long).unwrap();
        let first = "a".repeat(21) + ".txt";
        let updates = [
            RenameRecord {
                id: &view.records[0].id,
                name: &first,
                proof: &a,
            },
            RenameRecord {
                id: &view.records[1].id,
                name: "b.txt",
                proof: &b,
            },
        ];
        let hops = [
            RenameHop::ToFinal(updates[0].id),
            RenameHop::ToFinal(updates[1].id),
        ];
        let mut check = |catalog: &Catalog| {
            catalog.transfer_renames(
                &browser,
                &mut store,
                &session,
                (&[], &updates),
                &hops,
                false,
            )
        };
        catalog.enumerated.path_bytes = MAX_PATH_STORAGE - 20;
        check(&catalog).unwrap();
        catalog.enumerated.path_bytes += 1;
        assert_eq!(check(&catalog), Err(CatalogError::CatalogLimit));
        assert_eq!(fs::read(root.path().join("a.txt")).unwrap(), b"a");
        assert_eq!(fs::read(second).unwrap(), b"b");
    }

    #[test]
    fn transfer_capacity_reserves_against_enumeration_even_when_ignored_rows_are_not_saved() {
        use super::super::{Browser, Catalog, WorkspaceStore};
        use std::fs;
        let home = tempfile::tempdir().unwrap();
        let mut store = WorkspaceStore::open(home.path()).unwrap();
        let session = store.current().unwrap().session;
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("忽略.txt"), b"ignored").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(home.path(), root.path().join("链接")).unwrap();
        let ignore = root.path().join(".gitignore");
        let write = || fs::write(&ignore, "忽略.txt\n").unwrap();
        #[cfg(target_os = "macos")]
        super::super::test_fs_events::after_create_write(&ignore, write);
        #[cfg(not(target_os = "macos"))]
        write();
        let browser = Browser::open(root.path()).unwrap().0;
        let mut catalog = Catalog::default();
        let result = catalog
            .begin(&browser, &mut store, &session)
            .unwrap()
            .run()
            .unwrap();
        let view = catalog
            .commit(result, &browser, &mut store, &session)
            .unwrap();
        assert_eq!(view.records.len(), 1);
        assert_eq!(view.records[0].path, [".gitignore"]);
        let mut expected = Budget::default();
        for name in [
            ".gitignore",
            "忽略.txt",
            #[cfg(unix)]
            "链接",
        ] {
            expected.visit(&[name.to_owned()]).unwrap();
        }
        assert_eq!(catalog.enumerated.items, expected.items);
        assert_eq!(catalog.enumerated.path_bytes, expected.path_bytes);

        // 只扩大本轮枚举计量，保持持久记录只有一条。重复预演不能累加消耗。
        let path = ["续写.txt".to_owned()];
        let cost = std::mem::size_of_val(&path) + path[0].len();
        let mut check = |catalog: &Catalog| {
            browser.check_transfer_copy_capacity(catalog, &mut store, &session, &path)
        };
        catalog.enumerated.items = MAX_RECORDS - 1;
        catalog.enumerated.path_bytes = MAX_PATH_STORAGE - cost;
        check(&catalog).unwrap();
        check(&catalog).unwrap();
        catalog.enumerated.items += 1;
        assert_eq!(check(&catalog), Err(CatalogError::CatalogLimit));
        catalog.enumerated.items -= 1;
        catalog.enumerated.path_bytes += 1;
        assert_eq!(check(&catalog), Err(CatalogError::CatalogLimit));
    }

    #[test]
    fn transfer_capacity_checks_count_depth_storage_and_escaped_snapshot_before_copy() {
        let path = ["中\"文.txt".to_owned()];
        let cost = std::mem::size_of_val(&path) + path[0].len();
        let row = super::super::Record::copy_bound(path.to_vec());
        let bytes = serde_json::to_vec(&row).unwrap().len();
        let remaining = SNAPSHOT_LIMIT - bytes - 1;
        let mut exact = Budget {
            items: MAX_RECORDS - 1,
            path_bytes: MAX_PATH_STORAGE - cost,
        };
        exact.reserve_copy(&path, remaining).unwrap();
        for (mut planned, prior) in [
            (
                Budget {
                    items: MAX_RECORDS,
                    path_bytes: 0,
                },
                0,
            ),
            (
                Budget {
                    items: 0,
                    path_bytes: MAX_PATH_STORAGE - cost + 1,
                },
                0,
            ),
            (Budget::default(), remaining + 1),
        ] {
            assert!(matches!(
                planned.reserve_copy(&path, prior),
                Err(CatalogError::CatalogLimit)
            ));
        }
        Budget::default()
            .reserve_copy(&vec!["a".to_string(); 128], 0)
            .unwrap();
        assert!(matches!(
            Budget::default().reserve_copy(&vec!["a".to_string(); 129], 0),
            Err(CatalogError::CatalogLimit)
        ));
    }
}
