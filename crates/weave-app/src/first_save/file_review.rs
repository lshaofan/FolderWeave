//! 已建档项目的文件复核。相对位置只供展示，操作仅接受当前复核中的记录 ID。
use super::*;
use crate::browser::catalog::records::Record;
use crate::project::ProjectError::*;
use sha2::{Digest, Sha256};
use std::collections::HashSet;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub version: u32,
    pub revision: String,
    pub can_reconnect: bool,
    pub items: Vec<Item>,
    pub history: Vec<History>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub history_limited: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    pub path: Vec<String>,
    pub kind: String,
    pub state: String,
    pub available: bool,
    pub can_target: bool,
}

#[derive(Debug, Serialize)]
pub struct History {
    pub from: Vec<String>,
    pub to: Vec<String>,
    pub kind: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    pub version: u32,
    pub same_content: bool,
}

pub(super) struct Review {
    pub(super) view: View,
    pub(super) records: Vec<Record>,
    pub(super) catalog_revision: String,
    pub(super) groups: Vec<versions::Group>,
    pub(super) snapshots: Option<crate::snapshots::SnapshotCatalog>,
}

pub(super) fn renames(prior: &[Vec<String>], path: &Vec<String>, out: &mut Vec<History>) {
    for (from, to) in prior
        .iter()
        .zip(prior.iter().skip(1).chain(std::iter::once(path)))
    {
        out.push(History {
            from: from.clone(),
            to: to.clone(),
            kind: "renamed".into(),
        });
    }
}

// 内容比较在宿主锁外进行，只有复核当前授权和目录修订后才能取得可展示结果。
pub struct PendingComparison {
    revision: String,
    same_content: bool,
}

impl WorkspaceStore {
    pub fn file_reconnect(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
        revision: &str,
        source: &str,
        target: &str,
    ) -> Result<()> {
        let snapshot = self.review_snapshot(session, browser, cursor)?;
        if snapshot.view.revision != revision || source == target {
            return Err(StorageChanged);
        }
        if !snapshot.view.can_reconnect {
            return Err(ReadOnly);
        }
        let selected = |id: &str| {
            snapshot
                .view
                .items
                .iter()
                .find(|item| item.id == id)
                .ok_or(StorageChanged)
        };
        let old = selected(source)?;
        let new = selected(target)?;
        if old.available
            || !matches!(old.state.as_str(), "missing" | "replaced" | "disconnected")
            || !new.can_target
            || old.kind != new.kind
        {
            return Err(StorageChanged);
        }
        let target = snapshot
            .records
            .iter()
            .find(|r| r.entry.id == target && !r.hidden && r.available)
            .ok_or(StorageChanged)?;
        let owner = self.project_scope(session).map_err(|_| StorageChanged)?;
        let root = browser.project_root(cursor).map_err(Root)?;
        let prior = snapshot.records.iter().find(|r| r.entry.id == source);
        let evidence = match prior {
            Some(r) if !r.hidden && !r.available && r.identity.reliable() && r.links == 1 => {
                DisconnectedFile {
                    id: source.to_owned(),
                    path: r.entry.path.clone(),
                    evidence: crate::browser::graph::GraphFiles::evidence(r),
                    links: r.links,
                    kind: if old.kind == "folder" {
                        crate::graph::TargetKind::Folder
                    } else {
                        crate::graph::TargetKind::File
                    },
                }
            }
            None if old.state == "disconnected" => owner
                .disconnected_files(browser, cursor)?
                .into_iter()
                .find(|r| r.id == source)
                .ok_or(StorageChanged)?,
            _ => return Err(StorageChanged),
        };
        let validate = |store: &mut Self| -> Result<()> {
            let files = browser
                .graph_catalog(store, session, &snapshot.catalog_revision)
                .map_err(|_| StorageChanged)?;
            if !files.verifies_reconnection(prior, target) {
                return Err(StorageChanged);
            }
            Ok(())
        };
        validate(self)?;
        let private = owner.private_parent(&root, true)?.for_write()?;
        let _lock = migration::lock(&private)?;
        let current = owner.current(&root)?;
        let (parent, name) = match current.storage {
            StorageHint::Project => (&root.dir, LOCAL),
            StorageHint::Private => (&private, root.key.as_str()),
        };
        let image = project::image::Image::at(parent, name)?.ok_or(StorageChanged)?;
        let mut data = project::database::decode(&image.db)?;
        let metadata = data.metadata.get_or_insert_with(Default::default);
        let renamed = prior.map_or(&[][..], |r| r.renamed_from.as_slice());
        let previous = metadata.bindings.source_changes(&root.key);
        metadata.reconnect(&root.key, &evidence, prior.is_some(), renamed, target)?;
        let id = &data.project.id;
        let scope = graph::source_scope(&owner.space, &root.key, id, &root.key, id);
        let disconnected = identity::detached(id, source);
        let next = crate::browser::graph::GraphFiles::evidence(target);
        for subject in data
            .canvases
            .iter_mut()
            .flat_map(|canvas| &mut canvas.drawing.nodes)
            .filter_map(|node| node.subject.as_mut())
        {
            let local_alias = prior.is_some_and(|r| r.space_ids().any(|id| id == &subject.id));
            if (subject.id == source || local_alias)
                && (subject.source == scope || subject.source == disconnected)
                && subject.evidence.is_some()
            {
                // 其他空间的画布可能仍保存更早的证据。只有此前的确认链完整指向本次来源才可续接。
                let known = subject.source == scope
                    && subject.evidence.as_ref().is_some_and(|before| {
                        previous
                            .get(&(source.to_owned(), before.clone()))
                            .is_some_and(|(id, proof)| id == source && proof == &evidence.evidence)
                    });
                if subject.kind != evidence.kind
                    || (!known && subject.evidence.as_ref() != Some(&evidence.evidence))
                {
                    return Err(IdentityChanged);
                }
                subject.source.clone_from(&scope);
                subject.evidence = Some(next.clone());
            }
        }
        let bytes = project::database::encode(
            &data.project,
            data.record.as_ref(),
            Some(metadata),
            &data.canvases,
            data.snapshots.as_ref(),
            InvalidMetadata,
        )?;
        project::database::decode(&bytes)?;
        project::publish::replace_database(parent, name, &image, &bytes, || {
            let latest = self.review_snapshot(session, browser, cursor)?;
            if latest.view.revision != revision
                || !latest.view.can_reconnect
                || migration::identity(&owner.private_parent(&root, false)?.for_write()?)?
                    != migration::identity(&private)?
            {
                return Err(StorageChanged);
            }
            validate(self)
        })?;
        Ok(())
    }

    pub fn prepare_file_compare(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
        revision: &str,
        source: &str,
        target: &str,
    ) -> Result<impl FnOnce(&dyn Fn() -> bool) -> Result<PendingComparison> + Send + 'static> {
        let snapshot = self.review_snapshot(session, browser, cursor)?;
        if snapshot.view.revision != revision || source == target {
            return Err(StorageChanged);
        }
        let mut records = snapshot.records.into_iter().filter(|r| {
            (r.entry.id == source || r.entry.id == target)
                && !r.hidden
                && r.available
                && r.entry.kind == "file"
                && r.links == 1
                && r.identity.reliable()
                && matches!(r.entry.state.as_str(), "present" | "review")
        });
        let a = records.next().ok_or(StorageChanged)?;
        let b = records.next().ok_or(StorageChanged)?;
        if a.entry.id == b.entry.id || records.next().is_some() {
            return Err(StorageChanged);
        }
        let compare = browser.prepare_compare(self, session, &snapshot.catalog_revision, a, b)?;
        let revision = snapshot.view.revision;
        Ok(move |active: &dyn Fn() -> bool| {
            Ok(PendingComparison {
                revision,
                same_content: compare(active)?,
            })
        })
    }

    pub fn finish_file_compare(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
        pending: PendingComparison,
    ) -> Result<Comparison> {
        if self
            .review_snapshot(session, browser, cursor)?
            .view
            .revision
            != pending.revision
        {
            return Err(StorageChanged);
        }
        Ok(Comparison {
            version: 1,
            same_content: pending.same_content,
        })
    }

    pub fn file_compare(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
        revision: &str,
        source: &str,
        target: &str,
    ) -> Result<Comparison> {
        let result = self
            .prepare_file_compare(session, browser, cursor, revision, source, target)?(
            &|| true
        )?;
        self.finish_file_compare(session, browser, cursor, result)
    }

    pub fn file_review(&mut self, session: &str, browser: &Browser, cursor: &str) -> Result<View> {
        Ok(self.review_snapshot(session, browser, cursor)?.view)
    }

    pub(super) fn review_snapshot(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
    ) -> Result<Review> {
        let owner = self.project_scope(session).map_err(|_| StorageChanged)?;
        let tabs = [(browser, cursor, "")];
        let snap = owner.snapshot(cursor, &tabs)?;
        let project = snap.view.project_id.as_deref().ok_or(InvalidProject)?;
        if snap.temporary {
            return Err(ReadOnly);
        }
        let (rules, history_rules) = browser
            .review_rules(self, session)
            .map_err(|_| StorageChanged)?;
        let (base, payload) = self
            .catalog_base(session, &snap.root.key)
            .map_err(|_| StorageChanged)?;
        if base == 0 {
            return Err(StorageChanged);
        }
        let records: Vec<Record> = serde_json::from_slice(&payload).map_err(|_| StorageChanged)?;
        let mut used = snap
            .metadata
            .as_ref()
            .map(|m| m.referenced_records(project))
            .unwrap_or_default();
        if let Some(snapshots) = &snap.snapshots {
            used.extend(snapshots.referenced_records().cloned());
        }
        let space_data = metadata::load_space(&self.db, &owner.space)?;
        if let Some(data) = &space_data {
            used.extend(crate::metadata::Catalog::parse(data, None)?.referenced_records(project));
        }
        let scope = graph::source_scope(
            &owner.space,
            &snap.root.key,
            project,
            &snap.root.key,
            project,
        );
        for subject in snap
            .canvases
            .iter()
            .flat_map(|c| &c.drawing.nodes)
            .filter_map(|n| n.subject.as_ref())
        {
            if subject.source == scope && subject.evidence.is_some() {
                used.insert(subject.id.clone());
            }
        }
        let revision = migration::hex(
            &Sha256::new()
                .chain_update(b"file-review/v1")
                .chain_update(session)
                .chain_update(cursor)
                .chain_update(&snap.root.key)
                .chain_update(&snap.view.owner_revision)
                .chain_update(&rules)
                .chain_update(base.to_le_bytes())
                .chain_update(Sha256::digest(&payload))
                .chain_update(space_data.unwrap_or_default())
                .finalize(),
        );
        let mut view = View {
            version: 1,
            revision,
            can_reconnect: snap.view.can_save,
            items: Vec::new(),
            history: Vec::new(),
            history_limited: records.iter().any(|r| r.history_limited),
        };
        let occupied: HashSet<_> = records
            .iter()
            .filter(|r| !r.hidden && r.available)
            .map(|r| &r.entry.path)
            .collect();
        let mut ids = HashSet::new();
        for record in records.iter().filter(|r| !r.hidden) {
            let entry = &record.entry;
            if !ids.insert(entry.id.clone()) {
                return Err(IdentityChanged);
            }
            let available = record.available && entry.state != "missing";
            let state = if record.links != 1 {
                "hardLink"
            } else if !available {
                if occupied.contains(&entry.path) {
                    "replaced"
                } else {
                    "missing"
                }
            } else if entry.state == "review" {
                "replacement"
            } else {
                "present"
            };
            view.items.push(Item {
                id: entry.id.clone(),
                path: entry.path.clone(),
                kind: entry.kind.clone(),
                state: state.into(),
                available,
                can_target: available
                    && record.links == 1
                    && record.identity.reliable()
                    && record.space_ids().next().is_none()
                    && !used.contains(&entry.id)
                    && !snap
                        .metadata
                        .as_ref()
                        .is_some_and(|m| m.bindings.reconnected(&entry.id)),
            });
            renames(&record.renamed_from, &entry.path, &mut view.history);
        }
        for old in owner.disconnected_files(browser, cursor)? {
            if !history_rules.visible(
                &old.path,
                Some(old.kind == crate::graph::TargetKind::Folder),
            ) {
                continue;
            }
            if !ids.insert(old.id.clone()) {
                return Err(IdentityChanged);
            }
            view.items.push(Item {
                id: old.id,
                path: old.path,
                kind: if old.kind == crate::graph::TargetKind::Folder {
                    "folder"
                } else {
                    "file"
                }
                .into(),
                state: if old.links == 1 {
                    "disconnected"
                } else {
                    "hardLink"
                }
                .into(),
                available: false,
                can_target: false,
            });
        }
        if let Some(data) = &snap.metadata {
            for bindings in data
                .review_bindings
                .iter()
                .chain(std::iter::once(&data.bindings))
            {
                bindings.history(&ids, &mut view.history);
            }
        }
        view.history
            .retain(|h| history_rules.visible(&h.from, None) && history_rules.visible(&h.to, None));
        if view.history.len() > 512 {
            view.history.drain(..view.history.len() - 512);
            view.history_limited = true;
        }
        if !crate::browser::catalog::review_fits(&view) {
            view.history.clear();
            view.history_limited = true;
            if !crate::browser::catalog::review_fits(&view) {
                return Err(CatalogLimit);
            }
        }
        Ok(Review {
            view,
            records,
            catalog_revision: base.to_string(),
            groups: snap.metadata.map(|m| m.version_groups).unwrap_or_default(),
            snapshots: snap.snapshots,
        })
    }
}

#[cfg(test)]
mod tests;
