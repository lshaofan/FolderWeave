//! C15 统一输出前检查（Q29、Q139、Q140）。
//!
//! 在导出画布、交付包、报表或演示前统一执行可见性过滤、多跳私密引用泄漏检测、
//! 来源授权复核、元数据脱敏清单计算以及排他无覆盖写入。

use crate::project::ProjectError;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

pub const OUTPUT_CHECK_VERSION: u32 = 1;
pub const REASON_PRIVATE_REFERENCE_LEAK: &str = "PRIVATE_REFERENCE_LEAK";
pub const REASON_REVOKED_OR_UNKNOWN_SOURCE: &str = "REVOKED_OR_UNKNOWN_SOURCE";
pub const REASON_TARGET_OCCUPIED: &str = "TARGET_OCCUPIED";

pub const META_ABSOLUTE_PATH: &str = "absolutePath";
pub const META_GPS: &str = "gps";
pub const META_INTERNAL_NOTES: &str = "internalNotes";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Visibility {
    Public,
    Internal,
    Private,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputItem {
    pub id: String,
    pub label: String,
    pub visibility: Visibility,
    pub references: Vec<String>,
    pub authorized: bool,
    pub has_absolute_path: bool,
    pub has_gps: bool,
    pub has_internal_notes: bool,
    pub is_final: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputPolicy {
    pub allow_internal: bool,
    pub allow_private: bool,
    pub strip_absolute_path: bool,
    pub strip_gps: bool,
    pub strip_internal_notes: bool,
    pub require_final_only: bool,
}

impl Default for OutputPolicy {
    fn default() -> Self {
        Self {
            allow_internal: false,
            allow_private: false,
            strip_absolute_path: true,
            strip_gps: true,
            strip_internal_notes: true,
            require_final_only: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputCheckResult {
    pub version: u32,
    pub allowed: bool,
    pub blocked_reasons: Vec<String>,
    pub excluded_count: usize,
    pub stripped_metadata: Vec<String>,
}

fn push_unique(list: &mut Vec<String>, token: &str) {
    if !list.iter().any(|existing| existing == token) {
        list.push(token.to_owned());
    }
}

/// 对候选输出集合执行统一安全检查：
/// 1. 任何选定对象缺失或已撤权（`authorized == false`）→ 阻断 `REVOKED_OR_UNKNOWN_SOURCE`；
/// 2. 未获准输出的内部/私密/非定稿对象计入 `excluded_count`；
/// 3. 对纳入输出的对象沿引用图全链路 BFS 检查多跳引用（含环防死循环）：
///    - 引用未知来源或已撤权对象 → 阻断 `REVOKED_OR_UNKNOWN_SOURCE`；
///    - 直接或间接引用未解锁的 `Private` 对象 → 阻断 `PRIVATE_REFERENCE_LEAK`；
/// 4. 若目标输出路径已被外部抢占（`target_already_exists == true`）→ 阻断 `TARGET_OCCUPIED`；
/// 5. 按策略汇总需剥离的敏感元数据标签（`absolutePath` / `gps` / `internalNotes`）。
pub fn check_output(
    selected_ids: &[String],
    catalog: &[OutputItem],
    policy: &OutputPolicy,
    target_already_exists: bool,
) -> OutputCheckResult {
    let index: HashMap<&str, &OutputItem> = catalog
        .iter()
        .map(|item| (item.id.as_str(), item))
        .collect();

    let mut blocked_reasons = Vec::new();
    let mut excluded_count = 0usize;
    let mut included: Vec<&OutputItem> = Vec::new();

    for id in selected_ids {
        let Some(&item) = index.get(id.as_str()) else {
            push_unique(&mut blocked_reasons, REASON_REVOKED_OR_UNKNOWN_SOURCE);
            continue;
        };
        if !item.authorized {
            push_unique(&mut blocked_reasons, REASON_REVOKED_OR_UNKNOWN_SOURCE);
            continue;
        }
        let excluded_by_visibility = match item.visibility {
            Visibility::Public => false,
            Visibility::Internal => !policy.allow_internal,
            Visibility::Private => !policy.allow_private,
        };
        let excluded_by_final = policy.require_final_only && !item.is_final;
        if excluded_by_visibility || excluded_by_final {
            excluded_count += 1;
            continue;
        }
        included.push(item);
    }

    // 沿纳入输出对象的引用链做多跳可达性扫描，阻断间接私密泄漏与未知/撤权引用。
    let mut visited: HashSet<&str> = HashSet::new();
    let mut queue: VecDeque<&str> = VecDeque::new();
    for item in &included {
        for ref_id in &item.references {
            if visited.insert(ref_id.as_str()) {
                queue.push_back(ref_id.as_str());
            }
        }
    }

    while let Some(ref_id) = queue.pop_front() {
        let Some(&target) = index.get(ref_id) else {
            push_unique(&mut blocked_reasons, REASON_REVOKED_OR_UNKNOWN_SOURCE);
            continue;
        };
        if !target.authorized {
            push_unique(&mut blocked_reasons, REASON_REVOKED_OR_UNKNOWN_SOURCE);
        }
        if target.visibility == Visibility::Private && !policy.allow_private {
            push_unique(&mut blocked_reasons, REASON_PRIVATE_REFERENCE_LEAK);
        }
        for next_ref in &target.references {
            if visited.insert(next_ref.as_str()) {
                queue.push_back(next_ref.as_str());
            }
        }
    }

    if target_already_exists {
        push_unique(&mut blocked_reasons, REASON_TARGET_OCCUPIED);
    }

    let mut stripped_metadata = Vec::new();
    if policy.strip_absolute_path && included.iter().any(|item| item.has_absolute_path) {
        stripped_metadata.push(META_ABSOLUTE_PATH.to_owned());
    }
    if policy.strip_gps && included.iter().any(|item| item.has_gps) {
        stripped_metadata.push(META_GPS.to_owned());
    }
    if policy.strip_internal_notes && included.iter().any(|item| item.has_internal_notes) {
        stripped_metadata.push(META_INTERNAL_NOTES.to_owned());
    }

    OutputCheckResult {
        version: OUTPUT_CHECK_VERSION,
        allowed: blocked_reasons.is_empty(),
        blocked_reasons,
        excluded_count,
        stripped_metadata,
    }
}

/// 便捷入口：将整个列表同时作为待输出对象与授权目录执行检查。
pub fn check_all_output(
    items: &[OutputItem],
    policy: &OutputPolicy,
    target_already_exists: bool,
) -> OutputCheckResult {
    let ids: Vec<String> = items.iter().map(|item| item.id.clone()).collect();
    check_output(&ids, items, policy, target_already_exists)
}

fn validate_output_filename(name: &str) -> Result<(), ProjectError> {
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

/// 仅在 `check.allowed == true` 时以 `create_new(true)` 排他写入目标输出文件；
/// 若检查未放行则返回 `AlreadyExists`（目标被占）或 `ReadOnly`（安全阻断），保证零写入、零覆盖。
pub fn write_exclusive_output(
    dir: &Path,
    filename: &str,
    bytes: &[u8],
    check: &OutputCheckResult,
) -> Result<PathBuf, ProjectError> {
    validate_output_filename(filename)?;
    if !check.allowed {
        if check
            .blocked_reasons
            .iter()
            .any(|reason| reason == REASON_TARGET_OCCUPIED)
        {
            return Err(ProjectError::AlreadyExists);
        }
        return Err(ProjectError::ReadOnly);
    }

    let dir_meta = fs::symlink_metadata(dir)?;
    if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
        return Err(ProjectError::InvalidProject);
    }

    let target_path = dir.join(filename);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target_path)
        .map_err(|err| {
            if err.kind() == io::ErrorKind::AlreadyExists {
                ProjectError::AlreadyExists
            } else {
                err.into()
            }
        })?;

    if let Err(err) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&target_path);
        return Err(err.into());
    }
    Ok(target_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn sample_item(id: &str, visibility: Visibility, references: &[&str]) -> OutputItem {
        OutputItem {
            id: id.into(),
            label: id.into(),
            visibility,
            references: references.iter().map(|s| (*s).to_owned()).collect(),
            authorized: true,
            has_absolute_path: false,
            has_gps: false,
            has_internal_notes: false,
            is_final: true,
        }
    }

    #[test]
    fn matches_safety_v1_output_check_contract() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../tests/safety-v1.json")).unwrap();
        let mut pub_node = sample_item("pub-1", Visibility::Public, &["priv-1"]);
        pub_node.has_absolute_path = true;
        pub_node.has_gps = true;
        pub_node.has_internal_notes = true;
        let priv_node = sample_item("priv-1", Visibility::Private, &[]);

        let result = check_all_output(&[pub_node, priv_node], &OutputPolicy::default(), false);
        assert_eq!(
            serde_json::to_value(&result).unwrap(),
            fixture["outputCheck"]
        );
    }

    #[test]
    fn blocks_multi_hop_and_cyclic_private_reference_leak() {
        // Public -> Public(hop1) -> Internal(hop2) -> Private(secret) + 环 Public(hop1) -> Public
        let catalog = [
            sample_item("pub-root", Visibility::Public, &["pub-hop"]),
            sample_item("pub-hop", Visibility::Public, &["internal-mid", "pub-root"]),
            sample_item("internal-mid", Visibility::Internal, &["priv-secret"]),
            sample_item("priv-secret", Visibility::Private, &["pub-hop"]),
        ];
        let selected = ["pub-root".to_owned()];

        let blocked = check_output(&selected, &catalog, &OutputPolicy::default(), false);
        assert!(!blocked.allowed);
        assert_eq!(blocked.blocked_reasons, [REASON_PRIVATE_REFERENCE_LEAK]);

        // 显式获权解锁 allow_private 后允许通过
        let unlocked_policy = OutputPolicy {
            allow_private: true,
            ..OutputPolicy::default()
        };
        let allowed = check_output(&selected, &catalog, &unlocked_policy, false);
        assert!(allowed.allowed);
        assert!(allowed.blocked_reasons.is_empty());
    }

    #[test]
    fn blocks_revoked_authorization_and_unknown_source() {
        let mut revoked = sample_item("doc-1", Visibility::Public, &[]);
        revoked.authorized = false;
        let res_revoked = check_all_output(&[revoked], &OutputPolicy::default(), false);
        assert!(!res_revoked.allowed);
        assert_eq!(
            res_revoked.blocked_reasons,
            [REASON_REVOKED_OR_UNKNOWN_SOURCE]
        );

        // 公开节点引用了不在授权目录中的未知来源
        let unknown_ref = sample_item("doc-2", Visibility::Public, &["ghost-id"]);
        let res_unknown = check_all_output(&[unknown_ref], &OutputPolicy::default(), false);
        assert!(!res_unknown.allowed);
        assert_eq!(
            res_unknown.blocked_reasons,
            [REASON_REVOKED_OR_UNKNOWN_SOURCE]
        );

        // 间接引用了预演后被撤权的对象
        let pub_a = sample_item("pub-a", Visibility::Public, &["pub-b"]);
        let mut pub_b = sample_item("pub-b", Visibility::Public, &[]);
        pub_b.authorized = false;
        let res_indirect = check_output(
            &["pub-a".to_owned()],
            &[pub_a, pub_b],
            &OutputPolicy::default(),
            false,
        );
        assert!(!res_indirect.allowed);
        assert_eq!(
            res_indirect.blocked_reasons,
            [REASON_REVOKED_OR_UNKNOWN_SOURCE]
        );
    }

    #[test]
    fn blocks_occupied_target_and_enforces_exclusive_zero_write_guard() {
        let dir = tempfile::tempdir().unwrap();
        let pub_ok = sample_item("pub-ok", Visibility::Public, &[]);

        // 1. 预检判定目标已被抢占 -> 阻断且不写入
        let occupied_check = check_all_output(
            std::slice::from_ref(&pub_ok),
            &OutputPolicy::default(),
            true,
        );
        assert!(!occupied_check.allowed);
        assert_eq!(occupied_check.blocked_reasons, [REASON_TARGET_OCCUPIED]);
        assert_eq!(
            write_exclusive_output(dir.path(), "export.zip", b"payload", &occupied_check)
                .unwrap_err(),
            ProjectError::AlreadyExists
        );
        assert!(!dir.path().join("export.zip").exists());

        // 2. 私密泄漏阻断 -> 返回 ReadOnly 且零写入
        let leak_item = sample_item("pub-leak", Visibility::Public, &["priv"]);
        let priv_item = sample_item("priv", Visibility::Private, &[]);
        let leak_check = check_all_output(&[leak_item, priv_item], &OutputPolicy::default(), false);
        assert_eq!(
            write_exclusive_output(dir.path(), "leak.zip", b"secret", &leak_check).unwrap_err(),
            ProjectError::ReadOnly
        );
        assert!(!dir.path().join("leak.zip").exists());

        // 3. 放行检查首次写入成功，但外部已存在同名文件时 create_new 绝不覆盖
        let ok_check = check_all_output(&[pub_ok], &OutputPolicy::default(), false);
        assert!(ok_check.allowed);
        let written = write_exclusive_output(dir.path(), "deliver.zip", b"v1", &ok_check).unwrap();
        assert_eq!(fs::read(&written).unwrap(), b"v1");

        // 再次以同一放行结果写入同名路径（模拟预检后外部抢占）：返回 AlreadyExists 且保留原文件
        assert_eq!(
            write_exclusive_output(dir.path(), "deliver.zip", b"v2", &ok_check).unwrap_err(),
            ProjectError::AlreadyExists
        );
        assert_eq!(fs::read(&written).unwrap(), b"v1");
    }

    #[test]
    fn filters_non_final_and_internal_items_when_required() {
        let mut draft = sample_item("draft", Visibility::Public, &[]);
        draft.is_final = false;
        let internal = sample_item("internal", Visibility::Internal, &[]);
        let final_pub = sample_item("final-pub", Visibility::Public, &[]);

        let policy = OutputPolicy {
            require_final_only: true,
            ..OutputPolicy::default()
        };
        let res = check_all_output(&[draft, internal, final_pub], &policy, false);
        assert!(res.allowed);
        assert_eq!(res.excluded_count, 2);
    }
}
