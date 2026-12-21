//! 迁移只接受格式完整、无未知内容的首存 v1。保留原始字节与操作前的文件身份。
use super::*;
use sha2::{Digest, Sha256};

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Image {
    pub project: Project,
    pub json: Vec<u8>,
    pub db: Vec<u8>,
    pub snapshots: Vec<crate::snapshots::BlobRef>,
    pub fingerprint: [u8; 32],
}

impl Image {
    pub fn snapshot_bytes(&self) -> u64 {
        self.snapshots.iter().fold(0u64, |acc, blob| {
            acc.saturating_add(blob.size).saturating_add(4096)
        })
    }

    pub fn at(parent: &Dir, name: &str) -> Result<Option<Self>, ProjectError> {
        let dir = match crate::safe_fs::open_dir(parent, name.as_ref()) {
            Ok(dir) => dir,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(err.into()),
        };
        Self::read(&dir).map(Some)
    }

    pub fn read(dir: &Dir) -> Result<Self, ProjectError> {
        let Decoded {
            project,
            json,
            db,
            snapshots,
            ..
        } = decode(dir)?;
        let referenced = snapshots.as_ref().map_or_else(Vec::new, |s| s.blobs());
        if !crate::browser::allows_project_write(dir) {
            return Err(ReadOnly);
        }
        let mut has_snapshots_dir = false;
        for entry in dir.entries()? {
            let name = entry?.file_name();
            if name == SNAPSHOTS_DIR {
                has_snapshots_dir = true;
            } else if name != MANIFEST && name != DATABASE {
                return Err(InvalidProject);
            }
        }
        let mut hash = Sha256::new();
        for meta in [
            dir.dir_metadata()?,
            dir.symlink_metadata(MANIFEST)?,
            dir.symlink_metadata(DATABASE)?,
        ] {
            if meta.permissions().readonly() {
                return Err(ReadOnly);
            }
            if meta.is_file() {
                if meta.nlink() != 1 {
                    return Err(StorageChanged);
                }
                hash.update(
                    meta.modified()?
                        .into_std()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_err(|_| IdentityChanged)?
                        .as_nanos()
                        .to_le_bytes(),
                );
            } else if !meta.is_dir() {
                return Err(InvalidProject);
            }
            hash.update(meta.dev().to_le_bytes());
            hash.update(meta.ino().to_le_bytes());
            hash.update(
                meta.created()?
                    .into_std()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|_| IdentityChanged)?
                    .as_nanos()
                    .to_le_bytes(),
            );
        }
        if has_snapshots_dir {
            let snap_dir = crate::safe_fs::open_dir(dir, SNAPSHOTS_DIR.as_ref())?;
            let snap_meta = snap_dir.dir_metadata()?;
            if snap_meta.permissions().readonly()
                || !crate::browser::allows_project_write(&snap_dir)
            {
                return Err(ReadOnly);
            }
            if !referenced.is_empty() {
                hash.update(snap_meta.dev().to_le_bytes());
                hash.update(snap_meta.ino().to_le_bytes());
                for blob in &referenced {
                    let meta = crate::safe_fs::file_metadata(&snap_dir, blob.sha256.as_ref())
                        .map_err(|err| match err.kind() {
                            io::ErrorKind::NotFound => InvalidProject,
                            _ => err.into(),
                        })?;
                    if meta.permissions().readonly() {
                        return Err(ReadOnly);
                    }
                    if meta.nlink() != 1 {
                        return Err(StorageChanged);
                    }
                    if meta.len() != blob.size {
                        return Err(InvalidProject);
                    }
                    hash.update(blob.sha256.as_bytes());
                    hash.update(blob.size.to_le_bytes());
                    hash.update(meta.dev().to_le_bytes());
                    hash.update(meta.ino().to_le_bytes());
                    hash.update(
                        meta.modified()?
                            .into_std()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map_err(|_| IdentityChanged)?
                            .as_nanos()
                            .to_le_bytes(),
                    );
                    hash.update(
                        meta.created()?
                            .into_std()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map_err(|_| IdentityChanged)?
                            .as_nanos()
                            .to_le_bytes(),
                    );
                }
            }
        } else if !referenced.is_empty() {
            return Err(InvalidProject);
        }
        hash.update((json.len() as u64).to_le_bytes());
        hash.update(&json);
        hash.update(&db);
        Ok(Self {
            project,
            json,
            db,
            snapshots: referenced,
            fingerprint: hash.finalize().into(),
        })
    }
}
