//! 新建与复制共用预演、排他发布、操作回执和历史。恢复位保留原件，撤销不执行删除。
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Kind {
    Folder,
    Docx,
    Xlsx,
    Md,
    Csv,
    Txt,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Input {
    pub(super) kind: Kind,
    pub(super) name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Creation {
    pub(super) input: Input,
    stage: Option<(Vault, Staging)>,
    pub(super) ready: Option<TransferStamp>,
}

impl Input {
    pub(super) fn prepare(mut self) -> Result<Creation> {
        use weave_app::file_ops::validate_entry_name;
        if self.name.trim() != self.name
            || self.name.starts_with('.')
            || validate_entry_name(&self.name).is_err()
        {
            return Err(invalid());
        }
        originals::check_name(&self.name)?;
        let ext = match self.kind {
            Kind::Folder => None,
            Kind::Docx => Some("docx"),
            Kind::Xlsx => Some("xlsx"),
            Kind::Md => Some("md"),
            Kind::Csv => Some("csv"),
            Kind::Txt => Some("txt"),
        };
        if let Some(ext) = ext {
            self.name = ensure_extension(&self.name, ext);
        }
        validate_entry_name(&self.name).map_err(|_| invalid())?;
        Ok(Creation {
            input: self,
            stage: None,
            ready: None,
        })
    }
    fn bytes(&self) -> Result<Vec<u8>> {
        Ok(match self.kind {
            Kind::Folder | Kind::Txt => vec![],
            Kind::Md => b"# \n".to_vec(),
            Kind::Csv => vec![239, 187, 191],
            Kind::Docx => weave_preview::blank::docx().map_err(|_| invalid())?,
            Kind::Xlsx => weave_preview::blank::xlsx().map_err(|_| invalid())?,
        })
    }
    fn inspect(&self, dir: &TransferDir, name: &str) -> Result<TransferStamp> {
        Ok(if self.kind == Kind::Folder {
            dir.inspect_empty_dir(name)?
        } else {
            dir.inspect(name)?
        })
    }
}

struct Dirs {
    dst: TransferDir,
    root: TransferDir,
}
type Paths = BTreeMap<String, PathBuf>;
impl Batch {
    fn creation_dirs(&self, state: &HubState, paths: &Paths, permit: Permit) -> Result<Dirs> {
        let dst = self.destination.open(state, paths, true, permit.clone())?;
        // 恢复位留在同卷授权根，撤销子件后不会让其父目录含有隐藏的内部数据。
        let mut root = self.destination.clone();
        root.rel_path.clear();
        let root = root.open(state, paths, true, permit)?;
        if dst.key() != self.dest_parent || dst.volume() != root.volume() {
            return Err(changed());
        }
        Ok(Dirs { dst, root })
    }
    pub(super) fn inspect_creation(
        &mut self,
        state: &HubState,
        paths: &Paths,
        permit: Permit,
    ) -> Result<Vec<Item>> {
        let c = self.creation.as_ref().ok_or_else(invalid)?;
        if self.action != FileOpKind::Create
            || !self.steps.is_empty()
            || self.destination.inbox_id.is_some()
            || c.input.clone().prepare()?.input != c.input
        {
            return Err(invalid());
        }
        let dirs = self.creation_dirs(state, paths, permit)?;
        let c = self.creation.as_mut().ok_or_else(invalid)?;
        let bytes = c.input.bytes()?;
        let occupied = dirs.dst.occupied(&c.input.name)?;
        let conflict = if occupied && (c.ready.is_none() || self.status == Status::Undone) {
            Some("TARGET_EXISTS")
        } else if c
            .check(&dirs, &bytes, occupied, self.status, self.reverse)
            .is_err()
        {
            Some("SOURCE_CHANGED")
        } else if c.ready.is_none() && dirs.dst.remaining() < bytes.len() as u64 + 16384 {
            Some("NO_SPACE")
        } else {
            None
        };
        let input = &c.input;
        Ok(vec![Item {
            source: None,
            create_kind: Some(input.kind),
            destination: Route::from_place(&self.destination, Some(&input.name)),
            completed: conflict.is_none() && occupied != self.reverse,
            name: input.name.clone(),
            size: bytes.len() as u64,
            cross_volume: false,
            conflict,
        }])
    }
}

impl Creation {
    // 只改变恢复预演副本。没有持久化 created 就从未获准写入或发布，
    // 旧位的任何内容都不触碰。目标仍须为空，用户确认后才会排他分配另一处。
    pub(super) fn forget_unproven_stage(&mut self) {
        if self.ready.is_none()
            && self
                .stage
                .as_ref()
                .is_some_and(|(_, stage)| stage.created.is_none())
        {
            self.stage = None;
        }
    }
    // 首次核验只在预演副本补齐旧权限。确认重核同一副本，成功后随操作日志保存。
    fn check(
        &mut self,
        dirs: &Dirs,
        bytes: &[u8],
        occupied: bool,
        status: Status,
        reverse: bool,
    ) -> Result<()> {
        if self.ready.is_none() && (reverse || status != Status::Pending || occupied) {
            return Err(changed());
        }
        let Some((vault, stage)) = &mut self.stage else {
            return if self.ready.is_some() {
                Err(changed())
            } else {
                Ok(())
            };
        };
        let recovery = vault.open(&dirs.root)?;
        if let Some(stamp) = &mut self.ready {
            let created = stage.created.as_mut().ok_or_else(changed)?;
            if recovery.occupied(&stage.slot)? == occupied
                || (status != Status::Pending && occupied != (status == Status::Completed))
            {
                return Err(changed());
            }
            let actual = if occupied {
                self.input.inspect(&dirs.dst, &self.input.name)?
            } else {
                self.input.inspect(&recovery, &stage.slot)?
            };
            if !actual.matches_recorded(stamp) {
                return Err(changed());
            }
            created.bind_created_permissions(&actual)?;
            *stamp = actual;
        } else if let Some(created) = &mut stage.created {
            let actual = if self.input.kind == Kind::Folder {
                let actual = recovery.inspect_empty_dir(&stage.slot)?;
                if !actual.matches_recorded(created) {
                    return Err(changed());
                }
                actual
            } else {
                recovery.template_prefix(&stage.slot, created, bytes)?
            };
            created.bind_created_permissions(&actual)?;
        } else if !recovery.recovery_empty()? {
            return Err(changed());
        }
        Ok(())
    }
}

impl Desktop {
    pub(super) fn complete_creation(
        &self,
        state: &mut HubState,
        paths: &Paths,
        batch: &mut Batch,
    ) -> Result<()> {
        let dirs = batch.creation_dirs(state, paths, Arc::new(|| true))?;
        let c = batch.creation.as_mut().ok_or_else(invalid)?;
        if c.stage.is_none() {
            c.stage = Some((
                Vault::create(&dirs.root)?.0,
                Staging {
                    slot: uuid(),
                    created: None,
                },
            ));
            self.save_transfer(state, batch)?;
        }
        let c = batch.creation.as_mut().ok_or_else(invalid)?;
        let (vault, stage) = c.stage.as_mut().ok_or_else(changed)?;
        let recovery = vault.open(&dirs.root)?;
        if stage.created.is_none() {
            stage.created = Some(if c.input.kind == Kind::Folder {
                recovery.create_empty_dir_slot(&stage.slot)?
            } else {
                recovery.create_slot(&stage.slot)?
            });
            #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
            if tests::BEFORE_CREATED.take() {
                return Err(changed());
            }
            self.save_transfer(state, batch)?;
        }
        let c = batch.creation.as_mut().ok_or_else(invalid)?;
        if c.ready.is_none() {
            let (_, stage) = c.stage.as_ref().ok_or_else(changed)?;
            let created = stage.created.as_ref().ok_or_else(changed)?;
            c.ready = Some(if c.input.kind == Kind::Folder {
                if !recovery
                    .inspect_empty_dir(&stage.slot)?
                    .matches_recorded(created)
                {
                    return Err(changed());
                }
                created.clone()
            } else {
                recovery.finish_template(&stage.slot, created, &c.input.bytes()?)?
            });
            #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
            if tests::BEFORE_RECEIPT.take() {
                return Err(changed());
            }
            self.save_transfer(state, batch)?;
        }
        #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
        tests::checkpoint();
        let dirs = batch.creation_dirs(state, paths, Arc::new(|| true))?;
        let c = batch.creation.as_mut().ok_or_else(changed)?;
        let occupied = dirs.dst.occupied(&c.input.name)?;
        c.check(&dirs, &[], occupied, Status::Pending, batch.reverse)?;
        let (vault, stage) = c.stage.as_ref().ok_or_else(changed)?;
        let recovery = vault.open(&dirs.root)?;
        let name = &c.input.name;
        let ready = c.ready.as_ref().ok_or_else(changed)?;
        if occupied == batch.reverse {
            let changes = if batch.reverse {
                dirs.dst.move_to(name, &recovery, &stage.slot, ready)?
            } else {
                recovery.move_to(&stage.slot, &dirs.dst, name, ready)?
            };
            self.record_parents(state, batch, changes)?;
        }
        #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
        tests::after_item()?;
        if !batch.inspect_creation(state, paths, Arc::new(|| true))?[0].completed {
            return Err(changed());
        }
        Ok(())
    }
}
