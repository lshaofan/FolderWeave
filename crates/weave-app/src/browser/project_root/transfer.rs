//! 真实传输的目录句柄。只允许经过验证的本地卷及独占发布，不自动删除未知文件。
use super::{repository_marker, root_identity, root_keys, BrowseError, Dir, Metadata};
use crate::{
    browser::{is_private, open_saved_dir_checked},
    file_ops::{transfer::copy_digest, validate_entry_name},
    safe_fs,
};
use cap_fs_ext::{FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
use cap_std::fs::OpenOptions;
use serde::{Deserialize, Serialize};
use std::{io, path::Path, sync::Arc};
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

mod create;
mod delivery;
pub use delivery::{DeliveryFailure, PackageProof};

type Permit = Arc<dyn Fn() -> bool + Send + Sync>;
fn check(permit: &Permit) -> Result<()> {
    if permit() {
        Ok(())
    } else {
        Err(AccessDenied)
    }
}

// APFS 和 HFS+ 可接受大小写别名。核对枚举到的真实拼写，仅容许规范等价的 Unicode。
fn exact(dir: &Dir, name: &str, permit: &Permit) -> Result<()> {
    check(permit)?;
    let mut entries = dir.entries()?;
    for _ in 0..100_000 {
        check(permit)?;
        let Some(entry) = entries.next() else { break };
        let actual = entry?.file_name();
        if actual == name
            || (!name.is_ascii() && actual.to_str().is_some_and(|n| n.nfc().eq(name.nfc())))
        {
            return Ok(());
        }
    }
    Err(StalePage)
}

type Result<T> = std::result::Result<T, BrowseError>;
use BrowseError::{AccessDenied, StalePage};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransferStamp {
    identity: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mode: Option<u32>,
    modified: u128,
    pub size: u64,
    digest: String,
}
#[cfg(unix)]
fn permission_mode(meta: &Metadata) -> Option<u32> {
    use cap_std::fs::PermissionsExt;
    Some(meta.permissions().mode() & 0o7777)
}
#[cfg(not(unix))]
fn permission_mode(_: &Metadata) -> Option<u32> {
    None
}
impl TransferStamp {
    pub fn matches_snapshot(&self, sha256: &str, size: u64) -> bool {
        self.size == size && self.digest == sha256
    }
    pub(crate) fn matches_record_identity(
        &self,
        volume: &[u8],
        number: u64,
        created: i128,
    ) -> bool {
        self.identity == super::object_keys(volume, number, Some(created)).0
    }
    pub fn same_identity(&self, other: &Self) -> bool {
        self.identity == other.identity
    }
    pub fn same_permissions(&self, other: &Self) -> bool {
        self.mode == other.mode
    }
    // 仅旧日志可能缺失权限。实际文件的身份、时间、大小和摘要仍须全部相同。
    fn matches_created(&self, recorded: &Self) -> bool {
        self.same_identity(recorded) && (recorded.mode.is_none() || self.same_permissions(recorded))
    }
    // 旧创建槽可能已有部分模板字节。验证原身份后只补权限，保留创建时的空件凭据。
    pub fn bind_created_permissions(&mut self, verified: &Self) -> Result<()> {
        if !verified.matches_created(self) {
            return Err(StalePage);
        }
        self.mode = verified.mode;
        Ok(())
    }
    pub fn matches_recorded(&self, recorded: &Self) -> bool {
        self.matches_created(recorded)
            && self.modified == recorded.modified
            && self.same_content(recorded)
    }
    pub fn same_content(&self, other: &Self) -> bool {
        self.size == other.size && self.digest == other.digest
    }
}

pub struct TransferDir {
    granted_root: Option<Dir>,
    recovery: bool,
    permit: Permit,
    dir: Dir,
    volume: Vec<u8>,
    key: String,
    remaining: u64,
}
fn valid(name: &str) -> Result<()> {
    if name.starts_with('.') || is_private(name.as_ref()) || validate_entry_name(name).is_err() {
        return Err(AccessDenied);
    }
    Ok(())
}
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn volume(dir: &Dir) -> Result<(Vec<u8>, u64)> {
    use std::os::fd::AsRawFd;
    let (id, true) = super::macos::contact_volume(dir).ok_or(AccessDenied)? else {
        return Err(AccessDenied);
    };
    let mut stat = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: 使用仍由 dir 持有的句柄，成功后才访问结果。
    let stat = unsafe {
        if libc::fstatfs(dir.as_raw_fd(), stat.as_mut_ptr()) != 0 {
            return Err(AccessDenied);
        }
        stat.assume_init()
    };
    Ok((id, stat.f_bavail.saturating_mul(u64::from(stat.f_bsize))))
}
#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
fn volume(_: &Dir) -> Result<(Vec<u8>, u64)> {
    Err(AccessDenied)
}

impl TransferDir {
    /// 批内目的名称和跨批次的两端预留使用同一键。恢复时仍按实际拼写及原件身份核验。
    pub fn name_key(name: &str) -> String {
        // APFS 会合并尾形 ς、长 ſ、连字及多字符大小写映射。预留宁可保守，
        // 先分解再双向展开（含 ẞ → ß → SS），不把此键用作实际打开文件的凭据。
        name.nfd()
            .flat_map(char::to_lowercase)
            .flat_map(char::to_uppercase)
            .flat_map(char::to_lowercase)
            .nfc()
            .collect()
    }

    pub fn open(root: &Path, root_key: &str, parts: &[String]) -> Result<Self> {
        Self::open_while(root, root_key, parts, Arc::new(|| true))
    }
    pub fn open_while(
        root: &Path,
        root_key: &str,
        parts: &[String],
        permit: Permit,
    ) -> Result<Self> {
        check(&permit)?;
        let canonical = root.canonicalize()?;
        let mut dir =
            open_saved_dir_checked(&canonical, |dir| !permit() || repository_marker(dir))?;
        if root_identity(&dir, &dir.dir_metadata()?).0 != root_key || repository_marker(&dir) {
            return Err(AccessDenied);
        }
        let (disk, _) = volume(&dir)?;
        let granted_root = (!parts.is_empty()).then(|| dir.try_clone()).transpose()?;
        for part in parts {
            check(&permit)?;
            valid(part)?;
            exact(&dir, part, &permit)?;
            dir = safe_fs::open_dir(&dir, part.as_ref())?;
            if repository_marker(&dir) || volume(&dir)?.0 != disk {
                return Err(AccessDenied);
            }
        }
        let mut result = Self::at(dir, permit)?;
        result.granted_root = granted_root;
        Ok(result)
    }
    pub(super) fn at(dir: Dir, permit: Permit) -> Result<Self> {
        check(&permit)?;
        let meta = dir.dir_metadata()?;
        let (volume, remaining) = volume(&dir)?;
        if repository_marker(&dir)
            || meta.ino() == 0
            || meta.created().is_err()
            || meta.permissions().readonly()
        {
            return Err(AccessDenied);
        }
        let key = root_keys(&meta, &volume).0;
        Ok(Self {
            granted_root: None,
            recovery: false,
            permit,
            dir,
            key,
            volume,
            remaining,
        })
    }
    pub fn key(&self) -> &str {
        &self.key
    }
    pub fn volume(&self) -> &[u8] {
        &self.volume
    }
    pub fn remaining(&self) -> u64 {
        self.remaining
    }
    fn sync(&self) -> Result<()> {
        self.dir.try_clone()?.into_std_file().sync_all()?;
        Ok(())
    }
    fn check(&self) -> Result<()> {
        if Self::at(self.dir.try_clone()?, self.permit.clone())?.key != self.key {
            return Err(StalePage);
        }
        Ok(())
    }
    /// 新建目录作为传输父级时，不得让恢复区占据该目录。只重新使用检查过的同卷授权根。
    pub fn recovery_at_root(&self, id: &str, create: bool) -> Result<Self> {
        self.check()?;
        let Some(granted) = self.granted_root.as_ref() else {
            // 同一目录也可能单独被选为根。该授权不可越过根向上创建恢复位。
            return self.recovery(id, create);
        };
        let dir = granted.try_clone()?;
        let root = Self::at(dir, self.permit.clone())?;
        if root.volume != self.volume {
            return Err(AccessDenied);
        }
        root.recovery(id, create)
    }
    pub fn recovery(&self, id: &str, create: bool) -> Result<Self> {
        self.check()?;
        let id = Uuid::parse_str(id).map_err(|_| AccessDenied)?;
        let name = format!(".folderweave-recovery-{id}");
        if create {
            #[cfg(unix)]
            {
                use std::{ffi::CString, os::fd::AsRawFd};
                let n = CString::new(name.as_bytes()).map_err(|_| AccessDenied)?;
                // SAFETY: 固定单段、无链接、不可复用的恢复目录。仅所有者可打开。
                if unsafe { libc::mkdirat(self.dir.as_raw_fd(), n.as_ptr(), 0o700) } != 0 {
                    return Err(io::Error::last_os_error().into());
                }
                self.sync()?;
            }
            #[cfg(not(unix))]
            return Err(AccessDenied);
        }
        exact(&self.dir, &name, &self.permit)?;
        let dir = safe_fs::open_dir(&self.dir, name.as_ref())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let meta = dir.try_clone()?.into_std_file().metadata()?;
            // SAFETY: geteuid 无参数，不访问外部缓冲区。
            if meta.mode() & 0o077 != 0 || meta.uid() != unsafe { libc::geteuid() } {
                return Err(AccessDenied);
            }
        }
        let mut child = Self::at(dir, self.permit.clone())?;
        child.recovery = true;
        if child.volume != self.volume {
            return Err(AccessDenied);
        }
        Ok(child)
    }
    /// 大小写中转先核实目录内的实际拼写。非精确别名仍由排他发布阻断。
    pub fn spelled(&self, name: &str) -> Result<bool> {
        valid(name)?;
        let mut entries = self.dir.entries()?;
        for _ in 0..100_000 {
            check(&self.permit)?;
            let Some(entry) = entries.next() else {
                return Ok(false);
            };
            if entry?.file_name() == name {
                return Ok(true);
            }
        }
        Err(AccessDenied)
    }
    pub fn occupied(&self, name: &str) -> Result<bool> {
        check(&self.permit)?;
        valid(name)?;
        match self.dir.symlink_metadata(name) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e.into()),
            Ok(_) => {
                exact(&self.dir, name, &self.permit)?;
                Ok(true)
            }
        }
    }
    fn stamp(&self, m: &Metadata, digest: String) -> Result<TransferStamp> {
        if !m.is_file()
            || m.nlink() != 1
            || m.ino() == 0
            || m.created().is_err()
            || m.dev() != self.dir.dir_metadata()?.dev()
            || m.permissions().readonly()
        {
            return Err(AccessDenied);
        }
        Ok(TransferStamp {
            identity: root_keys(m, &self.volume).0,
            mode: permission_mode(m),
            modified: m
                .modified()?
                .into_std()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| StalePage)?
                .as_nanos(),
            size: m.len(),
            digest,
        })
    }
    /// 与 C06 相同，排他持有实际源文件直到操作和历史提交。拒绝已被其他进程锁住的原件。
    pub fn hold_file(&self, name: &str, expected: &TransferStamp) -> Result<std::fs::File> {
        self.check()?;
        valid(name)?;
        exact(&self.dir, name, &self.permit)?;
        let (file, meta) = safe_fs::open_file(&self.dir, name.as_ref())?;
        let held = file.into_std();
        held.try_lock().map_err(|_| StalePage)?;
        if !self
            .stamp(&meta, expected.digest.clone())?
            .matches_recorded(expected)
            || !self
                .stamp(
                    &safe_fs::file_metadata(&self.dir, name.as_ref())?,
                    expected.digest.clone(),
                )?
                .matches_recorded(expected)
        {
            return Err(StalePage);
        }
        Ok(held)
    }
    /// 规则预演不做内容散列。文件身份、权限、修改时间和状态变更时间绑定同一打开句柄。
    /// 只有调用方核对目录记录且明确选择拍摄日期后才读 JPEG 头。
    pub fn rename_rule_input(
        &self,
        name: &str,
        header: bool,
        verified: impl FnOnce(&TransferStamp) -> bool,
    ) -> Result<(String, Vec<u8>)> {
        self.read_verified(name, if header { 512 * 1024 } else { 0 }, verified)
    }
    fn read_verified(
        &self,
        name: &str,
        limit: u64,
        verified: impl FnOnce(&TransferStamp) -> bool,
    ) -> Result<(String, Vec<u8>)> {
        use io::Read;
        self.check()?;
        valid(name)?;
        let (mut file, metadata) = safe_fs::open_file(&self.dir, name.as_ref())?;
        let fingerprint = |meta: &Metadata| -> Result<_> {
            #[cfg(unix)]
            let changed = (
                cap_std::fs::MetadataExt::ctime(meta),
                cap_std::fs::MetadataExt::ctime_nsec(meta),
            );
            #[cfg(not(unix))]
            let changed = ();
            Ok((self.stamp(meta, String::new())?, changed))
        };
        let initial = fingerprint(&metadata)?;
        if initial.0.size > 64 * 1024 * 1024 || !verified(&initial.0) {
            return Err(AccessDenied);
        }
        let mut bytes = Vec::new();
        if limit > 0 {
            let mut buf = [0u8; 16384];
            let limit = initial.0.size.min(limit) as usize;
            while bytes.len() < limit {
                check(&self.permit)?;
                let count = buf.len().min(limit - bytes.len());
                file.read_exact(&mut buf[..count])?;
                bytes.extend_from_slice(&buf[..count]);
            }
        }
        check(&self.permit)?;
        if initial != fingerprint(&safe_fs::file_metadata(&self.dir, name.as_ref())?)? {
            return Err(StalePage);
        }
        let key = serde_json::to_vec(&initial).map_err(|_| StalePage)?;
        Ok((crate::sha256_hex(&key), bytes))
    }

    pub fn inspect(&self, name: &str) -> Result<TransferStamp> {
        Ok(self.inspect_with_metadata(name)?.0)
    }
    pub(crate) fn inspect_with_metadata(&self, name: &str) -> Result<(TransferStamp, Metadata)> {
        self.check()?;
        valid(name)?;
        exact(&self.dir, name, &self.permit)?;
        let (file, metadata) = safe_fs::open_file(&self.dir, name.as_ref())?;
        self.stamp(&metadata, String::new())?;
        if metadata.len() > 64 * 1024 * 1024 {
            return Err(AccessDenied);
        }
        let (digest, size) = copy_digest(file, io::sink(), metadata.len(), || (self.permit)())?;
        check(&self.permit)?;
        exact(&self.dir, name, &self.permit)?;
        let proof = self.stamp(&metadata, digest)?;
        if size != proof.size
            || self.stamp(
                &safe_fs::file_metadata(&self.dir, name.as_ref())?,
                proof.digest.clone(),
            )? != proof
        {
            return Err(StalePage);
        }
        Ok((proof, metadata))
    }
    pub fn recovery_empty(&self) -> Result<bool> {
        self.check()?;
        if !self.recovery {
            return Err(AccessDenied);
        }
        Ok(self.dir.entries()?.next().transpose()?.is_none())
    }

    /// 仅在专用恢复区创建空槽。持久化返回的创建凭据后才能写入原件内容。
    pub fn create_slot(&self, name: &str) -> Result<TransferStamp> {
        valid(name)?;
        if !self.recovery_empty()? || Uuid::parse_str(name).is_err() {
            return Err(AccessDenied);
        }
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true).follow(FollowSymlinks::No);
        #[cfg(unix)]
        {
            use cap_fs_ext::OpenOptionsExt;
            opts.mode(0o600);
        }
        let file = self.dir.open_with(name, &opts)?;
        file.sync_all()?;
        self.sync()?;
        let proof = self.inspect(name)?;
        if proof.size != 0 || self.stamp(&file.metadata()?, proof.digest.clone())? != proof {
            return Err(StalePage);
        }
        Ok(proof)
    }

    /// 仅承认同一空槽身份、且逐字节可由原件前缀证明的中断内容。
    pub fn slot_prefix(
        &self,
        name: &str,
        created: &TransferStamp,
        src: &Self,
        from: &str,
        expected: &TransferStamp,
    ) -> Result<TransferStamp> {
        use std::io::Read;
        self.check()?;
        if !self.recovery || Uuid::parse_str(name).is_err() || created.size != 0 {
            return Err(AccessDenied);
        }
        let now = self.stamp(
            &safe_fs::file_metadata(&self.dir, name.as_ref())?,
            String::new(),
        )?;
        if !now.matches_created(created) || now.size > expected.size {
            return Err(StalePage);
        }
        let current = self.inspect(name)?;
        if !current.matches_created(created) || current.size > expected.size {
            return Err(StalePage);
        }
        if current.size == expected.size {
            if !current.same_content(expected) {
                return Err(StalePage);
            }
        } else if current.size > 0 {
            src.check()?;
            exact(&src.dir, from, &src.permit)?;
            let (file, m) = safe_fs::open_file(&src.dir, from.as_ref())?;
            if !src
                .stamp(&m, expected.digest.clone())?
                .matches_recorded(expected)
            {
                return Err(StalePage);
            }
            let (digest, count) =
                copy_digest(file.take(current.size), io::sink(), current.size, || {
                    (self.permit)() && (src.permit)()
                })?;
            if count != current.size || digest != current.digest {
                return Err(StalePage);
            }
        }
        Ok(current)
    }
    pub fn finish_slot(
        &self,
        name: &str,
        created: &TransferStamp,
        src: &Self,
        from: &str,
        expected: &TransferStamp,
    ) -> Result<TransferStamp> {
        use std::io::{Seek, SeekFrom};
        if !src.inspect(from)?.matches_recorded(expected) {
            return Err(StalePage);
        }
        let current = self.slot_prefix(name, created, src, from, expected)?;
        let mut opts = OpenOptions::new();
        opts.append(true).follow(FollowSymlinks::No);
        #[cfg(unix)]
        {
            use cap_fs_ext::OpenOptionsExt;
            opts.custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY);
        }
        let mut target = self.dir.open_with(name, &opts)?;
        if self.stamp(&target.metadata()?, current.digest.clone())? != current {
            return Err(StalePage);
        }
        if current.size < expected.size {
            let (mut file, m) = safe_fs::open_file(&src.dir, from.as_ref())?;
            if !src
                .stamp(&m, expected.digest.clone())?
                .matches_recorded(expected)
            {
                return Err(StalePage);
            }
            file.seek(SeekFrom::Start(current.size))?;
            copy_digest(file, &mut target, expected.size - current.size, || {
                (self.permit)() && (src.permit)()
            })?;
        }
        target.sync_all()?;
        self.sync()?;
        let proof = self.inspect(name)?;
        if !proof.same_content(expected)
            || self.stamp(&target.metadata()?, proof.digest.clone())? != proof
            || !src.inspect(from)?.matches_recorded(expected)
        {
            return Err(StalePage);
        }
        Ok(proof)
    }
    pub fn move_to(
        &self,
        from: &str,
        to: &Self,
        name: &str,
        expected: &TransferStamp,
    ) -> Result<[(TransferStamp, TransferStamp); 2]> {
        to.check()?;
        if self.volume != to.volume
            || to.occupied(name)?
            || !self
                .inspect_for_move(from, expected)?
                .matches_recorded(expected)
        {
            return Err(StalePage);
        }
        // 只取排他改名紧邻的两端目录证据，避免在校验大文件期间误认外部变更。
        let source = self.parent_stamp()?;
        let dest = to.parent_stamp()?;
        exclusive(&self.dir, from, &to.dir, name)?;
        let changes = [(source, self.parent_stamp()?), (dest, to.parent_stamp()?)];
        self.sync()?;
        to.sync()?;
        if !to
            .inspect_for_move(name, expected)?
            .matches_recorded(expected)
            || self.occupied(from)?
        {
            return Err(StalePage);
        }
        Ok(changes)
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn exclusive(src: &Dir, from: &str, dst: &Dir, to: &str) -> Result<()> {
    use std::{ffi::CString, os::fd::AsRawFd};
    let from = CString::new(from).map_err(|_| AccessDenied)?;
    let to = CString::new(to).map_err(|_| AccessDenied)?;
    // SAFETY: 沿用 C06 的排他、禁链接和目录边界标志。两段名称均已逐段校验。
    if unsafe {
        libc::renameatx_np(
            src.as_raw_fd(),
            from.as_ptr(),
            dst.as_raw_fd(),
            to.as_ptr(),
            libc::RENAME_EXCL | 0x10 | 0x20,
        )
    } != 0
    {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}
#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
fn exclusive(_: &Dir, _: &str, _: &Dir, _: &str) -> Result<()> {
    Err(AccessDenied)
}
