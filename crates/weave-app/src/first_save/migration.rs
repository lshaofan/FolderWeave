//! 先发布完整副本，再排他改名原库。两份并存时，只有本空间的交接凭证可证明回滚方向。
use super::*;
use crate::project::{image::Image, publish, ProjectError::*};
use sha2::{Digest, Sha256};
use StorageHint::{Private, Project as Local};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrationPreview {
    pub token: String,
    pub source: StorageHint,
    pub target: StorageHint,
    #[serde(flatten)]
    pub project: Project,
    pub required_bytes: u64,
    pub available_bytes: u64,
    pub git: bool,
    pub recovery: bool,
}

struct Plan {
    root: AuthorizedRoot,
    private: PrivateParent,
    view: MigrationPreview,
    image: Image,
    operation: [u8; 32],
    staging: Option<String>,
    rollback: Option<String>,
}

pub(super) fn identity(dir: &Dir) -> Result<(u64, u64)> {
    let meta = dir.dir_metadata()?;
    Ok((meta.dev(), meta.ino()))
}

pub(super) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, byte| {
            write!(out, "{byte:02x}").expect("writing to String");
            out
        })
}

fn journal(key: &str, original: &Image, copy: &Image) -> String {
    let hash = Sha256::new()
        .chain_update(key)
        .chain_update(original.fingerprint)
        .chain_update(copy.fingerprint)
        .finalize();
    format!("handoff-{}", hex(&hash))
}

fn has_journal(dir: &Dir, name: &str) -> Result<bool> {
    match crate::safe_fs::open_dir(dir, name.as_ref()) {
        Ok(marker) => Ok(marker.entries()?.next().is_none()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

impl Plan {
    fn place(&self, storage: StorageHint) -> Result<(&Dir, &str)> {
        match storage {
            Local => Ok((&self.root.dir, LOCAL)),
            Private => Ok((
                self.private.dir.as_ref().ok_or(StorageChanged)?,
                &self.root.key,
            )),
        }
    }

    fn check_space(&self) -> Result<()> {
        if self.view.available_bytes < self.view.required_bytes {
            return Err(InsufficientSpace);
        }
        Ok(())
    }
}

// 私有旧暂存缺少根身份，一律保留并拒绝认领，在确认身份前不读取主题。
fn interrupted(
    root: &AuthorizedRoot,
    private: &PrivateParent,
) -> Result<(StorageHint, String, Image)> {
    let mut found = None;
    for (storage, parent) in [(Local, Some(&root.dir)), (Private, private.dir.as_ref())] {
        let Some(parent) = parent else { continue };
        for entry in parent.entries()? {
            let name = entry?.file_name();
            let Some(name) = name.to_str() else { continue };
            let Some(suffix) = name.strip_prefix(".folderweave-init-") else {
                continue;
            };
            let suffix = if storage == Private {
                if Uuid::try_parse(suffix).is_ok() {
                    return Err(IdentityChanged);
                }
                let Some((key, id)) = suffix.split_once('-') else {
                    continue;
                };
                if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
                    continue;
                }
                if key != root.key {
                    return Err(IdentityChanged);
                }
                id
            } else {
                suffix
            };
            let Ok(uuid) = Uuid::try_parse(suffix) else {
                continue;
            };
            if uuid.to_string() != suffix || uuid.is_nil() {
                continue;
            }
            if found.is_some() {
                return Err(StorageChanged);
            }
            let image = Image::at(parent, name)?.ok_or(StorageChanged)?;
            found = Some((storage, name.to_owned(), image));
        }
    }
    found.ok_or(NoRecovery)
}

impl ProjectScope {
    fn plan(&self, browser: &Browser, cursor: &str) -> Result<Plan> {
        let root = browser.project_root(cursor).map_err(Root)?;
        if !self.mode.can_organize() || !root.writable {
            return Err(ReadOnly);
        }
        let private = self.private_parent(&root, false)?;
        if !private.writable {
            return Err(ReadOnly);
        }
        let local = Image::at(&root.dir, LOCAL)?;
        let remote = match &private.dir {
            Some(dir) => Image::at(dir, &root.key)?,
            None => None,
        };
        let mut staging = None;
        let mut rollback = None;
        let (source, target, image) = match (local, remote) {
            (Some(a), None) => (Local, Private, a),
            (None, Some(b)) => (Private, Local, b),
            (None, None) => {
                let (storage, name, image) = interrupted(&root, &private)?;
                staging = Some(name);
                (storage, storage, image)
            }
            (Some(a), Some(b)) => {
                if a.json != b.json || a.db != b.db || a.snapshots != b.snapshots {
                    return Err(StorageChanged);
                }
                let dir = private.dir.as_ref().ok_or(StorageChanged)?;
                let local_original = journal(&root.key, &a, &b);
                let private_original = journal(&root.key, &b, &a);
                match (
                    has_journal(dir, &local_original)?,
                    has_journal(dir, &private_original)?,
                ) {
                    (true, false) => {
                        rollback = Some(local_original);
                        (Private, Local, b)
                    }
                    (false, true) => {
                        rollback = Some(private_original);
                        (Local, Private, a)
                    }
                    _ => return Err(StorageChanged),
                }
            }
        };
        if self.binding(&root, &image.project.id)?.is_some() {
            return Err(ReadOnly);
        }
        if (source == Local || target == Local) && !browser.allows_migration_in_root(&root) {
            return Err(ReadOnly);
        }
        let volume = if target == Local {
            &root.dir
        } else {
            &private.volume
        };
        let available_bytes = space::available(volume)?;
        // 源目录仅同父改名。目标需完整副本和目录项，额外预留 64 KiB。
        let required_bytes = if rollback.is_some() {
            0
        } else {
            (image.json.len() + image.db.len()) as u64 + image.snapshot_bytes() + 65536
        };
        let git = root.storage == Private;
        let digest = Sha256::new()
            .chain_update(self.session.as_bytes())
            .chain_update(self.space.as_bytes())
            .chain_update(cursor.as_bytes())
            .chain_update(root.key.as_bytes())
            .chain_update([source as u8, target as u8, git as u8])
            .chain_update(rollback.as_deref().unwrap_or_default())
            .chain_update(staging.as_deref().unwrap_or_default())
            .chain_update(image.fingerprint)
            .finalize();
        let mut binding = Sha256::new().chain_update(digest);
        for (dev, ino) in &private.chain {
            binding.update(dev.to_le_bytes());
            binding.update(ino.to_le_bytes());
        }
        let view = MigrationPreview {
            source,
            target,
            token: hex(&binding.finalize()),
            project: image.project.clone(),
            required_bytes,
            available_bytes,
            git,
            recovery: staging.is_some() || rollback.is_some(),
        };
        Ok(Plan {
            root,
            private,
            view,
            image,
            operation: digest.into(),
            staging,
            rollback,
        })
    }

    pub fn migration_preview(&self, browser: &Browser, cursor: &str) -> Result<MigrationPreview> {
        Ok(self.plan(browser, cursor)?.view)
    }

    pub fn migration_apply(
        &self,
        browser: &Browser,
        cursor: &str,
        token: &str,
    ) -> Result<ProjectView> {
        self.apply_checked(browser, cursor, token, || Ok(()))
    }

    pub(super) fn apply_checked(
        &self,
        browser: &Browser,
        cursor: &str,
        token: &str,
        after_publish: impl FnOnce() -> Result<()>,
    ) -> Result<ProjectView> {
        let preview = self.plan(browser, cursor)?;
        if preview.view.token != token {
            return Err(StorageChanged);
        }
        preview.check_space()?;
        let bound = self.private_parent(&preview.root, true)?;
        if !bound.chain.starts_with(&preview.private.chain) {
            return Err(StorageChanged);
        }
        let chain = bound.chain.clone();
        let private = bound.for_write()?;
        let _lock = lock(&private)?;
        let recheck = || {
            let current = self.plan(browser, cursor)?;
            if current.operation != preview.operation || current.private.chain != chain {
                return Err(StorageChanged);
            }
            Ok(current)
        };
        let plan = recheck()?;
        plan.check_space()?;
        let (dest, name) = plan.place(plan.view.target)?;
        let (source, from) = plan.place(plan.view.source)?;
        if let Some(marker) = &plan.rollback {
            publish::retain(source, from, &plan.image)?;
            let _ = private.remove_dir(marker);
            return self.current(&plan.root);
        }
        let mut copy = None;
        let source_name = plan.staging.as_deref().unwrap_or(from);
        let source_snaps = if plan.image.snapshots.is_empty() {
            None
        } else {
            let src_project = crate::safe_fs::open_dir(source, source_name.as_ref())?;
            Some(crate::safe_fs::open_dir(
                &src_project,
                crate::project::SNAPSHOTS_DIR.as_ref(),
            )?)
        };
        let snapshots_source = source_snaps
            .as_ref()
            .map(|dir| (dir, plan.image.snapshots.as_slice()));
        publish::stage_and_publish_with_snapshots(
            dest,
            name,
            &plan.image.json,
            &plan.image.db,
            snapshots_source,
            ".folderweave-recovery-",
            |stage| {
                let staged = Image::read(stage)?;
                if plan.image.db != staged.db
                    || plan.image.json != staged.json
                    || plan.image.snapshots != staged.snapshots
                {
                    return Err(StorageChanged);
                }
                recheck()?;
                if plan.staging.is_none() {
                    private.create_dir(journal(&plan.root.key, &plan.image, &staged))?;
                    publish::sync(&private)?;
                }
                copy = Some(staged);
                Ok(())
            },
        )?;
        publish::sync(dest)?;
        after_publish()?;
        let latest = browser.project_root(cursor).map_err(Root)?;
        if !latest.writable
            || latest.key != plan.root.key
            || latest.storage != plan.root.storage
            || ((plan.view.source == Local || plan.view.target == Local)
                && !browser.allows_migration_in_root(&latest))
            || identity(&self.private_parent(&latest, false)?.for_write()?)? != identity(&private)?
            || Image::at(dest, name)? != copy
        {
            return Err(StorageChanged);
        }
        publish::retain(source, plan.staging.as_deref().unwrap_or(from), &plan.image)?;
        if let Some(copy) = copy.filter(|_| plan.staging.is_none()) {
            let _ = private.remove_dir(journal(&plan.root.key, &plan.image, &copy));
        }
        self.current(&latest)
    }
}

// 同一位置的两个进程不能同时决定完成或撤回迁移。锁仅在本机私有目录内。
pub(super) fn lock(private: &Dir) -> Result<std::fs::File> {
    use cap_fs_ext::{FollowSymlinks, OpenOptionsFollowExt};
    let name = "migration.lock";
    let mut options = cap_std::fs::OpenOptions::new();
    options
        .write(true)
        .create_new(true)
        .follow(FollowSymlinks::No);
    let file = match private.open_with(name, &options) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
            let (file, meta) = crate::safe_fs::open_file(private, name.as_ref())?;
            if meta.nlink() != 1 || meta.len() != 0 {
                return Err(StorageChanged);
            }
            file
        }
        Err(err) => return Err(err.into()),
    }
    .into_std();
    file.try_lock().map_err(|_| StorageChanged)?;
    Ok(file)
}
