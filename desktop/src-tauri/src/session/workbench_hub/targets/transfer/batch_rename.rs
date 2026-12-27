//! C10 只提供依赖顺序；真实移动仍使用受限目录、原件凭据及根内托管位。
use super::*;
use single::Single;
use weave_app::{file_ops::batch_rename::plan_explicit_renames, first_save::rename};
type Paths = BTreeMap<String, PathBuf>;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Renames {
    files: Vec<Single>,
    steps: Vec<Hop>,
    // 始终按正向计划计数。撤销逐步向前回退，重做从零继续。
    cursor: usize,
    vault: Option<Vault>,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Hop {
    index: usize,
    from: Position,
    to: Position,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Position {
    Source,
    Slot,
    Target,
}

impl Position {
    fn locate<'a>(
        self,
        f: &'a Single,
        parent: &'a TransferDir,
        vault: Option<&'a TransferDir>,
    ) -> Result<(&'a TransferDir, &'a str)> {
        Ok(match self {
            Self::Source => (parent, &f.name),
            Self::Target => (parent, f.rename_to.as_deref().ok_or_else(invalid)?),
            Self::Slot => (vault.ok_or_else(changed)?, &f.slot),
        })
    }
}

impl plan::Scans {
    pub(super) fn plan_renames(
        &mut self,
        host: &Desktop,
        s: &str,
        state: &HubState,
        sources: Vec<Place>,
        names: Vec<String>,
        proofs: Option<Vec<String>>,
    ) -> Result<Batch> {
        if !(1..=100).contains(&sources.len())
            || names.len() != sources.len()
            || proofs.as_ref().is_some_and(|v| v.len() != sources.len())
        {
            return Err(invalid());
        }
        let first = &sources[0];
        let mut files = Vec::new();
        let mut batch = None;
        for (index, (p, to)) in sources.iter().zip(names).enumerate() {
            let (dir, stable, row_id) = self.rename_source(host, s, state, first, p)?;
            let mut item = Batch::for_single(p, &dir, stable.clone(), None, Some(to))?;
            if let Some(expected) = &proofs {
                let (actual, _) =
                    self.0[&p.folder_id].rule_input(s, p, &dir, &stable, &row_id, false)?;
                if actual != expected[index] {
                    return Err(changed());
                }
            }
            files.push(item.single.take().ok_or_else(invalid)?);
            batch.get_or_insert(item);
        }
        let mut batch = batch.ok_or_else(invalid)?;
        let steps = Renames::plan(&files, &batch.id)?;
        batch.rename_batch = Some(Renames {
            files,
            steps,
            cursor: 0,
            vault: None,
        });
        Ok(batch)
    }
}

impl Renames {
    fn plan(files: &[Single], id: &str) -> Result<Vec<Hop>> {
        if !(1..=100).contains(&files.len()) {
            return Err(invalid());
        }
        let mut sources = BTreeMap::new();
        let mut targets = BTreeSet::new();
        let mut mappings = Vec::new();
        for (index, f) in files.iter().enumerate() {
            let to = f.rename_to.as_ref().ok_or_else(invalid)?;
            for n in [&f.name, to] {
                originals::check_name(n)?;
                if !rename::valid_file_name(n) {
                    return Err(invalid());
                }
            }
            if f.name == *to
                || sources
                    .insert(TransferDir::name_key(&f.name), &f.name)
                    .is_some()
            {
                return Err(invalid());
            }
            if !targets.insert(TransferDir::name_key(to)) {
                return Err(fault("TARGET_EXISTS"));
            }
            mappings.push((index.to_string(), f.name.clone(), to.clone()));
        }
        // 当平台等价关系比 C10 的大小写图更宽时，不允许规划成直接覆盖。
        for (_, _, to) in &mappings {
            if sources
                .get(&TransferDir::name_key(to))
                .is_some_and(|n| n.to_lowercase() != to.to_lowercase())
            {
                return Err(fault("TARGET_EXISTS"));
            }
        }
        let plan = plan_explicit_renames(id, &mappings, &[]).map_err(|_| invalid())?;
        if !plan.can_execute() {
            return Err(invalid());
        }
        plan.steps
            .into_iter()
            .map(|step| {
                let index = step.record_id.parse::<usize>().map_err(|_| invalid())?;
                let f = files.get(index).ok_or_else(invalid)?;
                let from = if step.from == f.name {
                    Position::Source
                } else {
                    Position::Slot
                };
                let to = if Some(&step.to) == f.rename_to.as_ref() {
                    Position::Target
                } else {
                    Position::Slot
                };
                Ok(Hop { index, from, to })
            })
            .collect()
    }

    fn next_at(&self, cursor: usize, reverse: bool) -> Option<(Hop, usize)> {
        if reverse {
            let next = cursor.checked_sub(1)?;
            self.steps.get(next).map(|h| {
                (
                    Hop {
                        index: h.index,
                        from: h.to,
                        to: h.from,
                    },
                    next,
                )
            })
        } else {
            self.steps.get(cursor).map(|h| (*h, cursor + 1))
        }
    }
    fn positions(&self, cursor: usize) -> Result<Vec<Position>> {
        let mut pos = vec![Position::Source; self.files.len()];
        for h in self.steps.get(..cursor).ok_or_else(changed)? {
            if pos[h.index] != h.from {
                return Err(changed());
            }
            pos[h.index] = h.to;
        }
        Ok(pos)
    }
    fn current(
        &self,
        dir: &TransferDir,
        vault: Option<&TransferDir>,
        cursor: usize,
    ) -> Result<Vec<Position>> {
        let positions = self.positions(cursor)?;
        for (f, pos) in self.files.iter().zip(&positions) {
            let (parent, name) = pos.locate(f, dir, vault)?;
            if !parent.inspect(name)?.matches_recorded(&f.proof) {
                return Err(changed());
            }
        }
        Ok(positions)
    }
    fn items(
        &mut self,
        place: &Place,
        dir: &TransferDir,
        reverse: bool,
        resuming: bool,
    ) -> Result<Vec<Item>> {
        let vault = self.vault.as_ref().map(|v| v.open(dir)).transpose()?;
        let positions = match self.current(dir, vault.as_ref(), self.cursor) {
            Ok(p) => p,
            Err(_) if resuming => {
                // 只有排他移动已完成、进度回执尚未落盘这一跳可以补认。全批所有实体必须一致。
                let (_, next) = self.next_at(self.cursor, reverse).ok_or_else(changed)?;
                let positions = self.current(dir, vault.as_ref(), next)?;
                self.cursor = next;
                positions
            }
            Err(_) => return Err(changed()),
        };
        let mut occupied = BTreeMap::new();
        for (f, pos) in self.files.iter().zip(&positions) {
            if *pos != Position::Slot {
                let (_, n) = pos.locate(f, dir, vault.as_ref())?;
                occupied.insert(TransferDir::name_key(n), n);
            }
        }
        let mut items = Vec::new();
        for (f, pos) in self.files.iter().zip(&positions) {
            let to = f.rename_to.as_ref().ok_or_else(invalid)?;
            let name = if reverse { &f.name } else { to };
            let completed = *pos
                == if reverse {
                    Position::Source
                } else {
                    Position::Target
                };
            // 大小写敏感卷可以同时存在等价键的两个拼写。若目标拼写单独在位，不能当作本批的来源。
            let blocked = match occupied.get(&TransferDir::name_key(name)) {
                Some(own) => *own != name && dir.spelled(name)?,
                None => dir.occupied(name).unwrap_or(true),
            };
            let conflict = blocked.then_some("TARGET_EXISTS");
            // 仅返回业务两端，绝不返回私有托管槽名。
            items.push(Item {
                source: Some(Route::from_place(place, Some(&f.name))),
                create_kind: None,
                destination: Route::from_place(place, Some(to)),
                name: to.clone(),
                size: f.proof.size,
                cross_volume: false,
                completed,
                conflict,
            });
        }
        Ok(items)
    }
}

impl Batch {
    pub(super) fn singles(&self) -> impl Iterator<Item = &Single> {
        self.single
            .iter()
            .chain(self.rename_batch.iter().flat_map(|b| &b.files))
    }
    pub(super) fn singles_mut(&mut self) -> impl Iterator<Item = &mut Single> {
        self.single
            .iter_mut()
            .chain(self.rename_batch.iter_mut().flat_map(|b| &mut b.files))
    }
    pub(super) fn inspect_renames(
        &mut self,
        state: &HubState,
        paths: &Paths,
        permit: Permit,
    ) -> Result<Vec<Item>> {
        let dir = self.single_dir(state, paths, permit)?;
        let b = self.rename_batch.as_mut().ok_or_else(invalid)?;
        if self.action != FileOpKind::Rename
            || self.single.is_some()
            || self.creation.is_some()
            || !self.steps.is_empty()
            || b.steps != Renames::plan(&b.files, &self.id)?
            || b.files
                .iter()
                .any(|f| Route::from_place(&self.destination, Some(&f.name)).rel_path != f.original)
        {
            return Err(invalid());
        }
        b.items(
            &self.destination,
            &dir,
            self.reverse,
            self.status == Status::Pending && !self.requests.is_empty(),
        )
    }
    pub(super) fn hold_renames(
        &self,
        state: &HubState,
        paths: &Paths,
        permit: Permit,
    ) -> Result<Vec<fs::File>> {
        let Some(b) = &self.rename_batch else {
            return Ok(Vec::new());
        };
        let dir = self.single_dir(state, paths, permit)?;
        let vault = b.vault.as_ref().map(|v| v.open(&dir)).transpose()?;
        b.files
            .iter()
            .zip(b.positions(b.cursor)?)
            .map(|(f, pos)| {
                let (p, n) = pos.locate(f, &dir, vault.as_ref())?;
                Ok(p.hold_file(n, &f.proof)?)
            })
            .collect()
    }
}

impl Desktop {
    pub(super) fn complete_renames(
        &self,
        state: &mut HubState,
        paths: &Paths,
        batch: &mut Batch,
    ) -> Result<()> {
        let dir = batch.single_dir(state, paths, Arc::new(|| true))?;
        let b = batch.rename_batch.as_mut().ok_or_else(invalid)?;
        if b.files.iter().any(|f| f.snapshot_id.is_none()) {
            return Err(fault("SNAPSHOT_REQUIRED"));
        }
        if b.vault.is_none() && b.steps.iter().any(|h| h.to == Position::Slot) {
            b.vault = Some(Vault::allocate(&dir, true)?.0);
            self.save_transfer(state, batch)?;
        }
        loop {
            let b = batch.rename_batch.as_ref().ok_or_else(invalid)?;
            let Some((hop, next)) = b.next_at(b.cursor, batch.reverse) else {
                break;
            };
            #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
            tests::checkpoint();
            let fresh = batch.single_dir(state, paths, Arc::new(|| true))?;
            let vault = b.vault.as_ref().map(|v| v.open(&fresh)).transpose()?;
            let file = &b.files[hop.index];
            let (src, from) = hop.from.locate(file, &fresh, vault.as_ref())?;
            let (dst, to) = hop.to.locate(file, &fresh, vault.as_ref())?;
            let changes = src.move_to(from, dst, to, &file.proof)?;
            self.record_parents(state, batch, changes)?;
            #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
            tests::after_item()?;
            batch.rename_batch.as_mut().ok_or_else(invalid)?.cursor = next;
            self.save_transfer(state, batch)?;
        }
        if !batch
            .inspect_renames(state, paths, Arc::new(|| true))?
            .iter()
            .all(|i| i.completed && i.conflict.is_none())
        {
            return Err(changed());
        }
        Ok(())
    }
}

impl plan::Scans {
    pub(super) fn rename_records(
        &self,
        inner: &mut Inner,
        s: &str,
        batch: &Batch,
        publish: bool,
    ) -> Result<()> {
        use weave_app::browser::catalog::{RenameHop, RenameRecord};
        let Some(b) = &batch.rename_batch else {
            return Ok(());
        };
        let src = self.0.get(&batch.destination.folder_id).ok_or_else(stale)?;
        let mut q = src.q.clone();
        q.kind = TargetKind::File;
        let scope = q.scope(&src.scan.root.1)?;
        let wanted: BTreeSet<_> = b.files.iter().map(|f| &f.stable_id).collect();
        let mut map = HashMap::new();
        for r in src.scan.view.records.iter().filter(|r| r.kind == "file") {
            for id in
                std::iter::once(&r.id).chain(src.scan.aliases.get(&r.id).into_iter().flatten())
            {
                let stable = record_identity(&scope, id);
                if wanted.contains(&stable) && map.insert(stable, &r.id).is_some() {
                    return Err(changed());
                }
            }
        }
        let updates = b
            .files
            .iter()
            .map(|f| {
                Ok(RenameRecord {
                    id: map.get(&f.stable_id).ok_or_else(changed)?,
                    name: if batch.reverse {
                        &f.name
                    } else {
                        f.rename_to.as_ref().ok_or_else(invalid)?
                    },
                    proof: &f.proof,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        // 与执行器共用方向和游标。中断后已核实的首跳不会计第二次。
        let mut hops = Vec::new();
        let mut cursor = b.cursor;
        while let Some((hop, next)) = b.next_at(cursor, batch.reverse) {
            let id = updates[hop.index].id;
            hops.push(if hop.to == Position::Slot {
                RenameHop::ToVault(id)
            } else {
                RenameHop::ToFinal(id)
            });
            cursor = next;
        }
        src.scan.catalog.transfer_renames(
            &src.scan.browser,
            inner.store()?,
            s,
            (&batch.destination.rel_path, &updates),
            &hops,
            publish,
        )?;
        Ok(())
    }
}
