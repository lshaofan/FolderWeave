//! 空间内先登记真实根。项目 ID 不授予目录权限，也不能覆盖仍有效的登记。
use super::*;
use crate::project::ProjectError::*;
use std::collections::BTreeSet;
mod recovery;
mod registry;
use recovery::Pending;
use registry::{Binding, Registry};

impl ProjectScope {
    pub(super) fn self_sources(&self, id: &str, old: &Binding) -> Result<BTreeSet<String>> {
        Registry::access(self, |reg| Ok(reg.self_sources(id, old)))
    }

    pub(super) fn binding(&self, root: &AuthorizedRoot, id: &str) -> Result<Option<Binding>> {
        Registry::access(self, |registry| {
            if let Some(pending) = registry.pending.get(&root.key) {
                if !pending.accepts(root, id) {
                    return Err(StorageChanged);
                }
                return Ok(Some(pending.old.clone()));
            }
            if registry
                .projects
                .iter()
                .any(|(other, b)| other != id && b.location == root.location)
            {
                return Err(IdentityChanged);
            }
            Ok(registry
                .projects
                .get(id)
                .filter(|old| !old.matches(root))
                .cloned())
        })
    }

    pub(crate) fn require_unbound(&self, root: &AuthorizedRoot) -> Result<()> {
        Registry::access(self, |registry| {
            if registry
                .projects
                .values()
                .any(|b| b.location == root.location)
                || registry.pending.contains_key(&root.key)
                || registry.reserved_elsewhere(root)
            {
                return Err(IdentityChanged);
            }
            Ok(())
        })
    }

    pub(super) fn register_image(
        &self,
        root: &AuthorizedRoot,
        data: &project::Decoded,
    ) -> Result<()> {
        let id = &data.project.id;
        let blobs = data.snapshots.as_ref().map_or_else(Vec::new, |s| s.blobs());
        let digest = content(&data.json, &data.db, &blobs);
        Registry::access(self, |registry| {
            if let Some(pending) = registry.pending.get(&root.key) {
                return if pending.accepts(root, id) {
                    Ok(())
                } else {
                    Err(StorageChanged)
                };
            }
            if registry
                .pending
                .values()
                .any(|p| p.action == IdentityAction::Fork && p.next == *id)
            {
                return Err(IdentityChanged);
            }
            if registry
                .projects
                .iter()
                .any(|(key, b)| key != id && b.location == root.location)
            {
                return Err(IdentityChanged);
            }
            if let Some(old) = registry.projects.get_mut(id) {
                if old.matches(root) {
                    old.digest = digest;
                }
                return Ok(());
            }
            if registry.reserved_elsewhere(root) {
                return Err(IdentityChanged);
            }
            registry
                .projects
                .insert(id.to_owned(), Binding::capture(root, digest));
            Ok(())
        })
    }

    pub fn is_temporary(&self, browser: &Browser) -> Result<bool> {
        let root = browser.graph_root().map_err(Root)?;
        let view = match self.current(&root) {
            Ok(view) => view,
            Err(IdentityChanged) => {
                // 仅开放旧项目的恢复入口。当前库仍缺失时，首存与持久索引继续拒绝。
                let private = self.private_parent(&root, false)?;
                if project::read_project(&root.dir, LOCAL)?.is_some()
                    || match private.dir {
                        Some(dir) => project::read_project(&dir, &root.key)?.is_some(),
                        None => false,
                    }
                {
                    return Err(IdentityChanged);
                }
                return Registry::access(self, |registry| {
                    if !registry.pending.contains_key(&root.key)
                        && registry.projects.values().any(|b| b.matches(&root))
                    {
                        Ok(false)
                    } else {
                        Err(IdentityChanged)
                    }
                });
            }
            Err(error) => return Err(error),
        };
        match view.project {
            Some(project) => Ok(self.binding(&root, &project.id)?.is_some()),
            None => Ok(false),
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentityPreview {
    pub version: u32,
    pub token: String,
    pub project: Project,
    pub can_fork: bool,
    pub can_relocate: bool,
    pub recovery: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IdentityAction {
    Fork,
    Relocate,
    ReadOnly,
}

use crate::project::{image::Image, publish};
use sha2::{Digest, Sha256};

pub(super) fn detached(next: &str, key: &str) -> String {
    migration::hex(
        &Sha256::new()
            .chain_update(b"identity/detached/v1")
            .chain_update(next)
            .chain_update(key)
            .finalize(),
    )
}

fn content(json: &[u8], db: &[u8], snapshots: &[crate::snapshots::BlobRef]) -> String {
    let mut hash = Sha256::new();
    hash.update((json.len() as u64).to_le_bytes());
    hash.update(json);
    hash.update(db);
    if !snapshots.is_empty() {
        hash.update((snapshots.len() as u64).to_le_bytes());
        for blob in snapshots {
            hash.update(blob.sha256.as_bytes());
            hash.update(blob.size.to_le_bytes());
        }
    }
    migration::hex(&hash.finalize())
}

struct Plan {
    root: AuthorizedRoot,
    old: Binding,
    view: IdentityPreview,
    image: Option<Image>,
    chain: Vec<(u64, u64)>,
    operation: [u8; 32],
    pending: Option<Pending>,
    self_sources: BTreeSet<String>,
    rules: Option<(Option<String>, String)>,
}

impl ProjectScope {
    pub fn identity_preview(
        &self,
        browser: &Browser,
        cursor: &str,
    ) -> Result<Option<IdentityPreview>> {
        Ok(self.identity_plan(browser, cursor)?.map(|plan| plan.view))
    }

    fn identity_plan(&self, browser: &Browser, cursor: &str) -> Result<Option<Plan>> {
        let root = browser.project_root(cursor).map_err(Root)?;
        let (current, data) = self.project_data(&root)?;
        let Some(data) = data else { return Ok(None) };
        let Some(old) = self.binding(&root, &data.project.id)? else {
            return Ok(None);
        };
        let private = self.private_parent(&root, false)?;
        let writable = self.mode.can_organize() && root.writable && private.writable;
        let image = if writable
            && current.storage == StorageHint::Project
            && root.storage == StorageHint::Project
        {
            match Image::at(&root.dir, LOCAL) {
                Ok(Some(image)) if image.db == data.db && image.json == data.json => Some(image),
                Ok(_) => return Err(StorageChanged),
                Err(ReadOnly | InvalidProject) => None,
                Err(e) => return Err(e),
            }
        } else {
            None
        };
        let (pending, reserved, movable, self_sources) = Registry::access(self, |reg| {
            Ok((
                reg.pending.get(&root.key).cloned(),
                reg.reserved_elsewhere(&root),
                reg.can_move_source(&data.project.id, &old, &root),
                reg.self_sources(&data.project.id, &old),
            ))
        })?;
        let rules = root
            .portable_rules(
                data.portable_rules_owner
                    .as_deref()
                    .unwrap_or(&data.project.id),
            )
            .ok();
        let mut can_fork = rules.is_some()
            && !reserved
            && cfg!(target_os = "macos")
            && image.is_some()
            && old.location != root.location
            && old.path.as_ref().is_none_or(|path| path != &root.path);
        let blobs = data.snapshots.as_ref().map_or_else(Vec::new, |s| s.blobs());
        let mut can_relocate = writable
            && !reserved
            && movable
            && rules.is_some()
            && (old.key == root.key
                || (can_fork && old.digest == content(&data.json, &data.db, &blobs)))
            && old.old_name_absent();
        if let Some(mark) = &pending {
            let verified = can_fork
                && Registry::access(self, |registry| Ok(mark.verify(registry, &root).is_ok()))?
                && mark.valid_for(&root, &private.chain)
                && image
                    .as_ref()
                    .is_some_and(|i| mark.exchanged(&root, i).is_ok());
            can_fork = verified && mark.action == IdentityAction::Fork;
            can_relocate = verified && mark.action == IdentityAction::Relocate;
        }
        let operation: [u8; 32] = Sha256::new()
            .chain_update(b"identity/v1")
            .chain_update(&self.space)
            .chain_update(&self.session)
            .chain_update(cursor)
            .chain_update(&root.key)
            .chain_update(serde_json::to_vec(&rules).map_err(|_| StorageError)?)
            .chain_update(serde_json::to_vec(&pending).map_err(|_| StorageError)?)
            .chain_update(serde_json::to_vec(&old).map_err(|_| StorageError)?)
            .chain_update(serde_json::to_vec(&self_sources).map_err(|_| StorageError)?)
            .chain_update([
                can_fork as u8,
                can_relocate as u8,
                current.storage as u8,
                root.storage as u8,
            ])
            .chain_update(image.as_ref().map_or([0; 32], |i| i.fingerprint))
            .chain_update(&data.json)
            .chain_update(&data.db)
            .finalize()
            .into();
        let mut digest = Sha256::new().chain_update(operation);
        for (dev, ino) in &private.chain {
            digest.update(dev.to_le_bytes());
            digest.update(ino.to_le_bytes());
        }
        let view = IdentityPreview {
            version: 1,
            token: migration::hex(&digest.finalize()),
            project: data.project,
            can_fork,
            can_relocate,
            recovery: pending.is_some(),
        };
        Ok(Some(Plan {
            root,
            old,
            view,
            image,
            chain: private.chain,
            operation,
            pending,
            self_sources,
            rules,
        }))
    }

    pub fn identity_apply(
        &self,
        browser: &Browser,
        cursor: &str,
        token: &str,
        action: IdentityAction,
    ) -> Result<ProjectView> {
        self.identity_apply_checked(browser, cursor, token, action, |_| Ok(()))
    }

    pub(super) fn identity_apply_checked(
        &self,
        browser: &Browser,
        cursor: &str,
        token: &str,
        action: IdentityAction,
        checkpoint: impl Fn(bool) -> Result<()>,
    ) -> Result<ProjectView> {
        let plan = self.identity_plan(browser, cursor)?.ok_or(StorageChanged)?;
        if plan.view.token != token {
            return Err(StorageChanged);
        }
        match action {
            IdentityAction::ReadOnly => return self.current(&plan.root),
            IdentityAction::Fork if plan.view.can_fork => (),
            IdentityAction::Relocate if plan.view.can_relocate => (),
            _ => return Err(ReadOnly),
        }
        let private = self.private_parent(&plan.root, true)?;
        if !private.chain.starts_with(&plan.chain) {
            return Err(StorageChanged);
        }
        let chain = private.chain.clone();
        let _lock = migration::lock(&private.for_write()?)?;
        let recheck = || {
            let latest = self.identity_plan(browser, cursor)?.ok_or(StorageChanged)?;
            if latest.operation != plan.operation || latest.chain != chain {
                return Err(StorageChanged);
            }
            Ok(())
        };
        recheck()?;
        if action == IdentityAction::Relocate && plan.old.key == plan.root.key {
            self.relocate(&plan, plan.old.digest.clone())?;
            return self.current(&plan.root);
        }
        let pending = match &plan.pending {
            Some(mark) => mark.clone(),
            None => self.stage_identity(&plan, action, chain.clone(), recheck)?,
        };
        self.finish_identity(pending, browser, cursor, checkpoint)
    }

    fn relocate(&self, plan: &Plan, digest: String) -> Result<()> {
        let id = &plan.view.project.id;
        Registry::access(self, |registry| {
            if registry
                .projects
                .iter()
                .any(|(key, b)| key != id && b.location == plan.root.location)
                || !plan.old.old_name_absent()
            {
                return Err(IdentityChanged);
            }
            registry.relocate(
                id,
                &plan.old,
                &plan.root,
                Binding::capture(&plan.root, digest),
            )
        })
    }

    fn rewrite_project(
        &self,
        plan: &Plan,
        image: &Image,
        next: &str,
    ) -> Result<(Vec<u8>, Vec<u8>)> {
        let mut data = project::database::decode(&image.db)?;
        let prior = &image.project.id;
        let to = graph::source_scope(&self.space, &plan.root.key, next, &plan.root.key, next);
        for canvas in &mut data.canvases {
            for subject in canvas
                .drawing
                .nodes
                .iter_mut()
                .filter_map(|n| n.subject.as_mut())
            {
                let own = plan.self_sources.contains(&subject.source);
                if subject.evidence.is_some()
                    && (own || subject.source == detached(prior, &subject.id))
                {
                    // 文件号随复制改变。脱离原授权，保留旧主体与摘要供显式重连。
                    subject.source = detached(next, &subject.id);
                } else if prior != next && subject.kind == crate::graph::TargetKind::Smart {
                    subject.source = detached(next, &subject.source);
                } else if own {
                    subject.source.clone_from(&to);
                    if subject.kind == crate::graph::TargetKind::Project && subject.id == *prior {
                        subject.id = next.to_owned();
                    }
                }
            }
        }
        if let Some(metadata) = &mut data.metadata {
            metadata.redirect_project(prior, next)?;
        }
        if let Some(record) = data.record.as_mut().filter(|_| prior != next) {
            for link in &mut record.roots {
                link.key = detached(next, &link.key);
            }
        }
        if let Some(snapshots) = data.snapshots.as_mut().filter(|_| prior != next) {
            snapshots.operations.clear();
        }
        data.project.id = next.to_owned();
        let db = project::database::encode(
            &data.project,
            data.record.as_ref(),
            data.metadata.as_ref(),
            &data.canvases,
            data.snapshots.as_ref(),
            InvalidProject,
        )?;
        let owner = plan.rules.as_ref().ok_or(ReadOnly)?.0.clone();
        let json = project::manifest(&data.project, owner.filter(|id| id != next))?;
        Ok((json, db))
    }
}

#[cfg(target_os = "macos")]
fn exchange(parent: &Dir, history: &str) -> Result<()> {
    use std::os::fd::AsRawFd;
    let fd = parent.as_raw_fd();
    let other = std::ffi::CString::new(history).map_err(|_| InvalidProject)?;
    // 同一 APFS 目录上的单次原子交换，两个管理库都保留，绝不出现空的项目位置。
    let code = unsafe {
        libc::renameatx_np(
            fd,
            c".folderweave".as_ptr(),
            fd,
            other.as_ptr(),
            libc::RENAME_SWAP,
        )
    };
    if code == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error().into())
    }
}

#[cfg(not(target_os = "macos"))]
fn exchange(_: &Dir, _: &str) -> Result<()> {
    Err(ReadOnly)
}
