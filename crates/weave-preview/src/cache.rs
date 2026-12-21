//! D03 预览缓存（LRU 预算、按绑定/修订/引擎隔离、源变更与空间锁定失效）与线程安全取消注册表（Q59）。

use crate::hash::{is_valid_sha256_hex, sha256_hex, unique_token, Sha256};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// 默认预览缓存预算：2 GiB（2,147,483,648 字节）。
pub const DEFAULT_BUDGET_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// 缓存状态视图契约版本（对齐 `tests/preview-upgrade-v1.json`）。
pub const CACHE_STATUS_VERSION: u32 = 1;
/// 本地缓存索引格式版本。
const CACHE_INDEX_VERSION: u32 = 1;
const INDEX_FILE_NAME: &str = "index.json";
const TMP_PREFIX: &str = ".tmp-";
const BLOB_SUFFIX: &str = ".blob";

/// 预览缓存结构化错误。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CacheError {
    InvalidKey { reason: String },
    PathTraversal { path: String },
    CorruptedIndex { reason: String },
    StorageError { reason: String },
}

impl fmt::Display for CacheError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidKey { reason } => write!(f, "invalid cache key: {reason}"),
            Self::PathTraversal { path } => write!(f, "unsafe cache path rejected: {path}"),
            Self::CorruptedIndex { reason } => write!(f, "corrupted cache index: {reason}"),
            Self::StorageError { reason } => write!(f, "cache storage error: {reason}"),
        }
    }
}

impl std::error::Error for CacheError {}

/// 预览缓存键：按工作空间、授权根、记录、修订、解析引擎与变体完全隔离。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CacheKey {
    pub space_id: String,
    pub root_key: String,
    pub record_id: String,
    pub revision: String,
    pub engine_id: String,
    pub variant: String,
}

impl CacheKey {
    /// 校验全部六个维度均非空。
    pub fn validate(&self) -> Result<(), CacheError> {
        let fields = [
            ("spaceId", &self.space_id),
            ("rootKey", &self.root_key),
            ("recordId", &self.record_id),
            ("revision", &self.revision),
            ("engineId", &self.engine_id),
            ("variant", &self.variant),
        ];
        for (name, val) in fields {
            if val.is_empty() {
                return Err(CacheError::InvalidKey {
                    reason: format!("{name} must not be empty"),
                });
            }
        }
        Ok(())
    }

    /// 将缓存键映射为定长 64 位小写十六进制单级安全标识，不泄漏任何源路径或业务标识。
    pub fn blob_id(&self) -> String {
        let mut hasher = Sha256::new();
        for field in [
            &self.space_id,
            &self.root_key,
            &self.record_id,
            &self.revision,
            &self.engine_id,
            &self.variant,
        ] {
            let bytes = field.as_bytes();
            hasher.update(&(bytes.len() as u64).to_be_bytes());
            hasher.update(bytes);
        }
        hasher.finalize_hex()
    }
}

/// 预览缓存状态视图（字段严格对齐 `tests/preview-upgrade-v1.json` 的 `cacheStatus`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CacheStatusView {
    pub version: u32,
    pub budget_bytes: u64,
    pub used_bytes: u64,
    pub entry_count: usize,
    pub active_tasks: usize,
    pub max_prefetch: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CacheEntryMeta {
    blob_id: String,
    space_id: String,
    root_key: String,
    record_id: String,
    revision: String,
    engine_id: String,
    variant: String,
    size_bytes: u64,
    sha256: String,
    access_seq: u64,
}

impl CacheEntryMeta {
    fn matches_key(&self, key: &CacheKey) -> bool {
        self.space_id == key.space_id
            && self.root_key == key.root_key
            && self.record_id == key.record_id
            && self.revision == key.revision
            && self.engine_id == key.engine_id
            && self.variant == key.variant
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CacheIndex {
    version: u32,
    next_seq: u64,
    entries: Vec<CacheEntryMeta>,
}

impl Default for CacheIndex {
    fn default() -> Self {
        Self {
            version: CACHE_INDEX_VERSION,
            next_seq: 0,
            entries: Vec::new(),
        }
    }
}

/// 目录持久化预览缓存：索引 `index.json` 与单级 `<hash>.blob` 文件均采用临时文件原子替换。
#[derive(Debug)]
pub struct PreviewCache {
    dir: PathBuf,
    budget_bytes: u64,
    index: CacheIndex,
}

impl PreviewCache {
    /// 打开或初始化预览缓存目录，清理残留 `.tmp-*` 与孤立 `.blob`，并按当前预算收敛。
    pub fn open(dir: &Path, budget_bytes: u64) -> Result<Self, CacheError> {
        ensure_safe_cache_dir(dir)?;
        cleanup_stale_temps(dir)?;

        let index_path = dir.join(INDEX_FILE_NAME);
        let mut index = match fs::symlink_metadata(&index_path) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(CacheError::PathTraversal {
                        path: INDEX_FILE_NAME.into(),
                    });
                }
                if !meta.is_file() {
                    return Err(CacheError::CorruptedIndex {
                        reason: "index.json is not a regular file".into(),
                    });
                }
                let raw = fs::read(&index_path).map_err(|e| storage_err("read cache index", e))?;
                let parsed: CacheIndex =
                    serde_json::from_slice(&raw).map_err(|e| CacheError::CorruptedIndex {
                        reason: format!("invalid index json: {e}"),
                    })?;
                if parsed.version != CACHE_INDEX_VERSION {
                    return Err(CacheError::CorruptedIndex {
                        reason: format!("unsupported cache index version {}", parsed.version),
                    });
                }
                parsed
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => CacheIndex::default(),
            Err(err) => return Err(storage_err("stat cache index", err)),
        };

        // 过滤无效记录或缺失/软链 blob 的悬挂条目。
        let mut dirty = false;
        let mut seen_ids = HashSet::with_capacity(index.entries.len());
        let mut max_seq = index.next_seq;
        index.entries.retain(|entry| {
            let valid_id = is_valid_sha256_hex(&entry.blob_id)
                && is_valid_sha256_hex(&entry.sha256)
                && seen_ids.insert(entry.blob_id.clone());
            if !valid_id {
                dirty = true;
                return false;
            }
            let blob_path = blob_path_for(dir, &entry.blob_id);
            match fs::symlink_metadata(&blob_path) {
                Ok(meta) if !meta.file_type().is_symlink() && meta.is_file() => {
                    max_seq = max_seq.max(entry.access_seq);
                    true
                }
                _ => {
                    dirty = true;
                    false
                }
            }
        });
        index.next_seq = max_seq;

        // 清理未被索引引用的孤立 `.blob` 文件（绝不触碰外部目录）。
        cleanup_orphan_blobs(dir, &seen_ids)?;

        let mut cache = Self {
            dir: dir.to_path_buf(),
            budget_bytes,
            index,
        };

        if cache.evict_to_budget(budget_bytes)? {
            dirty = true;
        }
        if dirty || !index_path.exists() {
            cache.persist_index()?;
        }

        Ok(cache)
    }

    /// 写入缓存条目。
    /// - 单条超过总预算时拒绝缓存但不报错崩溃，同时移除该键可能存在的旧条目；
    /// - 写入前后严格按单调递增 `access_seq` 淘汰最久未用条目，确保 `used_bytes <= budget_bytes`。
    pub fn put(&mut self, key: &CacheKey, bytes: &[u8]) -> Result<CacheStatusView, CacheError> {
        key.validate()?;

        let blob_id = key.blob_id();
        let size = bytes.len() as u64;

        // 若旧条目存在，先移除旧元数据（避免重复计费或超预算时残留过期条目）。
        let mut removed_old = false;
        if let Some(pos) = self.index.entries.iter().position(|e| e.blob_id == blob_id) {
            self.index.entries.remove(pos);
            removed_old = true;
        }

        if size > self.budget_bytes {
            if removed_old {
                let _ = remove_blob_file(&self.dir, &blob_id);
                self.persist_index()?;
            }
            return Ok(self.status(0, 0));
        }

        // 写入前按最久未用顺序淘汰旧条目，留足空间。
        let target_before_write = self.budget_bytes.saturating_sub(size);
        let _ = self.evict_to_budget(target_before_write)?;

        let payload_sha256 = sha256_hex(bytes);
        let blob_path = blob_path_for(&self.dir, &blob_id);
        write_atomic(&self.dir, &blob_path, bytes)?;

        let seq = self.next_seq();
        self.index.entries.push(CacheEntryMeta {
            blob_id,
            space_id: key.space_id.clone(),
            root_key: key.root_key.clone(),
            record_id: key.record_id.clone(),
            revision: key.revision.clone(),
            engine_id: key.engine_id.clone(),
            variant: key.variant.clone(),
            size_bytes: size,
            sha256: payload_sha256,
            access_seq: seq,
        });

        // 写入后二次守卫，确保预算绝不超限。
        let _ = self.evict_to_budget(self.budget_bytes)?;
        self.persist_index()?;

        Ok(self.status(0, 0))
    }

    /// 读取缓存条目。命中时刷新单调 `access_seq` 并校验字节长度与 SHA-256；
    /// 发现缺失、符号链接或内容损坏时自动剔除条目并返回 `Ok(None)`。
    pub fn get(&mut self, key: &CacheKey) -> Result<Option<Vec<u8>>, CacheError> {
        key.validate()?;
        let blob_id = key.blob_id();

        let Some(pos) = self
            .index
            .entries
            .iter()
            .position(|e| e.blob_id == blob_id && e.matches_key(key))
        else {
            return Ok(None);
        };

        let expected_size = self.index.entries[pos].size_bytes;
        let expected_sha256 = self.index.entries[pos].sha256.clone();
        let blob_path = blob_path_for(&self.dir, &blob_id);

        let valid_bytes = match fs::symlink_metadata(&blob_path) {
            Ok(meta) if !meta.file_type().is_symlink() && meta.is_file() => {
                match fs::read(&blob_path) {
                    Ok(data)
                        if data.len() as u64 == expected_size
                            && sha256_hex(&data) == expected_sha256 =>
                    {
                        Some(data)
                    }
                    _ => None,
                }
            }
            _ => None,
        };

        match valid_bytes {
            Some(data) => {
                let seq = self.next_seq();
                self.index.entries[pos].access_seq = seq;
                self.persist_index()?;
                Ok(Some(data))
            }
            None => {
                self.index.entries.remove(pos);
                let _ = remove_blob_file(&self.dir, &blob_id);
                self.persist_index()?;
                Ok(None)
            }
        }
    }

    /// 源记录变更时失效该记录下全部缓存（所有修订、引擎与变体）。
    pub fn invalidate_record(
        &mut self,
        space_id: &str,
        root_key: &str,
        record_id: &str,
    ) -> Result<usize, CacheError> {
        self.remove_matching(|e| {
            e.space_id == space_id && e.root_key == root_key && e.record_id == record_id
        })
    }

    /// 源记录升级到新修订后，失效同记录下除 `keep_revision` 之外的全部旧修订缓存。
    pub fn invalidate_revision(
        &mut self,
        space_id: &str,
        root_key: &str,
        record_id: &str,
        keep_revision: &str,
    ) -> Result<usize, CacheError> {
        self.remove_matching(|e| {
            e.space_id == space_id
                && e.root_key == root_key
                && e.record_id == record_id
                && e.revision != keep_revision
        })
    }

    /// 空间锁定或切换空间时立即清零该空间全部缓存。
    pub fn invalidate_space(&mut self, space_id: &str) -> Result<usize, CacheError> {
        self.remove_matching(|e| e.space_id == space_id)
    }

    /// 手动清理全部预览缓存。仅操作本缓存目录内的 `.blob`、`.tmp-*` 与 `index.json`，
    /// 绝不触碰父目录、兄弟目录或任何项目原件与附件。
    pub fn clear_all(&mut self) -> Result<usize, CacheError> {
        let removed = self.index.entries.len();
        for entry in self.index.entries.drain(..) {
            remove_blob_file(&self.dir, &entry.blob_id)?;
        }
        cleanup_orphan_blobs(&self.dir, &HashSet::new())?;
        cleanup_stale_temps(&self.dir)?;
        self.persist_index()?;
        Ok(removed)
    }

    /// 返回当前缓存状态视图（与 `tests/preview-upgrade-v1.json` 的 `cacheStatus` 严格对齐）。
    pub fn status(&self, active_tasks: usize, max_prefetch: usize) -> CacheStatusView {
        CacheStatusView {
            version: CACHE_STATUS_VERSION,
            budget_bytes: self.budget_bytes,
            used_bytes: self.used_bytes(),
            entry_count: self.index.entries.len(),
            active_tasks,
            max_prefetch,
        }
    }

    fn used_bytes(&self) -> u64 {
        self.index
            .entries
            .iter()
            .fold(0u64, |acc, e| acc.saturating_add(e.size_bytes))
    }

    fn next_seq(&mut self) -> u64 {
        self.index.next_seq = self.index.next_seq.saturating_add(1);
        self.index.next_seq
    }

    fn evict_to_budget(&mut self, max_bytes: u64) -> Result<bool, CacheError> {
        let mut evicted_any = false;
        while self.used_bytes() > max_bytes {
            let Some((victim_idx, _)) = self
                .index
                .entries
                .iter()
                .enumerate()
                .min_by_key(|(_, e)| e.access_seq)
            else {
                break;
            };
            let victim = self.index.entries.remove(victim_idx);
            remove_blob_file(&self.dir, &victim.blob_id)?;
            evicted_any = true;
        }
        Ok(evicted_any)
    }

    fn remove_matching<F>(&mut self, mut predicate: F) -> Result<usize, CacheError>
    where
        F: FnMut(&CacheEntryMeta) -> bool,
    {
        let mut removed_ids = Vec::new();
        self.index.entries.retain(|entry| {
            if predicate(entry) {
                removed_ids.push(entry.blob_id.clone());
                false
            } else {
                true
            }
        });
        if removed_ids.is_empty() {
            return Ok(0);
        }
        for blob_id in &removed_ids {
            remove_blob_file(&self.dir, blob_id)?;
        }
        self.persist_index()?;
        Ok(removed_ids.len())
    }

    fn persist_index(&self) -> Result<(), CacheError> {
        let data =
            serde_json::to_vec_pretty(&self.index).map_err(|e| CacheError::StorageError {
                reason: format!("serialize cache index: {e}"),
            })?;
        let index_path = self.dir.join(INDEX_FILE_NAME);
        write_atomic(&self.dir, &index_path, &data)
    }
}

/// 单个预览任务的取消令牌。
#[derive(Debug, Clone)]
pub struct CancelToken {
    task_id: String,
    cancelled: Arc<AtomicBool>,
}

impl CancelToken {
    /// 返回目标任务是否已被请求取消。
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    /// 返回关联的任务 ID。
    pub fn task_id(&self) -> &str {
        &self.task_id
    }
}

/// 线程安全的预览任务取消注册表：取消单个任务仅置位目标令牌，绝不影响并发任务。
#[derive(Debug, Default)]
pub struct PreviewTaskHub {
    tasks: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl PreviewTaskHub {
    pub fn new() -> Self {
        Self::default()
    }

    /// 注册新任务并返回专属 `CancelToken`。若同 ID 旧任务仍存在，先标记旧令牌取消再替换。
    pub fn register(&self, task_id: String) -> CancelToken {
        let flag = Arc::new(AtomicBool::new(false));
        let mut guard = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(prev) = guard.insert(task_id.clone(), Arc::clone(&flag)) {
            prev.store(true, Ordering::Release);
        }
        CancelToken {
            task_id,
            cancelled: flag,
        }
    }

    /// 取消指定任务。返回 `true` 表示命中活跃任务并已置位取消标志，绝不影响其他并发任务。
    pub fn cancel(&self, task_id: &str) -> bool {
        let guard = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(flag) = guard.get(task_id) {
            flag.store(true, Ordering::Release);
            true
        } else {
            false
        }
    }

    /// 取消当前全部活跃任务（如工作空间锁定或窗口关闭场景）。
    pub fn cancel_all(&self) -> usize {
        let guard = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        for flag in guard.values() {
            flag.store(true, Ordering::Release);
        }
        guard.len()
    }

    /// 注销已结束的任务。
    pub fn finish(&self, task_id: &str) {
        let mut guard = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(task_id);
    }

    /// 返回当前仍在注册表中的活跃任务数量。
    pub fn active_count(&self) -> usize {
        let guard = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        guard.len()
    }
}

/// 按资源模式计算允许的预取上限：`eco` → 0，`balanced` → 2，`performance` → 4。
pub fn prefetch_limit(resource_mode: &str) -> usize {
    match resource_mode {
        "eco" => 0,
        "balanced" => 2,
        "performance" => 4,
        _ => 0,
    }
}

fn ensure_safe_cache_dir(dir: &Path) -> Result<(), CacheError> {
    match fs::symlink_metadata(dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(CacheError::PathTraversal { path: ".".into() });
            }
            if !meta.is_dir() {
                return Err(CacheError::StorageError {
                    reason: "cache path is not a directory".into(),
                });
            }
            Ok(())
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            fs::create_dir_all(dir).map_err(|e| storage_err("create cache directory", e))
        }
        Err(err) => Err(storage_err("stat cache directory", err)),
    }
}

fn blob_path_for(dir: &Path, blob_id: &str) -> PathBuf {
    dir.join(format!("{blob_id}{BLOB_SUFFIX}"))
}

fn write_atomic(dir: &Path, target: &Path, data: &[u8]) -> Result<(), CacheError> {
    let tmp_path = dir.join(format!("{TMP_PREFIX}{}", unique_token()));
    let write_res = (|| -> io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        file.write_all(data)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(storage_err("write temporary cache file", err));
    }
    if let Err(err) = fs::rename(&tmp_path, target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(storage_err("replace cache file atomically", err));
    }
    Ok(())
}

fn remove_blob_file(dir: &Path, blob_id: &str) -> Result<(), CacheError> {
    if !is_valid_sha256_hex(blob_id) {
        return Err(CacheError::PathTraversal {
            path: blob_id.to_string(),
        });
    }
    let path = blob_path_for(dir, blob_id);
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            // 仅移除符号链接本身，绝不追踪目标。
            fs::remove_file(&path).map_err(|e| storage_err("remove symlink blob", e))
        }
        Ok(meta) if meta.is_file() => {
            fs::remove_file(&path).map_err(|e| storage_err("remove blob file", e))
        }
        Ok(_) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(storage_err("stat blob file", err)),
    }
}

fn cleanup_stale_temps(dir: &Path) -> Result<(), CacheError> {
    let entries = fs::read_dir(dir).map_err(|e| storage_err("read cache dir for temps", e))?;
    for entry_res in entries {
        let entry = entry_res.map_err(|e| storage_err("iterate cache dir", e))?;
        let name = match entry.file_name().into_string() {
            Ok(name) => name,
            Err(_) => continue,
        };
        if !name.starts_with(TMP_PREFIX) {
            continue;
        }
        let path = entry.path();
        if let Ok(meta) = fs::symlink_metadata(&path) {
            if !meta.file_type().is_symlink() && meta.is_file() {
                let _ = fs::remove_file(&path);
            }
        }
    }
    Ok(())
}

fn cleanup_orphan_blobs(dir: &Path, live_ids: &HashSet<String>) -> Result<(), CacheError> {
    let entries = fs::read_dir(dir).map_err(|e| storage_err("read cache dir for blobs", e))?;
    for entry_res in entries {
        let entry = entry_res.map_err(|e| storage_err("iterate cache dir", e))?;
        let name = match entry.file_name().into_string() {
            Ok(name) => name,
            Err(_) => continue,
        };
        let Some(stem) = name.strip_suffix(BLOB_SUFFIX) else {
            continue;
        };
        if !is_valid_sha256_hex(stem) || live_ids.contains(stem) {
            continue;
        }
        let path = entry.path();
        if let Ok(meta) = fs::symlink_metadata(&path) {
            if !meta.file_type().is_symlink() && meta.is_file() {
                let _ = fs::remove_file(&path);
            }
        }
    }
    Ok(())
}

fn storage_err(context: &str, err: io::Error) -> CacheError {
    CacheError::StorageError {
        reason: format!("{context}: {}", err.kind()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;
    use std::thread;
    use tempfile::TempDir;

    fn make_key(
        space: &str,
        root: &str,
        record: &str,
        rev: &str,
        engine: &str,
        variant: &str,
    ) -> CacheKey {
        CacheKey {
            space_id: space.into(),
            root_key: root.into(),
            record_id: record.into(),
            revision: rev.into(),
            engine_id: engine.into(),
            variant: variant.into(),
        }
    }

    #[test]
    fn default_budget_is_exactly_2_gib() {
        assert_eq!(DEFAULT_BUDGET_BYTES, 2_147_483_648);
    }

    #[test]
    fn lru_eviction_uses_monotonic_access_seq_without_timestamp_jitter() {
        let root = TempDir::new().unwrap();
        let mut cache = PreviewCache::open(root.path(), 100).unwrap();

        let key_a = make_key("sp1", "root1", "recA", "rev1", "pdf", "page-1");
        let key_b = make_key("sp1", "root1", "recB", "rev1", "pdf", "page-1");
        let key_c = make_key("sp1", "root1", "recC", "rev1", "pdf", "page-1");

        cache.put(&key_a, &[b'a'; 40]).unwrap();
        cache.put(&key_b, &[b'b'; 40]).unwrap();
        // 访问 A 刷新其 access_seq，使 B 成为最久未用。
        assert_eq!(cache.get(&key_a).unwrap(), Some(vec![b'a'; 40]));

        // 写入 40 字节的 C：80 + 40 = 120 > 100，应精确淘汰 B，保留 A 与 C。
        let st = cache.put(&key_c, &[b'c'; 40]).unwrap();
        assert_eq!(st.used_bytes, 80);
        assert_eq!(st.entry_count, 2);
        assert!(cache.get(&key_b).unwrap().is_none());
        assert_eq!(cache.get(&key_a).unwrap(), Some(vec![b'a'; 40]));
        assert_eq!(cache.get(&key_c).unwrap(), Some(vec![b'c'; 40]));

        // 单条超过总预算时拒绝缓存但不报错崩溃，且不破坏现有缓存。
        let key_huge = make_key("sp1", "root1", "recHuge", "rev1", "pdf", "page-1");
        let st = cache.put(&key_huge, &[b'x'; 101]).unwrap();
        assert_eq!(st.used_bytes, 80);
        assert_eq!(st.entry_count, 2);
        assert!(cache.get(&key_huge).unwrap().is_none());
    }

    #[test]
    fn isolates_all_six_key_dimensions_and_hashes_filenames_safely() {
        let root = TempDir::new().unwrap();
        let mut cache = PreviewCache::open(root.path(), DEFAULT_BUDGET_BYTES).unwrap();

        let base = make_key(
            "space-a",
            "root/with/../secret",
            "rec-1",
            "rev-1",
            "fw-pdf",
            "thumb-256",
        );
        let diff_space = make_key(
            "space-b",
            "root/with/../secret",
            "rec-1",
            "rev-1",
            "fw-pdf",
            "thumb-256",
        );
        let diff_root = make_key(
            "space-a",
            "root-other",
            "rec-1",
            "rev-1",
            "fw-pdf",
            "thumb-256",
        );
        let diff_record = make_key(
            "space-a",
            "root/with/../secret",
            "rec-2",
            "rev-1",
            "fw-pdf",
            "thumb-256",
        );
        let diff_rev = make_key(
            "space-a",
            "root/with/../secret",
            "rec-1",
            "rev-2",
            "fw-pdf",
            "thumb-256",
        );
        let diff_engine = make_key(
            "space-a",
            "root/with/../secret",
            "rec-1",
            "rev-1",
            "builtin",
            "thumb-256",
        );
        let diff_variant = make_key(
            "space-a",
            "root/with/../secret",
            "rec-1",
            "rev-1",
            "fw-pdf",
            "page-1",
        );

        let keys = [
            (&base, b"base".as_slice()),
            (&diff_space, b"space".as_slice()),
            (&diff_root, b"root".as_slice()),
            (&diff_record, b"record".as_slice()),
            (&diff_rev, b"rev".as_slice()),
            (&diff_engine, b"engine".as_slice()),
            (&diff_variant, b"variant".as_slice()),
        ];
        for (k, val) in &keys {
            cache.put(k, val).unwrap();
        }
        for (k, val) in &keys {
            assert_eq!(cache.get(k).unwrap().as_deref(), Some(*val));
        }

        // 检查磁盘上所有文件名均为单级安全哈希或 index.json，不泄漏原路径。
        for entry in fs::read_dir(root.path()).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            assert!(!name.contains("secret"));
            assert!(!name.contains("space-a"));
            assert!(name == INDEX_FILE_NAME || name.ends_with(BLOB_SUFFIX));
        }
    }

    #[test]
    fn invalidates_on_source_change_revision_upgrade_and_space_lock() {
        let root = TempDir::new().unwrap();
        let mut cache = PreviewCache::open(root.path(), DEFAULT_BUDGET_BYTES).unwrap();

        let sp1_r1_v1 = make_key("sp1", "r1", "doc1", "rev1", "pdf", "p1");
        let sp1_r1_v2 = make_key("sp1", "r1", "doc1", "rev2", "pdf", "p1");
        let sp1_r1_doc2 = make_key("sp1", "r1", "doc2", "rev1", "pdf", "p1");
        let sp2_r1 = make_key("sp2", "r1", "doc1", "rev1", "pdf", "p1");

        cache.put(&sp1_r1_v1, b"old-rev").unwrap();
        cache.put(&sp1_r1_v2, b"new-rev").unwrap();
        cache.put(&sp1_r1_doc2, b"other-doc").unwrap();
        cache.put(&sp2_r1, b"other-space").unwrap();

        // 修订升级：保留 rev2，清掉 rev1。
        let removed = cache
            .invalidate_revision("sp1", "r1", "doc1", "rev2")
            .unwrap();
        assert_eq!(removed, 1);
        assert!(cache.get(&sp1_r1_v1).unwrap().is_none());
        assert_eq!(cache.get(&sp1_r1_v2).unwrap(), Some(b"new-rev".to_vec()));

        // 源变更失效整条记录。
        let removed = cache.invalidate_record("sp1", "r1", "doc1").unwrap();
        assert_eq!(removed, 1);
        assert!(cache.get(&sp1_r1_v2).unwrap().is_none());
        assert_eq!(
            cache.get(&sp1_r1_doc2).unwrap(),
            Some(b"other-doc".to_vec())
        );

        // 锁定/切空间立即清零 sp1，绝不影响 sp2。
        let removed = cache.invalidate_space("sp1").unwrap();
        assert_eq!(removed, 1);
        assert!(cache.get(&sp1_r1_doc2).unwrap().is_none());
        assert_eq!(cache.get(&sp2_r1).unwrap(), Some(b"other-space".to_vec()));
    }

    #[test]
    fn clear_all_only_touches_cache_dir_and_preserves_sibling_attachments() {
        let parent = TempDir::new().unwrap();
        let cache_dir = parent.path().join("preview-cache");
        let attachments_dir = parent.path().join("attachments");
        fs::create_dir_all(&attachments_dir).unwrap();
        let user_attachment = attachments_dir.join("contract-signed.pdf");
        fs::write(&user_attachment, b"precious-user-attachment").unwrap();

        let mut cache = PreviewCache::open(&cache_dir, DEFAULT_BUDGET_BYTES).unwrap();
        let k1 = make_key("sp1", "r1", "doc1", "rev1", "pdf", "p1");
        let k2 = make_key("sp1", "r1", "doc2", "rev1", "pdf", "p2");
        cache.put(&k1, &[1u8; 2048]).unwrap();
        cache.put(&k2, &[2u8; 2048]).unwrap();

        let cleared = cache.clear_all().unwrap();
        assert_eq!(cleared, 2);
        let st = cache.status(0, 2);
        assert_eq!(st.used_bytes, 0);
        assert_eq!(st.entry_count, 0);
        assert!(cache.get(&k1).unwrap().is_none());

        // 同父目录下的项目附件目录与文件原封不动。
        assert_eq!(
            fs::read(&user_attachment).unwrap(),
            b"precious-user-attachment"
        );
    }

    #[test]
    fn corrupted_blob_is_auto_evicted_on_get_and_persists_across_reopen() {
        let root = TempDir::new().unwrap();
        let key = make_key("sp1", "r1", "doc1", "rev1", "pdf", "p1");
        {
            let mut cache = PreviewCache::open(root.path(), DEFAULT_BUDGET_BYTES).unwrap();
            cache.put(&key, b"valid-preview-bytes").unwrap();
        }
        // 重新打开后仍命中。
        {
            let mut cache = PreviewCache::open(root.path(), DEFAULT_BUDGET_BYTES).unwrap();
            assert_eq!(
                cache.get(&key).unwrap(),
                Some(b"valid-preview-bytes".to_vec())
            );
            // 篡改磁盘上的 blob 文件。
            let blob_path = root.path().join(format!("{}{BLOB_SUFFIX}", key.blob_id()));
            fs::write(&blob_path, b"CORRUPTED-preview!!").unwrap();
            assert!(cache.get(&key).unwrap().is_none());
            assert!(!blob_path.exists());
            assert_eq!(cache.status(0, 2).entry_count, 0);
        }
    }

    #[test]
    fn cancelling_task_a_never_affects_concurrent_task_b() {
        let hub = Arc::new(PreviewTaskHub::new());
        let token_a = hub.register("task-a".into());
        let token_b = hub.register("task-b".into());
        assert_eq!(hub.active_count(), 2);

        let barrier = Arc::new(Barrier::new(3));
        let b_a = Arc::clone(&barrier);
        let b_b = Arc::clone(&barrier);

        let handle_a = thread::spawn(move || {
            b_a.wait();
            while !token_a.is_cancelled() {
                thread::yield_now();
            }
            assert_eq!(token_a.task_id(), "task-a");
            true
        });

        let hub_b = Arc::clone(&hub);
        let handle_b = thread::spawn(move || {
            b_b.wait();
            for _ in 0..64 {
                assert!(!token_b.is_cancelled());
                thread::yield_now();
            }
            let still_running = !token_b.is_cancelled();
            hub_b.finish("task-b");
            still_running
        });

        barrier.wait();
        assert!(hub.cancel("task-a"));
        assert!(!hub.cancel("non-existent-task"));

        assert!(handle_a.join().unwrap());
        assert!(handle_b.join().unwrap());
        hub.finish("task-a");
        assert_eq!(hub.active_count(), 0);
    }

    #[test]
    fn eco_mode_disables_prefetch_and_modes_match_spec() {
        assert_eq!(prefetch_limit("eco"), 0);
        assert_eq!(prefetch_limit("balanced"), 2);
        assert_eq!(prefetch_limit("performance"), 4);
        assert_eq!(prefetch_limit("unknown"), 0);
    }

    #[test]
    fn aligns_bidirectionally_with_preview_upgrade_v1_cache_status_contract() {
        let raw = include_str!("../../../tests/preview-upgrade-v1.json");
        let doc: serde_json::Value = serde_json::from_str(raw).unwrap();
        let fixture = doc.get("cacheStatus").unwrap().clone();

        let parsed: CacheStatusView = serde_json::from_value(fixture.clone()).unwrap();
        assert_eq!(parsed.version, 1);
        assert_eq!(parsed.budget_bytes, DEFAULT_BUDGET_BYTES);
        assert_eq!(parsed.used_bytes, 4096);
        assert_eq!(parsed.entry_count, 2);
        assert_eq!(parsed.active_tasks, 0);
        assert_eq!(parsed.max_prefetch, 2);

        let reserialized = serde_json::to_value(&parsed).unwrap();
        assert_eq!(reserialized, fixture);

        // 真实缓存实例产生完全一致的契约 JSON。
        let root = TempDir::new().unwrap();
        let mut cache = PreviewCache::open(root.path(), DEFAULT_BUDGET_BYTES).unwrap();
        cache
            .put(
                &make_key("sp1", "r1", "d1", "v1", "pdf", "p1"),
                &[0u8; 2048],
            )
            .unwrap();
        cache
            .put(
                &make_key("sp1", "r1", "d2", "v1", "pdf", "p1"),
                &[1u8; 2048],
            )
            .unwrap();
        let live_status = cache.status(0, prefetch_limit("balanced"));
        assert_eq!(serde_json::to_value(&live_status).unwrap(), fixture);
    }

    #[test]
    fn validates_keys_handles_budget_shrink_on_reopen_and_cleans_orphans() {
        let root = TempDir::new().unwrap();
        let mut cache = PreviewCache::open(root.path(), 100).unwrap();

        let bad_key = make_key("", "r1", "d1", "v1", "pdf", "p1");
        assert!(matches!(
            cache.put(&bad_key, b"x"),
            Err(CacheError::InvalidKey { .. })
        ));

        let k1 = make_key("sp1", "r1", "d1", "v1", "pdf", "p1");
        let k2 = make_key("sp1", "r1", "d2", "v1", "pdf", "p1");
        cache.put(&k1, &[1u8; 40]).unwrap();
        cache.put(&k2, &[2u8; 40]).unwrap();
        // 刷新 k1 顺序使 k2 成为最久未用。
        assert!(cache.get(&k1).unwrap().is_some());

        // 放置模拟残留临时文件与孤立 blob 文件。
        let stale_tmp = root.path().join(".tmp-stale-crash");
        let orphan_blob = root.path().join(format!("{}{BLOB_SUFFIX}", "a".repeat(64)));
        fs::write(&stale_tmp, b"partial").unwrap();
        fs::write(&orphan_blob, b"orphan").unwrap();
        drop(cache);

        // 以更小预算重新打开：应清理残留临时文件与孤立 blob，并淘汰最久未用的 k2。
        let mut reopened = PreviewCache::open(root.path(), 50).unwrap();
        assert!(!stale_tmp.exists());
        assert!(!orphan_blob.exists());
        assert_eq!(reopened.status(0, 0).entry_count, 1);
        assert!(reopened.get(&k2).unwrap().is_none());
        assert_eq!(reopened.get(&k1).unwrap(), Some(vec![1u8; 40]));

        // 用超过总预算的新内容覆盖 k1 时，必须清除旧条目避免提供过期内容。
        reopened.put(&k1, &[9u8; 60]).unwrap();
        assert!(reopened.get(&k1).unwrap().is_none());
        assert_eq!(reopened.status(0, 0).used_bytes, 0);
    }

    #[test]
    fn duplicate_task_registration_cancels_superseded_token() {
        let hub = PreviewTaskHub::new();
        let old_token = hub.register("same-id".into());
        let new_token = hub.register("same-id".into());
        assert!(old_token.is_cancelled());
        assert!(!new_token.is_cancelled());
        assert_eq!(hub.active_count(), 1);
        assert_eq!(hub.cancel_all(), 1);
        assert!(new_token.is_cancelled());
        hub.finish("same-id");
        assert_eq!(hub.active_count(), 0);
    }
}
