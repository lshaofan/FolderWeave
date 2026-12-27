//! 最终发布只接收已核验的目录句柄、单段名称和副本字节。未知暂存件不认领、不覆盖。
use super::*;
use std::{collections::BTreeMap, io::Write};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageProof {
    directory: Option<String>,
    entries: BTreeMap<String, TransferStamp>,
}
impl PackageProof {
    /// 目录回执按已发布的成员名排序，调用方须先核验整批目录。
    pub fn directory_members(&self) -> Option<&BTreeMap<String, TransferStamp>> {
        self.directory.as_ref().map(|_| &self.entries)
    }
}
#[derive(Debug)]
pub enum DeliveryFailure {
    NotPublished(BrowseError),
    StagingRemains,
    OutputUnrecorded,
}
impl From<BrowseError> for DeliveryFailure {
    fn from(e: BrowseError) -> Self {
        Self::NotPublished(e)
    }
}
const PACKAGE_LIMIT: u64 = 130 * 1024 * 1024;
impl TransferDir {
    pub fn delivery_input(
        &self,
        name: &str,
        verified: impl FnOnce(&TransferStamp) -> bool,
    ) -> Result<(String, Vec<u8>)> {
        self.read_verified(name, 64 * 1024 * 1024, verified)
    }
    fn delivery_write(&self, name: &str, bytes: &[u8], proof: &mut PackageProof) -> Result<()> {
        self.check()?;
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true).follow(FollowSymlinks::No);
        #[cfg(unix)]
        {
            use cap_fs_ext::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = self.dir.open_with(name, &opts)?;
        let mut written = 0;
        let result = (|| -> Result<()> {
            while written < bytes.len() {
                check(&self.permit)?;
                let n = file.write(&bytes[written..bytes.len().min(written + 64 * 1024)])?;
                if n == 0 {
                    return Err(io::Error::from(io::ErrorKind::WriteZero).into());
                }
                written += n;
            }
            file.sync_all()?;
            Ok(())
        })();
        // 即使是满盘短写，也只登记本次句柄实际写入的前缀，清理前仍须核对磁盘字节。
        let stamp = self.stamp(&file.metadata()?, crate::sha256_hex(&bytes[..written]))?;
        if stamp.size != written as u64 {
            return Err(StalePage);
        }
        proof.entries.insert(
            if proof.directory.is_some() {
                name.to_owned()
            } else {
                String::new()
            },
            stamp,
        );
        result
    }
    fn discard_delivery(&self, temp: &str, proof: &PackageProof) -> Result<()> {
        // 在原名核对通过后移入新建的随机隔离名，再次核对。只用持有的父目录句柄，
        // 不遍历清扫其他操作。外来占位、增加的子项和被修改的副本一律保留。
        self.verify_delivery_at(temp, proof)?;
        let isolated = format!(".folderweave-recovery-{}", Uuid::new_v4());
        exclusive(&self.dir, temp, &self.dir, &isolated)?;
        let result = (|| -> Result<()> {
            self.verify_delivery_at(&isolated, proof)?;
            if let Some(key) = &proof.directory {
                let stage = Self::at(
                    safe_fs::open_dir(&self.dir, isolated.as_ref())?,
                    self.permit.clone(),
                )?;
                if stage.key != *key {
                    return Err(StalePage);
                }
                for (entry, expected) in &proof.entries {
                    stage.verify_delivery_file(entry, expected)?;
                    stage.dir.remove_file(entry)?;
                }
                if Self::at(
                    safe_fs::open_dir(&self.dir, isolated.as_ref())?,
                    self.permit.clone(),
                )?
                .key != *key
                {
                    return Err(StalePage);
                }
                self.dir.remove_dir(&isolated)?;
            } else {
                self.dir.remove_file(&isolated)?;
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = exclusive(&self.dir, &isolated, &self.dir, temp);
        }
        result
    }
    fn verify_delivery_file(&self, name: &str, expected: &TransferStamp) -> Result<()> {
        let (file, meta) = safe_fs::open_file(&self.dir, name.as_ref())?;
        if expected.size > PACKAGE_LIMIT || self.stamp(&meta, expected.digest.clone())? != *expected
        {
            return Err(StalePage);
        }
        let (digest, len) = copy_digest(file, io::sink(), expected.size, || (self.permit)())?;
        if len != expected.size
            || self.stamp(&safe_fs::file_metadata(&self.dir, name.as_ref())?, digest)? != *expected
        {
            return Err(StalePage);
        }
        Ok(())
    }
    fn verify_delivery_at(&self, name: &str, proof: &PackageProof) -> Result<()> {
        self.check()?;
        if let Some(key) = &proof.directory {
            let folder = Self::at(
                safe_fs::open_dir(&self.dir, name.as_ref())?,
                self.permit.clone(),
            )?;
            if &folder.key != key || folder.volume != self.volume {
                return Err(StalePage);
            }
            let mut count = 0;
            for entry in folder.dir.entries()? {
                check(&self.permit)?;
                entry?;
                count += 1;
                if count > proof.entries.len() {
                    return Err(StalePage);
                }
            }
            if count != proof.entries.len() {
                return Err(StalePage);
            }
            for (entry, expected) in &proof.entries {
                valid(entry)?;
                exact(&folder.dir, entry, &self.permit)?;
                folder.verify_delivery_file(entry, expected)?;
            }
            if Self::at(
                safe_fs::open_dir(&self.dir, name.as_ref())?,
                self.permit.clone(),
            )?
            .key != *key
            {
                return Err(StalePage);
            }
        } else {
            self.verify_delivery_file(name, proof.entries.get("").ok_or(StalePage)?)?;
        }
        Ok(())
    }
    /// 资料库按单件核验，不因同批其他副本变更而误报，也不读取其他记录。
    pub fn verify_delivery_member(
        &self,
        batch: &str,
        entry: &str,
        proof: &PackageProof,
    ) -> Result<()> {
        valid(batch)?;
        valid(entry)?;
        self.check()?;
        exact(&self.dir, batch, &self.permit)?;
        let folder = Self::at(
            safe_fs::open_dir(&self.dir, batch.as_ref())?,
            self.permit.clone(),
        )?;
        if proof.directory.as_ref() != Some(&folder.key) || folder.volume != self.volume {
            return Err(StalePage);
        }
        exact(&folder.dir, entry, &self.permit)?;
        folder.verify_delivery_file(entry, proof.entries.get(entry).ok_or(StalePage)?)?;
        if Self::at(
            safe_fs::open_dir(&self.dir, batch.as_ref())?,
            self.permit.clone(),
        )?
        .key != folder.key
        {
            return Err(StalePage);
        }
        Ok(())
    }
    pub fn verify_delivery(&self, name: &str, proof: &PackageProof) -> Result<()> {
        valid(name)?;
        exact(&self.dir, name, &self.permit)?;
        self.verify_delivery_at(name, proof)
    }
    pub fn publish_delivery(
        &self,
        name: &str,
        entries: &BTreeMap<String, Vec<u8>>,
        zip: bool,
        ready: impl FnOnce(&PackageProof) -> bool,
        still_bound: impl Fn() -> bool,
    ) -> std::result::Result<PackageProof, DeliveryFailure> {
        self.publish_delivery_with_stage(
            name,
            entries,
            zip,
            |_, proof| ready(proof),
            still_bound,
            || false,
        )
    }

    /// 只接续本机生成的随机目录名。目标有占位或暂存证据不符时保留现场。
    pub fn resume_staged_directory(
        &self,
        name: &str,
        stage: Uuid,
        proof: &PackageProof,
        still_bound: impl Fn() -> bool,
    ) -> std::result::Result<(), DeliveryFailure> {
        self.check()?;
        valid(name)?;
        if self.recovery || proof.directory.is_none() || !still_bound() || self.occupied(name)? {
            return Err(StalePage.into());
        }
        let id = stage.to_string();
        let temp = format!(".folderweave-recovery-{id}");
        let slot = self.recovery(&id, false)?;
        if proof.directory.as_ref() != Some(&slot.key) {
            return Err(StalePage.into());
        }
        self.verify_delivery_at(&temp, proof)?;
        if !still_bound() {
            return Err(StalePage.into());
        }
        exclusive(&self.dir, &temp, &self.dir, name)?;
        if !still_bound()
            || self.sync().is_err()
            || self.verify_delivery(name, proof).is_err()
            || !still_bound()
        {
            return Err(DeliveryFailure::OutputUnrecorded);
        }
        Ok(())
    }

    /// 已记入恢复凭据的暂存件须保留到续试。普通交付沿用失败后核验并清理的策略。
    pub fn publish_delivery_with_stage(
        &self,
        name: &str,
        entries: &BTreeMap<String, Vec<u8>>,
        zip: bool,
        ready: impl FnOnce(&str, &PackageProof) -> bool,
        still_bound: impl Fn() -> bool,
        retain_stage: impl FnOnce() -> bool,
    ) -> std::result::Result<PackageProof, DeliveryFailure> {
        self.check()?;
        valid(name)?;
        if !still_bound()
            || self.recovery
            || self.occupied(name)?
            || entries.is_empty()
            || entries.len() > 103
            || entries.values().map(|b| b.len() as u64).sum::<u64>() > PACKAGE_LIMIT
        {
            return Err(AccessDenied.into());
        }
        let mut keys = std::collections::HashSet::new();
        for entry in entries.keys() {
            valid(entry)?;
            if !keys.insert(Self::name_key(entry)) {
                return Err(AccessDenied.into());
            }
        }
        self.publish_checked(
            name,
            |id, temp, proof| {
                if zip {
                    let data = crate::archive::build_zip_bytes(
                        &entries
                            .iter()
                            .map(|(n, b)| (n.as_str(), b.as_slice()))
                            .collect::<Vec<_>>(),
                    )
                    .map_err(|_| AccessDenied)?;
                    if data.len() as u64 > PACKAGE_LIMIT {
                        return Err(AccessDenied);
                    }
                    self.delivery_write(temp, &data, proof)?;
                } else {
                    let stage = self.recovery(id, true)?;
                    proof.directory = Some(stage.key.clone());
                    for (entry, data) in entries {
                        stage.delivery_write(entry, data, proof)?;
                    }
                    stage.sync()?;
                }
                Ok(())
            },
            ready,
            still_bound,
            retain_stage,
        )
    }

    pub(in crate::browser::project_root) fn publish_report(
        &self,
        name: &str,
        bytes: &[u8],
        verify: impl FnOnce() -> bool,
        still_bound: impl Fn() -> bool,
    ) -> std::result::Result<(), DeliveryFailure> {
        self.check()?;
        valid(name)?;
        if !still_bound()
            || self.recovery
            || self.occupied(name)?
            || bytes.is_empty()
            || bytes.len() as u64 > PACKAGE_LIMIT
        {
            return Err(AccessDenied.into());
        }
        self.publish_checked(
            name,
            |_, temp, proof| self.delivery_write(temp, bytes, proof),
            |_, _| verify(),
            still_bound,
            || false,
        )
        .map(|_| ())
    }

    fn publish_checked(
        &self,
        name: &str,
        fill: impl FnOnce(&str, &str, &mut PackageProof) -> Result<()>,
        ready: impl FnOnce(&str, &PackageProof) -> bool,
        still_bound: impl Fn() -> bool,
        retain_stage: impl FnOnce() -> bool,
    ) -> std::result::Result<PackageProof, DeliveryFailure> {
        let id = Uuid::new_v4().to_string();
        let temp = format!(".folderweave-recovery-{id}");
        let mut proof = PackageProof {
            directory: None,
            entries: BTreeMap::new(),
        };
        let pending = (|| -> Result<()> {
            fill(&id, &temp, &mut proof)?;
            self.verify_delivery_at(&temp, &proof)?;
            if !ready(&id, &proof) || !still_bound() || self.occupied(name)? {
                return Err(StalePage);
            }
            self.verify_delivery_at(&temp, &proof)?;
            // 内容核验可能耗时；不能把此前的目录句柄当作仍在授权树中的证明。
            if !still_bound() {
                return Err(StalePage);
            }
            exclusive(&self.dir, &temp, &self.dir, name)
        })();
        if let Err(error) = pending {
            if retain_stage()
                || !still_bound()
                || (!self
                    .dir
                    .symlink_metadata(&temp)
                    .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
                    && self.discard_delivery(&temp, &proof).is_err())
            {
                return Err(DeliveryFailure::StagingRemains);
            }
            return Err(error.into());
        }
        if !still_bound()
            || self.sync().is_err()
            || self.verify_delivery(name, &proof).is_err()
            || !still_bound()
        {
            return Err(DeliveryFailure::OutputUnrecorded);
        }
        Ok(proof)
    }
}
