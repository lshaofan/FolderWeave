//! 整个写入、发布、恢复过程都在现有工作台会话锁内。只有本空间自己的单个
//! 待提交清单可触发回收；从不枚举附件目录，也不从交换包或备份接收清单。
use super::*;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Claim {
    attachment: String,
    object: String,
    stamp: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    space: String,
    package: String,
    files: Vec<Claim>,
}
fn path(h: &Desktop, space: &str) -> PathBuf {
    h.root
        .join("hub-state")
        .join(format!(".handoff-{}.pending", sha256_hex(space.as_bytes())))
}
fn remains() -> Error {
    fault("HANDOFF_STAGING_REMAINS")
}

pub(in crate::session::workbench_hub) fn recover(h: &Desktop, st: &HubState) -> Result<()> {
    recover_for(h, st, None)
}
fn recover_for(h: &Desktop, st: &HubState, incoming: Option<&str>) -> Result<()> {
    let marker = path(h, &st.space_id);
    match fs::symlink_metadata(&marker) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Ok(m) if m.is_file() && m.len() < 128 * 1024 => (),
        _ => return Err(remains()),
    }
    let raw = fs::read(&marker).map_err(|_| remains())?;
    let list: Manifest = serde_json::from_slice(&raw).map_err(|_| remains())?;
    if list.space != st.space_id
        || list.files.len() > 100
        || Uuid::parse_str(&list.package).is_err()
    {
        return Err(remains());
    }
    if !st.handoff.records.contains_key(&list.package) {
        let retained: BTreeSet<_> = st
            .handoff
            .records
            .values()
            .chain(
                st.handoff
                    .checkpoints
                    .values()
                    .filter_map(|c| c.suspended.as_ref()),
            )
            .flat_map(|r| r.links.values())
            .flat_map(|l| l.files.iter().map(|a| &a.object_id))
            .collect();
        let mut changed = false;
        for claim in list.files {
            if retained.contains(&claim.object) {
                continue;
            }
            let scope = ImageScope {
                root: &h.root,
                space: &list.space,
                project: &list.package,
                card: &claim.attachment,
            };
            changed |= scope.discard_handoff(&claim.object, &claim.stamp).is_err();
        }
        if changed {
            // 换件证据留存，不处理该对象。其他包只可使用自己独立的内容键。
            if incoming.is_some_and(|id| id != list.package)
                && fs::read(&marker).is_ok_and(|b| b == raw)
            {
                let archive = marker.with_extension(format!("{}.unverified", sha256_hex(&raw)));
                if fs::read(&archive).is_ok_and(|b| b == raw)
                    || fs::hard_link(&marker, archive).is_ok()
                {
                    return Ok(());
                }
            }
            return Err(remains());
        }
    }
    if fs::read(&marker).map_err(|_| remains())? != raw {
        return Err(remains());
    }
    fs::remove_file(marker).map_err(|_| remains())
}

pub(super) struct Journal<'a> {
    h: &'a Desktop,
    list: Manifest,
}
impl<'a> Journal<'a> {
    pub(super) fn begin(h: &'a Desktop, st: &HubState, package: &str) -> Result<Self> {
        recover_for(h, st, Some(package))?;
        Ok(Self {
            h,
            list: Manifest {
                space: st.space_id.clone(),
                package: package.into(),
                files: vec![],
            },
        })
    }
    pub(super) fn write(&mut self, asset: &Asset, st: &HubState, bytes: &[u8]) -> Result<String> {
        let marker = path(self.h, &st.space_id);
        asset
            .scope(self.h, &st.space_id)
            .stage_handoff(bytes, |id, stamp| {
                self.list.files.push(Claim {
                    attachment: asset.info.id.clone(),
                    object: id.into(),
                    stamp: stamp.into(),
                });
                atomic_write_json(&marker, &self.list)
                    .map_err(|_| std::io::Error::from(std::io::ErrorKind::Other))?;
                #[cfg(unix)]
                fs::File::open(marker.parent().ok_or(std::io::ErrorKind::NotFound)?)?.sync_all()?;
                Ok(())
            })
            .map_err(|err| {
                if err.kind() == std::io::ErrorKind::AlreadyExists {
                    remains()
                } else {
                    WorkspaceError::StorageError.into()
                }
            })
    }
    fn marker_matches(&self) -> bool {
        fs::read(path(self.h, &self.list.space))
            .ok()
            .is_some_and(|data| serde_json::to_vec_pretty(&self.list).is_ok_and(|r| r == data))
    }
    pub(super) fn verify(&self) -> Result<()> {
        if !self.list.files.is_empty() && !self.marker_matches() {
            return Err(remains());
        }
        for claim in &self.list.files {
            ImageScope {
                root: &self.h.root,
                space: &self.list.space,
                project: &self.list.package,
                card: &claim.attachment,
            }
            .verify_handoff(&claim.object, &claim.stamp)
            .map_err(|_| remains())?;
        }
        Ok(())
    }
    pub(super) fn committed(mut self) {
        if !self.list.files.is_empty() {
            if self.marker_matches() {
                let _ = fs::remove_file(path(self.h, &self.list.space));
            }
            self.list.files.clear();
        }
    }
}
impl Drop for Journal<'_> {
    fn drop(&mut self) {
        if !self.list.files.is_empty() {
            if let Ok(state) = self.h.load_hub_state_raw(&self.list.space) {
                let _ = recover(self.h, &state);
            }
        }
    }
}
