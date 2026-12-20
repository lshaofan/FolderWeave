//! 迁移只接受格式完整、无未知内容的首存 v1。保留原始字节与操作前的文件身份。
use super::*;
use sha2::{Digest, Sha256};

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Image {
    pub project: Project,
    pub json: Vec<u8>,
    pub db: Vec<u8>,
    pub fingerprint: [u8; 32],
}

impl Image {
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
            project, json, db, ..
        } = decode(dir)?;
        if !crate::browser::allows_project_write(dir) {
            return Err(ReadOnly);
        }
        for entry in dir.entries()? {
            let name = entry?.file_name();
            if name != MANIFEST && name != DATABASE {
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
        hash.update((json.len() as u64).to_le_bytes());
        hash.update(&json);
        hash.update(&db);
        Ok(Self {
            project,
            json,
            db,
            fingerprint: hash.finalize().into(),
        })
    }
}
