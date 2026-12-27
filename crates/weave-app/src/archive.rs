//! D14 压缩包免解压浏览、选择性安全解压与排他 ZIP 创建（Q47、Q58、Q139）。
//!
//! 基于纯 Rust 与已锁定的 `flate2`（raw deflate）及内置 IEEE CRC32 实现标准 ZIP 读取与写入，
//! 内置防路径穿越、防软链逃逸、防压缩炸弹、加密条目拒绝及 C15 输出前检查门禁。

use crate::output_guard::{OutputCheckResult, REASON_TARGET_OCCUPIED};
use crate::project::ProjectError;
use flate2::{read::DeflateDecoder, write::DeflateEncoder, Compression};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

/// 有界展开单个 zlib 数据流，尾部仅允许文档格式的空白分隔。
pub fn bounded_zlib(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    use flate2::{Decompress, FlushDecompress, Status};
    let mut decoder = Decompress::new(true);
    let mut buf = [0u8; 16384];
    let mut output = Vec::new();
    loop {
        let start = decoder.total_in() as usize;
        let status = decoder
            .decompress(&data[start..], &mut buf, FlushDecompress::None)
            .ok()?;
        let used = decoder.total_in() as usize;
        let count = decoder.total_out() as usize;
        if count > limit || (used == start && count == output.len() && status != Status::StreamEnd)
        {
            return None;
        }
        output.extend_from_slice(&buf[..count - output.len()]);
        if status == Status::StreamEnd {
            return data[used..]
                .iter()
                .all(u8::is_ascii_whitespace)
                .then_some(output);
        }
    }
}

const SIG_LOCAL_FILE_HEADER: u32 = 0x0403_4b50;
const SIG_CENTRAL_DIR_HEADER: u32 = 0x0201_4b50;
const SIG_END_OF_CENTRAL_DIR: u32 = 0x0605_4b50;

const METHOD_STORE: u16 = 0;
const METHOD_DEFLATE: u16 = 8;

const FLAG_ENCRYPTED: u16 = 0x0001;
const FLAG_UTF8: u16 = 0x0800;

const UNIX_FILE_TYPE_MASK: u32 = 0o170_000;
const UNIX_FILE_TYPE_SYMLINK: u32 = 0o120_000;

const EOCD_MIN_LEN: usize = 22;
const EOCD_MAX_COMMENT: usize = 65_535;
const CDFH_MIN_LEN: usize = 46;
const LFH_MIN_LEN: usize = 30;

/// 解压与浏览安全限额（默认拦截 ZIP 压缩炸弹与超深目录）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveLimits {
    pub max_entries: usize,
    pub max_depth: usize,
    pub max_entry_bytes: u64,
    pub max_total_bytes: u64,
    pub max_compression_ratio: u64,
}

impl Default for ArchiveLimits {
    fn default() -> Self {
        Self {
            max_entries: 4096,
            max_depth: 32,
            max_entry_bytes: 64 * 1024 * 1024,
            max_total_bytes: 256 * 1024 * 1024,
            max_compression_ratio: 100,
        }
    }
}

/// 从 ZIP 中央目录解析出的条目元数据（免解压）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveEntry {
    pub name: String,
    pub uncompressed_size: u64,
    pub compressed_size: u64,
    pub compression_method: u16,
    pub crc32: u32,
    pub is_dir: bool,
    pub encrypted: bool,
}

#[derive(Clone, Debug)]
struct ParsedCentralEntry {
    entry: ArchiveEntry,
    flags: u16,
    external_attr: u32,
    local_header_offset: u64,
}

/// 计算标准 IEEE 802.3 CRC32 校验值（多项式 0xEDB88320）。
pub fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn read_u16_le(bytes: &[u8], offset: usize) -> Result<u16, ProjectError> {
    let slice = bytes
        .get(offset..offset + 2)
        .ok_or(ProjectError::InvalidProject)?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Result<u32, ProjectError> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or(ProjectError::InvalidProject)?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn find_eocd(zip_bytes: &[u8]) -> Result<usize, ProjectError> {
    if zip_bytes.len() < EOCD_MIN_LEN {
        return Err(ProjectError::InvalidProject);
    }
    let min_pos = zip_bytes
        .len()
        .saturating_sub(EOCD_MIN_LEN + EOCD_MAX_COMMENT);
    let max_pos = zip_bytes.len() - EOCD_MIN_LEN;
    for pos in (min_pos..=max_pos).rev() {
        if read_u32_le(zip_bytes, pos)? == SIG_END_OF_CENTRAL_DIR {
            let comment_len = usize::from(read_u16_le(zip_bytes, pos + 20)?);
            if pos + EOCD_MIN_LEN + comment_len == zip_bytes.len() {
                return Ok(pos);
            }
        }
    }
    Err(ProjectError::InvalidProject)
}

fn parse_central_directory(
    zip_bytes: &[u8],
    max_entries: usize,
) -> Result<Vec<ParsedCentralEntry>, ProjectError> {
    let eocd_pos = find_eocd(zip_bytes)?;
    let disk_num = read_u16_le(zip_bytes, eocd_pos + 4)?;
    let cd_start_disk = read_u16_le(zip_bytes, eocd_pos + 6)?;
    let entries_on_disk = read_u16_le(zip_bytes, eocd_pos + 8)?;
    let total_entries = read_u16_le(zip_bytes, eocd_pos + 10)?;
    let cd_size = read_u32_le(zip_bytes, eocd_pos + 12)?;
    let cd_offset = read_u32_le(zip_bytes, eocd_pos + 16)?;

    if disk_num != 0 || cd_start_disk != 0 || entries_on_disk != total_entries {
        return Err(ProjectError::InvalidProject);
    }
    if total_entries == u16::MAX || cd_size == u32::MAX || cd_offset == u32::MAX {
        return Err(ProjectError::InvalidProject);
    }
    let total_entries_usize = usize::from(total_entries);
    if total_entries_usize > max_entries {
        return Err(ProjectError::CatalogLimit);
    }

    let cd_start = usize::try_from(cd_offset).map_err(|_| ProjectError::InvalidProject)?;
    let cd_len = usize::try_from(cd_size).map_err(|_| ProjectError::InvalidProject)?;
    let cd_end = cd_start
        .checked_add(cd_len)
        .ok_or(ProjectError::InvalidProject)?;
    if cd_end > eocd_pos {
        return Err(ProjectError::InvalidProject);
    }

    let mut entries = Vec::with_capacity(total_entries_usize);
    let mut cursor = cd_start;
    for _ in 0..total_entries_usize {
        if cursor
            .checked_add(CDFH_MIN_LEN)
            .is_none_or(|end| end > cd_end)
        {
            return Err(ProjectError::InvalidProject);
        }
        if read_u32_le(zip_bytes, cursor)? != SIG_CENTRAL_DIR_HEADER {
            return Err(ProjectError::InvalidProject);
        }
        let flags = read_u16_le(zip_bytes, cursor + 8)?;
        let compression_method = read_u16_le(zip_bytes, cursor + 10)?;
        let crc32 = read_u32_le(zip_bytes, cursor + 16)?;
        let compressed_size = read_u32_le(zip_bytes, cursor + 20)?;
        let uncompressed_size = read_u32_le(zip_bytes, cursor + 24)?;
        let name_len = usize::from(read_u16_le(zip_bytes, cursor + 28)?);
        let extra_len = usize::from(read_u16_le(zip_bytes, cursor + 30)?);
        let comment_len = usize::from(read_u16_le(zip_bytes, cursor + 32)?);
        let disk_start = read_u16_le(zip_bytes, cursor + 34)?;
        let external_attr = read_u32_le(zip_bytes, cursor + 38)?;
        let local_header_offset = read_u32_le(zip_bytes, cursor + 42)?;

        if disk_start != 0
            || compressed_size == u32::MAX
            || uncompressed_size == u32::MAX
            || local_header_offset == u32::MAX
        {
            return Err(ProjectError::InvalidProject);
        }

        let name_start = cursor + CDFH_MIN_LEN;
        let name_end = name_start
            .checked_add(name_len)
            .ok_or(ProjectError::InvalidProject)?;
        let next_cursor = name_end
            .checked_add(extra_len)
            .and_then(|v| v.checked_add(comment_len))
            .ok_or(ProjectError::InvalidProject)?;
        if next_cursor > cd_end {
            return Err(ProjectError::InvalidProject);
        }

        let name_bytes = &zip_bytes[name_start..name_end];
        let name =
            String::from_utf8(name_bytes.to_vec()).map_err(|_| ProjectError::InvalidProject)?;
        let is_dir = name.ends_with('/');
        let encrypted = (flags & FLAG_ENCRYPTED) != 0;

        entries.push(ParsedCentralEntry {
            entry: ArchiveEntry {
                name,
                uncompressed_size: u64::from(uncompressed_size),
                compressed_size: u64::from(compressed_size),
                compression_method,
                crc32,
                is_dir,
                encrypted,
            },
            flags,
            external_attr,
            local_header_offset: u64::from(local_header_offset),
        });
        cursor = next_cursor;
    }

    if cursor != cd_end {
        return Err(ProjectError::InvalidProject);
    }
    Ok(entries)
}

/// 免解压读取 ZIP 中央目录，列出所有条目元数据。
pub fn list_zip_entries(zip_bytes: &[u8]) -> Result<Vec<ArchiveEntry>, ProjectError> {
    list_zip_entries_with_limits(zip_bytes, &ArchiveLimits::default())
}

/// 按自定义条目上限免解压读取 ZIP 中央目录。
pub fn list_zip_entries_with_limits(
    zip_bytes: &[u8],
    limits: &ArchiveLimits,
) -> Result<Vec<ArchiveEntry>, ProjectError> {
    let parsed = parse_central_directory(zip_bytes, limits.max_entries)?;
    Ok(parsed.into_iter().map(|item| item.entry).collect())
}

/// 免解压按文件名关键词过滤 ZIP 条目（支持大小写与简繁归一化匹配）。
pub fn search_zip_entries(
    zip_bytes: &[u8],
    query: &str,
) -> Result<Vec<ArchiveEntry>, ProjectError> {
    let entries = list_zip_entries(zip_bytes)?;
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(entries);
    }
    let needle = fast2s::convert(&trimmed.to_lowercase());
    Ok(entries
        .into_iter()
        .filter(|entry| {
            let haystack = fast2s::convert(&entry.name.to_lowercase());
            haystack.contains(&needle)
        })
        .collect())
}

fn validate_entry_path(
    raw_name: &str,
    allow_trailing_slash: bool,
    max_depth: usize,
) -> Result<Vec<&str>, ProjectError> {
    if raw_name.is_empty()
        || raw_name.starts_with('/')
        || raw_name.contains('\\')
        || raw_name.contains(':')
        || raw_name.chars().any(char::is_control)
    {
        return Err(ProjectError::InvalidName);
    }
    let trimmed = if allow_trailing_slash && raw_name.ends_with('/') {
        &raw_name[..raw_name.len() - 1]
    } else {
        if raw_name.ends_with('/') {
            return Err(ProjectError::InvalidName);
        }
        raw_name
    };
    if trimmed.is_empty() {
        return Err(ProjectError::InvalidName);
    }

    let mut segments = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty()
            || seg == "."
            || seg == ".."
            || seg.len() > 255
            || seg.ends_with(' ')
            || seg.ends_with('.')
            || seg
                .chars()
                .any(|c| c.is_control() || matches!(c, '*' | '?' | '"' | '<' | '>' | '|'))
        {
            return Err(ProjectError::InvalidName);
        }
        segments.push(seg);
    }
    if segments.len() > max_depth {
        return Err(ProjectError::CatalogLimit);
    }
    Ok(segments)
}

fn validate_archive_filename(name: &str) -> Result<(), ProjectError> {
    if name.is_empty()
        || name.len() > 255
        || name == "."
        || name == ".."
        || name.ends_with(' ')
        || name.ends_with('.')
        || name.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
    {
        return Err(ProjectError::InvalidName);
    }
    Ok(())
}

fn exceeds_compression_ratio(uncompressed: u64, compressed: u64, max_ratio: u64) -> bool {
    if uncompressed == 0 {
        return false;
    }
    if compressed == 0 {
        return true;
    }
    uncompressed > compressed.saturating_mul(max_ratio)
}

fn read_local_payload<'a>(
    zip_bytes: &'a [u8],
    parsed: &ParsedCentralEntry,
) -> Result<&'a [u8], ProjectError> {
    let offset =
        usize::try_from(parsed.local_header_offset).map_err(|_| ProjectError::InvalidProject)?;
    let header_end = offset
        .checked_add(LFH_MIN_LEN)
        .ok_or(ProjectError::InvalidProject)?;
    if header_end > zip_bytes.len() {
        return Err(ProjectError::InvalidProject);
    }
    if read_u32_le(zip_bytes, offset)? != SIG_LOCAL_FILE_HEADER {
        return Err(ProjectError::InvalidProject);
    }
    let local_flags = read_u16_le(zip_bytes, offset + 6)?;
    let local_method = read_u16_le(zip_bytes, offset + 8)?;
    let local_name_len = usize::from(read_u16_le(zip_bytes, offset + 26)?);
    let local_extra_len = usize::from(read_u16_le(zip_bytes, offset + 28)?);

    if ((parsed.flags | local_flags) & FLAG_ENCRYPTED) != 0 {
        return Err(ProjectError::ReadOnly);
    }
    if local_method != parsed.entry.compression_method {
        return Err(ProjectError::InvalidProject);
    }

    let data_start = header_end
        .checked_add(local_name_len)
        .and_then(|v| v.checked_add(local_extra_len))
        .ok_or(ProjectError::InvalidProject)?;
    let compressed_len =
        usize::try_from(parsed.entry.compressed_size).map_err(|_| ProjectError::InvalidProject)?;
    let data_end = data_start
        .checked_add(compressed_len)
        .ok_or(ProjectError::InvalidProject)?;
    if data_end > zip_bytes.len() {
        return Err(ProjectError::InvalidProject);
    }
    Ok(&zip_bytes[data_start..data_end])
}

fn decompress_checked(
    payload: &[u8],
    entry: &ArchiveEntry,
    remaining_total: u64,
    limits: &ArchiveLimits,
) -> Result<Vec<u8>, ProjectError> {
    if entry.uncompressed_size > limits.max_entry_bytes || entry.uncompressed_size > remaining_total
    {
        return Err(ProjectError::CatalogLimit);
    }
    if exceeds_compression_ratio(
        entry.uncompressed_size,
        entry.compressed_size,
        limits.max_compression_ratio,
    ) {
        return Err(ProjectError::CatalogLimit);
    }

    let byte_cap = limits.max_entry_bytes.min(remaining_total);
    let decompressed = match entry.compression_method {
        METHOD_STORE => {
            if u64::try_from(payload.len()).unwrap_or(u64::MAX) > byte_cap {
                return Err(ProjectError::CatalogLimit);
            }
            payload.to_vec()
        }
        METHOD_DEFLATE => {
            let mut decoder = DeflateDecoder::new(payload).take(byte_cap.saturating_add(1));
            let mut out = Vec::new();
            decoder
                .read_to_end(&mut out)
                .map_err(|_| ProjectError::InvalidProject)?;
            if u64::try_from(out.len()).unwrap_or(u64::MAX) > byte_cap {
                return Err(ProjectError::CatalogLimit);
            }
            out
        }
        _ => return Err(ProjectError::InvalidProject),
    };

    let actual_len = u64::try_from(decompressed.len()).map_err(|_| ProjectError::CatalogLimit)?;
    if exceeds_compression_ratio(
        actual_len,
        entry.compressed_size,
        limits.max_compression_ratio,
    ) {
        return Err(ProjectError::CatalogLimit);
    }
    if actual_len != entry.uncompressed_size {
        return Err(ProjectError::InvalidProject);
    }
    if crc32_ieee(&decompressed) != entry.crc32 {
        return Err(ProjectError::InvalidProject);
    }
    Ok(decompressed)
}

/// 内存中的有界只读检查，不解包到文件系统。所有嵌套层共享同一剩余条数和字节数。
pub fn inspect_zip_members(
    bytes: &[u8],
    budget: &mut ArchiveLimits,
    mut accept: impl FnMut(&str, &[u8], &mut ArchiveLimits) -> bool,
) -> Result<bool, ProjectError> {
    let entries = parse_central_directory(bytes, budget.max_entries)?;
    budget.max_entries = budget
        .max_entries
        .checked_sub(entries.len())
        .ok_or(ProjectError::CatalogLimit)?;
    let mut seen = HashSet::new();
    for item in entries {
        let entry = &item.entry;
        validate_entry_path(&entry.name, entry.is_dir, budget.max_depth)?;
        if entry.encrypted
            || !seen.insert(entry.name.clone())
            || ((item.external_attr >> 16) & UNIX_FILE_TYPE_MASK) == UNIX_FILE_TYPE_SYMLINK
        {
            return Err(ProjectError::InvalidProject);
        }
        let payload = read_local_payload(bytes, &item)?;
        let data = decompress_checked(payload, entry, budget.max_total_bytes, budget)?;
        budget.max_total_bytes -= data.len() as u64;
        if !accept(&entry.name, &data, budget) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn ensure_safe_directory(dest_dir: &Path, dir_segments: &[&str]) -> Result<PathBuf, ProjectError> {
    let mut current = dest_dir.to_path_buf();
    for seg in dir_segments {
        current.push(seg);
        match fs::symlink_metadata(&current) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    return Err(ProjectError::InvalidProject);
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(&current)?;
            }
            Err(err) => return Err(err.into()),
        }
    }
    Ok(current)
}

/// 选择性安全解压指定条目到 `dest_dir`：
/// - 严格拦截路径穿越、盘符、空段、控制字符、软链条目与超深嵌套；
/// - 严格限制单文件字节数、总解压字节数与压缩比（防 ZIP 炸弹）；
/// - 强制校验 IEEE CRC32 完整性；
/// - 加密条目无密码时明确拒绝返回 `ProjectError::ReadOnly`；
/// - 强制使用 `create_new(true)` 写入，绝不覆盖已有文件（冲突返回 `ProjectError::AlreadyExists`）。
pub fn extract_selected_entries(
    zip_bytes: &[u8],
    selected_names: &[&str],
    dest_dir: &Path,
    limits: &ArchiveLimits,
) -> Result<Vec<PathBuf>, ProjectError> {
    let dir_meta = fs::symlink_metadata(dest_dir)?;
    if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
        return Err(ProjectError::InvalidProject);
    }

    let parsed = parse_central_directory(zip_bytes, limits.max_entries)?;
    let mut by_name: HashMap<&str, Option<&ParsedCentralEntry>> = HashMap::new();
    for item in &parsed {
        by_name
            .entry(item.entry.name.as_str())
            .and_modify(|slot| *slot = None)
            .or_insert(Some(item));
    }

    let mut seen_selected: HashSet<&str> = HashSet::new();
    let mut extracted = Vec::with_capacity(selected_names.len());
    let mut total_written: u64 = 0;

    for &target_name in selected_names {
        if !seen_selected.insert(target_name) {
            return Err(ProjectError::AlreadyExists);
        }
        let item = match by_name.get(target_name) {
            Some(Some(found)) => *found,
            Some(None) => return Err(ProjectError::InvalidProject),
            None => return Err(ProjectError::InvalidName),
        };

        if ((item.external_attr >> 16) & UNIX_FILE_TYPE_MASK) == UNIX_FILE_TYPE_SYMLINK {
            return Err(ProjectError::InvalidProject);
        }

        let segments = validate_entry_path(&item.entry.name, item.entry.is_dir, limits.max_depth)?;

        if item.entry.encrypted {
            return Err(ProjectError::ReadOnly);
        }

        if item.entry.is_dir {
            let dir_path = ensure_safe_directory(dest_dir, &segments)?;
            extracted.push(dir_path);
            continue;
        }

        let payload = read_local_payload(zip_bytes, item)?;
        let remaining_total = limits.max_total_bytes.saturating_sub(total_written);
        let decompressed = decompress_checked(payload, &item.entry, remaining_total, limits)?;

        let (file_name, parent_segments) =
            segments.split_last().ok_or(ProjectError::InvalidName)?;
        let parent_dir = ensure_safe_directory(dest_dir, parent_segments)?;
        let out_path = parent_dir.join(file_name);

        if let Ok(existing_meta) = fs::symlink_metadata(&out_path) {
            if existing_meta.file_type().is_symlink() {
                return Err(ProjectError::InvalidProject);
            }
            return Err(ProjectError::AlreadyExists);
        }

        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&out_path)
            .map_err(|err| {
                if err.kind() == io::ErrorKind::AlreadyExists {
                    ProjectError::AlreadyExists
                } else {
                    err.into()
                }
            })?;

        if let Err(err) = file.write_all(&decompressed).and_then(|()| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(&out_path);
            return Err(err.into());
        }

        total_written = total_written.saturating_add(item.entry.uncompressed_size);
        extracted.push(out_path);
    }

    Ok(extracted)
}

/// 在内存中构造标准 ZIP 字节流（根据可压缩性自动选用 Store 或 Deflate）。
pub fn build_zip_bytes(entries: &[(&str, &[u8])]) -> Result<Vec<u8>, ProjectError> {
    let default_limits = ArchiveLimits::default();
    if entries.len() > default_limits.max_entries {
        return Err(ProjectError::CatalogLimit);
    }

    let mut seen_names: HashSet<&str> = HashSet::new();
    let mut out = Vec::new();
    let mut central_dir = Vec::new();

    for &(name, data) in entries {
        validate_entry_path(name, false, default_limits.max_depth)?;
        if !seen_names.insert(name) {
            return Err(ProjectError::AlreadyExists);
        }

        let name_bytes = name.as_bytes();
        let name_len = u16::try_from(name_bytes.len()).map_err(|_| ProjectError::InvalidName)?;
        let uncompressed_size =
            u32::try_from(data.len()).map_err(|_| ProjectError::CatalogLimit)?;
        let crc = crc32_ieee(data);

        let (method, compressed_buf) = if data.is_empty() {
            (METHOD_STORE, Vec::new())
        } else {
            let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
            encoder
                .write_all(data)
                .map_err(|_| ProjectError::StorageError)?;
            let deflated = encoder.finish().map_err(|_| ProjectError::StorageError)?;
            if deflated.len() < data.len() {
                (METHOD_DEFLATE, deflated)
            } else {
                (METHOD_STORE, data.to_vec())
            }
        };

        let compressed_size =
            u32::try_from(compressed_buf.len()).map_err(|_| ProjectError::CatalogLimit)?;
        let local_offset = u32::try_from(out.len()).map_err(|_| ProjectError::CatalogLimit)?;

        // Local File Header
        out.extend_from_slice(&SIG_LOCAL_FILE_HEADER.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed: 2.0
        out.extend_from_slice(&FLAG_UTF8.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0x0021u16.to_le_bytes()); // mod date: 1980-01-01
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&compressed_size.to_le_bytes());
        out.extend_from_slice(&uncompressed_size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&compressed_buf);

        // Central Directory File Header
        central_dir.extend_from_slice(&SIG_CENTRAL_DIR_HEADER.to_le_bytes());
        central_dir.extend_from_slice(&0x0314u16.to_le_bytes()); // Unix + 2.0
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version needed: 2.0
        central_dir.extend_from_slice(&FLAG_UTF8.to_le_bytes());
        central_dir.extend_from_slice(&method.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0x0021u16.to_le_bytes());
        central_dir.extend_from_slice(&crc.to_le_bytes());
        central_dir.extend_from_slice(&compressed_size.to_le_bytes());
        central_dir.extend_from_slice(&uncompressed_size.to_le_bytes());
        central_dir.extend_from_slice(&name_len.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // disk start
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // internal attr
        central_dir.extend_from_slice(&(0o100_644u32 << 16).to_le_bytes()); // external attr
        central_dir.extend_from_slice(&local_offset.to_le_bytes());
        central_dir.extend_from_slice(name_bytes);
    }

    let cd_offset = u32::try_from(out.len()).map_err(|_| ProjectError::CatalogLimit)?;
    let cd_size = u32::try_from(central_dir.len()).map_err(|_| ProjectError::CatalogLimit)?;
    let entry_count = u16::try_from(entries.len()).map_err(|_| ProjectError::CatalogLimit)?;

    out.extend_from_slice(&central_dir);

    // End of Central Directory
    out.extend_from_slice(&SIG_END_OF_CENTRAL_DIR.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0u16.to_le_bytes()); // cd start disk
    out.extend_from_slice(&entry_count.to_le_bytes());
    out.extend_from_slice(&entry_count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len

    Ok(out)
}

/// 创建标准 ZIP 归档文件并排他发布到 `dest_dir/archive_name`：
/// - 必须先通过 C15 `output_check.allowed == true` 检查，未通过时零写入拒绝；
/// - 先写入同目录临时文件并 `sync_all`，再以无覆盖方式发布到目标路径；
/// - 目标已存在时返回 `ProjectError::AlreadyExists`，绝不静默覆盖。
pub fn create_zip_exclusive(
    dest_dir: &Path,
    archive_name: &str,
    entries: &[(&str, &[u8])],
    output_check: &OutputCheckResult,
) -> Result<u64, ProjectError> {
    if !output_check.allowed {
        if output_check
            .blocked_reasons
            .iter()
            .any(|reason| reason == REASON_TARGET_OCCUPIED)
        {
            return Err(ProjectError::AlreadyExists);
        }
        return Err(ProjectError::ReadOnly);
    }

    validate_archive_filename(archive_name)?;

    let dir_meta = fs::symlink_metadata(dest_dir)?;
    if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
        return Err(ProjectError::InvalidProject);
    }

    let target_path = dest_dir.join(archive_name);
    if fs::symlink_metadata(&target_path).is_ok() {
        return Err(ProjectError::AlreadyExists);
    }

    let zip_bytes = build_zip_bytes(entries)?;
    let byte_len = u64::try_from(zip_bytes.len()).map_err(|_| ProjectError::CatalogLimit)?;

    let tmp_path = dest_dir.join(format!(".tmp-{}.zip", Uuid::new_v4()));
    let mut tmp_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp_path)?;
    if let Err(err) = tmp_file
        .write_all(&zip_bytes)
        .and_then(|()| tmp_file.sync_all())
    {
        drop(tmp_file);
        let _ = fs::remove_file(&tmp_path);
        return Err(err.into());
    }
    drop(tmp_file);

    // 优先使用原子硬链（存在同名目标时必然返回 AlreadyExists），不支持硬链的文件系统回退到 create_new 排他写入。
    match fs::hard_link(&tmp_path, &target_path) {
        Ok(()) => {
            let _ = fs::remove_file(&tmp_path);
            Ok(byte_len)
        }
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
            let _ = fs::remove_file(&tmp_path);
            Err(ProjectError::AlreadyExists)
        }
        Err(err)
            if matches!(
                err.kind(),
                io::ErrorKind::Unsupported | io::ErrorKind::PermissionDenied
            ) =>
        {
            let write_res = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target_path)
                .map_err(|open_err| {
                    if open_err.kind() == io::ErrorKind::AlreadyExists {
                        ProjectError::AlreadyExists
                    } else {
                        open_err.into()
                    }
                })
                .and_then(|mut target| {
                    target
                        .write_all(&zip_bytes)
                        .and_then(|()| target.sync_all())
                        .map_err(|write_err| {
                            let _ = fs::remove_file(&target_path);
                            write_err.into()
                        })
                });
            let _ = fs::remove_file(&tmp_path);
            write_res.map(|()| byte_len)
        }
        Err(err) => {
            let _ = fs::remove_file(&tmp_path);
            Err(err.into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output_guard::{check_all_output, OutputItem, OutputPolicy, Visibility};

    fn allowed_check() -> OutputCheckResult {
        let item = OutputItem {
            id: "pub-1".into(),
            label: "交付文件".into(),
            visibility: Visibility::Public,
            references: Vec::new(),
            authorized: true,
            has_absolute_path: false,
            has_gps: false,
            has_internal_notes: false,
            is_final: true,
        };
        check_all_output(&[item], &OutputPolicy::default(), false)
    }

    fn blocked_leak_check() -> OutputCheckResult {
        let pub_item = OutputItem {
            id: "pub-1".into(),
            label: "公开".into(),
            visibility: Visibility::Public,
            references: vec!["priv-1".into()],
            authorized: true,
            has_absolute_path: false,
            has_gps: false,
            has_internal_notes: false,
            is_final: true,
        };
        let priv_item = OutputItem {
            id: "priv-1".into(),
            label: "私密".into(),
            visibility: Visibility::Private,
            references: Vec::new(),
            authorized: true,
            has_absolute_path: false,
            has_gps: false,
            has_internal_notes: false,
            is_final: true,
        };
        check_all_output(&[pub_item, priv_item], &OutputPolicy::default(), false)
    }

    struct RawZipEntry<'a> {
        name: &'a str,
        flags: u16,
        method: u16,
        payload: &'a [u8],
        crc: u32,
        uncompressed_size: u32,
        external_attr: u32,
    }

    /// 构造可控原始 ZIP，用于测试异常路径、加密标记、压缩炸弹与损坏 CRC。
    fn build_raw_zip(raw_entries: &[RawZipEntry<'_>]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for entry in raw_entries {
            let name_bytes = entry.name.as_bytes();
            let name_len = u16::try_from(name_bytes.len()).unwrap();
            let comp_size = u32::try_from(entry.payload.len()).unwrap();
            let local_offset = u32::try_from(out.len()).unwrap();

            out.extend_from_slice(&SIG_LOCAL_FILE_HEADER.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&entry.flags.to_le_bytes());
            out.extend_from_slice(&entry.method.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0x0021u16.to_le_bytes());
            out.extend_from_slice(&entry.crc.to_le_bytes());
            out.extend_from_slice(&comp_size.to_le_bytes());
            out.extend_from_slice(&entry.uncompressed_size.to_le_bytes());
            out.extend_from_slice(&name_len.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(entry.payload);

            cd.extend_from_slice(&SIG_CENTRAL_DIR_HEADER.to_le_bytes());
            cd.extend_from_slice(&0x0314u16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&entry.flags.to_le_bytes());
            cd.extend_from_slice(&entry.method.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0x0021u16.to_le_bytes());
            cd.extend_from_slice(&entry.crc.to_le_bytes());
            cd.extend_from_slice(&comp_size.to_le_bytes());
            cd.extend_from_slice(&entry.uncompressed_size.to_le_bytes());
            cd.extend_from_slice(&name_len.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&entry.external_attr.to_le_bytes());
            cd.extend_from_slice(&local_offset.to_le_bytes());
            cd.extend_from_slice(name_bytes);
        }
        let cd_offset = u32::try_from(out.len()).unwrap();
        let cd_size = u32::try_from(cd.len()).unwrap();
        let count = u16::try_from(raw_entries.len()).unwrap();
        out.extend_from_slice(&cd);

        out.extend_from_slice(&SIG_END_OF_CENTRAL_DIR.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn crc32_matches_ieee_standard_vector() {
        assert_eq!(crc32_ieee(b""), 0x0000_0000);
        assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn lists_searches_and_selectively_extracts_store_and_deflate() {
        let dir = tempfile::tempdir().unwrap();
        let repeated = "织档工程交付说明——重复正文内容。\n".repeat(40);
        let short_store = b"OK";
        let zip = build_zip_bytes(&[
            ("说明/总览.txt", repeated.as_bytes()),
            ("清单/简表.txt", short_store),
            ("空文件.txt", b""),
        ])
        .unwrap();

        let entries = list_zip_entries(&zip).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].compression_method, METHOD_DEFLATE);
        assert_eq!(entries[1].compression_method, METHOD_STORE);
        assert_eq!(entries[2].uncompressed_size, 0);
        assert!(!entries[0].encrypted);

        // 支持简繁/大小写文件名搜索
        let found = search_zip_entries(&zip, "總覽").unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "说明/总览.txt");

        // 仅选择性解压 1 个文件，其他条目绝不落盘
        let out_paths = extract_selected_entries(
            &zip,
            &["说明/总览.txt"],
            dir.path(),
            &ArchiveLimits::default(),
        )
        .unwrap();
        assert_eq!(out_paths.len(), 1);
        assert_eq!(fs::read_to_string(&out_paths[0]).unwrap(), repeated);
        assert!(!dir.path().join("清单/简表.txt").exists());
    }

    #[test]
    fn blocks_path_traversal_drive_letters_control_chars_and_deep_nesting() {
        let dir = tempfile::tempdir().unwrap();
        let payload = b"evil";
        let crc = crc32_ieee(payload);
        let bad_names = [
            "../escape.txt",
            "a/../../escape.txt",
            "/abs/root.txt",
            "win\\slash.txt",
            "C:drive.txt",
            "a//empty.txt",
            "bad\0name.txt",
        ];

        for bad in bad_names {
            let zip = build_raw_zip(&[RawZipEntry {
                name: bad,
                flags: FLAG_UTF8,
                method: METHOD_STORE,
                payload,
                crc,
                uncompressed_size: 4,
                external_attr: 0,
            }]);
            let err = extract_selected_entries(&zip, &[bad], dir.path(), &ArchiveLimits::default())
                .unwrap_err();
            assert_eq!(err, ProjectError::InvalidName, "failed for {bad}");
        }

        // 超深嵌套被 max_depth 拦截
        let deep = "a/b/c/d/file.txt";
        let zip = build_raw_zip(&[RawZipEntry {
            name: deep,
            flags: FLAG_UTF8,
            method: METHOD_STORE,
            payload,
            crc,
            uncompressed_size: 4,
            external_attr: 0,
        }]);
        let limits = ArchiveLimits {
            max_depth: 3,
            ..ArchiveLimits::default()
        };
        assert_eq!(
            extract_selected_entries(&zip, &[deep], dir.path(), &limits).unwrap_err(),
            ProjectError::CatalogLimit
        );

        // Unix 软链条目被拦截
        let symlink_zip = build_raw_zip(&[RawZipEntry {
            name: "link.txt",
            flags: FLAG_UTF8,
            method: METHOD_STORE,
            payload: b"/etc/passwd",
            crc: crc32_ieee(b"/etc/passwd"),
            uncompressed_size: 11,
            external_attr: UNIX_FILE_TYPE_SYMLINK << 16,
        }]);
        assert_eq!(
            extract_selected_entries(
                &symlink_zip,
                &["link.txt"],
                dir.path(),
                &ArchiveLimits::default(),
            )
            .unwrap_err(),
            ProjectError::InvalidProject
        );
    }

    #[test]
    fn blocks_zip_bomb_entry_limit_total_limit_and_ratio() {
        let dir = tempfile::tempdir().unwrap();
        // 高压缩比：200 KiB 零字节可压缩到极小体积，压缩比远超 100
        let bomb_raw = vec![0u8; 200 * 1024];
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
        encoder.write_all(&bomb_raw).unwrap();
        let deflated = encoder.finish().unwrap();
        assert!(bomb_raw.len() / deflated.len() > 100);

        let zip = build_raw_zip(&[RawZipEntry {
            name: "bomb.bin",
            flags: FLAG_UTF8,
            method: METHOD_DEFLATE,
            payload: &deflated,
            crc: crc32_ieee(&bomb_raw),
            uncompressed_size: u32::try_from(bomb_raw.len()).unwrap(),
            external_attr: 0,
        }]);
        assert_eq!(
            extract_selected_entries(&zip, &["bomb.bin"], dir.path(), &ArchiveLimits::default())
                .unwrap_err(),
            ProjectError::CatalogLimit
        );
        assert!(!dir.path().join("bomb.bin").exists());

        // 伪造头部声称很小但实际解压流超限的压缩炸弹同样被流式截断拦截
        let spoofed_zip = build_raw_zip(&[RawZipEntry {
            name: "spoof.bin",
            flags: FLAG_UTF8,
            method: METHOD_DEFLATE,
            payload: &deflated,
            crc: crc32_ieee(&bomb_raw),
            uncompressed_size: 16,
            external_attr: 0,
        }]);
        assert_eq!(
            extract_selected_entries(
                &spoofed_zip,
                &["spoof.bin"],
                dir.path(),
                &ArchiveLimits::default(),
            )
            .unwrap_err(),
            ProjectError::CatalogLimit
        );

        // 单文件与总量上限检查
        let data = b"0123456789";
        let normal_zip = build_zip_bytes(&[("a.txt", data), ("b.txt", data)]).unwrap();
        let entry_cap = ArchiveLimits {
            max_entry_bytes: 5,
            ..ArchiveLimits::default()
        };
        assert_eq!(
            extract_selected_entries(&normal_zip, &["a.txt"], dir.path(), &entry_cap).unwrap_err(),
            ProjectError::CatalogLimit
        );

        let total_cap = ArchiveLimits {
            max_total_bytes: 15,
            ..ArchiveLimits::default()
        };
        assert_eq!(
            extract_selected_entries(&normal_zip, &["a.txt", "b.txt"], dir.path(), &total_cap)
                .unwrap_err(),
            ProjectError::CatalogLimit
        );
    }

    #[test]
    fn rejects_crc_mismatch_encrypted_entries_and_existing_targets() {
        let dir = tempfile::tempdir().unwrap();
        let payload = b"integrity-check";
        // 1. CRC 损坏
        let bad_crc_zip = build_raw_zip(&[RawZipEntry {
            name: "corrupt.txt",
            flags: FLAG_UTF8,
            method: METHOD_STORE,
            payload,
            crc: crc32_ieee(payload) ^ 0xFFFF,
            uncompressed_size: u32::try_from(payload.len()).unwrap(),
            external_attr: 0,
        }]);
        assert_eq!(
            extract_selected_entries(
                &bad_crc_zip,
                &["corrupt.txt"],
                dir.path(),
                &ArchiveLimits::default(),
            )
            .unwrap_err(),
            ProjectError::InvalidProject
        );

        // 2. 加密条目无密码拒绝
        let enc_zip = build_raw_zip(&[RawZipEntry {
            name: "secret.txt",
            flags: FLAG_ENCRYPTED | FLAG_UTF8,
            method: METHOD_STORE,
            payload,
            crc: crc32_ieee(payload),
            uncompressed_size: u32::try_from(payload.len()).unwrap(),
            external_attr: 0,
        }]);
        let listed = list_zip_entries(&enc_zip).unwrap();
        assert!(listed[0].encrypted);
        assert_eq!(
            extract_selected_entries(
                &enc_zip,
                &["secret.txt"],
                dir.path(),
                &ArchiveLimits::default(),
            )
            .unwrap_err(),
            ProjectError::ReadOnly
        );

        // 3. 目标已存在时绝不静默覆盖
        let good_zip = build_zip_bytes(&[("keep.txt", b"new-content")]).unwrap();
        fs::write(dir.path().join("keep.txt"), b"original").unwrap();
        assert_eq!(
            extract_selected_entries(
                &good_zip,
                &["keep.txt"],
                dir.path(),
                &ArchiveLimits::default(),
            )
            .unwrap_err(),
            ProjectError::AlreadyExists
        );
        assert_eq!(fs::read(dir.path().join("keep.txt")).unwrap(), b"original");
    }

    #[test]
    fn create_zip_exclusive_enforces_output_check_and_no_overwrite() {
        let dir = tempfile::tempdir().unwrap();

        // C15 未放行 -> 拒绝且零写入
        let blocked = blocked_leak_check();
        assert_eq!(
            create_zip_exclusive(dir.path(), "leak.zip", &[("a.txt", b"1")], &blocked).unwrap_err(),
            ProjectError::ReadOnly
        );
        assert!(!dir.path().join("leak.zip").exists());

        // C15 放行 -> 写入完整可用 ZIP
        let ok = allowed_check();
        let written = create_zip_exclusive(
            dir.path(),
            "deliver.zip",
            &[("设计/说明.txt", b"hello weave")],
            &ok,
        )
        .unwrap();
        assert!(written > 0);

        let disk_bytes = fs::read(dir.path().join("deliver.zip")).unwrap();
        assert_eq!(u64::try_from(disk_bytes.len()).unwrap(), written);
        let listed = list_zip_entries(&disk_bytes).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "设计/说明.txt");

        // 同名再次创建 -> 返回 AlreadyExists 且保留原文件
        assert_eq!(
            create_zip_exclusive(dir.path(), "deliver.zip", &[("other.txt", b"2")], &ok)
                .unwrap_err(),
            ProjectError::AlreadyExists
        );
        assert_eq!(
            fs::read(dir.path().join("deliver.zip")).unwrap(),
            disk_bytes
        );
    }
}
