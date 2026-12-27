//! 另存时只在用户选择的目录中创建最终文件，不把通讯录正文写入临时目录。
//! 私有区以空文件记录未确认完成的目标身份。中断后不删除、续写或覆盖任何旧件。
#[cfg(target_os = "macos")]
use super::macos::contact_volume;
#[cfg(not(target_os = "macos"))]
use super::volume as contact_volume;
use super::{identity, repository_marker, root_keys, BrowseError, Dir, Metadata};
use crate::browser::{is_link, is_private, open_saved_dir_checked};
use cap_fs_ext::{FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
use cap_std::fs::OpenOptions;
use std::{
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
};

#[derive(Debug, PartialEq, Eq)]
pub enum OutputFailure {
    Folder(BrowseError),
    Occupied,
    Incomplete,
}
impl From<BrowseError> for OutputFailure {
    fn from(e: BrowseError) -> Self {
        Self::Folder(e)
    }
}
impl From<io::Error> for OutputFailure {
    fn from(e: io::Error) -> Self {
        Self::Folder(e.into())
    }
}

pub struct ContactOutput {
    parent: Dir,
    key: String,
    path: PathBuf,
    name: String,
    private: Dir,
}

fn checked_parent(path: &Path, private: &Dir) -> Result<(Dir, String), BrowseError> {
    let protected = identity(&private.dir_metadata()?);
    let blocked = |dir: &Dir| {
        repository_marker(dir) || !dir.dir_metadata().is_ok_and(|m| identity(&m) != protected)
    };
    let dir = open_saved_dir_checked(path, blocked)?;
    let meta = dir.dir_metadata()?;
    if blocked(&dir) || meta.ino() == 0 || meta.created().is_err() {
        return Err(BrowseError::AccessDenied);
    }
    let (volume, writable) = contact_volume(&dir).ok_or(BrowseError::VolumeOffline)?;
    if !writable || meta.permissions().readonly() {
        return Err(BrowseError::AccessDenied);
    }
    let key = root_keys(&meta, &volume).0;
    Ok((dir, key))
}

impl ContactOutput {
    pub fn select(dest: &Path, app_root: &Path) -> Result<Self, OutputFailure> {
        let path = dest.parent().ok_or(BrowseError::AccessDenied)?;
        // macOS 系统临时目录会使用 /var → /private/var；其他目录仍逐层禁止链接。
        #[cfg(target_os = "macos")]
        let path = path
            .strip_prefix("/var")
            .map(|tail| Path::new("/private/var").join(tail))
            .unwrap_or_else(|_| path.to_owned());
        #[cfg(not(target_os = "macos"))]
        let path = path.to_owned();
        let name = dest
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or(BrowseError::AccessDenied)?;
        if name.contains([':', '\\'])
            || dest.iter().any(|part| {
                is_private(part)
                    || part
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .starts_with(".folderweave")
            })
        {
            return Err(BrowseError::AccessDenied.into());
        }
        let private = Dir::open_ambient_dir(app_root, cap_std::ambient_authority())?;
        let (parent, key) = checked_parent(&path, &private)?;
        Ok(Self {
            parent,
            key,
            path,
            name: name.into(),
            private,
        })
    }

    fn check(&self) -> Result<(), OutputFailure> {
        let (dir, key) = checked_parent(&self.path, &self.private)?;
        if key != self.key
            || identity(&dir.dir_metadata()?) != identity(&self.parent.dir_metadata()?)
        {
            return Err(BrowseError::StalePage.into());
        }
        Ok(())
    }

    fn marker(&self, meta: &Metadata) -> String {
        let id = crate::sha256_hex(
            format!(
                "{}:{}:{:?}:{:?}",
                self.key,
                self.name,
                identity(meta),
                meta.created().ok()
            )
            .as_bytes(),
        );
        format!(".contact-export-{id}")
    }

    /// 报告使用已选择的父目录句柄，先写同卷私有暂存名，再核对预览与授权并排他发布。
    pub fn save_report(
        self,
        bytes: &[u8],
        verify: impl FnOnce() -> bool,
    ) -> Result<(), OutputFailure> {
        use super::transfer::{DeliveryFailure, TransferDir};
        self.check()?;
        if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            // 其他平台沿用联系人另存的独占创建与中断识别，不要求支持原件移动。
            if !verify() {
                return Err(BrowseError::StalePage.into());
            }
            return self.save(bytes);
        }
        let dir = TransferDir::at(self.parent.try_clone()?, std::sync::Arc::new(|| true))?;
        if dir.occupied(&self.name)? {
            return Err(OutputFailure::Occupied);
        }
        dir.publish_report(&self.name, bytes, verify, || self.check().is_ok())
            .map_err(|e| match e {
                DeliveryFailure::NotPublished(_) if dir.occupied(&self.name).unwrap_or(false) => {
                    OutputFailure::Occupied
                }
                DeliveryFailure::NotPublished(e) => OutputFailure::Folder(e),
                DeliveryFailure::StagingRemains | DeliveryFailure::OutputUnrecorded => {
                    OutputFailure::Incomplete
                }
            })
    }

    pub fn save(self, bytes: &[u8]) -> Result<(), OutputFailure> {
        self.publish(bytes, |file, data| file.write_all(data))
    }

    fn publish(
        self,
        bytes: &[u8],
        write: impl FnOnce(&mut std::fs::File, &[u8]) -> io::Result<()>,
    ) -> Result<(), OutputFailure> {
        self.check()?;
        let mut opts = OpenOptions::new();
        opts.read(true)
            .write(true)
            .create_new(true)
            .follow(FollowSymlinks::No);
        #[cfg(unix)]
        {
            use cap_fs_ext::OpenOptionsExt;
            opts.mode(0o600);
        }
        let file = match self.parent.open_with(&self.name, &opts) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                let stale = self
                    .parent
                    .symlink_metadata(&self.name)
                    .is_ok_and(|meta| self.private.symlink_metadata(self.marker(&meta)).is_ok());
                return Err(if stale {
                    OutputFailure::Incomplete
                } else {
                    OutputFailure::Occupied
                });
            }
            Err(e) => return Err(e.into()),
        };
        let opened = file.metadata().map_err(|_| OutputFailure::Incomplete)?;
        let marker = self.marker(&opened);
        let same = || {
            self.parent.symlink_metadata(&self.name).is_ok_and(|m| {
                m.is_file()
                    && !is_link(&m)
                    && m.nlink() == 1
                    && m.ino() != 0
                    && identity(&m) == identity(&opened)
            })
        };
        let mut file = file.into_std();
        file.try_lock().map_err(|_| OutputFailure::Incomplete)?;
        let mut journal = false;
        let mut written = 0;
        let result = (|| {
            if !same() || file.metadata()?.len() != 0 {
                return Err(OutputFailure::Incomplete);
            }
            let receipt = self.private.open_with(&marker, &opts)?;
            journal = true;
            receipt.sync_all()?;
            self.check()?;
            if !same() {
                return Err(OutputFailure::Incomplete);
            }
            let saved = write(&mut file, bytes);
            written = file
                .stream_position()
                .map_err(|_| OutputFailure::Incomplete)?;
            saved?;
            file.sync_all()?;
            self.check()?;
            if !same() || !matches_bytes(&mut file, bytes, false)? {
                return Err(OutputFailure::Incomplete);
            }
            Ok(())
        })();
        if result.is_err() {
            // 只有持有排他锁的本次新件、仍为单链接且未被外部修改时才允许回收。
            if !same()
                || !file.metadata().is_ok_and(|m| m.len() == written)
                || !matches_bytes(&mut file, bytes, true).unwrap_or(false)
                || !same()
            {
                return Err(OutputFailure::Incomplete);
            }
            // 只清空仍锁定的原句柄，绝不对用户选定名称直接执行删除。
            file.set_len(0).map_err(|_| OutputFailure::Incomplete)?;
            #[cfg(test)]
            tests::BEFORE_CLEANUP.with(|hook| {
                if let Some(f) = hook.take() {
                    f();
                }
            });
            use crate::project::publish::rename_file_exclusive;
            let empty = format!(".contact-empty-{}", uuid::Uuid::new_v4());
            rename_file_exclusive(&self.parent, &self.name, &empty)
                .map_err(|_| OutputFailure::Incomplete)?;
            let owned = self.parent.symlink_metadata(&empty).is_ok_and(|m| {
                m.is_file()
                    && !is_link(&m)
                    && m.nlink() == 1
                    && m.len() == 0
                    && identity(&m) == identity(&opened)
            });
            if !owned {
                // 检查后若被换件，只尝试无覆盖归位；保留可疑文件供人工处置。
                let _ = rename_file_exclusive(&self.parent, &empty, &self.name);
                return Err(OutputFailure::Incomplete);
            }
            self.parent
                .remove_file(empty)
                .map_err(|_| OutputFailure::Incomplete)?;
        }
        if journal {
            self.private
                .remove_file(marker)
                .map_err(|_| OutputFailure::Incomplete)?;
        }
        result
    }
}

fn matches_bytes(file: &mut std::fs::File, bytes: &[u8], partial: bool) -> io::Result<bool> {
    file.rewind()?;
    let mut actual = Vec::new();
    file.take(bytes.len() as u64 + 1).read_to_end(&mut actual)?;
    Ok(if partial {
        bytes.starts_with(&actual)
    } else {
        bytes == actual
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    thread_local! {
        pub(super) static BEFORE_CLEANUP:std::cell::Cell<Option<Box<dyn FnOnce()>>>=const{std::cell::Cell::new(None)};
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn contact_export_requires_effective_write_permission_before_creation() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempdir().unwrap();
        let out = tempdir().unwrap();
        let dest = out.path().join("private.csv");
        let selected = ContactOutput::select(&dest, home.path()).unwrap();
        fs::set_permissions(out.path(), fs::Permissions::from_mode(0o500)).unwrap();
        let denied = ContactOutput::select(&dest, home.path());
        let changed = selected.save(b"private");
        fs::set_permissions(out.path(), fs::Permissions::from_mode(0o700)).unwrap();
        assert!(matches!(
            denied,
            Err(OutputFailure::Folder(BrowseError::AccessDenied))
        ));
        assert!(matches!(
            changed,
            Err(OutputFailure::Folder(BrowseError::AccessDenied))
        ));
        assert!(!dest.exists());
        assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn replacement_in_the_last_cleanup_gap_is_preserved() {
        let home = tempdir().unwrap();
        let out = tempdir().unwrap();
        let dest = out.path().join("a.csv");
        let replaced = dest.clone();
        BEFORE_CLEANUP.with(|hook| {
            hook.set(Some(Box::new(move || {
                fs::rename(&replaced, replaced.with_file_name("original")).unwrap();
                fs::write(&replaced, b"external").unwrap();
            })))
        });
        let result =
            ContactOutput::select(&dest, home.path())
                .unwrap()
                .publish(b"private", |file, data| {
                    file.write_all(&data[..2])?;
                    Err(io::Error::other("故障注入"))
                });
        assert!(result.is_err());
        assert_eq!(fs::read(&dest).unwrap(), b"external");
    }

    #[test]
    fn saving_rechecks_selected_parent_and_new_repository_marker() {
        let home = tempdir().unwrap();
        let out = tempdir().unwrap();
        let parent = out.path().join("out");
        let dest = parent.join("a.csv");
        fs::create_dir(&parent).unwrap();
        let pending = || ContactOutput::select(&dest, home.path()).unwrap();
        let selected = pending();
        fs::rename(&parent, out.path().join("old")).unwrap();
        fs::create_dir(&parent).unwrap();
        assert!(selected.save(b"private").is_err());
        assert!(!dest.exists() && !out.path().join("old/a.csv").exists());
        let selected = pending();
        fs::create_dir(out.path().join(".git")).unwrap();
        assert!(selected.save(b"private").is_err());
        assert!(!dest.exists());
    }

    #[test]
    fn partial_write_discards_only_a_locked_unmodified_prefix_and_retries() {
        let home = tempdir().unwrap();
        let out = tempdir().unwrap();
        let dest = out.path().join("a.csv");
        let pending = || ContactOutput::select(&dest, home.path()).unwrap();
        let result = pending().publish(b"private", |file, bytes| {
            file.write_all(&bytes[..3])?;
            Err(io::Error::from(io::ErrorKind::StorageFull))
        });
        assert!(result.is_err());
        assert!(!dest.exists());
        assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
        pending().save(b"private").unwrap();
        assert_eq!(pending().save(b"different"), Err(OutputFailure::Occupied));
        assert_eq!(fs::read(&dest).unwrap(), b"private");
    }

    #[test]
    fn interruption_preserves_existing_bytes_reports_pending_and_permits_another_name() {
        let home = tempdir().unwrap();
        let out = tempdir().unwrap();
        let dest = out.path().join("a.csv");
        let pending = || ContactOutput::select(&dest, home.path()).unwrap();
        let crash = std::panic::catch_unwind(|| {
            pending().publish(b"private", |file, bytes| {
                file.write_all(&bytes[..3])?;
                file.sync_all()?;
                assert_eq!(pending().save(bytes), Err(OutputFailure::Incomplete));
                panic!("模拟进程中断")
            })
        });
        assert!(crash.is_err());
        assert_eq!(pending().save(b"private"), Err(OutputFailure::Incomplete));
        assert_eq!(fs::read(&dest).unwrap(), b"pri");
        assert_eq!(fs::read_dir(out.path()).unwrap().count(), 1);
        let receipts: Vec<_> = fs::read_dir(home.path())
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert_eq!(receipts.len(), 1);
        assert_eq!(receipts[0].metadata().unwrap().len(), 0);
        ContactOutput::select(&out.path().join("b.csv"), home.path())
            .unwrap()
            .save(b"private")
            .unwrap();
    }

    #[test]
    fn changed_or_replaced_output_is_not_deleted() {
        let home = tempdir().unwrap();
        let out = tempdir().unwrap();
        let dest = out.path().join("a.csv");
        let pending = || ContactOutput::select(&dest, home.path()).unwrap();
        let save = pending().publish(b"private", |file, _| {
            file.write_all(b"other")?;
            Err(io::Error::other("并发修改"))
        });
        assert_eq!(save, Err(OutputFailure::Incomplete));
        assert_eq!(fs::read(&dest).unwrap(), b"other");
        fs::rename(&dest, out.path().join("first")).unwrap();
        #[cfg(unix)]
        {
            let save = pending().publish(b"private", |_, _| {
                fs::rename(&dest, out.path().join("old"))?;
                fs::write(&dest, b"external")?;
                Err(io::Error::other("同名替换"))
            });
            assert_eq!(save, Err(OutputFailure::Incomplete));
            assert_eq!(fs::read(&dest).unwrap(), b"external");
            assert_eq!(pending().save(b"private"), Err(OutputFailure::Occupied));
        }
    }
}
