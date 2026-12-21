//! E05 批量创建目录模板（Q86）。
//!
//! 支持：
//! - 变量替换（项目字段 `{field}`、`{date}`、`{seq}`、`{seq:02}` 连续补零编号）；
//! - 嵌套层级与条件开关（`flag`、`!flag`、`key=val`、`key!=val`）；
//! - 写前预演（非法字符、Windows 保留名、路径长度 > 240、未解析变量、模板内重名、磁盘现存冲突）；
//! - 存在任意冲突时拒绝执行，全部合法时安全逐级创建（不覆盖已有文件/目录，失败自动回滚并支持整批撤销）。

use crate::project::ProjectError;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const DIR_TEMPLATE_VERSION: u32 = 1;
pub const MAX_TEMPLATE_PATH_LEN: usize = 240;
pub const MAX_REPEAT_COUNT: u32 = 1000;

/// 目录模板条目类型：目录或空占位文件。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DirEntryKind {
    #[default]
    Directory,
    FilePlaceholder,
}

/// 连续编号展开范围（闭区间 `[start, end]`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepeatRange {
    pub start: u32,
    pub end: u32,
}

/// 目录模板树中的单个节点。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirTemplateNode {
    /// 目录或文件名称模板，支持 `{field}`、`{date}`、`{seq:02}`。
    pub name_pattern: String,
    #[serde(default)]
    pub kind: DirEntryKind,
    /// 可选条件表达式：`"flag"`、`"!flag"`、`"key=value"`、`"key!=value"`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    /// 可选数字范围，用于按 `{seq}` / `{seq:02}` 批量展开。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<RepeatRange>,
    /// 嵌套子节点（仅目录节点有效）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<DirTemplateNode>,
}

impl DirTemplateNode {
    pub fn dir(name_pattern: impl Into<String>) -> Self {
        Self {
            name_pattern: name_pattern.into(),
            kind: DirEntryKind::Directory,
            condition: None,
            repeat: None,
            children: Vec::new(),
        }
    }

    pub fn file(name_pattern: impl Into<String>) -> Self {
        Self {
            name_pattern: name_pattern.into(),
            kind: DirEntryKind::FilePlaceholder,
            condition: None,
            repeat: None,
            children: Vec::new(),
        }
    }
}

/// 批量目录模板定义。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirTemplate {
    pub version: u32,
    pub name: String,
    pub nodes: Vec<DirTemplateNode>,
}

/// 预演生成的单条待创建条目。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedDirEntry {
    pub relative_path: String,
    pub kind: DirEntryKind,
}

/// 预演发现的冲突类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DirConflictKind {
    UnresolvedVariable,
    InvalidCharacter,
    ReservedName,
    PathTraversal,
    PathTooLong,
    InvalidRepeatRange,
    DuplicateInTemplate,
    AlreadyExistsOnDisk,
    ParentNotDirectory,
}

/// 单条预演冲突详情。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirConflict {
    pub relative_path: String,
    pub kind: DirConflictKind,
    pub reason: String,
}

/// `preview_batch_dirs` 的完整预演结果。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchDirPreview {
    pub entries: Vec<PlannedDirEntry>,
    pub conflicts: Vec<DirConflict>,
}

impl BatchDirPreview {
    /// 仅当冲突列表为空时允许执行创建。
    pub fn can_apply(&self) -> bool {
        self.conflicts.is_empty()
    }
}

/// `apply_batch_dirs` 成功创建后的可撤销记录。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchDirApplyResult {
    pub created_paths: Vec<PlannedDirEntry>,
}

/// 离线计算当前 UTC 公历日期 `YYYY-MM-DD`（零外部依赖）。
fn current_utc_date_string() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let days = (secs / 86_400) as i64;
    // Howard Hinnant civil-from-days 算法
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

fn is_truthy(val: &str) -> bool {
    matches!(
        val.trim().to_ascii_lowercase().as_str(),
        "true" | "1" | "yes" | "on"
    )
}

fn evaluate_condition(cond: &str, vars: &HashMap<String, String>) -> bool {
    let expr = cond.trim();
    if expr.is_empty() {
        return true;
    }
    if let Some((key, expected)) = expr.split_once("!=") {
        let actual = vars.get(key.trim()).map(String::as_str).unwrap_or("");
        return actual.trim() != expected.trim();
    }
    if let Some((key, expected)) = expr.split_once('=') {
        let actual = vars.get(key.trim()).map(String::as_str).unwrap_or("");
        return actual.trim() == expected.trim();
    }
    if let Some(neg_key) = expr.strip_prefix('!') {
        let key = neg_key.trim();
        return !vars.get(key).is_some_and(|v| is_truthy(v));
    }
    vars.get(expr).is_some_and(|v| is_truthy(v))
}

/// 展开模板中的 `{field}`、`{date}`、`{seq}`、`{seq:02}` 占位符。
/// 返回 `(展开后字符串, 是否存在未解析占位符)`。
fn expand_pattern(
    pattern: &str,
    vars: &HashMap<String, String>,
    seq: u32,
    default_date: &str,
) -> (String, bool) {
    let mut out = String::with_capacity(pattern.len());
    let mut unresolved = false;
    let bytes = pattern.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'{' {
            let Some(rel_end) = pattern[i + 1..].find('}') else {
                // 未闭合的 `{`
                unresolved = true;
                out.push_str(&pattern[i..]);
                break;
            };
            let token = &pattern[i + 1..i + 1 + rel_end];
            if token == "date" {
                let date_val = vars.get("date").map(String::as_str).unwrap_or(default_date);
                out.push_str(date_val);
            } else if token == "seq" {
                out.push_str(&seq.to_string());
            } else if let Some(fmt_spec) = token.strip_prefix("seq:") {
                if let Ok(width) = fmt_spec.parse::<usize>() {
                    if width > 0 && width <= 16 {
                        out.push_str(&format!("{seq:0width$}"));
                    } else {
                        unresolved = true;
                        out.push('{');
                        out.push_str(token);
                        out.push('}');
                    }
                } else {
                    unresolved = true;
                    out.push('{');
                    out.push_str(token);
                    out.push('}');
                }
            } else if let Some(val) = vars.get(token) {
                out.push_str(val);
            } else {
                unresolved = true;
                out.push('{');
                out.push_str(token);
                out.push('}');
            }
            i += rel_end + 2;
        } else if bytes[i] == b'}' {
            unresolved = true;
            out.push('}');
            i += 1;
        } else {
            let ch = pattern[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }

    (out, unresolved)
}

fn is_windows_reserved_name(segment: &str) -> bool {
    let stem = segment.split('.').next().unwrap_or(segment).trim_end();
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn validate_relative_path(rel_path: &str) -> Vec<(DirConflictKind, String)> {
    let mut issues = Vec::new();
    if rel_path.is_empty() {
        issues.push((DirConflictKind::InvalidCharacter, "路径不能为空".to_owned()));
        return issues;
    }
    if rel_path.starts_with('/') || rel_path.starts_with('\\') {
        issues.push((
            DirConflictKind::PathTraversal,
            "禁止使用绝对路径".to_owned(),
        ));
    }
    if rel_path.contains('\\') {
        issues.push((
            DirConflictKind::InvalidCharacter,
            "路径包含非法反斜杠字符 '\\'".to_owned(),
        ));
    }
    if rel_path.chars().count() > MAX_TEMPLATE_PATH_LEN || rel_path.len() > MAX_TEMPLATE_PATH_LEN {
        issues.push((
            DirConflictKind::PathTooLong,
            format!("相对路径长度超过上限 {MAX_TEMPLATE_PATH_LEN}"),
        ));
    }

    for seg in rel_path.split('/') {
        if seg.is_empty() {
            issues.push((
                DirConflictKind::InvalidCharacter,
                "路径包含空段或重复斜杠".to_owned(),
            ));
            continue;
        }
        if seg == "." || seg == ".." {
            issues.push((
                DirConflictKind::PathTraversal,
                format!("禁止路径穿越段 '{seg}'"),
            ));
            continue;
        }
        if seg.ends_with(' ') || seg.ends_with('.') {
            issues.push((
                DirConflictKind::InvalidCharacter,
                format!("名称 '{seg}' 不能以空格或句点结尾"),
            ));
        }
        if seg
            .chars()
            .any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\\'))
        {
            issues.push((
                DirConflictKind::InvalidCharacter,
                format!("名称 '{seg}' 包含非法字符"),
            ));
        }
        if is_windows_reserved_name(seg) {
            issues.push((
                DirConflictKind::ReservedName,
                format!("名称 '{seg}' 命中系统保留设备名"),
            ));
        }
    }

    issues
}

fn expand_nodes(
    nodes: &[DirTemplateNode],
    parent_rel: Option<&str>,
    vars: &HashMap<String, String>,
    default_date: &str,
    entries: &mut Vec<PlannedDirEntry>,
    conflicts: &mut Vec<DirConflict>,
) {
    for (idx, node) in nodes.iter().enumerate() {
        if let Some(cond) = node.condition.as_deref() {
            if !evaluate_condition(cond, vars) {
                continue;
            }
        }

        let seq_values: Vec<u32> = match node.repeat {
            Some(range) => {
                if range.end < range.start {
                    conflicts.push(DirConflict {
                        relative_path: node.name_pattern.clone(),
                        kind: DirConflictKind::InvalidRepeatRange,
                        reason: format!("无效编号范围 {}..={}", range.start, range.end),
                    });
                    continue;
                }
                let count = range.end.saturating_sub(range.start).saturating_add(1);
                if count > MAX_REPEAT_COUNT {
                    conflicts.push(DirConflict {
                        relative_path: node.name_pattern.clone(),
                        kind: DirConflictKind::InvalidRepeatRange,
                        reason: format!("编号展开数量 {count} 超过上限 {MAX_REPEAT_COUNT}"),
                    });
                    continue;
                }
                (range.start..=range.end).collect()
            }
            None => vec![(idx + 1) as u32],
        };

        for seq in seq_values {
            let (expanded, unresolved) =
                expand_pattern(&node.name_pattern, vars, seq, default_date);
            let rel_path = match parent_rel {
                Some(prefix) => format!("{prefix}/{expanded}"),
                None => expanded,
            };

            if unresolved {
                conflicts.push(DirConflict {
                    relative_path: rel_path.clone(),
                    kind: DirConflictKind::UnresolvedVariable,
                    reason: "存在未替换的变量占位符".to_owned(),
                });
            }

            for (kind, reason) in validate_relative_path(&rel_path) {
                conflicts.push(DirConflict {
                    relative_path: rel_path.clone(),
                    kind,
                    reason,
                });
            }

            entries.push(PlannedDirEntry {
                relative_path: rel_path.clone(),
                kind: node.kind,
            });

            if node.kind == DirEntryKind::Directory && !node.children.is_empty() {
                expand_nodes(
                    &node.children,
                    Some(&rel_path),
                    vars,
                    default_date,
                    entries,
                    conflicts,
                );
            }
        }
    }
}

fn check_disk_conflicts(
    root: &Path,
    entries: &[PlannedDirEntry],
    conflicts: &mut Vec<DirConflict>,
) {
    let mut seen_ci: HashSet<String> = HashSet::with_capacity(entries.len());
    let mut planned_kinds_ci: HashMap<String, DirEntryKind> = HashMap::with_capacity(entries.len());

    for entry in entries {
        let key = entry.relative_path.to_ascii_lowercase();
        if !seen_ci.insert(key.clone()) {
            conflicts.push(DirConflict {
                relative_path: entry.relative_path.clone(),
                kind: DirConflictKind::DuplicateInTemplate,
                reason: "模板展开后存在重复路径（不区分大小写）".to_owned(),
            });
        } else {
            planned_kinds_ci.insert(key, entry.kind);
        }
    }

    for entry in entries {
        // 如果路径本身存在穿越或非法字符，不探测磁盘
        if !validate_relative_path(&entry.relative_path).is_empty() {
            continue;
        }

        // 检查各层祖先路径在模板或磁盘中是否被文件占用
        let segments: Vec<&str> = entry.relative_path.split('/').collect();
        let mut cursor = PathBuf::from(root);
        let mut rel_prefix = String::new();
        for (idx, seg) in segments.iter().enumerate() {
            if idx > 0 {
                rel_prefix.push('/');
            }
            rel_prefix.push_str(seg);
            cursor.push(seg);

            let is_leaf = idx + 1 == segments.len();
            if !is_leaf {
                if let Some(&DirEntryKind::FilePlaceholder) =
                    planned_kinds_ci.get(&rel_prefix.to_ascii_lowercase())
                {
                    conflicts.push(DirConflict {
                        relative_path: entry.relative_path.clone(),
                        kind: DirConflictKind::ParentNotDirectory,
                        reason: format!("父路径 '{rel_prefix}' 在模板中被声明为文件而非目录"),
                    });
                    break;
                }
                if let Ok(meta) = fs::symlink_metadata(&cursor) {
                    if meta.file_type().is_symlink() || !meta.is_dir() {
                        conflicts.push(DirConflict {
                            relative_path: entry.relative_path.clone(),
                            kind: DirConflictKind::ParentNotDirectory,
                            reason: format!("磁盘父路径 '{rel_prefix}' 已存在且不是真实目录"),
                        });
                        break;
                    }
                }
            } else if fs::symlink_metadata(&cursor).is_ok() {
                conflicts.push(DirConflict {
                    relative_path: entry.relative_path.clone(),
                    kind: DirConflictKind::AlreadyExistsOnDisk,
                    reason: "磁盘上已存在同名目录、文件或符号链接".to_owned(),
                });
            }
        }
    }
}

/// E05 预演批量目录创建，列出全部目标相对路径并定位全部冲突。
pub fn preview_batch_dirs(
    root: &Path,
    template: &DirTemplate,
    vars: &HashMap<String, String>,
) -> BatchDirPreview {
    let default_date = current_utc_date_string();
    let mut entries = Vec::new();
    let mut conflicts = Vec::new();

    expand_nodes(
        &template.nodes,
        None,
        vars,
        &default_date,
        &mut entries,
        &mut conflicts,
    );
    check_disk_conflicts(root, &entries, &mut conflicts);

    BatchDirPreview { entries, conflicts }
}

fn rollback_created(root: &Path, created: &[PlannedDirEntry]) {
    for entry in created.iter().rev() {
        let target = root.join(&entry.relative_path);
        match entry.kind {
            DirEntryKind::FilePlaceholder => {
                let _ = fs::remove_file(&target);
            }
            DirEntryKind::Directory => {
                let _ = fs::remove_dir(&target);
            }
        }
    }
}

/// E05 执行批量目录创建。
///
/// 安全保证：
/// - 只要预演中存在任意冲突，立即拒绝执行（零写入）；
/// - 创建前校验根目录为真实非软链目录，并对所有条目复验路径合法性；
/// - 逐级使用非覆盖原语（`fs::create_dir` / `OpenOptions::create_new(true)`）创建，
///   如遇外部并发抢占立即回滚本次新建项并返回 `ProjectError::AlreadyExists`。
pub fn apply_batch_dirs(
    root: &Path,
    preview: &BatchDirPreview,
) -> Result<BatchDirApplyResult, ProjectError> {
    if !preview.can_apply() {
        let has_exists = preview.conflicts.iter().any(|c| {
            matches!(
                c.kind,
                DirConflictKind::AlreadyExistsOnDisk | DirConflictKind::DuplicateInTemplate
            )
        });
        return Err(if has_exists {
            ProjectError::AlreadyExists
        } else {
            ProjectError::InvalidName
        });
    }

    let root_meta = fs::symlink_metadata(root)?;
    if root_meta.file_type().is_symlink() || !root_meta.is_dir() {
        return Err(ProjectError::InvalidProject);
    }

    let mut created: Vec<PlannedDirEntry> = Vec::new();
    let mut created_set: HashSet<String> = HashSet::new();

    for entry in &preview.entries {
        if !validate_relative_path(&entry.relative_path).is_empty() {
            rollback_created(root, &created);
            return Err(ProjectError::InvalidName);
        }

        let segments: Vec<&str> = entry.relative_path.split('/').collect();
        let mut cursor = PathBuf::from(root);
        let mut prefix = String::new();

        for (idx, seg) in segments.iter().enumerate() {
            if idx > 0 {
                prefix.push('/');
            }
            prefix.push_str(seg);
            cursor.push(seg);

            let is_leaf = idx + 1 == segments.len();
            if !is_leaf {
                match fs::symlink_metadata(&cursor) {
                    Ok(meta) => {
                        if meta.file_type().is_symlink() || !meta.is_dir() {
                            rollback_created(root, &created);
                            return Err(ProjectError::AlreadyExists);
                        }
                    }
                    Err(err) if err.kind() == io::ErrorKind::NotFound => {
                        if let Err(create_err) = fs::create_dir(&cursor) {
                            rollback_created(root, &created);
                            return Err(if create_err.kind() == io::ErrorKind::AlreadyExists {
                                ProjectError::AlreadyExists
                            } else {
                                create_err.into()
                            });
                        }
                        if created_set.insert(prefix.clone()) {
                            created.push(PlannedDirEntry {
                                relative_path: prefix.clone(),
                                kind: DirEntryKind::Directory,
                            });
                        }
                    }
                    Err(err) => {
                        rollback_created(root, &created);
                        return Err(err.into());
                    }
                }
            } else {
                match entry.kind {
                    DirEntryKind::Directory => {
                        if let Err(create_err) = fs::create_dir(&cursor) {
                            rollback_created(root, &created);
                            return Err(if create_err.kind() == io::ErrorKind::AlreadyExists {
                                ProjectError::AlreadyExists
                            } else {
                                create_err.into()
                            });
                        }
                    }
                    DirEntryKind::FilePlaceholder => {
                        if let Err(create_err) = OpenOptions::new()
                            .write(true)
                            .create_new(true)
                            .open(&cursor)
                        {
                            rollback_created(root, &created);
                            return Err(if create_err.kind() == io::ErrorKind::AlreadyExists {
                                ProjectError::AlreadyExists
                            } else {
                                create_err.into()
                            });
                        }
                    }
                }
                if created_set.insert(entry.relative_path.clone()) {
                    created.push(entry.clone());
                }
            }
        }
    }

    Ok(BatchDirApplyResult {
        created_paths: created,
    })
}

/// 整批安全撤销已创建的空目录与空占位文件。
/// 若目标目录内已被用户放入新文件或占位文件已有内容，拒绝静默删除并返回 `OpConflict`。
pub fn undo_batch_dirs(root: &Path, applied: &BatchDirApplyResult) -> Result<usize, ProjectError> {
    // 先预检所有目标均处于安全可撤销状态，避免半撤销
    for entry in &applied.created_paths {
        if !validate_relative_path(&entry.relative_path).is_empty() {
            return Err(ProjectError::InvalidName);
        }
        let target = root.join(&entry.relative_path);
        let meta = match fs::symlink_metadata(&target) {
            Ok(m) => m,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                return Err(ProjectError::OpConflict);
            }
            Err(err) => return Err(err.into()),
        };
        if meta.file_type().is_symlink() {
            return Err(ProjectError::OpConflict);
        }
        if entry.kind == DirEntryKind::FilePlaceholder && meta.len() > 0 {
            return Err(ProjectError::OpConflict);
        }
    }

    let mut removed = 0usize;
    for entry in applied.created_paths.iter().rev() {
        let target = root.join(&entry.relative_path);
        match entry.kind {
            DirEntryKind::FilePlaceholder => {
                fs::remove_file(&target)?;
                removed += 1;
            }
            DirEntryKind::Directory => {
                if let Err(err) = fs::remove_dir(&target) {
                    return Err(if err.kind() == io::ErrorKind::DirectoryNotEmpty {
                        ProjectError::OpConflict
                    } else {
                        err.into()
                    });
                }
                removed += 1;
            }
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_template() -> DirTemplate {
        let mut stage_node = DirTemplateNode::dir("{seq:02}-{project}-{date}");
        stage_node.repeat = Some(RepeatRange { start: 1, end: 3 });
        stage_node.children = vec![
            DirTemplateNode::dir("图纸"),
            DirTemplateNode {
                name_pattern: "审查记录".into(),
                kind: DirEntryKind::Directory,
                condition: Some("include_review".into()),
                repeat: None,
                children: vec![],
            },
        ];

        let mut optional_archive = DirTemplateNode::dir("99-归档");
        optional_archive.condition = Some("phase=施工图".into());

        DirTemplate {
            version: DIR_TEMPLATE_VERSION,
            name: "建筑项目目录模板".into(),
            nodes: vec![stage_node, optional_archive],
        }
    }

    #[test]
    fn previews_applies_and_undoes_nested_templated_dirs() {
        let root = tempfile::tempdir().unwrap();
        let template = sample_template();
        let mut vars = HashMap::new();
        vars.insert("project".into(), "星河中心".into());
        vars.insert("date".into(), "2026-12-20".into());
        vars.insert("include_review".into(), "true".into());
        vars.insert("phase".into(), "方案".into());

        let preview = preview_batch_dirs(root.path(), &template, &vars);
        assert!(preview.can_apply(), "conflicts: {:?}", preview.conflicts);

        let paths: Vec<&str> = preview
            .entries
            .iter()
            .map(|e| e.relative_path.as_str())
            .collect();
        assert_eq!(
            paths,
            vec![
                "01-星河中心-2026-12-20",
                "01-星河中心-2026-12-20/图纸",
                "01-星河中心-2026-12-20/审查记录",
                "02-星河中心-2026-12-20",
                "02-星河中心-2026-12-20/图纸",
                "02-星河中心-2026-12-20/审查记录",
                "03-星河中心-2026-12-20",
                "03-星河中心-2026-12-20/图纸",
                "03-星河中心-2026-12-20/审查记录",
            ]
        );
        // 条件 phase=施工图 不满足，不应出现 99-归档
        assert!(!paths.iter().any(|p| p.contains("99-归档")));

        let applied = apply_batch_dirs(root.path(), &preview).unwrap();
        assert_eq!(applied.created_paths.len(), 9);
        assert!(root.path().join("02-星河中心-2026-12-20/审查记录").is_dir());

        // 整批撤销
        let removed = undo_batch_dirs(root.path(), &applied).unwrap();
        assert_eq!(removed, 9);
        assert!(!root.path().join("01-星河中心-2026-12-20").exists());
    }

    #[test]
    fn detects_illegal_chars_reserved_names_long_paths_duplicates_and_disk_conflicts() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("已存在目录")).unwrap();

        let long_seg = "a".repeat(245);
        let template = DirTemplate {
            version: DIR_TEMPLATE_VERSION,
            name: "非法冲突测试".into(),
            nodes: vec![
                DirTemplateNode::dir("非法*名称"),
                DirTemplateNode::dir("CON"),
                DirTemplateNode::dir(long_seg),
                DirTemplateNode::dir("repeat-dir"),
                DirTemplateNode::dir("REPEAT-DIR"),
                DirTemplateNode::dir("已存在目录"),
                DirTemplateNode::dir("{missing_var}"),
            ],
        };

        let preview = preview_batch_dirs(root.path(), &template, &HashMap::new());
        assert!(!preview.can_apply());

        let kinds: HashSet<DirConflictKind> = preview.conflicts.iter().map(|c| c.kind).collect();
        assert!(kinds.contains(&DirConflictKind::InvalidCharacter));
        assert!(kinds.contains(&DirConflictKind::ReservedName));
        assert!(kinds.contains(&DirConflictKind::PathTooLong));
        assert!(kinds.contains(&DirConflictKind::DuplicateInTemplate));
        assert!(kinds.contains(&DirConflictKind::AlreadyExistsOnDisk));
        assert!(kinds.contains(&DirConflictKind::UnresolvedVariable));

        // 存在冲突时拒绝执行，磁盘无新增目录
        assert!(apply_batch_dirs(root.path(), &preview).is_err());
        assert!(!root.path().join("repeat-dir").exists());
    }

    #[test]
    fn rolls_back_created_dirs_if_concurrent_conflict_occurs_mid_apply() {
        let root = tempfile::tempdir().unwrap();
        let template = DirTemplate {
            version: DIR_TEMPLATE_VERSION,
            name: "并发抢占回滚".into(),
            nodes: vec![
                DirTemplateNode::dir("step-1"),
                DirTemplateNode::dir("step-2"),
            ],
        };

        let preview = preview_batch_dirs(root.path(), &template, &HashMap::new());
        assert!(preview.can_apply());

        // 模拟预演后外部抢先创建 step-2 文件
        fs::write(root.path().join("step-2"), b"existing").unwrap();

        let err = apply_batch_dirs(root.path(), &preview).unwrap_err();
        assert_eq!(err, ProjectError::AlreadyExists);
        // step-1 应已自动回滚，step-2 保持原文件内容不变
        assert!(!root.path().join("step-1").exists());
        assert_eq!(fs::read(root.path().join("step-2")).unwrap(), b"existing");
    }
}
