//! 手动捕获与核验项目级内容寻址快照。大文件流式落盘在宿主锁外完成，数据库仅存索引。
use super::*;
use crate::{
    browser::{catalog::records::Record, search::SearchReader},
    project::{ProjectError::*, DATABASE_LIMIT, SNAPSHOTS_DIR},
    safe_fs,
    snapshots::{
        valid_note, valid_uuid, valid_uuid_v4, SnapshotCatalog, SnapshotReceipt, SnapshotRecord,
        SnapshotTrigger, MAX_SNAPSHOT_BYTES,
    },
};
use cap_fs_ext::{FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
use cap_std::fs::{DirBuilder, Metadata, OpenOptions};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    io::{Read, Write},
};

const STREAM_CHUNK: usize = 64 * 1024;
const MAX_MS: u64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct View {
    pub version: u32,
    pub revision: String,
    pub can_capture: bool,
    pub summary: Summary,
    pub files: Vec<FileOption>,
    pub snapshots: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Summary {
    pub total_snapshots: usize,
    pub protected_snapshots: usize,
    pub unique_blobs: usize,
    pub logical_bytes: u64,
    pub dedup_bytes: u64,
    pub saved_bytes: u64,
    pub auto_enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileOption {
    pub id: String,
    pub path: Vec<String>,
    pub available: bool,
    #[serde(default)]
    pub size: Option<u64>,
    pub snapshot_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub record_id: String,
    pub path: Vec<String>,
    #[serde(default)]
    pub current_path: Option<Vec<String>>,
    pub available: bool,
    pub sha256: String,
    pub size: u64,
    pub captured_at_ms: u64,
    pub trigger: SnapshotTrigger,
    pub protected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CaptureRequest {
    pub version: u32,
    pub operation_id: String,
    pub revision: String,
    pub record_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CaptureResult {
    pub version: u32,
    pub snapshot: Entry,
    pub reused_blob: bool,
    pub replayed: bool,
    pub summary: Summary,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VerifyResult {
    pub version: u32,
    pub snapshot_id: String,
    pub sha256: String,
    pub size: u64,
    pub verified: bool,
}

pub enum PreparedCapture {
    Replayed(Box<CaptureResult>),
    Stage(Box<CaptureStager>),
}

pub struct CaptureStager {
    reader: SearchReader,
    volume: u64,
    record: Record,
    storage_parent: Dir,
    location: String,
    private: Dir,
    project_id: String,
    request: CaptureRequest,
    digest: String,
}

struct BlobStamp {
    dir_id: (u64, u64),
    dev: u64,
    ino: u64,
    modified: i128,
    created: i128,
}

fn time_nanos(time: cap_std::time::SystemTime) -> i128 {
    time.into_std()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or_else(
            |e| -(e.duration().as_nanos() as i128),
            |d| d.as_nanos() as i128,
        )
}

impl BlobStamp {
    fn capture(snap_dir: &Dir, meta: &Metadata) -> Result<Self> {
        let dir_meta = snap_dir.dir_metadata()?;
        Ok(Self {
            dir_id: (dir_meta.dev(), dir_meta.ino()),
            dev: meta.dev(),
            ino: meta.ino(),
            modified: time_nanos(meta.modified().map_err(|_| IdentityChanged)?),
            created: time_nanos(meta.created().map_err(|_| IdentityChanged)?),
        })
    }

    fn matches(&self, snap_dir: &Dir, meta: &Metadata, expected_size: u64) -> bool {
        let Ok(dir_meta) = snap_dir.dir_metadata() else {
            return false;
        };
        let (Ok(modified), Ok(created)) = (meta.modified(), meta.created()) else {
            return false;
        };
        (dir_meta.dev(), dir_meta.ino()) == self.dir_id
            && meta.nlink() == 1
            && meta.len() == expected_size
            && meta.dev() == self.dev
            && meta.ino() == self.ino
            && time_nanos(modified) == self.modified
            && time_nanos(created) == self.created
    }
}

pub struct StagedCapture {
    request: CaptureRequest,
    digest: String,
    path: Vec<String>,
    sha256: String,
    size: u64,
    reused_blob: bool,
    created_new_blob: bool,
    blob_stamp: BlobStamp,
    source_record: Record,
}

impl Summary {
    fn from_catalog(catalog: Option<&SnapshotCatalog>) -> Self {
        let Some(catalog) = catalog else {
            return Self {
                total_snapshots: 0,
                protected_snapshots: 0,
                unique_blobs: 0,
                logical_bytes: 0,
                dedup_bytes: 0,
                saved_bytes: 0,
                auto_enabled: false,
            };
        };
        let blobs = catalog.blobs();
        let logical_bytes = catalog
            .records
            .iter()
            .fold(0u64, |acc, rec| acc.saturating_add(rec.size));
        let dedup_bytes = blobs
            .iter()
            .fold(0u64, |acc, blob| acc.saturating_add(blob.size));
        Self {
            total_snapshots: catalog.records.len(),
            protected_snapshots: catalog.records.iter().filter(|r| r.protected).count(),
            unique_blobs: blobs.len(),
            logical_bytes,
            dedup_bytes,
            saved_bytes: logical_bytes.saturating_sub(dedup_bytes),
            auto_enabled: false,
        }
    }
}

impl CaptureRequest {
    fn normalize_and_digest(&mut self) -> Result<String> {
        if let Some(note) = &mut self.note {
            if !note.chars().any(char::is_control) {
                let trimmed = note.trim();
                if trimmed.is_empty() {
                    self.note = None;
                } else {
                    *note = trimmed.to_owned();
                }
            }
        }
        let canonical =
            serde_json::to_vec(&(self.version, &self.revision, &self.record_id, &self.note))
                .map_err(|_| InvalidMetadata)?;
        Ok(migration::hex(&Sha256::digest(canonical)))
    }
}

fn revision(review: &file_review::Review) -> String {
    migration::hex(
        &Sha256::new()
            .chain_update(b"snapshots/v1")
            .chain_update(&review.view.revision)
            .finalize(),
    )
}

fn eligible(record: &Record) -> bool {
    !record.hidden
        && record.available
        && record.links == 1
        && record.identity.reliable()
        && record.entry.kind == "file"
        && record.entry.state == "present"
        && record.entry.size.is_some()
}

fn ensure_active(active: &dyn Fn() -> bool) -> Result<()> {
    active().then_some(()).ok_or(IdentityChanged)
}

fn same_file(a: &Metadata, b: &Metadata) -> bool {
    a.dev() == b.dev() && a.ino() == b.ino()
}

fn build_entry(record: &SnapshotRecord, live_files: &HashMap<&str, &Vec<String>>) -> Entry {
    let current_path = live_files
        .get(record.record_id.as_str())
        .map(|path| (*path).clone());
    let available = current_path.is_some();
    Entry {
        id: record.id.clone(),
        record_id: record.record_id.clone(),
        path: record.path.clone(),
        current_path,
        available,
        sha256: record.sha256.clone(),
        size: record.size,
        captured_at_ms: record.captured_at_ms,
        trigger: record.trigger,
        protected: record.protected,
        note: record.note.clone(),
    }
}

fn live_file_paths(records: &[Record]) -> HashMap<&str, &Vec<String>> {
    records
        .iter()
        .filter(|r| {
            !r.hidden && r.available && r.entry.kind == "file" && r.entry.state != "missing"
        })
        .map(|r| (r.entry.id.as_str(), &r.entry.path))
        .collect()
}

fn verify_blob_stream(
    snap_dir: &Dir,
    expected_sha256: &str,
    expected_size: u64,
    active: &dyn Fn() -> bool,
) -> Result<Option<Metadata>> {
    ensure_active(active)?;
    let (mut file, meta) = match safe_fs::open_file(snap_dir, expected_sha256.as_ref()) {
        Ok(pair) => pair,
        Err(err)
            if matches!(
                err.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::InvalidData
            ) =>
        {
            return Ok(None);
        }
        Err(err) => return Err(err.into()),
    };
    if meta.nlink() != 1 || meta.len() != expected_size {
        return Ok(None);
    }
    let mut buf = vec![0u8; STREAM_CHUNK];
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    loop {
        ensure_active(active)?;
        let read = file.read(&mut buf)?;
        if read == 0 {
            break;
        }
        total = total.saturating_add(read as u64);
        if total > expected_size {
            return Ok(None);
        }
        hasher.update(&buf[..read]);
    }
    if total != expected_size {
        return Ok(None);
    }
    let after = file.metadata()?;
    let current = match safe_fs::file_metadata(snap_dir, expected_sha256.as_ref()) {
        Ok(m) => m,
        Err(_) => return Ok(None),
    };
    if !same_file(&meta, &after)
        || !same_file(&meta, &current)
        || after.nlink() != 1
        || current.nlink() != 1
        || after.len() != expected_size
        || current.len() != expected_size
        || after.modified().ok() != meta.modified().ok()
        || current.modified().ok() != meta.modified().ok()
        || current.created().ok() != meta.created().ok()
    {
        return Ok(None);
    }
    if migration::hex(&hasher.finalize()) == expected_sha256 {
        Ok(Some(current))
    } else {
        Ok(None)
    }
}

impl CaptureStager {
    pub fn run(self, active: &dyn Fn() -> bool) -> Result<StagedCapture> {
        self.run_inner(active, || ())
    }

    #[cfg(test)]
    pub(crate) fn run_with_hook(
        self,
        active: &dyn Fn() -> bool,
        between_passes: impl FnOnce(),
    ) -> Result<StagedCapture> {
        self.run_inner(active, between_passes)
    }

    fn open_verified_source(
        &self,
        active: &dyn Fn() -> bool,
    ) -> Result<(cap_std::fs::File, Metadata)> {
        ensure_active(active)?;
        let name = self.record.entry.path.last().ok_or(IdentityChanged)?;
        let parent = self
            .reader
            .parent(&self.record.entry.path, true)
            .map_err(|_| IdentityChanged)?;
        ensure_active(active)?;
        let (file, meta) =
            safe_fs::open_file(&parent, name.as_ref()).map_err(|_| IdentityChanged)?;
        if self.record.entry.size == Some(meta.len()) && meta.len() > MAX_SNAPSHOT_BYTES {
            return Err(SnapshotLimit);
        }
        if meta.dev() != self.volume
            || meta.nlink() != 1
            || self.record.entry.size != Some(meta.len())
            || !self
                .record
                .file_stamp()
                .is_some_and(|stamp| stamp.matches(&meta))
        {
            return Err(IdentityChanged);
        }
        Ok((file, meta))
    }

    fn verify_same_source(&self, meta: &Metadata, baseline: &Metadata) -> Result<()> {
        if !same_file(meta, baseline)
            || meta.dev() != self.volume
            || meta.nlink() != 1
            || meta.len() != baseline.len()
            || meta.modified().ok() != baseline.modified().ok()
            || !self
                .record
                .file_stamp()
                .is_some_and(|stamp| stamp.matches(meta))
        {
            return Err(IdentityChanged);
        }
        Ok(())
    }

    fn run_inner(
        self,
        active: &dyn Fn() -> bool,
        between_passes: impl FnOnce(),
    ) -> Result<StagedCapture> {
        // 第一遍：流式读取原件计算 SHA-256，不把大文件读入内存。
        let (mut src_file, src_meta) = self.open_verified_source(active)?;
        let expected_size = src_meta.len();
        if expected_size > MAX_SNAPSHOT_BYTES {
            return Err(SnapshotLimit);
        }
        let mut buf = vec![0u8; STREAM_CHUNK];
        let mut hash1 = Sha256::new();
        let mut total_read = 0u64;
        loop {
            ensure_active(active)?;
            let read = src_file.read(&mut buf).map_err(|_| IdentityChanged)?;
            if read == 0 {
                break;
            }
            total_read = total_read.saturating_add(read as u64);
            if total_read > expected_size {
                return Err(IdentityChanged);
            }
            hash1.update(&buf[..read]);
        }
        if total_read != expected_size {
            return Err(IdentityChanged);
        }
        let after1 = src_file.metadata().map_err(|_| IdentityChanged)?;
        self.verify_same_source(&after1, &src_meta)?;
        drop(src_file);
        let (_, recheck1) = self.open_verified_source(active)?;
        self.verify_same_source(&recheck1, &src_meta)?;
        let sha256 = migration::hex(&hash1.finalize());

        between_passes();
        ensure_active(active)?;

        // 持有项目迁移锁检查或写入 snapshots/<sha256>。
        let _lock = migration::lock(&self.private)?;
        let project_dir = safe_fs::open_dir(&self.storage_parent, self.location.as_ref())?;
        let decoded = project::decode(&project_dir)?;
        if decoded.project.id != self.project_id {
            return Err(StorageChanged);
        }

        let mut existing_snap_dir = match safe_fs::open_dir(&project_dir, SNAPSHOTS_DIR.as_ref()) {
            Ok(dir) => Some(dir),
            Err(err) if err.kind() == io::ErrorKind::NotFound => None,
            Err(err) => return Err(err.into()),
        };

        if let Some(snap_dir) = &existing_snap_dir {
            match snap_dir.symlink_metadata(&sha256) {
                Ok(_) => {
                    // 已存在目标对象：必须完整流式核验内容与大小，绝不复用损坏对象。
                    let Some(blob_meta) =
                        verify_blob_stream(snap_dir, &sha256, expected_size, active)?
                    else {
                        return Err(InvalidProject);
                    };
                    if space::available(&self.storage_parent)? < DATABASE_LIMIT as u64 + 65536 {
                        return Err(InsufficientSpace);
                    }
                    let blob_stamp = BlobStamp::capture(snap_dir, &blob_meta)?;
                    return Ok(StagedCapture {
                        path: self.record.entry.path.clone(),
                        request: self.request,
                        digest: self.digest,
                        sha256,
                        size: expected_size,
                        reused_blob: true,
                        created_new_blob: false,
                        blob_stamp,
                        source_record: self.record,
                    });
                }
                Err(err) if err.kind() == io::ErrorKind::NotFound => (),
                Err(err) => return Err(err.into()),
            }
        }

        // 新正文需校验目标卷空间足以容纳正文 + 数据库 + 余量。
        let required = expected_size.saturating_add(DATABASE_LIMIT as u64 + 65536);
        if space::available(&self.storage_parent)? < required {
            return Err(InsufficientSpace);
        }

        let created_snapshots_dir = if existing_snap_dir.is_none() {
            let builder = DirBuilder::new();
            #[cfg(unix)]
            let builder = {
                use cap_std::fs::DirBuilderExt;
                let mut builder = builder;
                builder.mode(0o700);
                builder
            };
            match project_dir.create_dir_with(SNAPSHOTS_DIR, &builder) {
                Ok(()) => {
                    existing_snap_dir =
                        Some(safe_fs::open_dir(&project_dir, SNAPSHOTS_DIR.as_ref())?);
                    true
                }
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                    existing_snap_dir =
                        Some(safe_fs::open_dir(&project_dir, SNAPSHOTS_DIR.as_ref())?);
                    false
                }
                Err(err) => return Err(err.into()),
            }
        } else {
            false
        };
        let snap_dir = existing_snap_dir.take().ok_or(StorageChanged)?;

        let tmp_name = format!(".tmp-{}", Uuid::new_v4());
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
        let mut tmp_file = match snap_dir.open_with(&tmp_name, &options) {
            Ok(file) => file,
            Err(err) => {
                drop(snap_dir);
                if created_snapshots_dir {
                    let _ = project_dir.remove_dir(SNAPSHOTS_DIR);
                }
                return Err(err.into());
            }
        };
        let tmp_meta = tmp_file.metadata()?;

        let copy_result: Result<(bool, bool, BlobStamp)> = (|| {
            // 第二遍：重新按路径核验打开原件并流式写入 .tmp-<uuid>，同步计算 SHA-256。
            let (mut src_file2, src_meta2) = self.open_verified_source(active)?;
            self.verify_same_source(&src_meta2, &src_meta)?;
            let mut hash2 = Sha256::new();
            let mut copied = 0u64;
            loop {
                ensure_active(active)?;
                let read = src_file2.read(&mut buf).map_err(|_| IdentityChanged)?;
                if read == 0 {
                    break;
                }
                copied = copied.saturating_add(read as u64);
                if copied > expected_size {
                    return Err(IdentityChanged);
                }
                hash2.update(&buf[..read]);
                tmp_file.write_all(&buf[..read])?;
            }
            if copied != expected_size || migration::hex(&hash2.finalize()) != sha256 {
                return Err(IdentityChanged);
            }
            let after2 = src_file2.metadata().map_err(|_| IdentityChanged)?;
            self.verify_same_source(&after2, &src_meta)?;
            drop(src_file2);
            // 第三次复核：确认原件在拷贝完成后仍处于原位未改动。
            let (_, recheck3) = self.open_verified_source(active)?;
            self.verify_same_source(&recheck3, &src_meta)?;

            tmp_file.sync_all()?;
            let tmp_after = tmp_file.metadata()?;
            if !same_file(&tmp_meta, &tmp_after)
                || tmp_after.nlink() != 1
                || tmp_after.len() != expected_size
            {
                return Err(StorageChanged);
            }
            drop(tmp_file);

            match project::publish::rename_file_exclusive(&snap_dir, &tmp_name, &sha256) {
                Ok(()) => {
                    project::publish::sync(&snap_dir)?;
                    if created_snapshots_dir {
                        project::publish::sync(&project_dir)?;
                    }
                    let published_meta = safe_fs::file_metadata(&snap_dir, sha256.as_ref())
                        .map_err(|_| StorageChanged)?;
                    if !same_file(&tmp_meta, &published_meta)
                        || published_meta.nlink() != 1
                        || published_meta.len() != expected_size
                    {
                        return Err(StorageChanged);
                    }
                    let stamp = BlobStamp::capture(&snap_dir, &published_meta)?;
                    Ok((false, true, stamp))
                }
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                    let Some(existing_meta) =
                        verify_blob_stream(&snap_dir, &sha256, expected_size, active)?
                    else {
                        return Err(InvalidProject);
                    };
                    if safe_fs::file_metadata(&snap_dir, tmp_name.as_ref())
                        .is_ok_and(|m| same_file(&tmp_meta, &m) && m.nlink() == 1)
                    {
                        let _ = snap_dir.remove_file(&tmp_name);
                    }
                    let stamp = BlobStamp::capture(&snap_dir, &existing_meta)?;
                    Ok((true, false, stamp))
                }
                Err(err) => Err(err.into()),
            }
        })();

        let (reused_blob, created_new_blob, blob_stamp) = match copy_result {
            Ok(outcome) => outcome,
            Err(err) => {
                if safe_fs::file_metadata(&snap_dir, tmp_name.as_ref())
                    .is_ok_and(|m| same_file(&tmp_meta, &m) && m.nlink() == 1)
                {
                    let _ = snap_dir.remove_file(&tmp_name);
                }
                // 显式释放 snap_dir 句柄后再尝试删空目录，避免 Windows 句柄占用失败。
                drop(snap_dir);
                if created_snapshots_dir {
                    let _ = project_dir.remove_dir(SNAPSHOTS_DIR);
                }
                return Err(err);
            }
        };

        Ok(StagedCapture {
            path: self.record.entry.path.clone(),
            request: self.request,
            digest: self.digest,
            sha256,
            size: expected_size,
            reused_blob,
            created_new_blob,
            blob_stamp,
            source_record: self.record,
        })
    }
}

impl WorkspaceStore {
    pub fn snapshots_read(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
    ) -> Result<View> {
        let review = self.review_snapshot(session, browser, cursor)?;
        let rev = revision(&review);
        let catalog = review.snapshots;
        let summary = Summary::from_catalog(catalog.as_ref());

        let mut counts = HashMap::<&str, usize>::new();
        if let Some(c) = &catalog {
            for rec in &c.records {
                *counts.entry(rec.record_id.as_str()).or_default() += 1;
            }
        }
        let eligible_ids: HashSet<&str> = review
            .records
            .iter()
            .filter(|r| eligible(r))
            .map(|r| r.entry.id.as_str())
            .collect();
        let sizes: HashMap<&str, Option<u64>> = review
            .records
            .iter()
            .filter(|r| !r.hidden && r.entry.kind == "file")
            .map(|r| (r.entry.id.as_str(), r.entry.size))
            .collect();
        let live_files = live_file_paths(&review.records);

        let files: Vec<FileOption> = review
            .view
            .items
            .iter()
            .filter(|item| item.kind == "file")
            .map(|item| FileOption {
                id: item.id.clone(),
                path: item.path.clone(),
                available: eligible_ids.contains(item.id.as_str()),
                size: sizes.get(item.id.as_str()).copied().flatten(),
                snapshot_count: counts.get(item.id.as_str()).copied().unwrap_or(0),
            })
            .collect();

        let snapshots: Vec<Entry> = catalog
            .as_ref()
            .map(|c| {
                c.records
                    .iter()
                    .rev()
                    .map(|rec| build_entry(rec, &live_files))
                    .collect()
            })
            .unwrap_or_default();

        let view = View {
            version: 1,
            revision: rev,
            can_capture: review.view.can_reconnect,
            summary,
            files,
            snapshots,
        };
        if !crate::browser::catalog::review_fits(&view) {
            return Err(CatalogLimit);
        }
        Ok(view)
    }

    pub fn prepare_snapshot_capture(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
        mut request: CaptureRequest,
    ) -> Result<PreparedCapture> {
        if request.version > 1 {
            return Err(NewerFormat);
        }
        if request.version != 1 || !valid_uuid_v4(&request.operation_id) {
            return Err(InvalidMetadata);
        }
        let digest = request.normalize_and_digest()?;
        if !valid_uuid(&request.record_id)
            || request.note.as_deref().is_some_and(|n| !valid_note(n))
        {
            return Err(InvalidMetadata);
        }
        let owner = self.project_scope(session).map_err(|_| StorageChanged)?;
        let tabs = [(browser, cursor, "")];
        let access = owner.snapshot(cursor, &tabs)?;
        let project_id = access.view.project_id.as_deref().ok_or(InvalidProject)?;
        if access.temporary || !access.view.can_save {
            return Err(ReadOnly);
        }

        // 先检查操作号幂等重放，避免成功后的重试被修订号变化误拒。
        if let Some(catalog) = &access.snapshots {
            if let Some(saved) = catalog
                .operations
                .iter()
                .find(|op| op.id == request.operation_id)
            {
                if saved.digest != digest {
                    return Err(OpConflict);
                }
                let rec = catalog
                    .records
                    .iter()
                    .find(|r| r.id == saved.snapshot_id)
                    .ok_or(InvalidProject)?;
                let review = self.review_snapshot(session, browser, cursor)?;
                let live_files = live_file_paths(&review.records);
                return Ok(PreparedCapture::Replayed(Box::new(CaptureResult {
                    version: 1,
                    snapshot: build_entry(rec, &live_files),
                    reused_blob: saved.reused_blob,
                    replayed: true,
                    summary: Summary::from_catalog(Some(catalog)),
                })));
            }
        }

        let review = self.review_snapshot(session, browser, cursor)?;
        if !review.view.can_reconnect {
            return Err(ReadOnly);
        }
        if revision(&review) != request.revision {
            return Err(StorageChanged);
        }
        let record = review
            .records
            .into_iter()
            .find(|r| r.entry.id == request.record_id && eligible(r))
            .ok_or(InvalidMetadata)?;
        if record.entry.size.ok_or(InvalidMetadata)? > MAX_SNAPSHOT_BYTES {
            return Err(SnapshotLimit);
        }

        let (reader, volume) = browser.snapshot_source(self, session, &review.catalog_revision)?;
        let private = owner.private_parent(&access.root, true)?.for_write()?;
        let (storage_parent, location) = match access.view.storage {
            StorageHint::Project => (access.root.dir.try_clone()?, LOCAL.to_owned()),
            StorageHint::Private => (private.try_clone()?, access.root.key.clone()),
        };

        Ok(PreparedCapture::Stage(Box::new(CaptureStager {
            reader,
            volume,
            record,
            storage_parent,
            location,
            private,
            project_id: project_id.to_owned(),
            request,
            digest,
        })))
    }

    pub fn commit_snapshot_capture(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
        staged: StagedCapture,
    ) -> Result<CaptureResult> {
        self.commit_snapshot_capture_inner(session, browser, cursor, staged, || Ok(()))
    }

    #[cfg(test)]
    pub(crate) fn commit_snapshot_capture_with_hook(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
        staged: StagedCapture,
        before_replace: impl FnOnce() -> Result<()>,
    ) -> Result<CaptureResult> {
        self.commit_snapshot_capture_inner(session, browser, cursor, staged, before_replace)
    }

    fn commit_snapshot_capture_inner(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
        staged: StagedCapture,
        before_replace: impl FnOnce() -> Result<()>,
    ) -> Result<CaptureResult> {
        let owner = self.project_scope(session).map_err(|_| StorageChanged)?;
        let tabs = [(browser, cursor, "")];
        let access = owner.snapshot(cursor, &tabs)?;
        let project_id = access.view.project_id.as_deref().ok_or(InvalidProject)?;
        if access.temporary || !access.view.can_save {
            return Err(ReadOnly);
        }
        let root = access.root;
        let private = owner.private_parent(&root, true)?.for_write()?;
        let _lock = migration::lock(&private)?;
        let (parent, location) = match access.view.storage {
            StorageHint::Project => (&root.dir, LOCAL),
            StorageHint::Private => (&private, root.key.as_str()),
        };

        let mut published = false;
        let result = (|| -> Result<CaptureResult> {
            let image = project::image::Image::at(parent, location)?.ok_or(StorageChanged)?;
            if image.project.id != project_id {
                return Err(StorageChanged);
            }
            let mut data = project::database::decode(&image.db)?;
            if let Some(catalog) = &data.snapshots {
                if let Some(saved) = catalog
                    .operations
                    .iter()
                    .find(|op| op.id == staged.request.operation_id)
                {
                    if saved.digest != staged.digest {
                        return Err(OpConflict);
                    }
                    let rec = catalog
                        .records
                        .iter()
                        .find(|r| r.id == saved.snapshot_id)
                        .ok_or(InvalidProject)?;
                    let review = self.review_snapshot(session, browser, cursor)?;
                    let live_files = live_file_paths(&review.records);
                    return Ok(CaptureResult {
                        version: 1,
                        snapshot: build_entry(rec, &live_files),
                        reused_blob: saved.reused_blob,
                        replayed: true,
                        summary: Summary::from_catalog(Some(catalog)),
                    });
                }
            }

            let review = self.review_snapshot(session, browser, cursor)?;
            if !review.view.can_reconnect {
                return Err(ReadOnly);
            }
            if revision(&review) != staged.request.revision {
                return Err(StorageChanged);
            }
            let live_record = review
                .records
                .iter()
                .find(|r| r.entry.id == staged.request.record_id && eligible(r))
                .ok_or(StorageChanged)?;
            if live_record.identity != staged.source_record.identity
                || live_record.entry.path != staged.path
                || live_record.entry.size != Some(staged.size)
            {
                return Err(StorageChanged);
            }

            // 确认 snapshots 目录与目标内容对象的身份、时间戳、大小与链接数与阶段 2 核验时完全一致。
            let project_dir = safe_fs::open_dir(parent, location.as_ref())?;
            let snap_dir = safe_fs::open_dir(&project_dir, SNAPSHOTS_DIR.as_ref())
                .map_err(|_| StorageChanged)?;
            let blob_meta = safe_fs::file_metadata(&snap_dir, staged.sha256.as_ref())
                .map_err(|_| StorageChanged)?;
            if !staged
                .blob_stamp
                .matches(&snap_dir, &blob_meta, staged.size)
            {
                return Err(StorageChanged);
            }

            if space::available(parent)? < DATABASE_LIMIT as u64 + 65536 {
                return Err(InsufficientSpace);
            }

            let captured_at_ms: u64 = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| StorageError)?
                .as_millis()
                .try_into()
                .map_err(|_| StorageError)?;
            if !(1..=MAX_MS).contains(&captured_at_ms) {
                return Err(StorageError);
            }

            let record = SnapshotRecord {
                id: Uuid::new_v4().to_string(),
                record_id: staged.request.record_id.clone(),
                path: staged.path.clone(),
                sha256: staged.sha256.clone(),
                size: staged.size,
                captured_at_ms,
                trigger: SnapshotTrigger::Manual,
                protected: true,
                note: staged.request.note.clone(),
            };
            let receipt = SnapshotReceipt {
                id: staged.request.operation_id.clone(),
                digest: staged.digest.clone(),
                snapshot_id: record.id.clone(),
                reused_blob: staged.reused_blob,
            };

            let snapshots = data.snapshots.get_or_insert_with(SnapshotCatalog::new);
            snapshots.records.push(record.clone());
            snapshots.operations.push(receipt);

            let metadata = data.metadata.get_or_insert_with(Default::default);
            self.bind_catalog_records(session, &root, &data.project.id, metadata, Some(snapshots))?;

            let bytes = project::database::encode(
                &data.project,
                data.record.as_ref(),
                Some(metadata),
                &data.canvases,
                Some(snapshots),
                CatalogLimit,
            )?;
            project::database::decode(&bytes)?;

            before_replace()?;

            let wanted = HashSet::from([staged.request.record_id.clone()]);
            project::publish::replace_database(parent, location, &image, &bytes, || {
                let latest = self.review_snapshot(session, browser, cursor)?;
                if !latest.view.can_reconnect
                    || revision(&latest) != staged.request.revision
                    || migration::identity(&owner.private_parent(&root, false)?.for_write()?)?
                        != migration::identity(&private)?
                {
                    return Err(StorageChanged);
                }
                let files = browser
                    .graph_catalog(self, session, &latest.catalog_revision)
                    .and_then(|c| c.resolve(Some(&wanted)))
                    .map_err(|_| StorageChanged)?;
                if files.entries.len() != 1
                    || files.entries.iter().any(|r| {
                        r.entry.id != staged.request.record_id
                            || !eligible(r)
                            || !files.verified_exact(r)
                    })
                {
                    return Err(StorageChanged);
                }
                let live_project_dir =
                    safe_fs::open_dir(parent, location.as_ref()).map_err(|_| StorageChanged)?;
                let live_snap_dir = safe_fs::open_dir(&live_project_dir, SNAPSHOTS_DIR.as_ref())
                    .map_err(|_| StorageChanged)?;
                let check_meta = safe_fs::file_metadata(&live_snap_dir, staged.sha256.as_ref())
                    .map_err(|_| StorageChanged)?;
                if !staged
                    .blob_stamp
                    .matches(&live_snap_dir, &check_meta, staged.size)
                {
                    return Err(StorageChanged);
                }
                Ok(())
            })?;
            published = true;
            // 同步刷新本机身份登记摘要，但不应因刷新失败将已发布的提交判错或触发清理。
            let _ = owner.current(&root);

            let summary = Summary::from_catalog(Some(snapshots));
            let snapshot = Entry {
                id: record.id,
                record_id: record.record_id,
                path: record.path,
                current_path: Some(staged.path),
                available: true,
                sha256: record.sha256,
                size: record.size,
                captured_at_ms: record.captured_at_ms,
                trigger: record.trigger,
                protected: record.protected,
                note: record.note,
            };
            Ok(CaptureResult {
                version: 1,
                snapshot,
                reused_blob: staged.reused_blob,
                replayed: false,
                summary,
            })
        })();

        if !published && result.is_err() && staged.created_new_blob {
            if let Ok(Some(decoded)) = project::read_project(parent, location) {
                let referenced = decoded
                    .snapshots
                    .as_ref()
                    .is_some_and(|s| s.records.iter().any(|r| r.sha256 == staged.sha256));
                if decoded.project.id == project_id && !referenced {
                    if let Ok(project_dir) = safe_fs::open_dir(parent, location.as_ref()) {
                        if let Ok(snap_dir) =
                            safe_fs::open_dir(&project_dir, SNAPSHOTS_DIR.as_ref())
                        {
                            if let Ok(dir_meta) = snap_dir.dir_metadata() {
                                if (dir_meta.dev(), dir_meta.ino()) == staged.blob_stamp.dir_id
                                    && safe_fs::file_metadata(&snap_dir, staged.sha256.as_ref())
                                        .is_ok_and(|m| {
                                            m.dev() == staged.blob_stamp.dev
                                                && m.ino() == staged.blob_stamp.ino
                                                && m.nlink() == 1
                                        })
                                {
                                    let _ = snap_dir.remove_file(&staged.sha256);
                                }
                            }
                            drop(snap_dir);
                            let _ = project_dir.remove_dir(SNAPSHOTS_DIR);
                        }
                    }
                }
            }
        }
        result
    }

    pub fn capture_snapshot(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
        request: CaptureRequest,
    ) -> Result<CaptureResult> {
        match self.prepare_snapshot_capture(session, browser, cursor, request)? {
            PreparedCapture::Replayed(result) => Ok(*result),
            PreparedCapture::Stage(stager) => {
                let staged = stager.run(&|| true)?;
                self.commit_snapshot_capture(session, browser, cursor, staged)
            }
        }
    }

    pub fn prepare_snapshot_verify(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
        snapshot_id: &str,
    ) -> Result<impl FnOnce(&dyn Fn() -> bool) -> Result<VerifyResult> + Send + 'static> {
        if !valid_uuid(snapshot_id) {
            return Err(InvalidMetadata);
        }
        let owner = self.project_scope(session).map_err(|_| StorageChanged)?;
        let tabs = [(browser, cursor, "")];
        let snap = owner.snapshot(cursor, &tabs)?;
        snap.view.project_id.as_deref().ok_or(InvalidProject)?;
        if snap.temporary {
            return Err(ReadOnly);
        }
        let record = snap
            .snapshots
            .as_ref()
            .and_then(|catalog| catalog.records.iter().find(|r| r.id == snapshot_id))
            .ok_or(InvalidMetadata)?;
        let id = record.id.clone();
        let sha256 = record.sha256.clone();
        let size = record.size;
        let project_dir = owner.organization_dir(&snap.root, snap.view.storage)?;
        let snap_dir = safe_fs::open_dir(&project_dir, SNAPSHOTS_DIR.as_ref())?;
        Ok(move |active: &dyn Fn() -> bool| {
            let verified = verify_blob_stream(&snap_dir, &sha256, size, active)?.is_some();
            Ok(VerifyResult {
                version: 1,
                snapshot_id: id,
                sha256,
                size,
                verified,
            })
        })
    }

    pub fn verify_snapshot(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
        snapshot_id: &str,
    ) -> Result<VerifyResult> {
        self.prepare_snapshot_verify(session, browser, cursor, snapshot_id)?(&|| true)
    }

    pub fn restore_snapshot_as_new(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
        snapshot_id: &str,
        dest_name: &str,
    ) -> Result<crate::snapshot_policy::RestoreReport> {
        if !valid_uuid(snapshot_id) {
            return Err(InvalidMetadata);
        }
        let owner = self.project_scope(session).map_err(|_| StorageChanged)?;
        let tabs = [(browser, cursor, "")];
        let snap = owner.snapshot(cursor, &tabs)?;
        snap.view.project_id.as_deref().ok_or(InvalidProject)?;
        if snap.temporary || !snap.view.can_save || !snap.root.writable {
            return Err(ReadOnly);
        }
        let record = snap
            .snapshots
            .as_ref()
            .and_then(|catalog| catalog.records.iter().find(|r| r.id == snapshot_id))
            .ok_or(InvalidMetadata)?
            .clone();
        let project_dir = owner.organization_dir(&snap.root, snap.view.storage)?;
        let snap_dir = safe_fs::open_dir(&project_dir, SNAPSHOTS_DIR.as_ref())?;
        crate::snapshot_policy::restore_snapshot_to_new_file(
            &snap_dir,
            &record,
            &snap.root.dir,
            dest_name,
        )
    }
}

#[cfg(all(test, any(target_os = "macos", windows)))]
mod tests;
