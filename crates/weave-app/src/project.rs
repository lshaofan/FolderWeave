//! 仅初始化首个主题。调用方决定已授权的父目录、存储位置和写入权限。
#[cfg(test)]
mod tests;

pub(crate) mod database;
pub(crate) mod image;
pub(crate) mod publish;

use cap_fs_ext::MetadataExt;
use cap_std::fs::Dir;
use serde::{Deserialize, Serialize};
use std::io;
use uuid::Uuid;
use ProjectError::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProjectError {
    InvalidName,
    CanvasLimit,
    CompareLimit,
    SnapshotLimit,
    ReconnectConflict,
    OpConflict,
    CatalogLimit,
    InvalidOrganization,
    InvalidMetadata,
    ConfirmMetadata,
    KnowledgePending,
    ProjectCycle,
    MissingAncestor,
    DuplicateRoot,
    NoRecovery,
    InsufficientSpace,
    InvalidTopic,
    InvalidProject,
    NewerFormat,
    AlreadyExists,
    StorageError,
    StorageChanged,
    IdentityChanged,
    ReadOnly,
    #[serde(untagged)]
    Root(crate::browser::BrowseError),
}

pub fn validate_topic(topic: &str) -> Result<&str, ProjectError> {
    let trimmed = topic.trim();
    if topic.chars().any(char::is_control) || !(1..=80).contains(&trimmed.chars().count()) {
        return Err(ProjectError::InvalidTopic);
    }
    Ok(trimmed)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub format_version: u32,
    pub topic: String,
}

// 新版可能变更身份描述，先独立识别版本，再按 v1 读取其余字段。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Header {
    format_version: u32,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Manifest {
    id: String,
    format_version: u32,
    // 只供同一目录附带的忽略日志校验历史归属，不用于本机授权和私有规则。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    portable_rules_owner: Option<String>,
}

pub(crate) fn manifest(
    project: &Project,
    portable_rules_owner: Option<String>,
) -> Result<Vec<u8>, ProjectError> {
    serde_json::to_vec(&Manifest {
        id: project.id.clone(),
        format_version: project.format_version,
        portable_rules_owner,
    })
    .map_err(|_| StorageError)
}

const FORMAT_VERSION: u32 = 1;
pub(crate) const MANIFEST: &str = "project.json";
pub(crate) const DATABASE: &str = "project.db";
pub(crate) const SNAPSHOTS_DIR: &str = "snapshots";
pub(crate) const DATABASE_LIMIT: usize = 64 * 1024;
// 只有图内附件页可使用额外空间，其他表仍共用 64 KiB。
pub(crate) const IMAGE_LIMIT: usize = 16 * 1024 * 1024;

impl From<io::Error> for ProjectError {
    fn from(err: io::Error) -> Self {
        match err.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => InsufficientSpace,
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => ReadOnly,
            io::ErrorKind::InvalidData | io::ErrorKind::NotADirectory => InvalidProject,
            _ => StorageError,
        }
    }
}

pub(crate) fn check_name(name: &str) -> Result<(), ProjectError> {
    if name == ".folderweave"
        || (name.len() == 64 && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
    {
        Ok(())
    } else {
        Err(InvalidProject)
    }
}

pub fn inspect(parent: &Dir, name: &str) -> Result<Option<Project>, ProjectError> {
    Ok(read_project(parent, name)?.map(|image| image.project))
}

pub(crate) struct Decoded {
    pub project: Project,
    pub portable_rules_owner: Option<String>,
    pub record: Option<crate::organization::Record>,
    pub metadata: Option<crate::metadata::Catalog>,
    pub canvases: Vec<crate::overview::Canvas>,
    pub snapshots: Option<crate::snapshots::SnapshotCatalog>,
    pub json: Vec<u8>,
    pub db: Vec<u8>,
}

pub(crate) fn read_project(parent: &Dir, name: &str) -> Result<Option<Decoded>, ProjectError> {
    check_name(name)?;
    let dir = match crate::safe_fs::open_dir(parent, name.as_ref()) {
        Ok(dir) => dir,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    decode(&dir).map(Some)
}

pub(crate) fn decode(dir: &Dir) -> Result<Decoded, ProjectError> {
    let json = read(dir, MANIFEST, 4096)?;
    let header: Header = serde_json::from_slice(&json).map_err(|_| InvalidProject)?;
    if header.format_version > FORMAT_VERSION {
        return Err(NewerFormat);
    }
    let manifest: Manifest = serde_json::from_slice(&json).map_err(|_| InvalidProject)?;
    let id = Uuid::parse_str(&manifest.id).map_err(|_| InvalidProject)?;
    if let Some(owner) = &manifest.portable_rules_owner {
        if !Uuid::try_parse(owner).is_ok_and(|u| !u.is_nil() && u.to_string() == *owner) {
            return Err(InvalidProject);
        }
    }
    if manifest.format_version != FORMAT_VERSION || id.is_nil() || id.to_string() != manifest.id {
        return Err(InvalidProject);
    }
    // v1 仅发布已关闭的单文件库，不能跳过可能尚未合并的事务。
    for sidecar in ["project.db-wal", "project.db-shm", "project.db-journal"] {
        match dir.symlink_metadata(sidecar) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => (),
            Err(err) => return Err(err.into()),
            Ok(_) => return Err(InvalidProject),
        }
    }
    let bytes = read(dir, DATABASE, IMAGE_LIMIT)?;
    let database::Contents {
        project,
        record,
        metadata,
        canvases,
        snapshots,
    } = database::decode(&bytes)?;
    if manifest.id != project.id
        || project.format_version != manifest.format_version
        || validate_topic(&project.topic) != Ok(project.topic.as_str())
    {
        return Err(InvalidProject);
    }
    let referenced = snapshots.as_ref().map_or_else(Vec::new, |s| s.blobs());
    match crate::safe_fs::open_dir(dir, SNAPSHOTS_DIR.as_ref()) {
        Ok(snap_dir) => {
            for blob in &referenced {
                let meta = crate::safe_fs::file_metadata(&snap_dir, blob.sha256.as_ref()).map_err(
                    |err| match err.kind() {
                        io::ErrorKind::NotFound => InvalidProject,
                        _ => err.into(),
                    },
                )?;
                if meta.nlink() != 1 || meta.len() != blob.size {
                    return Err(InvalidProject);
                }
            }
            for entry in snap_dir.entries()? {
                let name = entry?.file_name();
                let Some(name_str) = name.to_str() else {
                    return Err(InvalidProject);
                };
                if !crate::snapshots::valid_sha256(name_str)
                    && !crate::snapshots::valid_tmp_name(name_str)
                {
                    return Err(InvalidProject);
                }
                let meta = crate::safe_fs::file_metadata(&snap_dir, &name)?;
                if meta.nlink() != 1 {
                    return Err(InvalidProject);
                }
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            if !referenced.is_empty() {
                return Err(InvalidProject);
            }
        }
        Err(err) => return Err(err.into()),
    }
    Ok(Decoded {
        project,
        portable_rules_owner: manifest.portable_rules_owner,
        record,
        metadata,
        canvases,
        snapshots,
        json,
        db: bytes,
    })
}

fn read(dir: &Dir, name: &str, limit: usize) -> Result<Vec<u8>, ProjectError> {
    let map_error = |err: io::Error| match err.kind() {
        io::ErrorKind::NotFound => InvalidProject,
        _ => err.into(),
    };
    let expected = dir.symlink_metadata(name).map_err(map_error)?;
    if !expected.is_file() || expected.nlink() != 1 {
        return Err(InvalidProject);
    }
    let (bytes, opened) =
        crate::safe_fs::read_with_metadata(dir, name.as_ref(), limit).map_err(map_error)?;
    if opened.nlink() != 1 || opened.dev() != expected.dev() || opened.ino() != expected.ino() {
        return Err(StorageChanged);
    }
    Ok(bytes)
}

pub fn create(
    parent: &Dir,
    name: &str,
    topic: &str,
    recheck: impl FnOnce() -> Result<(), ProjectError>,
) -> Result<Project, ProjectError> {
    create_with_record(parent, name, topic, None, recheck)
}

pub(crate) fn create_with_record(
    parent: &Dir,
    name: &str,
    topic: &str,
    record: Option<&crate::organization::Record>,
    recheck: impl FnOnce() -> Result<(), ProjectError>,
) -> Result<Project, ProjectError> {
    let topic = validate_topic(topic)?;
    if inspect(parent, name)?.is_some() {
        return Err(AlreadyExists);
    }
    let project = Project {
        id: Uuid::new_v4().to_string(),
        format_version: FORMAT_VERSION,
        topic: topic.to_owned(),
    };
    let manifest = manifest(&project, None)?;
    let db = database::encode(&project, record, None, &[], None, InvalidOrganization)?;
    publish::install(parent, name, &manifest, &db, recheck)?;
    Ok(project)
}
