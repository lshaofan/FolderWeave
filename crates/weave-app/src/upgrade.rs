//! H01 格式升级与回滚路径（Q122）。
//! 从旧版项目顺序迁移至当前版本：先核对空间与版本差异，建立经 SHA-256 校验的独立临时恢复副本，
//! 在暂存目录完成升级与解码自检后再替换；任何中断或失败均自动从恢复副本还原并逐字节核验，
//! 未知高版本严格拒绝且零字节写入，绝不自动开启周期备份。
use crate::{
    browser::allows_project_write,
    first_save::space,
    project::{
        self, database, publish, validate_topic, Project, ProjectError, ProjectError::*, DATABASE,
        IMAGE_LIMIT, MANIFEST, SNAPSHOTS_DIR,
    },
    safe_fs,
};
use cap_fs_ext::{FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
use cap_std::fs::{Dir, DirBuilder, OpenOptions};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
};
use uuid::Uuid;

pub const UPGRADE_PROTOCOL_VERSION: u32 = 1;
pub const CURRENT_FORMAT_VERSION: u32 = 1;
const SAFETY_MARGIN_BYTES: u64 = 64 * 1024;
const MANIFEST_LIMIT: usize = 4096;
const V0_TO_V1_STEP: &str = "v0 -> v1: 补齐项目格式清单与校验结构";

pub(crate) const BACKUP_PREFIX: &str = ".folderweave-upgrade-backup-";
pub(crate) const STAGE_PREFIX: &str = ".folderweave-upgrade-stage-";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpgradePlan {
    pub version: u32,
    pub project_id: String,
    pub current_version: u32,
    pub target_version: u32,
    pub needs_upgrade: bool,
    pub can_upgrade: bool,
    pub newer_unsupported: bool,
    pub steps: Vec<String>,
    pub required_bytes: u64,
    pub available_bytes: u64,
    pub auto_backup_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpgradeResult {
    pub version: u32,
    pub project_id: String,
    pub from_version: u32,
    pub to_version: u32,
    pub backup_dir_name: String,
    pub rolled_back: bool,
    pub auto_backup_enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UpgradePhase {
    AfterStageVerified,
    DuringReplace,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VersionHeader {
    #[serde(default)]
    id: Option<String>,
    format_version: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LegacyManifestV0 {
    id: String,
    format_version: u32,
    #[serde(default)]
    portable_rules_owner: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileDigest {
    size: u64,
    sha256: [u8; 32],
}

#[derive(Clone, Debug)]
struct SourceInventory {
    manifest: FileDigest,
    database: FileDigest,
    has_snapshots_dir: bool,
    snapshots: BTreeMap<String, FileDigest>,
}

struct LegacyProjectV0 {
    portable_rules_owner: Option<String>,
    contents: database::Contents,
    json: Vec<u8>,
    db: Vec<u8>,
    has_snapshots_dir: bool,
    snapshot_files: BTreeMap<String, u64>,
}

fn dir_builder() -> DirBuilder {
    let builder = DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        use cap_std::fs::DirBuilderExt;
        let mut builder = builder;
        builder.mode(0o700);
        builder
    };
    builder
}

fn create_new_file_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options
        .create_new(true)
        .write(true)
        .follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
}

fn sha256_bytes(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn read_checked_file(dir: &Dir, name: &str, limit: usize) -> Result<Vec<u8>, ProjectError> {
    let map_err = |err: io::Error| match err.kind() {
        io::ErrorKind::NotFound => InvalidProject,
        _ => err.into(),
    };
    let expected = dir.symlink_metadata(name).map_err(map_err)?;
    if !expected.is_file() || expected.nlink() != 1 {
        return Err(InvalidProject);
    }
    let (bytes, opened) =
        safe_fs::read_with_metadata(dir, name.as_ref(), limit).map_err(map_err)?;
    if opened.nlink() != 1 || opened.dev() != expected.dev() || opened.ino() != expected.ino() {
        return Err(StorageChanged);
    }
    Ok(bytes)
}

fn hash_file_streaming(dir: &Dir, name: &str) -> Result<FileDigest, ProjectError> {
    let (mut file, meta) =
        safe_fs::open_file(dir, name.as_ref()).map_err(|err| match err.kind() {
            io::ErrorKind::NotFound => InvalidProject,
            _ => err.into(),
        })?;
    if meta.nlink() != 1 {
        return Err(InvalidProject);
    }
    let expected_size = meta.len();
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let read = file.read(&mut buf)?;
        if read == 0 {
            break;
        }
        total = total.saturating_add(read as u64);
        if total > expected_size {
            return Err(StorageChanged);
        }
        hasher.update(&buf[..read]);
    }
    if total != expected_size {
        return Err(StorageChanged);
    }
    Ok(FileDigest {
        size: total,
        sha256: hasher.finalize().into(),
    })
}

fn copy_file_streaming_verified(
    src_dir: &Dir,
    dst_dir: &Dir,
    name: &str,
    expected: Option<&FileDigest>,
) -> Result<FileDigest, ProjectError> {
    let (mut src_file, src_meta) =
        safe_fs::open_file(src_dir, name.as_ref()).map_err(|err| match err.kind() {
            io::ErrorKind::NotFound => StorageChanged,
            _ => err.into(),
        })?;
    if src_meta.nlink() != 1 {
        return Err(StorageChanged);
    }
    let expected_size = expected.map_or(src_meta.len(), |d| d.size);
    if src_meta.len() != expected_size {
        return Err(StorageChanged);
    }

    let options = create_new_file_options();
    let mut dst_file = dst_dir.open_with(name, &options)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut copied = 0u64;
    loop {
        let read = src_file.read(&mut buf)?;
        if read == 0 {
            break;
        }
        copied = copied.saturating_add(read as u64);
        if copied > expected_size {
            return Err(StorageChanged);
        }
        hasher.update(&buf[..read]);
        dst_file.write_all(&buf[..read])?;
    }
    if copied != expected_size {
        return Err(StorageChanged);
    }
    dst_file.sync_all()?;
    drop(dst_file);

    let written_digest = FileDigest {
        size: copied,
        sha256: hasher.finalize().into(),
    };
    if let Some(exp) = expected {
        if *exp != written_digest {
            return Err(StorageChanged);
        }
    }
    // 落盘后重读校验目标文件 SHA-256 与长度，确认副本完整无损。
    let reread = hash_file_streaming(dst_dir, name)?;
    if reread != written_digest {
        return Err(StorageChanged);
    }
    Ok(written_digest)
}

fn write_file_verified(dir: &Dir, name: &str, bytes: &[u8]) -> Result<FileDigest, ProjectError> {
    let options = create_new_file_options();
    let mut file = dir.open_with(name, &options)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);

    let expected = FileDigest {
        size: bytes.len() as u64,
        sha256: sha256_bytes(bytes),
    };
    let reread = hash_file_streaming(dir, name)?;
    if reread != expected {
        return Err(StorageChanged);
    }
    Ok(expected)
}

fn check_no_sidecars(dir: &Dir) -> Result<(), ProjectError> {
    for sidecar in ["project.db-wal", "project.db-shm", "project.db-journal"] {
        match dir.symlink_metadata(sidecar) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => (),
            Err(err) => return Err(err.into()),
            Ok(_) => return Err(InvalidProject),
        }
    }
    Ok(())
}

fn list_snapshot_sizes(dir: &Dir) -> Result<(bool, BTreeMap<String, u64>), ProjectError> {
    let mut files = BTreeMap::new();
    match safe_fs::open_dir(dir, SNAPSHOTS_DIR.as_ref()) {
        Ok(snap_dir) => {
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
                let meta = safe_fs::file_metadata(&snap_dir, &name)?;
                if meta.nlink() != 1 {
                    return Err(InvalidProject);
                }
                files.insert(name_str.to_owned(), meta.len());
            }
            Ok((true, files))
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok((false, files)),
        Err(err) => Err(err.into()),
    }
}

fn measure_source_bytes_best_effort(dir: &Dir) -> Result<u64, ProjectError> {
    let mut total = 0u64;
    for file in [MANIFEST, DATABASE] {
        match safe_fs::file_metadata(dir, file.as_ref()) {
            Ok(meta) => total = total.saturating_add(meta.len()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => (),
            Err(err) => return Err(err.into()),
        }
    }
    match safe_fs::open_dir(dir, SNAPSHOTS_DIR.as_ref()) {
        Ok(snap_dir) => {
            for entry in snap_dir.entries()? {
                let name = entry?.file_name();
                if let Ok(meta) = safe_fs::file_metadata(&snap_dir, &name) {
                    total = total.saturating_add(meta.len());
                }
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => (),
        Err(err) => return Err(err.into()),
    }
    Ok(total)
}

fn decode_v0(dir: &Dir) -> Result<LegacyProjectV0, ProjectError> {
    let json = read_checked_file(dir, MANIFEST, MANIFEST_LIMIT)?;
    let manifest: LegacyManifestV0 = serde_json::from_slice(&json).map_err(|_| InvalidProject)?;
    let id = Uuid::parse_str(&manifest.id).map_err(|_| InvalidProject)?;
    if manifest.format_version != 0 || id.is_nil() || id.to_string() != manifest.id {
        return Err(InvalidProject);
    }
    if let Some(owner) = &manifest.portable_rules_owner {
        if !Uuid::try_parse(owner).is_ok_and(|u| !u.is_nil() && u.to_string() == *owner) {
            return Err(InvalidProject);
        }
    }
    check_no_sidecars(dir)?;
    for entry in dir.entries()? {
        let name = entry?.file_name();
        if name != MANIFEST && name != DATABASE && name != SNAPSHOTS_DIR {
            return Err(InvalidProject);
        }
    }
    let db = read_checked_file(dir, DATABASE, IMAGE_LIMIT)?;
    let contents = database::decode_for_version(&db, 0)?;
    if contents.project.id != manifest.id
        || contents.project.format_version != 0
        || validate_topic(&contents.project.topic) != Ok(contents.project.topic.as_str())
    {
        return Err(InvalidProject);
    }
    let (has_snapshots_dir, snapshot_files) = list_snapshot_sizes(dir)?;
    let referenced = contents
        .snapshots
        .as_ref()
        .map_or_else(Vec::new, |s| s.blobs());
    for blob in &referenced {
        let Some(&size) = snapshot_files.get(&blob.sha256) else {
            return Err(InvalidProject);
        };
        if size != blob.size {
            return Err(InvalidProject);
        }
    }
    Ok(LegacyProjectV0 {
        portable_rules_owner: manifest.portable_rules_owner,
        contents,
        json,
        db,
        has_snapshots_dir,
        snapshot_files,
    })
}

fn read_db_user_version_if_newer(dir: &Dir) -> Option<u32> {
    let bytes = read_checked_file(dir, DATABASE, IMAGE_LIMIT).ok()?;
    if !bytes.starts_with(b"SQLite format 3\0") {
        return None;
    }
    let mut db = rusqlite::Connection::open_in_memory().ok()?;
    db.set_db_config(rusqlite::config::DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)
        .ok()?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY; PRAGMA query_only=ON;")
        .ok()?;
    db.deserialize_read_exact(rusqlite::MAIN_DB, bytes.as_slice(), bytes.len(), true)
        .ok()?;
    db.pragma_query_value(None, "user_version", |r| r.get(0))
        .ok()
}

/// 评估目标项目目录的格式版本、升级步骤与所需空间；纯只读，绝不写入任何字节。
pub fn plan_upgrade(parent: &Dir, name: &str) -> Result<UpgradePlan, ProjectError> {
    project::check_name(name)?;
    let dir = safe_fs::open_dir(parent, name.as_ref()).map_err(|err| match err.kind() {
        io::ErrorKind::NotFound => InvalidProject,
        _ => err.into(),
    })?;
    let json = read_checked_file(&dir, MANIFEST, MANIFEST_LIMIT)?;
    let header: VersionHeader = serde_json::from_slice(&json).map_err(|_| InvalidProject)?;
    let available_bytes = space::available(parent)?;

    if header.format_version > CURRENT_FORMAT_VERSION {
        let source_bytes = measure_source_bytes_best_effort(&dir)?;
        return Ok(UpgradePlan {
            version: UPGRADE_PROTOCOL_VERSION,
            project_id: header.id.unwrap_or_default(),
            current_version: header.format_version,
            target_version: CURRENT_FORMAT_VERSION,
            needs_upgrade: false,
            can_upgrade: false,
            newer_unsupported: true,
            steps: Vec::new(),
            required_bytes: source_bytes.saturating_add(SAFETY_MARGIN_BYTES),
            available_bytes,
            auto_backup_enabled: false,
        });
    }

    if header.format_version == CURRENT_FORMAT_VERSION {
        match project::decode(&dir) {
            Ok(decoded) => {
                let (_, snaps) = list_snapshot_sizes(&dir)?;
                let snap_bytes: u64 = snaps.values().copied().fold(0u64, u64::saturating_add);
                let source_bytes = (decoded.json.len() as u64)
                    .saturating_add(decoded.db.len() as u64)
                    .saturating_add(snap_bytes);
                return Ok(UpgradePlan {
                    version: UPGRADE_PROTOCOL_VERSION,
                    project_id: decoded.project.id,
                    current_version: CURRENT_FORMAT_VERSION,
                    target_version: CURRENT_FORMAT_VERSION,
                    needs_upgrade: false,
                    can_upgrade: false,
                    newer_unsupported: false,
                    steps: Vec::new(),
                    required_bytes: source_bytes.saturating_add(SAFETY_MARGIN_BYTES),
                    available_bytes,
                    auto_backup_enabled: false,
                });
            }
            Err(NewerFormat) => {
                let source_bytes = measure_source_bytes_best_effort(&dir)?;
                let current_version =
                    read_db_user_version_if_newer(&dir).unwrap_or(CURRENT_FORMAT_VERSION + 1);
                return Ok(UpgradePlan {
                    version: UPGRADE_PROTOCOL_VERSION,
                    project_id: header.id.unwrap_or_default(),
                    current_version,
                    target_version: CURRENT_FORMAT_VERSION,
                    needs_upgrade: false,
                    can_upgrade: false,
                    newer_unsupported: true,
                    steps: Vec::new(),
                    required_bytes: source_bytes.saturating_add(SAFETY_MARGIN_BYTES),
                    available_bytes,
                    auto_backup_enabled: false,
                });
            }
            Err(err) => return Err(err),
        }
    }

    // format_version == 0
    match decode_v0(&dir) {
        Ok(legacy) => {
            let snap_bytes: u64 = legacy
                .snapshot_files
                .values()
                .copied()
                .fold(0u64, u64::saturating_add);
            let source_bytes = (legacy.json.len() as u64)
                .saturating_add(legacy.db.len() as u64)
                .saturating_add(snap_bytes);
            let required_bytes = source_bytes.saturating_add(SAFETY_MARGIN_BYTES);
            let can_upgrade = available_bytes >= required_bytes;
            Ok(UpgradePlan {
                version: UPGRADE_PROTOCOL_VERSION,
                project_id: legacy.contents.project.id,
                current_version: 0,
                target_version: CURRENT_FORMAT_VERSION,
                needs_upgrade: true,
                can_upgrade,
                newer_unsupported: false,
                steps: vec![V0_TO_V1_STEP.to_owned()],
                required_bytes,
                available_bytes,
                auto_backup_enabled: false,
            })
        }
        Err(NewerFormat) => {
            let source_bytes = measure_source_bytes_best_effort(&dir)?;
            let current_version =
                read_db_user_version_if_newer(&dir).unwrap_or(CURRENT_FORMAT_VERSION + 1);
            Ok(UpgradePlan {
                version: UPGRADE_PROTOCOL_VERSION,
                project_id: header.id.unwrap_or_default(),
                current_version,
                target_version: CURRENT_FORMAT_VERSION,
                needs_upgrade: false,
                can_upgrade: false,
                newer_unsupported: true,
                steps: Vec::new(),
                required_bytes: source_bytes.saturating_add(SAFETY_MARGIN_BYTES),
                available_bytes,
                auto_backup_enabled: false,
            })
        }
        Err(err) => Err(err),
    }
}

fn remove_known_project_dir(
    parent: &Dir,
    dir_name: &str,
    snapshot_names: &[String],
    has_snapshots_dir: bool,
) {
    let Ok(dir) = safe_fs::open_dir(parent, dir_name.as_ref()) else {
        return;
    };
    if has_snapshots_dir {
        if let Ok(snap_dir) = safe_fs::open_dir(&dir, SNAPSHOTS_DIR.as_ref()) {
            for snap in snapshot_names {
                let _ = snap_dir.remove_file(snap);
            }
            drop(snap_dir);
            let _ = dir.remove_dir(SNAPSHOTS_DIR);
        }
    }
    let _ = dir.remove_file(MANIFEST);
    let _ = dir.remove_file(DATABASE);
    drop(dir);
    let _ = parent.remove_dir(dir_name);
}

fn create_backup_copy(
    parent: &Dir,
    src_dir: &Dir,
    legacy: &LegacyProjectV0,
    backup_name: &str,
) -> Result<SourceInventory, ProjectError> {
    let builder = dir_builder();
    parent.create_dir_with(backup_name, &builder)?;
    let backup_dir = safe_fs::open_dir(parent, backup_name.as_ref())?;
    let expected_manifest = FileDigest {
        size: legacy.json.len() as u64,
        sha256: sha256_bytes(&legacy.json),
    };
    let expected_db = FileDigest {
        size: legacy.db.len() as u64,
        sha256: sha256_bytes(&legacy.db),
    };
    let mut copied_snaps: BTreeMap<String, FileDigest> = BTreeMap::new();
    let result = (|| -> Result<SourceInventory, ProjectError> {
        let manifest =
            copy_file_streaming_verified(src_dir, &backup_dir, MANIFEST, Some(&expected_manifest))?;
        let database =
            copy_file_streaming_verified(src_dir, &backup_dir, DATABASE, Some(&expected_db))?;
        if legacy.has_snapshots_dir {
            backup_dir.create_dir_with(SNAPSHOTS_DIR, &builder)?;
            let src_snap = safe_fs::open_dir(src_dir, SNAPSHOTS_DIR.as_ref())?;
            let dst_snap = safe_fs::open_dir(&backup_dir, SNAPSHOTS_DIR.as_ref())?;
            for (snap_name, &expected_len) in &legacy.snapshot_files {
                let digest = copy_file_streaming_verified(&src_snap, &dst_snap, snap_name, None)?;
                if digest.size != expected_len {
                    return Err(StorageChanged);
                }
                copied_snaps.insert(snap_name.clone(), digest);
            }
            publish::sync(&dst_snap)?;
        }
        publish::sync(&backup_dir)?;
        publish::sync(parent)?;
        Ok(SourceInventory {
            manifest,
            database,
            has_snapshots_dir: legacy.has_snapshots_dir,
            snapshots: copied_snaps.clone(),
        })
    })();
    if result.is_err() {
        let snap_keys: Vec<String> = copied_snaps.keys().cloned().collect();
        drop(backup_dir);
        remove_known_project_dir(parent, backup_name, &snap_keys, legacy.has_snapshots_dir);
    }
    result
}

fn verify_snapshots_match(
    dir: &Dir,
    has_snapshots_dir: bool,
    expected: &BTreeMap<String, FileDigest>,
) -> Result<(), ProjectError> {
    if !has_snapshots_dir {
        match dir.symlink_metadata(SNAPSHOTS_DIR) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
            _ => return Err(StorageChanged),
        }
    }
    let snap_dir = safe_fs::open_dir(dir, SNAPSHOTS_DIR.as_ref())?;
    let mut count = 0usize;
    for entry in snap_dir.entries()? {
        let name = entry?.file_name();
        let Some(name_str) = name.to_str() else {
            return Err(StorageChanged);
        };
        let Some(exp) = expected.get(name_str) else {
            return Err(StorageChanged);
        };
        let actual = hash_file_streaming(&snap_dir, name_str)?;
        if actual != *exp {
            return Err(StorageChanged);
        }
        count += 1;
    }
    if count != expected.len() {
        return Err(StorageChanged);
    }
    Ok(())
}

fn verify_tree_matches(
    parent: &Dir,
    dir_name: &str,
    expected: &SourceInventory,
) -> Result<(), ProjectError> {
    let dir = safe_fs::open_dir(parent, dir_name.as_ref())?;
    for entry in dir.entries()? {
        let name = entry?.file_name();
        if name != MANIFEST
            && name != DATABASE
            && !(expected.has_snapshots_dir && name == SNAPSHOTS_DIR)
        {
            return Err(StorageChanged);
        }
    }
    if hash_file_streaming(&dir, MANIFEST)? != expected.manifest {
        return Err(StorageChanged);
    }
    if hash_file_streaming(&dir, DATABASE)? != expected.database {
        return Err(StorageChanged);
    }
    verify_snapshots_match(&dir, expected.has_snapshots_dir, &expected.snapshots)?;
    Ok(())
}

fn restore_from_backup(
    parent: &Dir,
    target_name: &str,
    backup_name: &str,
    expected: &SourceInventory,
) -> Result<(), ProjectError> {
    let backup_dir = safe_fs::open_dir(parent, backup_name.as_ref())?;
    let restore_stage = format!("{STAGE_PREFIX}{}", Uuid::new_v4());
    let builder = dir_builder();
    parent.create_dir_with(&restore_stage, &builder)?;
    let restore_dir = safe_fs::open_dir(parent, restore_stage.as_ref())?;
    let snap_names: Vec<String> = expected.snapshots.keys().cloned().collect();

    let copy_result = (|| -> Result<(), ProjectError> {
        copy_file_streaming_verified(
            &backup_dir,
            &restore_dir,
            MANIFEST,
            Some(&expected.manifest),
        )?;
        copy_file_streaming_verified(
            &backup_dir,
            &restore_dir,
            DATABASE,
            Some(&expected.database),
        )?;
        if expected.has_snapshots_dir {
            restore_dir.create_dir_with(SNAPSHOTS_DIR, &builder)?;
            let src_snap = safe_fs::open_dir(&backup_dir, SNAPSHOTS_DIR.as_ref())?;
            let dst_snap = safe_fs::open_dir(&restore_dir, SNAPSHOTS_DIR.as_ref())?;
            for (snap_name, digest) in &expected.snapshots {
                copy_file_streaming_verified(&src_snap, &dst_snap, snap_name, Some(digest))?;
            }
            publish::sync(&dst_snap)?;
        }
        publish::sync(&restore_dir)?;
        publish::sync(parent)?;
        Ok(())
    })();
    drop(restore_dir);
    if let Err(err) = copy_result {
        remove_known_project_dir(
            parent,
            &restore_stage,
            &snap_names,
            expected.has_snapshots_dir,
        );
        return Err(err);
    }

    // 若目标位存在残留/损坏目录，先移走再以排他改名恢复原版。
    let mut bad_target: Option<String> = None;
    if parent.symlink_metadata(target_name).is_ok() {
        let displaced_bad = format!("{STAGE_PREFIX}{}", Uuid::new_v4());
        publish::rename_dir_exclusive(parent, target_name, &displaced_bad)?;
        bad_target = Some(displaced_bad);
    }

    if let Err(err) = publish::rename_dir_exclusive(parent, &restore_stage, target_name) {
        remove_known_project_dir(
            parent,
            &restore_stage,
            &snap_names,
            expected.has_snapshots_dir,
        );
        return Err(err.into());
    }
    publish::sync(parent)?;

    // 逐字节校验恢复后的原目录与原版本可读性。
    verify_tree_matches(parent, target_name, expected)?;
    let restored = safe_fs::open_dir(parent, target_name.as_ref())?;
    decode_v0(&restored)?;
    if let Some(bad) = bad_target {
        remove_known_project_dir(parent, &bad, &snap_names, expected.has_snapshots_dir);
    }
    Ok(())
}

/// 执行从已确认旧版到当前 v1 的安全升级；失败自动回滚并验证原版完好。
pub fn execute_upgrade(
    parent: &Dir,
    name: &str,
    expected_current_version: u32,
) -> Result<UpgradeResult, ProjectError> {
    execute_upgrade_with_hook(parent, name, expected_current_version, |_| Ok(()))
}

pub(crate) fn execute_upgrade_with_hook(
    parent: &Dir,
    name: &str,
    expected_current_version: u32,
    mut hook: impl FnMut(UpgradePhase) -> Result<(), ProjectError>,
) -> Result<UpgradeResult, ProjectError> {
    // 第 1 步：重新评估版本与空间；高版本/无需升级/空间不足均在任何写入前直接拒绝。
    let plan = plan_upgrade(parent, name)?;
    if plan.newer_unsupported {
        return Err(NewerFormat);
    }
    if !plan.needs_upgrade || plan.current_version != expected_current_version {
        return Err(StorageChanged);
    }
    if plan.available_bytes < plan.required_bytes {
        return Err(InsufficientSpace);
    }
    let src_dir = safe_fs::open_dir(parent, name.as_ref())?;
    if !allows_project_write(parent) || !allows_project_write(&src_dir) {
        return Err(ReadOnly);
    }

    let legacy = decode_v0(&src_dir)?;
    if legacy.contents.project.id != plan.project_id {
        return Err(StorageChanged);
    }

    // 第 2 步：在父目录下建立独立临时恢复副本，流式拷贝并逐文件 SHA-256 + sync_all 校验。
    let backup_name = format!("{BACKUP_PREFIX}{}", Uuid::new_v4());
    let inventory = create_backup_copy(parent, &src_dir, &legacy, &backup_name)?;
    let snap_names: Vec<String> = inventory.snapshots.keys().cloned().collect();

    // 第 3 步：在独立暂存目录生成 v1 清单与 v1 数据库（顺序升级），并解码自检。
    let upgraded_project = Project {
        id: legacy.contents.project.id.clone(),
        format_version: CURRENT_FORMAT_VERSION,
        topic: legacy.contents.project.topic.clone(),
    };
    let v1_json = project::manifest(&upgraded_project, legacy.portable_rules_owner.clone())?;
    let v1_db = database::encode(
        &upgraded_project,
        legacy.contents.record.as_ref(),
        legacy.contents.metadata.as_ref(),
        &legacy.contents.canvases,
        legacy.contents.snapshots.as_ref(),
        InvalidProject,
    )?;

    let stage_name = format!("{STAGE_PREFIX}{}", Uuid::new_v4());
    let builder = dir_builder();
    let stage_result = (|| -> Result<(), ProjectError> {
        parent.create_dir_with(&stage_name, &builder)?;
        let stage_dir = safe_fs::open_dir(parent, stage_name.as_ref())?;
        write_file_verified(&stage_dir, MANIFEST, &v1_json)?;
        write_file_verified(&stage_dir, DATABASE, &v1_db)?;
        if inventory.has_snapshots_dir {
            stage_dir.create_dir_with(SNAPSHOTS_DIR, &builder)?;
            let src_snap = safe_fs::open_dir(&src_dir, SNAPSHOTS_DIR.as_ref())?;
            let dst_snap = safe_fs::open_dir(&stage_dir, SNAPSHOTS_DIR.as_ref())?;
            for (snap_name, digest) in &inventory.snapshots {
                copy_file_streaming_verified(&src_snap, &dst_snap, snap_name, Some(digest))?;
            }
            publish::sync(&dst_snap)?;
        }
        publish::sync(&stage_dir)?;
        publish::sync(parent)?;

        // 解码自检：确保升级产物可被当前 v1 解码器完整读取且内容一致。
        let decoded = project::decode(&stage_dir)?;
        if decoded.project != upgraded_project
            || decoded.project.format_version != CURRENT_FORMAT_VERSION
            || decoded.json != v1_json
            || decoded.db != v1_db
        {
            return Err(StorageChanged);
        }
        Ok(())
    })();
    if let Err(err) = stage_result {
        remove_known_project_dir(
            parent,
            &stage_name,
            &snap_names,
            inventory.has_snapshots_dir,
        );
        return Err(err);
    }

    // 第 4 步：触发替换前测试注入钩子；出错时确保原目录逐字节未损并清理暂存目录。
    if let Err(err) = hook(UpgradePhase::AfterStageVerified) {
        remove_known_project_dir(
            parent,
            &stage_name,
            &snap_names,
            inventory.has_snapshots_dir,
        );
        if verify_tree_matches(parent, name, &inventory).is_err() {
            restore_from_backup(parent, name, &backup_name, &inventory)?;
        }
        return Err(err);
    }

    // 替换前再次确认源目录在拷贝后未被外部篡改。
    drop(src_dir);
    if let Err(err) = verify_tree_matches(parent, name, &inventory) {
        remove_known_project_dir(
            parent,
            &stage_name,
            &snap_names,
            inventory.has_snapshots_dir,
        );
        return Err(err);
    }

    // 第 5 步：排他移出原目录并替换；期间任何错误均自动从 backup 完整恢复原版本并逐字节校验。
    let displaced_name = format!("{STAGE_PREFIX}{}", Uuid::new_v4());
    if let Err(err) = publish::rename_dir_exclusive(parent, name, &displaced_name) {
        remove_known_project_dir(
            parent,
            &stage_name,
            &snap_names,
            inventory.has_snapshots_dir,
        );
        return Err(err.into());
    }

    let replace_result = (|| -> Result<(), ProjectError> {
        hook(UpgradePhase::DuringReplace)?;
        publish::rename_dir_exclusive(parent, &stage_name, name)?;
        publish::sync(parent)?;

        let live_dir = safe_fs::open_dir(parent, name.as_ref())?;
        let decoded = project::decode(&live_dir)?;
        if decoded.project != upgraded_project
            || decoded.project.format_version != CURRENT_FORMAT_VERSION
            || decoded.json != v1_json
            || decoded.db != v1_db
        {
            return Err(StorageChanged);
        }
        verify_snapshots_match(&live_dir, inventory.has_snapshots_dir, &inventory.snapshots)?;
        Ok(())
    })();

    if let Err(err) = replace_result {
        restore_from_backup(parent, name, &backup_name, &inventory)?;
        remove_known_project_dir(
            parent,
            &stage_name,
            &snap_names,
            inventory.has_snapshots_dir,
        );
        remove_known_project_dir(
            parent,
            &displaced_name,
            &snap_names,
            inventory.has_snapshots_dir,
        );
        return Err(err);
    }

    // 第 6 步：替换与校验全部成功，清理旧移出目录，保留可验证的临时恢复副本，绝不开启自动备份。
    remove_known_project_dir(
        parent,
        &displaced_name,
        &snap_names,
        inventory.has_snapshots_dir,
    );
    publish::sync(parent)?;

    Ok(UpgradeResult {
        version: UPGRADE_PROTOCOL_VERSION,
        project_id: upgraded_project.id,
        from_version: plan.current_version,
        to_version: CURRENT_FORMAT_VERSION,
        backup_dir_name: backup_name,
        rolled_back: false,
        auto_backup_enabled: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::is_private;
    use rusqlite::{params, Connection, MAIN_DB};
    use serde_json::{json, Value};
    use std::{fs, path::Path};
    use tempfile::tempdir;

    fn build_synthetic_v0_db(id: &str, topic: &str) -> Vec<u8> {
        let db = Connection::open_in_memory().unwrap();
        db.pragma_update(None, "user_version", 0u32).unwrap();
        db.execute(
            "CREATE TABLE project (id TEXT, format_version INTEGER, topic TEXT)",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO project (id, format_version, topic) VALUES (?1, ?2, ?3)",
            params![id, 0u32, topic],
        )
        .unwrap();
        db.serialize(MAIN_DB).unwrap().to_vec()
    }

    struct SyntheticV0 {
        manifest: Vec<u8>,
        db: Vec<u8>,
        snapshot: Option<(String, Vec<u8>)>,
    }

    fn write_synthetic_v0_project(
        root: &Path,
        name: &str,
        id: &str,
        topic: &str,
        snapshot_payload: Option<&[u8]>,
    ) -> SyntheticV0 {
        let dir = root.join(name);
        fs::create_dir(&dir).unwrap();
        let manifest = serde_json::to_vec(&json!({
            "id": id,
            "formatVersion": 0
        }))
        .unwrap();
        let db = build_synthetic_v0_db(id, topic);
        fs::write(dir.join(MANIFEST), &manifest).unwrap();
        fs::write(dir.join(DATABASE), &db).unwrap();
        let snapshot = snapshot_payload.map(|payload| {
            let digest = Sha256::digest(payload);
            let mut hex = String::with_capacity(64);
            for b in digest {
                use std::fmt::Write;
                write!(hex, "{b:02x}").unwrap();
            }
            let snap_dir = dir.join(SNAPSHOTS_DIR);
            fs::create_dir(&snap_dir).unwrap();
            fs::write(snap_dir.join(&hex), payload).unwrap();
            (hex, payload.to_vec())
        });
        SyntheticV0 {
            manifest,
            db,
            snapshot,
        }
    }

    fn open_parent(path: &Path) -> Dir {
        Dir::open_ambient_dir(path, cap_std::ambient_authority()).unwrap()
    }

    #[test]
    fn upgrade_plan_wire_format_matches_contract_fixture() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../tests/preview-upgrade-v1.json")).unwrap();
        let expected = &fixture["upgradePlan"];
        let plan = UpgradePlan {
            version: 1,
            project_id: "11111111-1111-4111-8111-111111111111".into(),
            current_version: 0,
            target_version: 1,
            needs_upgrade: true,
            can_upgrade: true,
            newer_unsupported: false,
            steps: vec![V0_TO_V1_STEP.into()],
            required_bytes: 131072,
            available_bytes: 10485760,
            auto_backup_enabled: false,
        };
        assert_eq!(serde_json::to_value(&plan).unwrap(), *expected);
        let parsed: UpgradePlan = serde_json::from_value(expected.clone()).unwrap();
        assert_eq!(parsed, plan);
    }

    #[test]
    fn upgrades_v0_project_sequentially_to_v1_with_verified_backup_and_no_auto_backup() {
        let temp = tempdir().unwrap();
        let project_id = Uuid::new_v4().to_string();
        let SyntheticV0 {
            manifest: orig_json,
            db: orig_db,
            snapshot: snap,
        } = write_synthetic_v0_project(
            temp.path(),
            ".folderweave",
            &project_id,
            "旧版设计档案",
            Some(b"snapshot-content-v0"),
        );
        let (snap_hash, snap_bytes) = snap.unwrap();
        let parent = open_parent(temp.path());

        // 升级前当前 v1 检视器不能把 v0 当作 v1 直接接受。
        assert_eq!(
            project::inspect(&parent, ".folderweave"),
            Err(InvalidProject)
        );

        let plan = plan_upgrade(&parent, ".folderweave").unwrap();
        assert_eq!(plan.version, 1);
        assert_eq!(plan.project_id, project_id);
        assert_eq!(plan.current_version, 0);
        assert_eq!(plan.target_version, 1);
        assert!(plan.needs_upgrade);
        assert!(plan.can_upgrade);
        assert!(!plan.newer_unsupported);
        assert_eq!(plan.steps, vec![V0_TO_V1_STEP.to_owned()]);
        assert_eq!(
            plan.required_bytes,
            (orig_json.len() + orig_db.len() + snap_bytes.len()) as u64 + SAFETY_MARGIN_BYTES
        );
        assert!(!plan.auto_backup_enabled);

        let result = execute_upgrade(&parent, ".folderweave", 0).unwrap();
        assert_eq!(result.version, 1);
        assert_eq!(result.project_id, project_id);
        assert_eq!(result.from_version, 0);
        assert_eq!(result.to_version, 1);
        assert!(!result.rolled_back);
        assert!(!result.auto_backup_enabled);
        assert!(result.backup_dir_name.starts_with(BACKUP_PREFIX));
        assert!(is_private(result.backup_dir_name.as_ref()));

        // 升级后可被 project::inspect 正常读取为 v1，主题与 ID 完全保留。
        let inspected = project::inspect(&parent, ".folderweave").unwrap().unwrap();
        assert_eq!(inspected.id, project_id);
        assert_eq!(inspected.format_version, 1);
        assert_eq!(inspected.topic, "旧版设计档案");
        assert_eq!(
            fs::read(
                temp.path()
                    .join(".folderweave")
                    .join(SNAPSHOTS_DIR)
                    .join(&snap_hash)
            )
            .unwrap(),
            snap_bytes
        );

        // 临时恢复副本完整保留原 v0 字节，且无任何残留 stage 目录。
        let backup_path = temp.path().join(&result.backup_dir_name);
        assert_eq!(fs::read(backup_path.join(MANIFEST)).unwrap(), orig_json);
        assert_eq!(fs::read(backup_path.join(DATABASE)).unwrap(), orig_db);
        assert_eq!(
            fs::read(backup_path.join(SNAPSHOTS_DIR).join(&snap_hash)).unwrap(),
            snap_bytes
        );
        for entry in fs::read_dir(temp.path()).unwrap() {
            let name = entry.unwrap().file_name();
            let name = name.to_string_lossy();
            assert!(
                !name.starts_with(STAGE_PREFIX),
                "leftover stage dir: {name}"
            );
        }

        // 升级完成后再次 plan 显示已是最新版，无需重复升级。
        let after = plan_upgrade(&parent, ".folderweave").unwrap();
        assert_eq!(after.current_version, 1);
        assert!(!after.needs_upgrade);
        assert!(!after.can_upgrade);
        assert!(!after.newer_unsupported);
        assert!(after.steps.is_empty());
        assert!(!after.auto_backup_enabled);
        assert_eq!(
            execute_upgrade(&parent, ".folderweave", 0),
            Err(StorageChanged)
        );
    }

    #[test]
    fn rejects_newer_format_v2_with_zero_writes() {
        let temp = tempdir().unwrap();
        let project_id = Uuid::new_v4().to_string();
        let proj_dir = temp.path().join(".folderweave");
        fs::create_dir(&proj_dir).unwrap();
        let v2_manifest = serde_json::to_vec(&json!({
            "id": project_id,
            "formatVersion": 2,
            "futureField": true
        }))
        .unwrap();
        let v2_db = b"SQLite format 3\0future-v2-payload".to_vec();
        fs::write(proj_dir.join(MANIFEST), &v2_manifest).unwrap();
        fs::write(proj_dir.join(DATABASE), &v2_db).unwrap();

        let parent = open_parent(temp.path());
        let plan = plan_upgrade(&parent, ".folderweave").unwrap();
        assert_eq!(plan.project_id, project_id);
        assert_eq!(plan.current_version, 2);
        assert_eq!(plan.target_version, 1);
        assert!(!plan.needs_upgrade);
        assert!(!plan.can_upgrade);
        assert!(plan.newer_unsupported);
        assert!(plan.steps.is_empty());
        assert!(!plan.auto_backup_enabled);

        assert_eq!(
            execute_upgrade(&parent, ".folderweave", 2),
            Err(NewerFormat)
        );
        assert_eq!(
            execute_upgrade(&parent, ".folderweave", 0),
            Err(NewerFormat)
        );

        // 零字节写入：原目录字节未变，且未创建任何备份或暂存目录。
        assert_eq!(fs::read(proj_dir.join(MANIFEST)).unwrap(), v2_manifest);
        assert_eq!(fs::read(proj_dir.join(DATABASE)).unwrap(), v2_db);
        let entries: Vec<_> = fs::read_dir(temp.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec![".folderweave".to_owned()]);
    }

    #[test]
    fn stops_before_writing_when_space_is_insufficient() {
        let temp = tempdir().unwrap();
        let project_id = Uuid::new_v4().to_string();
        let SyntheticV0 {
            manifest: orig_json,
            db: orig_db,
            ..
        } = write_synthetic_v0_project(temp.path(), ".folderweave", &project_id, "空间测试", None);
        let parent = open_parent(temp.path());

        let prev = space::LIMIT.replace(1024);
        let plan_res = plan_upgrade(&parent, ".folderweave");
        let exec_res = execute_upgrade(&parent, ".folderweave", 0);
        space::LIMIT.set(prev);

        let plan = plan_res.unwrap();
        assert!(plan.needs_upgrade);
        assert!(!plan.can_upgrade);
        assert_eq!(plan.available_bytes, 1024);
        assert!(plan.required_bytes > plan.available_bytes);
        assert_eq!(exec_res, Err(InsufficientSpace));

        // 零残留、原文件字节完全未动。
        assert_eq!(
            fs::read(temp.path().join(".folderweave").join(MANIFEST)).unwrap(),
            orig_json
        );
        assert_eq!(
            fs::read(temp.path().join(".folderweave").join(DATABASE)).unwrap(),
            orig_db
        );
        let entries: Vec<_> = fs::read_dir(temp.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec![".folderweave".to_owned()]);
    }

    #[test]
    fn fault_injection_before_and_during_replace_rolls_back_byte_for_byte() {
        for phase in [
            UpgradePhase::AfterStageVerified,
            UpgradePhase::DuringReplace,
        ] {
            let temp = tempdir().unwrap();
            let project_id = Uuid::new_v4().to_string();
            let SyntheticV0 {
                manifest: orig_json,
                db: orig_db,
                snapshot: snap,
            } = write_synthetic_v0_project(
                temp.path(),
                ".folderweave",
                &project_id,
                "故障回滚测试",
                Some(b"precious-snapshot-bytes"),
            );
            let (snap_hash, snap_bytes) = snap.unwrap();
            let parent = open_parent(temp.path());

            let err = execute_upgrade_with_hook(&parent, ".folderweave", 0, |current| {
                if current == phase {
                    Err(StorageError)
                } else {
                    Ok(())
                }
            })
            .unwrap_err();
            assert_eq!(err, StorageError);

            // 原 v0 项目的每个文件逐位完好，且可被 v0 解码与重新规划。
            let proj_dir = temp.path().join(".folderweave");
            assert_eq!(fs::read(proj_dir.join(MANIFEST)).unwrap(), orig_json);
            assert_eq!(fs::read(proj_dir.join(DATABASE)).unwrap(), orig_db);
            assert_eq!(
                fs::read(proj_dir.join(SNAPSHOTS_DIR).join(&snap_hash)).unwrap(),
                snap_bytes
            );

            let plan_after = plan_upgrade(&parent, ".folderweave").unwrap();
            assert_eq!(plan_after.current_version, 0);
            assert_eq!(plan_after.project_id, project_id);
            assert!(plan_after.needs_upgrade);
            assert!(plan_after.can_upgrade);
            assert!(!plan_after.auto_backup_enabled);

            // 所有暂存目录已清理，且留下的恢复副本被 is_private 保护。
            for entry in fs::read_dir(temp.path()).unwrap() {
                let name = entry.unwrap().file_name();
                let name_str = name.to_string_lossy();
                assert!(
                    !name_str.starts_with(STAGE_PREFIX),
                    "stage dir leaked on {phase:?}: {name_str}"
                );
                if name_str != ".folderweave" {
                    assert!(name_str.starts_with(BACKUP_PREFIX));
                    assert!(is_private(name.as_ref()));
                }
            }
        }
    }

    #[test]
    fn browser_private_filter_hides_upgrade_backup_and_stage_prefixes() {
        let id = Uuid::new_v4();
        let backup = format!("{BACKUP_PREFIX}{id}");
        let stage = format!("{STAGE_PREFIX}{id}");
        assert!(is_private(backup.as_ref()));
        assert!(is_private(stage.as_ref()));
        // 非法 UUID 后缀不被误识别为私有目录。
        assert!(!is_private(format!("{BACKUP_PREFIX}not-a-uuid").as_ref()));
        assert!(!is_private(format!("{STAGE_PREFIX}not-a-uuid").as_ref()));
    }
}
