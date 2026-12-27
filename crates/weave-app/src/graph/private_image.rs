//! 工作台照片以空间、项目、卡片及内容共同寻址。公开卡片不保存绝对路径和图片正文。
use crate::{safe_fs, sha256_hex};
use cap_fs_ext::MetadataExt;
use cap_std::fs::{Dir, Metadata, OpenOptions};
use std::{
    io::{self, Write},
    path::Path,
};
use uuid::Uuid;

pub const IMAGE_DIR: &str = "hub-canvas-images";
const LIMIT: usize = 6 * 1024 * 1024;

pub struct ImageScope<'a> {
    pub root: &'a Path,
    pub space: &'a str,
    pub project: &'a str,
    pub card: &'a str,
}

pub struct PendingImage {
    dir: Dir,
    id: String,
    rollback: bool,
}

impl PendingImage {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn commit(mut self) {
        self.rollback = false;
    }
}

impl Drop for PendingImage {
    fn drop(&mut self) {
        if self.rollback {
            let _ = self.dir.remove_file(&self.id);
        }
    }
}

fn handoff_identity(meta: &Metadata) -> io::Result<String> {
    if !meta.is_file() || meta.nlink() != 1 || meta.ino() == 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(sha256_hex(
        format!("{}:{}:{:?}", meta.dev(), meta.ino(), meta.created()?).as_bytes(),
    ))
}

impl ImageScope<'_> {
    fn id(&self, bytes: &[u8]) -> io::Result<String> {
        let key = serde_json::to_vec(&(self.space, self.project, self.card, sha256_hex(bytes)))?;
        Ok(sha256_hex(&key))
    }
    fn directory(&self, components: &[&str], create: bool) -> io::Result<Dir> {
        let mut dir = Dir::open_ambient_dir(self.root, cap_std::ambient_authority())?;
        for &name in components {
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|x| x.is_ascii_alphanumeric() || matches!(x, b'-' | b'_'))
            {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            if create {
                match dir.create_dir(name) {
                    Ok(()) => (),
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                    Err(e) => return Err(e),
                }
            }
            dir = safe_fs::open_dir(&dir, name.as_ref())?;
        }
        Ok(dir)
    }
    /// 交接附件使用独立目录。任何画布或知识页的本地键都不能用于打开交接件。
    pub fn read_handoff(&self, id: &str) -> io::Result<Vec<u8>> {
        self.read_in(self.directory(&["hub-handoff-files"], false)?, id)
    }
    /// 写入期间只使用随机暂存名，完整同步并登记身份后才能占用内容键。
    /// 无清单的断电残件既不能被后续请求认领，也不能通过内容键读取。
    pub fn stage_handoff(
        &self,
        bytes: &[u8],
        reserve: impl FnOnce(&str, &str) -> io::Result<()>,
    ) -> io::Result<String> {
        if bytes.is_empty() || bytes.len() > LIMIT {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let dir = self.directory(&["hub-handoff-files"], true)?;
        let id = self.id(bytes)?;
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use cap_fs_ext::OpenOptionsExt;
            options.mode(0o600);
        }
        let nonce = Uuid::new_v4();
        let tmp = format!(".{nonce}.part");
        let mut file = dir.open_with(&tmp, &options)?;
        let stamp = handoff_identity(&file.metadata()?)?;
        let same = || {
            safe_fs::file_metadata(&dir, tmp.as_ref())
                .and_then(|m| handoff_identity(&m))
                .is_ok_and(|s| s == stamp)
        };
        #[cfg(test)]
        if let Some(n) = INTERRUPT_AT.take() {
            file.write_all(&bytes[..n])?;
            file.sync_all()?;
            return Err(io::ErrorKind::Interrupted.into());
        }
        let written = (|| {
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            let token = format!("{nonce}:{stamp}");
            reserve(&id, &token)?;
            if !same() || safe_fs::read_file(&dir, tmp.as_ref(), LIMIT)? != bytes {
                return Err(io::ErrorKind::InvalidData.into());
            }
            crate::project::publish::rename_file_exclusive(&dir, &tmp, &id)?;
            crate::project::publish::sync(&dir).map_err(|_| io::ErrorKind::Other)?;
            self.verify_handoff(&id, &token)?;
            Ok(id)
        })();
        if written.is_err()
            && same()
            && safe_fs::read_file(&dir, tmp.as_ref(), LIMIT).is_ok_and(|v| bytes.starts_with(&v))
            && same()
        {
            let _ = dir.remove_file(&tmp);
        }
        written
    }
    /// 新清单同时证明随机暂存名与正式名，兼容旧版仅有正式名的清单。
    fn handoff_claim<'a>(&self, token: &'a str) -> io::Result<(Option<String>, &'a str)> {
        let Some((name, stamp)) = token.split_once(':') else {
            return Ok((None, token));
        };
        let nonce = Uuid::parse_str(name).map_err(|_| io::ErrorKind::InvalidData)?;
        Ok((Some(format!(".{nonce}.part")), stamp))
    }
    pub fn discard_handoff(&self, id: &str, token: &str) -> io::Result<()> {
        let (tmp, stamp) = self.handoff_claim(token)?;
        let mut result = Ok(());
        for name in tmp.as_deref().into_iter().chain([id]) {
            match self.checked_handoff(id, stamp, name) {
                Ok(dir) => dir.remove_file(name)?,
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(e) => result = Err(e),
            }
        }
        result
    }
    pub fn verify_handoff(&self, id: &str, token: &str) -> io::Result<()> {
        let (_, stamp) = self.handoff_claim(token)?;
        self.checked_handoff(id, stamp, id).map(drop)
    }
    fn checked_handoff(&self, id: &str, stamp: &str, name: &str) -> io::Result<Dir> {
        if id.len() != 64 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let dir = self.directory(&["hub-handoff-files"], false)?;
        let (bytes, meta) = safe_fs::read_with_metadata(&dir, name.as_ref(), LIMIT)?;
        if self.id(&bytes)? != id
            || handoff_identity(&meta)? != stamp
            || handoff_identity(&safe_fs::file_metadata(&dir, name.as_ref())?)? != stamp
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(dir)
    }
    pub fn read(&self, id: &str) -> io::Result<Vec<u8>> {
        self.read_in(self.directory(&[IMAGE_DIR], false)?, id)
    }
    /// 本机知识备份有独立的不可变副本，不把工作台目录当作备份。
    pub fn read_backup(&self, space_folder: &str, id: &str) -> io::Result<Vec<u8>> {
        self.read_in(
            self.directory(&["hub-backups", space_folder, "knowledge"], false)?,
            id,
        )
    }
    fn read_in(&self, dir: Dir, id: &str) -> io::Result<Vec<u8>> {
        if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let bytes = safe_fs::read_file(&dir, id.as_ref(), LIMIT)?;
        if self.id(&bytes)? != id {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(bytes)
    }
    /// 先同步临时文件，再独占发布。重复内容复用原件，失败只撤销本次新建的附件。
    pub fn stage(&self, bytes: &[u8]) -> io::Result<PendingImage> {
        self.stage_in(&[IMAGE_DIR], bytes)
    }
    pub fn stage_backup(&self, space_folder: &str, bytes: &[u8]) -> io::Result<PendingImage> {
        self.stage_in(&["hub-backups", space_folder, "knowledge"], bytes)
    }
    fn stage_in(&self, components: &[&str], bytes: &[u8]) -> io::Result<PendingImage> {
        if bytes.is_empty() || bytes.len() > LIMIT {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let dir = self.directory(components, true)?;
        let id = self.id(bytes)?;
        if safe_fs::read_file(&dir, id.as_ref(), LIMIT).is_ok_and(|prior| prior == bytes) {
            return Ok(PendingImage {
                dir,
                id,
                rollback: false,
            });
        }
        let tmp = format!(".{}.tmp", Uuid::new_v4());
        let mut file = dir.open_with(&tmp, OpenOptions::new().write(true).create_new(true))?;
        let result = file.write_all(bytes).and_then(|_| file.sync_all());
        drop(file);
        let result = result.and_then(|_| dir.hard_link(&tmp, &dir, &id));
        let _ = dir.remove_file(&tmp);
        let rollback = match result {
            Ok(()) => true,
            Err(e)
                if e.kind() == io::ErrorKind::AlreadyExists
                    && safe_fs::read_file(&dir, id.as_ref(), LIMIT)? == bytes =>
            {
                false
            }
            Err(e) => return Err(e),
        };
        Ok(PendingImage { dir, id, rollback })
    }
}

#[cfg(test)]
thread_local! {static INTERRUPT_AT:std::cell::Cell<Option<usize>>=const{std::cell::Cell::new(None)};}

#[cfg(test)]
mod handoff_tests {
    use super::*;

    #[test]
    fn interrupted_partial_and_empty_writes_never_occupy_content_key() {
        for cut in [0, 3] {
            let home = tempfile::tempdir().unwrap();
            let scope = ImageScope {
                root: home.path(),
                space: "space",
                project: "batch",
                card: "asset",
            };
            let bytes = b"private test";
            let id = scope.id(bytes).unwrap();
            INTERRUPT_AT.set(Some(cut));
            assert!(scope.stage_handoff(bytes, |_, _| Ok(())).is_err());
            let dir = home.path().join("hub-handoff-files");
            assert!(!dir.join(&id).exists());
            let partial = std::fs::read_dir(&dir)
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path();
            assert_eq!(std::fs::read(&partial).unwrap(), &bytes[..cut]);
            assert_eq!(scope.stage_handoff(bytes, |_, _| Ok(())).unwrap(), id);
            assert_eq!(std::fs::read(partial).unwrap(), &bytes[..cut]);
            assert_eq!(scope.read_handoff(&id).unwrap(), bytes);
        }
    }

    #[test]
    fn complete_staging_is_recoverable_even_before_rename() {
        let home = tempfile::tempdir().unwrap();
        let scope = ImageScope {
            root: home.path(),
            space: "space",
            project: "batch",
            card: "asset",
        };
        let dir = home.path().join("hub-handoff-files");
        let bytes = b"private test";
        let mut claim = None;
        let stopped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = scope.stage_handoff(bytes, |id, stamp| {
                claim = Some((id.to_owned(), stamp.to_owned()));
                panic!("模拟清单落盘后退出")
            });
        }));
        assert!(stopped.is_err());
        let (id, stamp) = claim.unwrap();
        assert!(!dir.join(&id).exists());
        scope.discard_handoff(&id, &stamp).unwrap();
        scope.discard_handoff(&id, &stamp).unwrap();
        assert_eq!(std::fs::read_dir(dir).unwrap().count(), 0);
    }
}
