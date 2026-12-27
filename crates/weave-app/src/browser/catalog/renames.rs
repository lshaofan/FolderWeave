//! 批量改名只更新本批次占有的可靠原件。预演检验与最终发布使用同一组路径及编码预算。
use super::*;
use crate::browser::{TransferDir, TransferStamp};

pub struct RenameRecord<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub proof: &'a TransferStamp,
}

/// 仅 UUID 私有恢复目录可从枚举中扣除。其他中转路径必须像普通条目一样计量。
pub enum RenameHop<'a> {
    ToVault(&'a str),
    ToFinal(&'a str),
}

// 只计剩余物理步骤。同步模拟两份计量，入槽的原件不再被枚举，但其旧记录仍须保留。
// 返回相对最终状态多出的 JSON 路径字节，避免每一步都重新编码整个目录。
pub(super) fn rename_peak(
    mut disk: Budget,
    rows: &[Record],
    planned: &[(usize, Vec<String>)],
    hops: &[RenameHop<'_>],
) -> Result<usize> {
    let mut stored = Budget::default();
    for row in rows {
        stored.visit(&row.entry.path)?;
    }
    let mut pending: HashMap<_, _> = planned
        .iter()
        .map(|(i, path)| {
            let row = &rows[*i];
            (
                row.entry.id.as_str(),
                (&row.entry.path, path, row.available),
            )
        })
        .collect();
    let mut delta = 0isize;
    let mut peak = isize::MIN;
    for step in hops {
        let id = match step {
            RenameHop::ToVault(id) | RenameHop::ToFinal(id) => *id,
        };
        let (prior, target, available) = pending.remove(id).ok_or(BrowseError::StalePage)?;
        if available {
            disk.remove(prior)?;
        }
        match step {
            RenameHop::ToVault(_) if available => {
                pending.insert(id, (prior, target, false));
            }
            RenameHop::ToVault(_) => return Err(BrowseError::StalePage.into()),
            RenameHop::ToFinal(_) => {
                disk.visit(target)?;
                stored.remove(prior)?;
                stored.visit(target)?;
                let size = |path: &[String]| {
                    serde_json::to_vec(path)
                        .map(|v| v.len() as isize)
                        .map_err(|_| CatalogError::CatalogLimit)
                };
                delta += size(target)? - size(prior)?;
            }
        }
        peak = peak.max(delta);
    }
    if pending
        .values()
        .any(|(prior, target, available)| !available || prior != target)
    {
        return Err(BrowseError::StalePage.into());
    }
    Ok(peak.saturating_sub(delta).max(0) as usize)
}

impl Catalog {
    pub fn transfer_renames(
        &self,
        browser: &Browser,
        store: &mut WorkspaceStore,
        session: &str,
        entries: (&[String], &[RenameRecord<'_>]),
        hops: &[RenameHop<'_>],
        publish: bool,
    ) -> Result<()> {
        let (parent, updates) = entries;
        store.validate(session)?;
        let root = browser.rules_root()?;
        if store.current()?.mode != crate::workspace::AccessMode::Manage
            || self.watch.as_ref().is_none_or(|w| w.root != root.key)
            || !(1..=100).contains(&updates.len())
        {
            return Err(BrowseError::AccessDenied.into());
        }
        let dir = TransferDir::open(&root.path, &root.key, parent)?;
        let (base, bytes) = store.catalog_base(session, &root.key)?;
        let mut rows: Vec<Record> =
            serde_json::from_slice(&bytes).map_err(|_| WorkspaceError::StorageError)?;
        let (_, _, bindings) = browser.current_filter(store, session)?;
        let (_, rules) = browser.review_rules(store, session)?;
        let mut remaining: HashMap<_, _> = updates.iter().map(|u| (u.id, u)).collect();
        let mut targets = HashSet::new();
        let mut origins = HashSet::new();
        let names: HashSet<_> = updates.iter().map(|u| u.name).collect();
        let mut peers = HashSet::new();
        for r in &rows {
            if let Some((n, p)) = r.entry.path.split_last() {
                if p == parent
                    && names.contains(n.as_str())
                    && !remaining.contains_key(r.entry.id.as_str())
                {
                    peers.insert(n.clone());
                }
            }
        }
        let mut measured = self.enumerated;
        let mut planned = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            let Some(u) = remaining.remove(row.entry.id.as_str()) else {
                continue;
            };
            if row.hidden
                || row.links != 1
                || !row.identity.file_parts().is_some_and(|(number, created)| {
                    u.proof
                        .matches_record_identity(dir.volume(), number, created)
                })
                || !origins.insert(row.identity.clone())
                || !targets.insert(TransferDir::name_key(u.name))
            {
                return Err(BrowseError::StalePage.into());
            }
            let mut path = parent.to_vec();
            path.push(u.name.to_owned());
            if !rules.visible(&path, Some(false)) {
                return Err(BrowseError::AccessDenied.into());
            }
            if row.available {
                measured.remove(&row.entry.path)?;
            }
            planned.push((i, path));
        }
        if !remaining.is_empty()
            || planned.len() != updates.len()
            || rows
                .iter()
                .filter(|r| origins.contains(&r.identity))
                .count()
                != updates.len()
        {
            return Err(BrowseError::StalePage.into());
        }
        // 发布时已完成整批，enumerated 来自移动前同代扫描；不得按完成态再模拟一遍。
        let extra = if publish {
            0
        } else {
            rename_peak(self.enumerated, &rows, &planned, hops)?
        };
        for (i, path) in planned {
            measured.visit(&path)?;
            let displaced = path.last().is_some_and(|name| peers.contains(name));
            rows[i].assign_renamed_path(path, displaced);
        }
        let mut budget = Budget::default();
        for row in &rows {
            budget.visit(&row.entry.path)?;
        }
        checked_source_aliases(&rows)?;
        rows.sort_by(|a, b| {
            a.entry
                .path
                .cmp(&b.entry.path)
                .then(a.entry.id.cmp(&b.entry.id))
        });
        let limited = rows.iter().any(|r| r.history_limited);
        budget::retain_history(&mut rows, &bindings, limited);
        let mut data = Vec::new();
        budget::encode(&rows, &mut data, SNAPSHOT_LIMIT.saturating_sub(extra))?;
        let view = CatalogView {
            revision: base
                .checked_add(1)
                .ok_or(CatalogError::CatalogLimit)?
                .to_string(),
            records: rows
                .into_iter()
                .filter(|r| !r.hidden)
                .map(|r| r.entry)
                .collect(),
        };
        budget::encode(
            &view,
            std::io::sink(),
            budget::IPC_LIMIT.saturating_sub(extra),
        )?;
        if publish {
            for u in updates {
                if !dir.inspect(u.name)?.matches_recorded(u.proof) {
                    return Err(BrowseError::StalePage.into());
                }
            }
            if browser.root_key()? != root.key {
                return Err(BrowseError::StalePage.into());
            }
            if data != bytes {
                store.publish_catalog(session, &root.key, base, Some(&data))?;
            }
        }
        Ok(())
    }
}
