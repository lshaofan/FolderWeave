use super::*;

// 只有登记簿能指认两份管理库的方向。仅凭目录前缀或相同内容不能认领恢复项。
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pending {
    pub(super) action: IdentityAction,
    pub(super) old: Binding,
    pub(super) original: String,
    pub(super) next: String,
    target: Binding,
    history: [u8; 16],
    prior: [u8; 32],
    candidate: [u8; 32],
    chain: Vec<(u64, u64)>,
    rules: (Option<String>, String),
}

impl Pending {
    pub(super) fn reserves(&self, root: &AuthorizedRoot) -> bool {
        self.target.key == root.key
            || self.target.location == root.location
            || self.target.path.as_ref() == Some(&root.path)
    }

    pub(super) fn accepts(&self, root: &AuthorizedRoot, id: &str) -> bool {
        self.target.matches(root) && (self.original == id || self.next == id)
    }

    pub(super) fn valid_for(&self, root: &AuthorizedRoot, chain: &[(u64, u64)]) -> bool {
        self.target.matches(root)
            && chain == self.chain
            && root
                .portable_rules(self.rules.0.as_deref().unwrap_or(&self.original))
                .as_ref()
                == Ok(&self.rules)
            && root.storage == StorageHint::Project
            && root.writable
            && self.old.location != root.location
            && match self.action {
                IdentityAction::Relocate => {
                    self.next == self.original && self.old.old_name_absent()
                }
                IdentityAction::Fork => self.next != self.original,
                IdentityAction::ReadOnly => false,
            }
    }

    fn name(&self) -> String {
        format!(".folderweave-recovery-{}", Uuid::from_bytes(self.history))
    }

    // true 表示实际交换已完成，重试只需提交本机登记。
    pub(super) fn exchanged(&self, root: &AuthorizedRoot, active: &Image) -> Result<bool> {
        let other = Image::at(&root.dir, &self.name())?.ok_or(StorageChanged)?;
        let old = |i: &Image| i.project.id == self.original && i.fingerprint == self.prior;
        let new = |i: &Image| i.project.id == self.next && i.fingerprint == self.candidate;
        match (old(active) && new(&other), new(active) && old(&other)) {
            (true, false) => Ok(false),
            (false, true) => Ok(true),
            _ => Err(StorageChanged),
        }
    }

    pub(super) fn verify(&self, registry: &Registry, root: &AuthorizedRoot) -> Result<()> {
        // 独立副本有自己的两份已核验影像。原项目后续修改不能让它永久卡在交接中。
        let binding = registry
            .projects
            .get(&self.original)
            .ok_or(IdentityChanged)?;
        let source_valid = match self.action {
            IdentityAction::Fork => binding.same_source(&self.old),
            IdentityAction::Relocate => registry.can_move_source(&self.original, &self.old, root),
            IdentityAction::ReadOnly => false,
        };
        if !source_valid
            || registry.reserved_elsewhere(root)
            || registry
                .projects
                .values()
                .any(|b| b.location == self.target.location)
            || (self.action == IdentityAction::Fork && registry.projects.contains_key(&self.next))
        {
            return Err(IdentityChanged);
        }
        Ok(())
    }
}

impl ProjectScope {
    pub(super) fn stage_identity(
        &self,
        plan: &Plan,
        action: IdentityAction,
        chain: Vec<(u64, u64)>,
        recheck: impl Fn() -> Result<()>,
    ) -> Result<Pending> {
        let image = plan.image.as_ref().ok_or(ReadOnly)?;
        let next = if action == IdentityAction::Relocate {
            image.project.id.clone()
        } else {
            Uuid::new_v4().to_string()
        };
        let (json, db) = self.rewrite_project(plan, image, &next)?;
        let parent = &plan.root.dir;
        if space::available(parent)?
            < (json.len() + db.len()) as u64 + image.snapshot_bytes() + 65536
        {
            return Err(InsufficientSpace);
        }
        let mut pending = Pending {
            rules: plan.rules.clone().ok_or(ReadOnly)?,
            action,
            old: plan.old.clone(),
            original: image.project.id.clone(),
            next,
            target: Binding::capture(&plan.root, content(&json, &db, &image.snapshots)),
            history: *Uuid::new_v4().as_bytes(),
            prior: image.fingerprint,
            candidate: [0; 32],
            chain,
        };
        let source_snaps = if image.snapshots.is_empty() {
            None
        } else {
            let src_project = crate::safe_fs::open_dir(parent, LOCAL.as_ref())?;
            Some(crate::safe_fs::open_dir(
                &src_project,
                crate::project::SNAPSHOTS_DIR.as_ref(),
            )?)
        };
        let snapshots_source = source_snaps
            .as_ref()
            .map(|dir| (dir, image.snapshots.as_slice()));
        publish::stage_and_publish_with_snapshots(
            parent,
            &pending.name(),
            &json,
            &db,
            snapshots_source,
            ".folderweave-recovery-",
            |staged| {
                let new = Image::read(staged)?;
                if new.project.id != pending.next
                    || new.db != db
                    || new.json != json
                    || new.snapshots != image.snapshots
                {
                    return Err(StorageChanged);
                }
                recheck()?;
                pending.candidate = new.fingerprint;
                Ok(())
            },
        )?;
        publish::sync(parent)?;
        recheck()?;
        Registry::access(self, |registry| {
            pending.verify(registry, &plan.root)?;
            if registry.pending.contains_key(&plan.root.key)
                || pending.exchanged(&plan.root, image)?
            {
                return Err(StorageChanged);
            }
            registry
                .pending
                .insert(plan.root.key.clone(), pending.clone());
            Ok(())
        })?;
        Ok(pending)
    }

    pub(super) fn finish_identity(
        &self,
        pending: Pending,
        browser: &Browser,
        cursor: &str,
        checkpoint: impl Fn(bool) -> Result<()>,
    ) -> Result<ProjectView> {
        let verify = |registry: &Registry| {
            let root = browser.project_root(cursor).map_err(Root)?;
            let private = self.private_parent(&root, false)?;
            if registry.pending.get(&root.key) != Some(&pending)
                || !private.writable
                || !pending.valid_for(&root, &private.chain)
                || project::read_project(&private.for_write()?, &root.key)?.is_some()
            {
                return Err(StorageChanged);
            }
            pending.verify(registry, &root)?;
            let image = Image::at(&root.dir, LOCAL)?.ok_or(StorageChanged)?;
            let done = pending.exchanged(&root, &image)?;
            Ok((root, done))
        };
        checkpoint(false)?;
        Registry::access(self, |registry| {
            let (root, done) = verify(registry)?;
            if !done {
                exchange(&root.dir, &pending.name())?;
                publish::sync(&root.dir)?;
            }
            Ok(())
        })?;
        checkpoint(true)?;
        let root = Registry::access(self, |registry| {
            let (root, done) = verify(registry)?;
            if !done {
                return Err(StorageChanged);
            }
            registry.pending.remove(&root.key);
            if pending.action == IdentityAction::Relocate {
                registry.relocate(
                    &pending.original,
                    &pending.old,
                    &root,
                    pending.target.clone(),
                )?;
            } else {
                registry
                    .projects
                    .insert(pending.next.clone(), pending.target.clone());
            }
            Ok(root)
        })?;
        self.current(&root)
    }
}
