//! C11 重复文件核对与八类项目健康异常诊断（Q30、Q31）。
//! 重复文件检测依次执行大小初筛、流式 SHA-256 分组和逐字节比对，硬编码禁止自动删除原件；
//! 健康诊断区分八类异常并输出明确修复动作，卷离线时绝不误判为文件丢失。

use crate::{
    first_save::catalog::valid_path,
    project::ProjectError::{self, InvalidName, InvalidProject},
    safe_fs,
    snapshots::{valid_sha256, SnapshotRecord},
};
use cap_fs_ext::MetadataExt;
use cap_std::fs::{Dir, File, Metadata};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    io::{self, Read},
};

pub const HEALTH_REPORT_VERSION: u32 = 1;
const STREAM_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DuplicateCandidate {
    pub record_id: String,
    pub path: Vec<String>,
    pub size: u64,
    pub referenced_by_canvas: usize,
    pub in_version_groups: usize,
    pub is_final: bool,
    pub snapshot_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DuplicateMember {
    pub record_id: String,
    pub path: Vec<String>,
    pub size: u64,
    pub referenced_by_canvas: usize,
    pub in_version_groups: usize,
    pub is_final: bool,
    pub snapshot_count: usize,
}

impl From<&DuplicateCandidate> for DuplicateMember {
    fn from(candidate: &DuplicateCandidate) -> Self {
        Self {
            record_id: candidate.record_id.clone(),
            path: candidate.path.clone(),
            size: candidate.size,
            referenced_by_canvas: candidate.referenced_by_canvas,
            in_version_groups: candidate.in_version_groups,
            is_final: candidate.is_final,
            snapshot_count: candidate.snapshot_count,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DuplicateGroup {
    pub sha256: String,
    pub size: u64,
    pub reclaimable_bytes: u64,
    pub members: Vec<DuplicateMember>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DuplicateReport {
    pub version: u32,
    pub auto_delete_allowed: bool,
    pub groups: Vec<DuplicateGroup>,
    pub total_duplicate_files: usize,
    pub reclaimable_bytes: u64,
}

fn hex_lower(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

fn open_relative_file(root: &Dir, path: &[String]) -> io::Result<(File, Metadata)> {
    let Some((leaf, parents)) = path.split_last() else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    let mut current: Option<Dir> = None;
    for segment in parents {
        let base = current.as_ref().unwrap_or(root);
        let next = safe_fs::open_dir(base, segment.as_ref())?;
        current = Some(next);
    }
    let dir = current.as_ref().unwrap_or(root);
    safe_fs::open_file(dir, leaf.as_ref())
}

fn stream_sha256_in_dir(
    root: &Dir,
    path: &[String],
    expected_size: u64,
) -> Result<Option<String>, ProjectError> {
    let (mut file, meta) = match open_relative_file(root, path) {
        Ok(opened) => opened,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    if meta.len() != expected_size {
        return Ok(None);
    }
    let mut buf = vec![0u8; STREAM_CHUNK_BYTES];
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    loop {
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
    Ok(Some(hex_lower(&hasher.finalize())))
}

pub(crate) fn files_byte_equal_in_dir(
    root: &Dir,
    path_a: &[String],
    path_b: &[String],
    expected_size: u64,
) -> Result<bool, ProjectError> {
    let (mut file_a, meta_a) = match open_relative_file(root, path_a) {
        Ok(opened) => opened,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err.into()),
    };
    let (mut file_b, meta_b) = match open_relative_file(root, path_b) {
        Ok(opened) => opened,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err.into()),
    };
    if meta_a.len() != expected_size || meta_b.len() != expected_size {
        return Ok(false);
    }
    let mut buf_a = vec![0u8; STREAM_CHUNK_BYTES];
    let mut buf_b = vec![0u8; STREAM_CHUNK_BYTES];
    let mut compared = 0u64;
    loop {
        let remaining = expected_size.saturating_sub(compared) as usize;
        if remaining == 0 {
            // 确认两文件均已到达真实 EOF。
            let extra_a = file_a.read(&mut buf_a[..1])?;
            let extra_b = file_b.read(&mut buf_b[..1])?;
            return Ok(extra_a == 0 && extra_b == 0);
        }
        let to_read = remaining.min(STREAM_CHUNK_BYTES);
        if let Err(err) = file_a.read_exact(&mut buf_a[..to_read]) {
            if err.kind() == io::ErrorKind::UnexpectedEof {
                return Ok(false);
            }
            return Err(err.into());
        }
        if let Err(err) = file_b.read_exact(&mut buf_b[..to_read]) {
            if err.kind() == io::ErrorKind::UnexpectedEof {
                return Ok(false);
            }
            return Err(err.into());
        }
        if buf_a[..to_read] != buf_b[..to_read] {
            return Ok(false);
        }
        compared = compared.saturating_add(to_read as u64);
    }
}

/// 在授权目录内检测重复文件：先按大小初筛（跳过 0 字节文件），再流式计算 SHA-256 分组，
/// 最后逐字节比对防止哈希碰撞。只读核验，硬编码禁止自动删除原件。
pub fn scan_duplicates_in_dir(
    root: &Dir,
    candidates: &[DuplicateCandidate],
) -> Result<DuplicateReport, ProjectError> {
    let mut seen_ids = HashSet::with_capacity(candidates.len());
    let mut by_size: BTreeMap<u64, Vec<&DuplicateCandidate>> = BTreeMap::new();

    for candidate in candidates {
        if candidate.record_id.is_empty() || !seen_ids.insert(candidate.record_id.as_str()) {
            return Err(InvalidProject);
        }
        if !valid_path(&candidate.path) {
            return Err(InvalidName);
        }
        if candidate.size == 0 {
            continue;
        }
        by_size.entry(candidate.size).or_default().push(candidate);
    }

    let mut groups = Vec::new();
    for (size, bucket) in by_size {
        if bucket.len() < 2 {
            continue;
        }
        let mut by_hash: BTreeMap<String, Vec<&DuplicateCandidate>> = BTreeMap::new();
        for candidate in bucket {
            if let Some(digest) = stream_sha256_in_dir(root, &candidate.path, size)? {
                by_hash.entry(digest).or_default().push(candidate);
            }
        }
        for (sha256, hash_group) in by_hash {
            if hash_group.len() < 2 {
                continue;
            }
            let mut exact_classes: Vec<Vec<&DuplicateCandidate>> = Vec::new();
            for candidate in hash_group {
                let mut matched_class = None;
                for (class_idx, class) in exact_classes.iter().enumerate() {
                    if files_byte_equal_in_dir(root, &class[0].path, &candidate.path, size)? {
                        matched_class = Some(class_idx);
                        break;
                    }
                }
                if let Some(class_idx) = matched_class {
                    exact_classes[class_idx].push(candidate);
                } else {
                    exact_classes.push(vec![candidate]);
                }
            }
            for mut class in exact_classes {
                if class.len() < 2 {
                    continue;
                }
                class.sort_by(|a, b| {
                    a.path
                        .cmp(&b.path)
                        .then_with(|| a.record_id.cmp(&b.record_id))
                });
                let reclaimable = (class.len().saturating_sub(1) as u64).saturating_mul(size);
                let members = class.into_iter().map(DuplicateMember::from).collect();
                groups.push(DuplicateGroup {
                    sha256: sha256.clone(),
                    size,
                    reclaimable_bytes: reclaimable,
                    members,
                });
            }
        }
    }

    groups.sort_by(|a, b| {
        b.reclaimable_bytes
            .cmp(&a.reclaimable_bytes)
            .then_with(|| a.sha256.cmp(&b.sha256))
    });

    let total_duplicate_files = groups.iter().map(|g| g.members.len()).sum();
    let reclaimable_bytes = groups
        .iter()
        .map(|g| g.reclaimable_bytes)
        .fold(0u64, u64::saturating_add);

    Ok(DuplicateReport {
        version: HEALTH_REPORT_VERSION,
        auto_delete_allowed: false,
        groups,
        total_duplicate_files,
        reclaimable_bytes,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HealthIssueKind {
    Missing,
    VolumeOffline,
    Replaced,
    BrokenReference,
    MissingFinal,
    CorruptedSnapshot,
    Duplicate,
    IndexAnomaly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HealthAction {
    Reconnect,
    WaitVolume,
    Review,
    SelectFinal,
    Verify,
    ReviewDuplicates,
    RebuildIndex,
}

impl HealthIssueKind {
    pub const fn default_action(self) -> HealthAction {
        match self {
            Self::Missing => HealthAction::Reconnect,
            Self::VolumeOffline => HealthAction::WaitVolume,
            Self::Replaced => HealthAction::Review,
            Self::BrokenReference => HealthAction::Reconnect,
            Self::MissingFinal => HealthAction::SelectFinal,
            Self::CorruptedSnapshot => HealthAction::Verify,
            Self::Duplicate => HealthAction::ReviewDuplicates,
            Self::IndexAnomaly => HealthAction::RebuildIndex,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HealthIssue {
    pub kind: HealthIssueKind,
    pub target_id: String,
    pub label: String,
    pub action: HealthAction,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HealthReport {
    pub version: u32,
    pub issues: Vec<HealthIssue>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FileHealthStatus {
    Present,
    Missing,
    Replaced,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileHealthEntry {
    pub record_id: String,
    pub label: String,
    pub volume_id: String,
    pub volume_offline: bool,
    pub status: FileHealthStatus,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReferenceHealthEntry {
    pub node_id: String,
    pub label: String,
    pub target_record_id: String,
    pub target_exists: bool,
    pub volume_offline: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VersionGroupHealthEntry {
    pub group_id: String,
    pub label: String,
    pub final_record_id: Option<String>,
    pub final_available: bool,
    pub volume_offline: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SnapshotHealthEntry {
    pub snapshot_id: String,
    pub label: String,
    pub blob_present: bool,
    pub size_matches: bool,
    pub sha256_matches: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DuplicateHealthEntry {
    pub group_id: String,
    pub label: String,
    pub member_count: usize,
    pub reclaimable_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IndexHealthEntry {
    pub index_id: String,
    pub label: String,
    pub anomaly: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HealthCheckInput {
    #[serde(default)]
    pub offline_volumes: HashSet<String>,
    #[serde(default)]
    pub files: Vec<FileHealthEntry>,
    #[serde(default)]
    pub references: Vec<ReferenceHealthEntry>,
    #[serde(default)]
    pub version_groups: Vec<VersionGroupHealthEntry>,
    #[serde(default)]
    pub snapshots: Vec<SnapshotHealthEntry>,
    #[serde(default)]
    pub duplicates: Vec<DuplicateHealthEntry>,
    #[serde(default)]
    pub indexes: Vec<IndexHealthEntry>,
}

/// 实盘逐条校验快照正文是否存在、链接数与大小正常且 SHA-256 匹配，输出可供健康诊断使用的条目。
pub fn inspect_snapshot_health(
    snapshots_dir: Option<&Dir>,
    records: &[SnapshotRecord],
) -> Vec<SnapshotHealthEntry> {
    records
        .iter()
        .map(|record| {
            let label = if record.path.is_empty() {
                record.id.clone()
            } else {
                record.path.join("/")
            };
            let Some(dir) = snapshots_dir else {
                return SnapshotHealthEntry {
                    snapshot_id: record.id.clone(),
                    label,
                    blob_present: false,
                    size_matches: false,
                    sha256_matches: false,
                };
            };
            if !valid_sha256(&record.sha256) {
                return SnapshotHealthEntry {
                    snapshot_id: record.id.clone(),
                    label,
                    blob_present: false,
                    size_matches: false,
                    sha256_matches: false,
                };
            }
            let Ok((mut file, meta)) = safe_fs::open_file(dir, record.sha256.as_ref()) else {
                return SnapshotHealthEntry {
                    snapshot_id: record.id.clone(),
                    label,
                    blob_present: false,
                    size_matches: false,
                    sha256_matches: false,
                };
            };
            let size_matches = meta.nlink() == 1 && meta.len() == record.size;
            let mut buf = vec![0u8; STREAM_CHUNK_BYTES];
            let mut hasher = Sha256::new();
            let mut total = 0u64;
            let mut read_ok = true;
            loop {
                match file.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        total = total.saturating_add(n as u64);
                        hasher.update(&buf[..n]);
                    }
                    Err(_) => {
                        read_ok = false;
                        break;
                    }
                }
            }
            let sha256_matches =
                read_ok && total == record.size && hex_lower(&hasher.finalize()) == record.sha256;
            SnapshotHealthEntry {
                snapshot_id: record.id.clone(),
                label,
                blob_present: true,
                size_matches,
                sha256_matches,
            }
        })
        .collect()
}

/// 将重复文件扫描报告转换为健康诊断输入项，绝不触发任何删除。
pub fn duplicate_health_entries(report: &DuplicateReport) -> Vec<DuplicateHealthEntry> {
    report
        .groups
        .iter()
        .enumerate()
        .filter(|(_, group)| group.members.len() >= 2)
        .map(|(idx, group)| {
            let label = group
                .members
                .first()
                .map(|m| m.path.join("/"))
                .unwrap_or_else(|| format!("重复副本 #{}", idx + 1));
            DuplicateHealthEntry {
                group_id: format!("dup-{}", &group.sha256[..group.sha256.len().min(12)]),
                label,
                member_count: group.members.len(),
                reclaimable_bytes: group.reclaimable_bytes,
            }
        })
        .collect()
}

/// 诊断全部八类项目健康异常：只读分析，不自动删除用户记录或原件，
/// 并且对离线卷下的文件仅报告 `VolumeOffline` (`WaitVolume`)，绝不误判为 `Missing`。
pub fn diagnose_project_health(input: &HealthCheckInput) -> HealthReport {
    let mut issues = Vec::new();
    let mut offline_records = HashSet::new();

    for file in &input.files {
        let is_offline = file.volume_offline || input.offline_volumes.contains(&file.volume_id);
        if is_offline {
            offline_records.insert(file.record_id.as_str());
            issues.push(HealthIssue {
                kind: HealthIssueKind::VolumeOffline,
                target_id: file.record_id.clone(),
                label: file.label.clone(),
                action: HealthIssueKind::VolumeOffline.default_action(),
            });
            continue;
        }
        match file.status {
            FileHealthStatus::Present => {}
            FileHealthStatus::Missing => issues.push(HealthIssue {
                kind: HealthIssueKind::Missing,
                target_id: file.record_id.clone(),
                label: file.label.clone(),
                action: HealthIssueKind::Missing.default_action(),
            }),
            FileHealthStatus::Replaced => issues.push(HealthIssue {
                kind: HealthIssueKind::Replaced,
                target_id: file.record_id.clone(),
                label: file.label.clone(),
                action: HealthIssueKind::Replaced.default_action(),
            }),
        }
    }

    for reference in &input.references {
        let is_offline = reference.volume_offline
            || offline_records.contains(reference.target_record_id.as_str());
        if !is_offline && !reference.target_exists {
            issues.push(HealthIssue {
                kind: HealthIssueKind::BrokenReference,
                target_id: reference.node_id.clone(),
                label: reference.label.clone(),
                action: HealthIssueKind::BrokenReference.default_action(),
            });
        }
    }

    for group in &input.version_groups {
        let final_is_offline = group.volume_offline
            || group
                .final_record_id
                .as_deref()
                .is_some_and(|id| offline_records.contains(id));
        let missing_final =
            group.final_record_id.is_none() || (!final_is_offline && !group.final_available);
        if missing_final {
            issues.push(HealthIssue {
                kind: HealthIssueKind::MissingFinal,
                target_id: group.group_id.clone(),
                label: group.label.clone(),
                action: HealthIssueKind::MissingFinal.default_action(),
            });
        }
    }

    for snap in &input.snapshots {
        if !snap.blob_present || !snap.size_matches || !snap.sha256_matches {
            issues.push(HealthIssue {
                kind: HealthIssueKind::CorruptedSnapshot,
                target_id: snap.snapshot_id.clone(),
                label: snap.label.clone(),
                action: HealthIssueKind::CorruptedSnapshot.default_action(),
            });
        }
    }

    for dup in &input.duplicates {
        if dup.member_count >= 2 {
            issues.push(HealthIssue {
                kind: HealthIssueKind::Duplicate,
                target_id: dup.group_id.clone(),
                label: dup.label.clone(),
                action: HealthIssueKind::Duplicate.default_action(),
            });
        }
    }

    for idx in &input.indexes {
        if idx.anomaly {
            issues.push(HealthIssue {
                kind: HealthIssueKind::IndexAnomaly,
                target_id: idx.index_id.clone(),
                label: idx.label.clone(),
                action: HealthIssueKind::IndexAnomaly.default_action(),
            });
        }
    }

    HealthReport {
        version: HEALTH_REPORT_VERSION,
        issues,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshots::SnapshotTrigger;
    use cap_std::ambient_authority;
    use serde_json::Value;
    use tempfile::TempDir;

    fn sha256_of(bytes: &[u8]) -> String {
        hex_lower(&Sha256::digest(bytes))
    }

    #[test]
    fn health_report_matches_safety_v1_wire_contract_for_all_eight_kinds() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../tests/safety-v1.json")).unwrap();

        let input = HealthCheckInput {
            offline_volumes: HashSet::new(),
            files: vec![
                FileHealthEntry {
                    record_id: "r1".into(),
                    label: "方案.pdf".into(),
                    volume_id: "local".into(),
                    volume_offline: false,
                    status: FileHealthStatus::Missing,
                },
                FileHealthEntry {
                    record_id: "r2".into(),
                    label: "外接盘/图纸.dwg".into(),
                    volume_id: "ext-1".into(),
                    volume_offline: true,
                    // 即使底层探针回报 Missing，卷离线时也必须只报 VolumeOffline！
                    status: FileHealthStatus::Missing,
                },
                FileHealthEntry {
                    record_id: "r3".into(),
                    label: "合同.docx".into(),
                    volume_id: "local".into(),
                    volume_offline: false,
                    status: FileHealthStatus::Replaced,
                },
            ],
            references: vec![ReferenceHealthEntry {
                node_id: "n1".into(),
                label: "画布节点".into(),
                target_record_id: "r1".into(),
                target_exists: false,
                volume_offline: false,
            }],
            version_groups: vec![VersionGroupHealthEntry {
                group_id: "g1".into(),
                label: "版本组".into(),
                final_record_id: None,
                final_available: false,
                volume_offline: false,
            }],
            snapshots: vec![SnapshotHealthEntry {
                snapshot_id: "s1".into(),
                label: "快照正文".into(),
                blob_present: true,
                size_matches: true,
                sha256_matches: false,
            }],
            duplicates: vec![DuplicateHealthEntry {
                group_id: "dup1".into(),
                label: "重复副本".into(),
                member_count: 2,
                reclaimable_bytes: 1024,
            }],
            indexes: vec![IndexHealthEntry {
                index_id: "idx1".into(),
                label: "索引异常".into(),
                anomaly: true,
            }],
        };

        let report = diagnose_project_health(&input);
        assert_eq!(report.issues.len(), 8);
        assert_eq!(
            serde_json::to_value(&report).unwrap(),
            fixture["healthReport"]
        );
    }

    #[test]
    fn offline_volume_never_misclassified_as_missing_or_broken_reference() {
        let mut offline_volumes = HashSet::new();
        offline_volumes.insert("nas-01".to_owned());

        let input = HealthCheckInput {
            offline_volumes,
            files: vec![
                FileHealthEntry {
                    record_id: "f-nas".into(),
                    label: "外接盘/图纸.dwg".into(),
                    volume_id: "nas-01".into(),
                    volume_offline: false,
                    status: FileHealthStatus::Missing,
                },
                FileHealthEntry {
                    record_id: "f-local-ok".into(),
                    label: "本地.pdf".into(),
                    volume_id: "local".into(),
                    volume_offline: false,
                    status: FileHealthStatus::Present,
                },
            ],
            references: vec![ReferenceHealthEntry {
                node_id: "n-nas".into(),
                label: "引用断盘文件".into(),
                target_record_id: "f-nas".into(),
                target_exists: false,
                volume_offline: false,
            }],
            version_groups: vec![VersionGroupHealthEntry {
                group_id: "g-nas".into(),
                label: "断盘定稿组".into(),
                final_record_id: Some("f-nas".into()),
                final_available: false,
                volume_offline: false,
            }],
            snapshots: Vec::new(),
            duplicates: Vec::new(),
            indexes: Vec::new(),
        };

        let report = diagnose_project_health(&input);
        assert_eq!(report.issues.len(), 1);
        assert_eq!(report.issues[0].kind, HealthIssueKind::VolumeOffline);
        assert_eq!(report.issues[0].action, HealthAction::WaitVolume);
        assert_eq!(report.issues[0].target_id, "f-nas");
        assert!(report
            .issues
            .iter()
            .all(|issue| issue.kind != HealthIssueKind::Missing));
    }

    #[test]
    fn duplicate_scan_filters_size_hashes_byte_compares_and_forbids_auto_delete() {
        let tmp = TempDir::new().unwrap();
        let root = Dir::open_ambient_dir(tmp.path(), ambient_authority()).unwrap();
        root.create_dir("sub").unwrap();

        let dup_content = vec![42u8; 70 * 1024]; // > 64 KiB 覆盖多块流式哈希与逐字节比对
        let same_size_diff_content = {
            let mut v = vec![42u8; 70 * 1024];
            v[69 * 1024] = 99;
            v
        };
        let unique_content = b"unique-small".to_vec();

        root.write("a.bin", &dup_content).unwrap();
        root.write("sub/b.bin", &dup_content).unwrap();
        root.write("c.bin", &dup_content).unwrap();
        root.write("same-size-diff.bin", &same_size_diff_content)
            .unwrap();
        root.write("unique.txt", &unique_content).unwrap();
        root.write("empty1.txt", b"").unwrap();
        root.write("empty2.txt", b"").unwrap();

        let candidates = vec![
            DuplicateCandidate {
                record_id: "r-a".into(),
                path: vec!["a.bin".into()],
                size: dup_content.len() as u64,
                referenced_by_canvas: 2,
                in_version_groups: 1,
                is_final: true,
                snapshot_count: 3,
            },
            DuplicateCandidate {
                record_id: "r-b".into(),
                path: vec!["sub".into(), "b.bin".into()],
                size: dup_content.len() as u64,
                referenced_by_canvas: 0,
                in_version_groups: 0,
                is_final: false,
                snapshot_count: 0,
            },
            DuplicateCandidate {
                record_id: "r-c".into(),
                path: vec!["c.bin".into()],
                size: dup_content.len() as u64,
                referenced_by_canvas: 1,
                in_version_groups: 0,
                is_final: false,
                snapshot_count: 1,
            },
            DuplicateCandidate {
                record_id: "r-diff".into(),
                path: vec!["same-size-diff.bin".into()],
                size: same_size_diff_content.len() as u64,
                referenced_by_canvas: 0,
                in_version_groups: 0,
                is_final: false,
                snapshot_count: 0,
            },
            DuplicateCandidate {
                record_id: "r-uniq".into(),
                path: vec!["unique.txt".into()],
                size: unique_content.len() as u64,
                referenced_by_canvas: 0,
                in_version_groups: 0,
                is_final: false,
                snapshot_count: 0,
            },
            DuplicateCandidate {
                record_id: "r-e1".into(),
                path: vec!["empty1.txt".into()],
                size: 0,
                referenced_by_canvas: 0,
                in_version_groups: 0,
                is_final: false,
                snapshot_count: 0,
            },
            DuplicateCandidate {
                record_id: "r-e2".into(),
                path: vec!["empty2.txt".into()],
                size: 0,
                referenced_by_canvas: 0,
                in_version_groups: 0,
                is_final: false,
                snapshot_count: 0,
            },
        ];

        let report = scan_duplicates_in_dir(&root, &candidates).unwrap();
        assert_eq!(report.version, 1);
        assert!(!report.auto_delete_allowed);
        assert_eq!(report.groups.len(), 1);
        assert_eq!(report.total_duplicate_files, 3);
        assert_eq!(report.reclaimable_bytes, 2 * dup_content.len() as u64);

        let group = &report.groups[0];
        assert_eq!(group.sha256, sha256_of(&dup_content));
        assert_eq!(group.reclaimable_bytes, 2 * dup_content.len() as u64);
        assert_eq!(group.members.len(), 3);
        assert!(group.members.iter().any(|m| m.record_id == "r-a"
            && m.referenced_by_canvas == 2
            && m.in_version_groups == 1
            && m.is_final
            && m.snapshot_count == 3));

        // 确认所有原件仍在磁盘上且字节无损。
        assert_eq!(root.read("a.bin").unwrap(), dup_content);
        assert_eq!(root.read("sub/b.bin").unwrap(), dup_content);
        assert_eq!(root.read("c.bin").unwrap(), dup_content);

        // 逐字节比对工具直接区分等长不同内容。
        assert!(files_byte_equal_in_dir(
            &root,
            &["a.bin".into()],
            &["sub".into(), "b.bin".into()],
            dup_content.len() as u64
        )
        .unwrap());
        assert!(!files_byte_equal_in_dir(
            &root,
            &["a.bin".into()],
            &["same-size-diff.bin".into()],
            dup_content.len() as u64
        )
        .unwrap());

        // 转为健康诊断条目后，发出 Duplicate / ReviewDuplicates。
        let dup_entries = duplicate_health_entries(&report);
        assert_eq!(dup_entries.len(), 1);
        let health = diagnose_project_health(&HealthCheckInput {
            duplicates: dup_entries,
            ..Default::default()
        });
        assert_eq!(health.issues.len(), 1);
        assert_eq!(health.issues[0].kind, HealthIssueKind::Duplicate);
        assert_eq!(health.issues[0].action, HealthAction::ReviewDuplicates);
    }

    #[test]
    fn inspect_snapshot_health_detects_missing_size_mismatch_and_hash_corruption() {
        let tmp = TempDir::new().unwrap();
        let snap_dir = Dir::open_ambient_dir(tmp.path(), ambient_authority()).unwrap();

        let good_bytes = b"healthy-snapshot";
        let good_sha = sha256_of(good_bytes);
        snap_dir.write(&good_sha, good_bytes).unwrap();

        let missing_sha = sha256_of(b"missing-snapshot");

        let size_bad_sha = sha256_of(b"expected-length-1234");
        snap_dir.write(&size_bad_sha, b"short").unwrap();

        let hash_bad_sha = sha256_of(b"exact-length-1234");
        snap_dir.write(&hash_bad_sha, b"corrupted-xx-1234").unwrap();

        let records = vec![
            SnapshotRecord {
                id: "s-good".into(),
                record_id: "r1".into(),
                path: vec!["正常.pdf".into()],
                sha256: good_sha,
                size: good_bytes.len() as u64,
                captured_at_ms: 1000,
                trigger: SnapshotTrigger::Manual,
                protected: true,
                note: None,
            },
            SnapshotRecord {
                id: "s-missing".into(),
                record_id: "r2".into(),
                path: vec!["缺正文.pdf".into()],
                sha256: missing_sha,
                size: 16,
                captured_at_ms: 1000,
                trigger: SnapshotTrigger::Manual,
                protected: true,
                note: None,
            },
            SnapshotRecord {
                id: "s-size".into(),
                record_id: "r3".into(),
                path: vec!["大小不符.pdf".into()],
                sha256: size_bad_sha,
                size: 20,
                captured_at_ms: 1000,
                trigger: SnapshotTrigger::Manual,
                protected: true,
                note: None,
            },
            SnapshotRecord {
                id: "s-hash".into(),
                record_id: "r4".into(),
                path: vec!["校验失败.pdf".into()],
                sha256: hash_bad_sha,
                size: 17,
                captured_at_ms: 1000,
                trigger: SnapshotTrigger::Manual,
                protected: true,
                note: None,
            },
        ];

        let entries = inspect_snapshot_health(Some(&snap_dir), &records);
        let report = diagnose_project_health(&HealthCheckInput {
            snapshots: entries,
            ..Default::default()
        });
        assert_eq!(report.issues.len(), 3);
        let ids: Vec<&str> = report.issues.iter().map(|i| i.target_id.as_str()).collect();
        assert_eq!(ids, vec!["s-missing", "s-size", "s-hash"]);
        assert!(report
            .issues
            .iter()
            .all(|i| i.kind == HealthIssueKind::CorruptedSnapshot
                && i.action == HealthAction::Verify));
    }
}
