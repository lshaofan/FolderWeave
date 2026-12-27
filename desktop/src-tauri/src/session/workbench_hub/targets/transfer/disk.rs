use super::*;
type Paths = BTreeMap<String, PathBuf>;

impl Place {
    pub(super) fn name(&self) -> Result<&str> {
        let n = self.rel_path.last().ok_or_else(invalid)?;
        originals::check_name(n)?;
        Ok(n)
    }
    pub(super) fn parent_path(&self, folder: bool) -> Result<&[String]> {
        if folder {
            Ok(&self.rel_path)
        } else {
            Ok(self.rel_path.split_last().ok_or_else(invalid)?.1)
        }
    }
    pub(super) fn open(
        &self,
        state: &HubState,
        paths: &Paths,
        folder: bool,
        permit: Permit,
    ) -> Result<TransferDir> {
        check(&permit)?;
        let root = state.checked_folder_path(paths, &self.project_id, &self.folder_id, true)?;
        let grant = state
            .root_bindings
            .get(&self.folder_id)
            .filter(|g| g.project_id == self.project_id)
            .ok_or_else(changed)?;
        Ok(TransferDir::open_while(
            &root,
            &grant.root_key,
            self.parent_path(folder)?,
            permit,
        )?)
    }
}

impl Vault {
    pub(super) fn create(parent: &TransferDir) -> Result<(Self, TransferDir)> {
        Self::allocate(parent, false)
    }
    fn for_transfer(parent: &TransferDir, state: &HubState) -> Result<Self> {
        let created = state.transfers.values().any(|b| {
            b.creation
                .as_ref()
                .and_then(|c| c.ready.as_ref())
                .is_some_and(|s| s.matches_directory(parent.key()))
        });
        Ok(Self::allocate(parent, created)?.0)
    }
    pub(super) fn allocate(parent: &TransferDir, at_root: bool) -> Result<(Self, TransferDir)> {
        let id = uuid();
        let dir = if at_root {
            parent.recovery_at_root(&id, true)?
        } else {
            parent.recovery(&id, true)?
        };
        Ok((
            Self {
                at_root,
                id,
                key: dir.key().into(),
            },
            dir,
        ))
    }
    pub(super) fn open(&self, parent: &TransferDir) -> Result<TransferDir> {
        let dir = if self.at_root {
            parent.recovery_at_root(&self.id, false)?
        } else {
            parent.recovery(&self.id, false)?
        };
        if dir.key() != self.key {
            return Err(changed());
        }
        Ok(dir)
    }
}

fn require(dir: &TransferDir, name: &str, expected: &TransferStamp) -> Result<()> {
    if !dir.inspect(name)?.matches_recorded(expected) {
        return Err(changed());
    }
    Ok(())
}
struct Pair {
    src: TransferDir,
    dst: TransferDir,
}
impl Batch {
    fn pair(&self, state: &HubState, paths: &Paths, step: &Step) -> Result<Pair> {
        self.pair_while(state, paths, step, Arc::new(|| true))
    }
    fn pair_while(
        &self,
        state: &HubState,
        paths: &Paths,
        step: &Step,
        permit: Permit,
    ) -> Result<Pair> {
        let src = step.source.open(state, paths, false, permit.clone())?;
        let dst = self.destination.open(state, paths, true, permit)?;
        if src.key() != step.source_parent
            || dst.key() != self.dest_parent
            || (src.volume() != dst.volume()) != step.cross_volume
        {
            return Err(changed());
        }
        Ok(Pair { src, dst })
    }
    pub(super) fn inspect(
        &mut self,
        state: &HubState,
        paths: &Paths,
        permit: Permit,
    ) -> Result<Vec<Item>> {
        if self.rename_batch.is_some() {
            return self.inspect_renames(state, paths, permit);
        }
        if self.single.is_some() {
            return self.inspect_single(state, paths, permit);
        }
        if self.creation.is_some() {
            return self.inspect_creation(state, paths, permit);
        }
        if !(1..=100).contains(&self.steps.len())
            || !matches!(self.action, FileOpKind::Copy | FileOpKind::Move)
        {
            return Err(invalid());
        }
        let mut rows = Vec::new();
        let mut names = BTreeSet::new();
        let mut needed = BTreeMap::new();
        for step in &self.steps {
            check(&permit)?;
            let name = step.output_name()?;
            #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
            tests::OPENS.set(tests::OPENS.get() + 1);
            let pair = self.pair_while(state, paths, step, permit.clone())?;
            let mut conflict = None;
            let mut completed = false;
            let mut written = 0;
            if !names.insert(TransferDir::name_key(name)) {
                conflict = Some("DUPLICATE");
            } else if pair.dst.occupied(name)?
                && (step.copy.is_none()
                    || (step.continuation.is_some() && step.staged_copy_in(&pair.dst)?))
            {
                conflict = Some("TARGET_EXISTS");
            } else if !step
                .check(&pair, self.action)
                .is_ok_and(|(source, dest, prefix)| {
                    written = prefix;
                    completed = source == (self.reverse || self.action == FileOpKind::Copy)
                        && dest != self.reverse;
                    match self.status {
                        Status::Pending => true,
                        Status::Completed => dest && (source == (self.action == FileOpKind::Copy)),
                        Status::Undone => !dest && source,
                    }
                })
            {
                conflict = Some("SOURCE_CHANGED");
            }
            if step.copy.is_none() {
                let dir = if self.action == FileOpKind::Move && !step.cross_volume {
                    &pair.src
                } else {
                    &pair.dst
                };
                let bytes = needed.entry(dir.volume().to_owned()).or_insert(0u64);
                *bytes = bytes
                    .saturating_add(step.original.size.saturating_sub(written))
                    .saturating_add(16 * 1024);
                if *bytes > dir.remaining() {
                    conflict = Some("NO_SPACE");
                }
            }
            #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
            if let Some(f) = tests::AFTER_CHECK.take() {
                f();
            }
            check(&permit)?;
            rows.push(Item {
                source: Some(Route::from_place(&step.source, None)),
                create_kind: None,
                destination: Route::from_place(&self.destination, Some(name)),
                completed,
                name: name.into(),
                size: step.original.size,
                cross_volume: step.cross_volume,
                conflict,
            });
        }
        Ok(rows)
    }
    // 先保存确认过的源件留底或暂存副本。恢复位从不接管既有目录，即使内容相同。
    pub(super) fn allocate(&mut self, state: &HubState, paths: &Paths, n: usize) -> Result<()> {
        let pair = self.pair(state, paths, &self.steps[n])?;
        let step = &mut self.steps[n];
        step.check(&pair, self.action)?;
        if step.copy.is_some() {
            return Ok(());
        }
        if self.action == FileOpKind::Move && step.source_vault.is_none() {
            step.source_vault = Some(Vault::for_transfer(&pair.src, state)?);
        }
        if (self.action == FileOpKind::Copy || step.cross_volume) && step.dest_vault.is_none() {
            step.dest_vault = Some(Vault::for_transfer(&pair.dst, state)?);
        }
        step.staging.get_or_insert_with(|| Staging {
            slot: uuid(),
            created: None,
        });
        Ok(())
    }
    pub(super) fn reserve(&mut self, state: &HubState, paths: &Paths, n: usize) -> Result<bool> {
        let pair = self.pair(state, paths, &self.steps[n])?;
        let step = &mut self.steps[n];
        let dir = step.staging_dir(&pair, self.action)?;
        let staging = step.staging.as_mut().ok_or_else(changed)?;
        if staging.created.is_some() {
            return Ok(false);
        }
        staging.created = Some(dir.create_slot(&staging.slot)?);
        Ok(true)
    }
    pub(super) fn prepare(&mut self, state: &HubState, paths: &Paths, n: usize) -> Result<()> {
        let pair = self.pair(state, paths, &self.steps[n])?;
        let step = &mut self.steps[n];
        step.check(&pair, self.action)?;
        if step.copy.is_some() {
            return Ok(());
        }
        let name = step.source.name()?;
        let dir = step.staging_dir(&pair, self.action)?;
        let staging = step.staging.as_ref().ok_or_else(changed)?;
        let slot = staging.slot.clone();
        let stamp = dir.finish_slot(
            &slot,
            staging.created.as_ref().ok_or_else(changed)?,
            &pair.src,
            name,
            &step.original,
        )?;
        step.staging = None;
        step.copy = Some(Stored { slot, stamp });
        Ok(())
    }
    pub(super) fn execute(
        &self,
        host: &Desktop,
        state: &mut HubState,
        paths: &Paths,
        n: usize,
    ) -> Result<()> {
        let step = &self.steps[n];
        let pair = self.pair(state, paths, step)?;
        let (source, dest, _) = step.check(&pair, self.action)?;
        let name = step.source.name()?;
        let mut record = |changes| host.record_parents(state, self, changes);
        let Pair { src, dst } = pair;
        let copy = step.copy.as_ref().ok_or_else(changed)?;
        if self.action == FileOpKind::Move && !step.cross_volume {
            if self.reverse && dest {
                record(dst.move_to(name, &src, name, &step.original)?)?;
            }
            if !self.reverse && source {
                record(src.move_to(name, &dst, name, &step.original)?)?;
            }
            return Ok(());
        }
        let stage = step.dest_vault.as_ref().ok_or_else(changed)?.open(&dst)?;
        if self.reverse {
            if self.action == FileOpKind::Move && !source {
                let saved = step.source_vault.as_ref().ok_or_else(changed)?.open(&src)?;
                record(saved.move_to("original", &src, name, &step.original)?)?;
            }
            if dest {
                require(&src, name, &step.original)?;
                record(dst.move_to(name, &stage, &copy.slot, &copy.stamp)?)?;
            }
        } else {
            if !dest {
                require(&src, name, &step.original)?;
                record(stage.move_to(&copy.slot, &dst, step.output_name()?, &copy.stamp)?)?;
            }
            if self.action == FileOpKind::Move && source {
                // 跨卷先在最终位置重验副本，再将源件同卷排他移至受保护恢复位。
                require(&dst, name, &copy.stamp)?;
                let saved = step.source_vault.as_ref().ok_or_else(changed)?.open(&src)?;
                record(src.move_to(name, &saved, "original", &step.original)?)?;
            }
        }
        Ok(())
    }
    pub(super) fn verify_finished(&self, state: &HubState, paths: &Paths) -> Result<()> {
        for step in &self.steps {
            let (src, dst, _) = step.check(&self.pair(state, paths, step)?, self.action)?;
            if src != (self.reverse || self.action == FileOpKind::Copy) || dst == self.reverse {
                return Err(changed());
            }
        }
        Ok(())
    }
}

impl Step {
    pub(super) fn staged_copy_in(&self, dst: &TransferDir) -> Result<bool> {
        let copy = self.copy.as_ref().ok_or_else(changed)?;
        let stage = self.dest_vault.as_ref().ok_or_else(changed)?.open(dst)?;
        if !stage.occupied(&copy.slot)? {
            return Ok(false);
        }
        require(&stage, &copy.slot, &copy.stamp)?;
        Ok(true)
    }
    fn staging_dir(&self, pair: &Pair, action: FileOpKind) -> Result<TransferDir> {
        if action == FileOpKind::Move && !self.cross_volume {
            self.source_vault
                .as_ref()
                .ok_or_else(changed)?
                .open(&pair.src)
        } else {
            self.dest_vault
                .as_ref()
                .ok_or_else(changed)?
                .open(&pair.dst)
        }
    }

    // 中断后以两端和恢复区的身份及摘要判断已完成步骤，绝不只凭路径、文件名或摘要接替。
    fn check(&self, pair: &Pair, action: FileOpKind) -> Result<(bool, bool, u64)> {
        let Pair { src, dst } = pair;
        let name = self.source.name()?;
        let source = src.occupied(name)?;
        let dest = dst.occupied(self.output_name()?)?;
        if source {
            require(src, name, &self.original)?;
        }
        let Some(copy) = &self.copy else {
            if !source || dest {
                return Err(changed());
            }
            let written = if let Some(staging) = &self.staging {
                let dir = self.staging_dir(pair, action)?;
                match &staging.created {
                    Some(created) => {
                        dir.slot_prefix(&staging.slot, created, src, name, &self.original)?
                            .size
                    }
                    None if dir.recovery_empty()? => 0,
                    None => return Err(changed()),
                }
            } else {
                // 旧事务可能仅保存恢复目录，无法证明里面已有文件的归属，不能另建一份。
                if (self.source_vault.is_some() || self.dest_vault.is_some())
                    && !self.staging_dir(pair, action)?.recovery_empty()?
                {
                    return Err(changed());
                }
                0
            };
            return Ok((true, false, written));
        };
        if self.staging.is_some() || !copy.stamp.same_content(&self.original) {
            return Err(changed());
        }
        if action == FileOpKind::Move && !self.cross_volume {
            let saved = self.source_vault.as_ref().ok_or_else(changed)?.open(src)?;
            require(&saved, &copy.slot, &copy.stamp)?;
            if source == dest {
                return Err(changed());
            }
            if dest {
                require(dst, name, &self.original)?;
            }
        } else {
            let stage = self.dest_vault.as_ref().ok_or_else(changed)?.open(dst)?;
            if dest == stage.occupied(&copy.slot)? {
                return Err(changed());
            }
            if dest {
                require(dst, self.output_name()?, &copy.stamp)?;
            } else {
                require(&stage, &copy.slot, &copy.stamp)?;
            }
            if action == FileOpKind::Move {
                let saved = self.source_vault.as_ref().ok_or_else(changed)?.open(src)?;
                if source == saved.occupied("original")? || (!source && !dest) {
                    return Err(changed());
                }
                if !source {
                    require(&saved, "original", &self.original)?;
                }
            } else if !source {
                return Err(changed());
            }
        }
        Ok((source, dest, copy.stamp.size))
    }
}
