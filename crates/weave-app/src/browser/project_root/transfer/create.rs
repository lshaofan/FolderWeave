//! 只在私有恢复位初始化新件。确认字节前缀或空目录身份后才允许排他发布。
use super::*;
use crate::file_ops::sha256_bytes;

impl TransferStamp {
    pub fn matches_directory(&self, key: &str) -> bool {
        self.digest == "directory" && self.identity == key
    }
}

impl TransferDir {
    pub fn create_empty_dir_slot(&self, name: &str) -> Result<TransferStamp> {
        valid(name)?;
        if !self.recovery_empty()? || Uuid::parse_str(name).is_err() {
            return Err(AccessDenied);
        }
        self.dir.create_dir(name)?;
        self.sync()?;
        self.inspect_empty_dir(name)
    }

    pub fn inspect_empty_dir(&self, name: &str) -> Result<TransferStamp> {
        self.check()?;
        valid(name)?;
        exact(&self.dir, name, &self.permit)?;
        let dir = safe_fs::open_dir(&self.dir, name.as_ref())?;
        let m = dir.dir_metadata()?;
        if m.ino() == 0
            || m.created().is_err()
            || m.permissions().readonly()
            || volume(&dir)?.0 != self.volume
            || dir.entries()?.next().transpose()?.is_some()
        {
            return Err(AccessDenied);
        }
        let now = self.dir.symlink_metadata(name)?;
        if !now.is_dir()
            || now.dev() != m.dev()
            || now.ino() != m.ino()
            || permission_mode(&now) != permission_mode(&m)
            || now.modified()? != m.modified()?
        {
            return Err(StalePage);
        }
        self.directory_stamp(&m)
    }

    pub(super) fn parent_stamp(&self) -> Result<TransferStamp> {
        let stamp = self.directory_stamp(&self.dir.dir_metadata()?)?;
        if !stamp.matches_directory(self.key()) {
            return Err(StalePage);
        }
        Ok(stamp)
    }

    fn directory_stamp(&self, m: &Metadata) -> Result<TransferStamp> {
        Ok(TransferStamp {
            identity: root_keys(m, &self.volume).0,
            mode: permission_mode(m),
            modified: m
                .modified()?
                .into_std()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| StalePage)?
                .as_nanos(),
            size: 0,
            digest: "directory".to_owned(),
        })
    }
    pub(super) fn inspect_for_move(
        &self,
        name: &str,
        expected: &TransferStamp,
    ) -> Result<TransferStamp> {
        if expected.digest == "directory" {
            self.inspect_empty_dir(name)
        } else {
            self.inspect(name)
        }
    }

    pub fn template_prefix(
        &self,
        name: &str,
        created: &TransferStamp,
        bytes: &[u8],
    ) -> Result<TransferStamp> {
        if !self.recovery
            || Uuid::parse_str(name).is_err()
            || created.size != 0
            || bytes.len() > 1024 * 1024
        {
            return Err(AccessDenied);
        }
        let current = self.inspect(name)?;
        if !current.matches_created(created)
            || current.size > bytes.len() as u64
            || current.digest != sha256_bytes(&bytes[..current.size as usize])
        {
            return Err(StalePage);
        }
        Ok(current)
    }

    pub fn finish_template(
        &self,
        name: &str,
        created: &TransferStamp,
        bytes: &[u8],
    ) -> Result<TransferStamp> {
        use std::io::Write;
        let current = self.template_prefix(name, created, bytes)?;
        let mut options = OpenOptions::new();
        options.append(true).follow(FollowSymlinks::No);
        #[cfg(unix)]
        {
            use cap_fs_ext::OpenOptionsExt;
            options.custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY);
        }
        let mut file = self.dir.open_with(name, &options)?;
        if self.stamp(&file.metadata()?, current.digest.clone())? != current {
            return Err(StalePage);
        }
        file.write_all(&bytes[current.size as usize..])?;
        file.sync_all()?;
        self.sync()?;
        let proof = self.template_prefix(name, created, bytes)?;
        if proof.size != bytes.len() as u64
            || self.stamp(&file.metadata()?, proof.digest.clone())? != proof
        {
            return Err(StalePage);
        }
        Ok(proof)
    }
}
