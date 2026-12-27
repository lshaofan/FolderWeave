//! C10 批量编号改名与逆序撤销（Q29、Q70）。
//!
//! 支持规则链预演、重名/非法名/外部目标冲突检测、循环改名自动分解为安全临时中转步骤、
//! 重启后操作号幂等、部分失败可见以及严格逆序无覆盖撤销。

use super::{
    atomic_write_json, ensure_real_dir, now_ms, rename_file_exclusive, sha256_bytes,
    validate_entry_name,
};
use crate::project::ProjectError;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
};

pub const BATCH_RENAME_JOURNAL_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CaseKind {
    Lower,
    Upper,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RenameRule {
    Prefix(String),
    Suffix(String),
    Replace {
        pattern: String,
        replacement: String,
        is_regex: bool,
    },
    Sequence {
        start: u32,
        step: u32,
        pad: usize,
    },
    DateStamp(String),
    Variable {
        key: String,
        value: String,
    },
    CaseTransform(CaseKind),
    TrimSpaces,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameInputItem {
    pub record_id: String,
    pub current_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenamePreviewItem {
    pub record_id: String,
    pub from: String,
    pub to: String,
    pub changed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RenameConflictKind {
    DuplicateSource,
    MissingSource,
    InvalidTargetName,
    DuplicateTarget,
    ExternalTargetExists,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameConflict {
    pub kind: RenameConflictKind,
    pub record_id: String,
    pub from: String,
    pub to: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionStep {
    pub record_id: String,
    pub from: String,
    pub to: String,
    pub is_temp_hop: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchRenamePlan {
    pub operation_id: String,
    pub digest: String,
    pub previews: Vec<RenamePreviewItem>,
    pub conflicts: Vec<RenameConflict>,
    pub steps: Vec<ExecutionStep>,
    pub undo_steps: Vec<ExecutionStep>,
}

impl BatchRenamePlan {
    pub fn can_execute(&self) -> bool {
        self.conflicts.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BatchRenameStatus {
    Completed,
    PartialFailed,
    RolledBack,
    UndoConflict,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepFailure {
    pub step_index: usize,
    pub from: String,
    pub to: String,
    pub error: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchRenameOutcome {
    pub operation_id: String,
    pub digest: String,
    pub status: BatchRenameStatus,
    pub completed_steps: Vec<ExecutionStep>,
    pub failed_step: Option<StepFailure>,
    pub updated_at_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RenameJournalDisk {
    version: u32,
    entries: Vec<BatchRenameOutcome>,
}

#[derive(Clone, Debug, Default)]
pub struct BatchRenameJournal {
    path: Option<PathBuf>,
    entries: Vec<BatchRenameOutcome>,
}

impl BatchRenameJournal {
    pub fn in_memory() -> Self {
        Self::default()
    }

    pub fn open(path: &Path) -> Result<Self, ProjectError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        match fs::symlink_metadata(path) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.is_file() {
                    return Err(ProjectError::InvalidProject);
                }
                let raw = fs::read(path)?;
                #[derive(Deserialize)]
                struct Header {
                    version: u32,
                }
                let header: Header =
                    serde_json::from_slice(&raw).map_err(|_| ProjectError::InvalidProject)?;
                if header.version > BATCH_RENAME_JOURNAL_VERSION {
                    return Err(ProjectError::NewerFormat);
                }
                let disk: RenameJournalDisk =
                    serde_json::from_slice(&raw).map_err(|_| ProjectError::InvalidProject)?;
                Ok(Self {
                    path: Some(path.to_path_buf()),
                    entries: disk.entries,
                })
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                let journal = Self {
                    path: Some(path.to_path_buf()),
                    entries: Vec::new(),
                };
                journal.persist()?;
                Ok(journal)
            }
            Err(err) => Err(err.into()),
        }
    }

    pub fn get(&self, operation_id: &str) -> Option<&BatchRenameOutcome> {
        self.entries
            .iter()
            .find(|entry| entry.operation_id == operation_id)
    }

    pub fn entries(&self) -> &[BatchRenameOutcome] {
        &self.entries
    }

    fn upsert(&mut self, outcome: BatchRenameOutcome) -> Result<(), ProjectError> {
        if let Some(existing) = self
            .entries
            .iter_mut()
            .find(|entry| entry.operation_id == outcome.operation_id)
        {
            *existing = outcome;
        } else {
            self.entries.push(outcome);
        }
        self.persist()
    }

    fn persist(&self) -> Result<(), ProjectError> {
        if let Some(path) = &self.path {
            let disk = RenameJournalDisk {
                version: BATCH_RENAME_JOURNAL_VERSION,
                entries: self.entries.clone(),
            };
            atomic_write_json(path, &disk)?;
        }
        Ok(())
    }
}

fn split_stem_ext(name: &str) -> (String, Option<String>) {
    match name.rfind('.') {
        Some(dot_idx) if dot_idx > 0 && dot_idx + 1 < name.len() => (
            name[..dot_idx].to_owned(),
            Some(name[dot_idx + 1..].to_owned()),
        ),
        _ => (name.to_owned(), None),
    }
}

/// 显式按需预演。每批只编译一次，不能把完整路径或任意长内容交给规则。
pub struct StemRule<'a> {
    pattern: Regex,
    replacement: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub enum RuleError {
    Limit,
    InvalidRegex,
    InvalidName,
}

impl<'a> StemRule<'a> {
    pub fn new(pattern: &str, replacement: &'a str) -> Result<Self, RuleError> {
        if pattern.is_empty() {
            return Err(RuleError::InvalidRegex);
        }
        if pattern.len() > 256 || replacement.len() > 256 {
            return Err(RuleError::Limit);
        }
        let pattern = regex::RegexBuilder::new(pattern)
            .size_limit(512 * 1024)
            .dfa_size_limit(512 * 1024)
            .nest_limit(32)
            .build()
            .map_err(|e| match e {
                regex::Error::CompiledTooBig(_) => RuleError::Limit,
                _ => RuleError::InvalidRegex,
            })?;
        Ok(Self {
            pattern,
            replacement,
        })
    }

    pub fn apply(&self, name: &str) -> Result<String, RuleError> {
        if name.len() > 255 {
            return Err(RuleError::Limit);
        }
        let (stem, _) = split_stem_ext(name);
        let mut output = String::new();
        let mut cursor = 0;
        for (i, captures) in self.pattern.captures_iter(&stem).enumerate() {
            if i >= 128 {
                return Err(RuleError::Limit);
            }
            let m = captures.get(0).ok_or(RuleError::InvalidRegex)?;
            output.push_str(&stem[cursor..m.start()]);
            captures.expand(self.replacement, &mut output);
            if output.len() > 255 {
                return Err(RuleError::Limit);
            }
            cursor = m.end();
        }
        output.push_str(&stem[cursor..]);
        if output.len() > 255 {
            return Err(RuleError::Limit);
        }
        if output.contains(['/', '\\', ':']) || output.chars().any(char::is_control) {
            return Err(RuleError::InvalidName);
        }
        Ok(output)
    }
}

fn join_stem_ext(stem: String, ext: Option<String>) -> String {
    match ext {
        Some(e) => format!("{stem}.{e}"),
        None => stem,
    }
}

fn apply_rule_chain(
    current_name: &str,
    index: usize,
    rules: &[RenameRule],
) -> Result<String, ProjectError> {
    let (mut stem, ext) = split_stem_ext(current_name);
    for rule in rules {
        match rule {
            RenameRule::Prefix(prefix) => {
                stem = format!("{prefix}{stem}");
            }
            RenameRule::Suffix(suffix) => {
                stem.push_str(suffix);
            }
            RenameRule::Replace {
                pattern,
                replacement,
                is_regex,
            } => {
                if pattern.is_empty() {
                    return Err(ProjectError::InvalidName);
                }
                if *is_regex {
                    let re = Regex::new(pattern).map_err(|_| ProjectError::InvalidName)?;
                    stem = re.replace_all(&stem, replacement.as_str()).into_owned();
                } else {
                    stem = stem.replace(pattern.as_str(), replacement.as_str());
                }
            }
            RenameRule::Sequence { start, step, pad } => {
                let offset = u32::try_from(index)
                    .unwrap_or(u32::MAX)
                    .saturating_mul(*step);
                let num = start.saturating_add(offset);
                let formatted = format!("{num:0width$}", width = *pad);
                stem.push_str(&formatted);
            }
            RenameRule::DateStamp(stamp) => {
                if !stem.is_empty()
                    && !stem.ends_with('_')
                    && !stem.ends_with('-')
                    && !stamp.starts_with('_')
                    && !stamp.starts_with('-')
                {
                    stem.push('_');
                }
                stem.push_str(stamp);
            }
            RenameRule::Variable { key, value } => {
                let placeholder = format!("{{{key}}}");
                stem = stem.replace(&placeholder, value);
            }
            RenameRule::CaseTransform(kind) => match kind {
                CaseKind::Lower => stem = stem.to_lowercase(),
                CaseKind::Upper => stem = stem.to_uppercase(),
            },
            RenameRule::TrimSpaces => {
                let parts: Vec<&str> = stem.split_whitespace().collect();
                stem = parts.join(" ");
            }
        }
    }
    Ok(join_stem_ext(stem, ext))
}

/// 按规则链生成批量改名预演、冲突清单、无冲突执行步骤（自动拆解循环）与逆序撤销计划。
pub fn plan_batch_rename(
    operation_id: &str,
    items: &[RenameInputItem],
    rules: &[RenameRule],
    existing_entries: &[String],
) -> Result<BatchRenamePlan, ProjectError> {
    if operation_id.trim().is_empty() {
        return Err(ProjectError::InvalidMetadata);
    }
    let mut pairs = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let target = apply_rule_chain(&item.current_name, idx, rules)?;
        pairs.push((item.record_id.clone(), item.current_name.clone(), target));
    }
    build_plan_from_pairs(operation_id, &pairs, existing_entries)
}

/// 按显式 `(record_id, from, to)` 映射生成批量改名计划（便于精确互换/循环改名）。
pub fn plan_explicit_renames(
    operation_id: &str,
    mappings: &[(String, String, String)],
    existing_entries: &[String],
) -> Result<BatchRenamePlan, ProjectError> {
    if operation_id.trim().is_empty() {
        return Err(ProjectError::InvalidMetadata);
    }
    build_plan_from_pairs(operation_id, mappings, existing_entries)
}

fn build_plan_from_pairs(
    operation_id: &str,
    pairs: &[(String, String, String)],
    existing_entries: &[String],
) -> Result<BatchRenamePlan, ProjectError> {
    let existing_set: HashSet<&str> = existing_entries.iter().map(String::as_str).collect();
    let existing_lower: HashMap<String, &str> = existing_entries
        .iter()
        .map(|s| (s.to_lowercase(), s.as_str()))
        .collect();

    let mut previews = Vec::with_capacity(pairs.len());
    let mut conflicts = Vec::new();
    let mut seen_sources = HashSet::new();
    let mut seen_records = HashSet::new();

    for (record_id, from, to) in pairs {
        previews.push(RenamePreviewItem {
            record_id: record_id.clone(),
            from: from.clone(),
            to: to.clone(),
            changed: from != to,
        });

        if !seen_records.insert(record_id.as_str()) || !seen_sources.insert(from.as_str()) {
            conflicts.push(RenameConflict {
                kind: RenameConflictKind::DuplicateSource,
                record_id: record_id.clone(),
                from: from.clone(),
                to: to.clone(),
                detail: format!("源文件或记录重复：{from}"),
            });
        }
        if !existing_set.is_empty() && !existing_set.contains(from.as_str()) {
            conflicts.push(RenameConflict {
                kind: RenameConflictKind::MissingSource,
                record_id: record_id.clone(),
                from: from.clone(),
                to: to.clone(),
                detail: format!("源目录不存在文件：{from}"),
            });
        }
        if validate_entry_name(to).is_err() {
            conflicts.push(RenameConflict {
                kind: RenameConflictKind::InvalidTargetName,
                record_id: record_id.clone(),
                from: from.clone(),
                to: to.clone(),
                detail: format!("目标文件名非法：{to}"),
            });
        }
    }

    // 检查批量内重名（按跨平台大小写折叠检测不同项碰撞）
    let mut target_owners: HashMap<String, usize> = HashMap::new();
    for (idx, (record_id, from, to)) in pairs.iter().enumerate() {
        let key = to.to_lowercase();
        if let Some(&prev_idx) = target_owners.get(&key) {
            let prev = &pairs[prev_idx];
            conflicts.push(RenameConflict {
                kind: RenameConflictKind::DuplicateTarget,
                record_id: record_id.clone(),
                from: from.clone(),
                to: to.clone(),
                detail: format!("目标重名冲突：{to} 与 {} 重复", prev.1),
            });
        } else {
            target_owners.insert(key, idx);
        }
    }

    // 检查与外部已有文件冲突（目标名已存在且不属于本次参与迁走的源文件集合）
    let moving_sources_lower: HashSet<String> = pairs
        .iter()
        .filter(|(_, from, to)| from != to)
        .map(|(_, from, _)| from.to_lowercase())
        .collect();
    for (record_id, from, to) in pairs {
        if from == to {
            continue;
        }
        let to_lower = to.to_lowercase();
        if let Some(&occupied) = existing_lower.get(&to_lower) {
            let is_self_case_only = from.eq_ignore_ascii_case(to);
            if !is_self_case_only && !moving_sources_lower.contains(&to_lower) {
                conflicts.push(RenameConflict {
                    kind: RenameConflictKind::ExternalTargetExists,
                    record_id: record_id.clone(),
                    from: from.clone(),
                    to: to.clone(),
                    detail: format!("目标与目录中外部已有文件冲突：{occupied}"),
                });
            }
        }
    }

    let digest_json = serde_json::to_vec(&previews).map_err(|_| ProjectError::StorageError)?;
    let digest = sha256_bytes(&digest_json);

    let steps = if conflicts.is_empty() {
        decompose_steps(operation_id, &previews, existing_entries)
    } else {
        Vec::new()
    };
    let undo_steps: Vec<ExecutionStep> = steps
        .iter()
        .rev()
        .map(|step| ExecutionStep {
            record_id: step.record_id.clone(),
            from: step.to.clone(),
            to: step.from.clone(),
            is_temp_hop: step.is_temp_hop,
        })
        .collect();

    Ok(BatchRenamePlan {
        operation_id: operation_id.to_owned(),
        digest,
        previews,
        conflicts,
        steps,
        undo_steps,
    })
}

/// 将无冲突改名图（链与循环、含仅大小写改名）分解为每步目标均为空槽的安全执行序列。
fn decompose_steps(
    operation_id: &str,
    previews: &[RenamePreviewItem],
    existing_entries: &[String],
) -> Vec<ExecutionStep> {
    let moves: Vec<&RenamePreviewItem> = previews.iter().filter(|item| item.changed).collect();
    if moves.is_empty() {
        return Vec::new();
    }

    let mut reserved_lower: HashSet<String> = existing_entries
        .iter()
        .map(|name| name.to_lowercase())
        .collect();
    for m in &moves {
        reserved_lower.insert(m.from.to_lowercase());
        reserved_lower.insert(m.to.to_lowercase());
    }

    let op_tag: String = operation_id
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(12)
        .collect();
    let op_tag = if op_tag.is_empty() {
        "op".to_owned()
    } else {
        op_tag
    };

    let mut temp_seq = 0usize;
    let mut alloc_temp = || loop {
        let candidate = format!(".fw-rename-{op_tag}-{temp_seq}.tmp");
        temp_seq += 1;
        if reserved_lower.insert(candidate.to_lowercase()) {
            return candidate;
        }
    };

    // 用大小写折叠键建图，确保在大小写不敏感文件系统（如 macOS APFS / Windows NTFS）上循环与仅大小写变更也走中转。
    let mut by_from: HashMap<String, usize> = HashMap::new();
    for (idx, item) in moves.iter().enumerate() {
        by_from.insert(item.from.to_lowercase(), idx);
    }

    let mut visited = vec![false; moves.len()];
    let mut steps = Vec::with_capacity(moves.len() + 2);

    // 1. 先处理所有链（终点不在任何未处理源中）：逆序执行，每步目标皆空闲。
    let mut in_degree: HashMap<usize, usize> = HashMap::new();
    for item in &moves {
        if let Some(&next_idx) = by_from.get(&item.to.to_lowercase()) {
            *in_degree.entry(next_idx).or_insert(0) += 1;
        }
    }

    for start in 0..moves.len() {
        if visited[start] || in_degree.get(&start).copied().unwrap_or(0) > 0 {
            continue;
        }
        let mut chain = Vec::new();
        let mut cur = Some(start);
        while let Some(idx) = cur {
            if visited[idx] {
                break;
            }
            visited[idx] = true;
            chain.push(idx);
            let next_key = moves[idx].to.to_lowercase();
            cur = by_from.get(&next_key).copied();
        }
        for idx in chain.into_iter().rev() {
            let item = moves[idx];
            steps.push(ExecutionStep {
                record_id: item.record_id.clone(),
                from: item.from.clone(),
                to: item.to.clone(),
                is_temp_hop: false,
            });
        }
    }

    // 2. 剩余未访问节点必为纯循环（含 1-循环如 foo.txt -> Foo.txt、2-循环 a <-> b、k-循环）。
    for start in 0..moves.len() {
        if visited[start] {
            continue;
        }
        let mut cycle = Vec::new();
        let mut cur = start;
        while !visited[cur] {
            visited[cur] = true;
            cycle.push(cur);
            let next_key = moves[cur].to.to_lowercase();
            if let Some(&next_idx) = by_from.get(&next_key) {
                cur = next_idx;
            } else {
                break;
            }
        }
        if cycle.is_empty() {
            continue;
        }
        let head = moves[cycle[0]];
        let temp_name = alloc_temp();
        // 第一步：将循环首节点挪到唯一临时名，释放首槽位。
        steps.push(ExecutionStep {
            record_id: head.record_id.clone(),
            from: head.from.clone(),
            to: temp_name.clone(),
            is_temp_hop: true,
        });
        // 中间步骤：逆序推进其余节点填入刚释放的槽位。
        for &idx in cycle[1..].iter().rev() {
            let item = moves[idx];
            steps.push(ExecutionStep {
                record_id: item.record_id.clone(),
                from: item.from.clone(),
                to: item.to.clone(),
                is_temp_hop: false,
            });
        }
        // 最后一步：将临时文件落入首节点的目标名。
        steps.push(ExecutionStep {
            record_id: head.record_id.clone(),
            from: temp_name,
            to: head.to.clone(),
            is_temp_hop: true,
        });
    }

    steps
}

/// 在目标目录执行批量改名计划：
/// - 相同 `operation_id` 已完成且摘要一致时幂等直接返回；
/// - 任一步骤因外部新增同名文件失败时绝不覆盖，记录已完成步骤与失败详情并返回 `PartialFailed`。
pub fn execute_batch_rename(
    dir: &Path,
    plan: &BatchRenamePlan,
    journal: &mut BatchRenameJournal,
) -> Result<BatchRenameOutcome, ProjectError> {
    ensure_real_dir(dir)?;
    if !plan.can_execute() {
        return Err(ProjectError::OpConflict);
    }

    if let Some(existing) = journal.get(&plan.operation_id) {
        if existing.digest != plan.digest {
            return Err(ProjectError::OpConflict);
        }
        if existing.status == BatchRenameStatus::Completed {
            return Ok(existing.clone());
        }
    }

    let mut completed_steps = Vec::with_capacity(plan.steps.len());
    for (idx, step) in plan.steps.iter().enumerate() {
        let src = dir.join(&step.from);
        let dst = dir.join(&step.to);
        if let Err(err) = rename_file_exclusive(&src, &dst) {
            let outcome = BatchRenameOutcome {
                operation_id: plan.operation_id.clone(),
                digest: plan.digest.clone(),
                status: BatchRenameStatus::PartialFailed,
                completed_steps,
                failed_step: Some(StepFailure {
                    step_index: idx,
                    from: step.from.clone(),
                    to: step.to.clone(),
                    error: format!("{err:?}"),
                }),
                updated_at_ms: now_ms(),
            };
            journal.upsert(outcome.clone())?;
            return Ok(outcome);
        }
        completed_steps.push(step.clone());
    }

    let outcome = BatchRenameOutcome {
        operation_id: plan.operation_id.clone(),
        digest: plan.digest.clone(),
        status: BatchRenameStatus::Completed,
        completed_steps,
        failed_step: None,
        updated_at_ms: now_ms(),
    };
    journal.upsert(outcome.clone())?;
    Ok(outcome)
}

/// 严格按已完成步骤的逆序撤销批量改名。若回退目标已被外部新文件占用，保留双方并返回 `OpConflict`。
pub fn undo_batch_rename(
    dir: &Path,
    operation_id: &str,
    journal: &mut BatchRenameJournal,
) -> Result<BatchRenameOutcome, ProjectError> {
    ensure_real_dir(dir)?;
    let existing = journal
        .get(operation_id)
        .cloned()
        .ok_or(ProjectError::NoRecovery)?;
    if existing.status == BatchRenameStatus::RolledBack {
        return Ok(existing);
    }
    if existing.status != BatchRenameStatus::Completed
        && existing.status != BatchRenameStatus::PartialFailed
    {
        return Err(ProjectError::OpConflict);
    }

    let reverse_steps: Vec<ExecutionStep> = existing
        .completed_steps
        .iter()
        .rev()
        .map(|s| ExecutionStep {
            record_id: s.record_id.clone(),
            from: s.to.clone(),
            to: s.from.clone(),
            is_temp_hop: s.is_temp_hop,
        })
        .collect();

    let mut undone_steps = Vec::with_capacity(reverse_steps.len());
    for (idx, step) in reverse_steps.iter().enumerate() {
        let src = dir.join(&step.from);
        let dst = dir.join(&step.to);
        if let Err(err) = rename_file_exclusive(&src, &dst) {
            let conflict_outcome = BatchRenameOutcome {
                operation_id: existing.operation_id.clone(),
                digest: existing.digest.clone(),
                status: BatchRenameStatus::UndoConflict,
                completed_steps: undone_steps,
                failed_step: Some(StepFailure {
                    step_index: idx,
                    from: step.from.clone(),
                    to: step.to.clone(),
                    error: format!("{err:?}"),
                }),
                updated_at_ms: now_ms(),
            };
            let _ = journal.upsert(conflict_outcome);
            return Err(ProjectError::OpConflict);
        }
        undone_steps.push(step.clone());
    }

    let rolled_back = BatchRenameOutcome {
        operation_id: existing.operation_id,
        digest: existing.digest,
        status: BatchRenameStatus::RolledBack,
        completed_steps: undone_steps,
        failed_step: None,
        updated_at_ms: now_ms(),
    };
    journal.upsert(rolled_back.clone())?;
    Ok(rolled_back)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guarded_stem_rules_limit_compilation_matches_and_expansions() {
        let rule = StemRule::new("^IMG_0*([1-9]+)$", "现场-$1").unwrap();
        assert_eq!(rule.apply("IMG_00012.JPG").unwrap(), "现场-12");
        assert_eq!(rule.apply("IMG_123.txt.jpg").unwrap(), "IMG_123.txt");
        assert!(matches!(
            StemRule::new("(", ""),
            Err(RuleError::InvalidRegex)
        ));
        assert!(matches!(
            StemRule::new("a{999999}", ""),
            Err(RuleError::Limit)
        ));
        assert!(StemRule::new("a", &"字".repeat(86)).is_err());
        assert!(StemRule::new("a", "")
            .unwrap()
            .apply(&"a".repeat(129))
            .is_err());
        assert!(StemRule::new("(a+)", "$1$1")
            .unwrap()
            .apply(&"a".repeat(128))
            .is_err());
        assert!(StemRule::new("a", "/tmp/").unwrap().apply("a.txt").is_err());
    }

    #[test]
    fn evaluates_full_rule_chain_and_detects_conflicts() {
        let items = [
            RenameInputItem {
                record_id: "r1".into(),
                current_name: "  Draft   Alpha .pdf".into(),
            },
            RenameInputItem {
                record_id: "r2".into(),
                current_name: "  Draft   Beta .pdf".into(),
            },
        ];
        let rules = [
            RenameRule::TrimSpaces,
            RenameRule::Replace {
                pattern: r"\s+".into(),
                replacement: "_".into(),
                is_regex: true,
            },
            RenameRule::Prefix("{proj}_".into()),
            RenameRule::Variable {
                key: "proj".into(),
                value: "FW".into(),
            },
            RenameRule::CaseTransform(CaseKind::Lower),
            RenameRule::DateStamp("20260417".into()),
            RenameRule::Suffix("_".into()),
            RenameRule::Sequence {
                start: 1,
                step: 1,
                pad: 3,
            },
        ];
        let existing = [
            "  Draft   Alpha .pdf".to_owned(),
            "  Draft   Beta .pdf".to_owned(),
        ];
        let plan = plan_batch_rename("op-rules-1", &items, &rules, &existing).unwrap();
        assert!(plan.can_execute());
        assert_eq!(plan.previews[0].to, "fw_draft_alpha_20260417_001.pdf");
        assert_eq!(plan.previews[1].to, "fw_draft_beta_20260417_002.pdf");

        // 重名冲突 + 非法名称冲突 + 外部已存在冲突均能检出
        let bad_plan = plan_explicit_renames(
            "op-bad",
            &[
                ("r1".into(), "a.txt".into(), "same.txt".into()),
                ("r2".into(), "b.txt".into(), "same.txt".into()),
                ("r3".into(), "c.txt".into(), "bad/name.txt".into()),
                ("r4".into(), "d.txt".into(), "external.txt".into()),
            ],
            &[
                "a.txt".into(),
                "b.txt".into(),
                "c.txt".into(),
                "d.txt".into(),
                "external.txt".into(),
            ],
        )
        .unwrap();
        assert!(!bad_plan.can_execute());
        assert!(bad_plan
            .conflicts
            .iter()
            .any(|c| c.kind == RenameConflictKind::DuplicateTarget));
        assert!(bad_plan
            .conflicts
            .iter()
            .any(|c| c.kind == RenameConflictKind::InvalidTargetName));
        assert!(bad_plan
            .conflicts
            .iter()
            .any(|c| c.kind == RenameConflictKind::ExternalTargetExists));
    }

    #[test]
    fn decomposes_cycle_renames_executes_idempotently_and_undoes_in_reverse() {
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().join("work");
        let journal_path = dir.path().join("rename-journal.json");
        fs::create_dir_all(&work).unwrap();
        fs::write(work.join("a.txt"), b"content-A").unwrap();
        fs::write(work.join("b.txt"), b"content-B").unwrap();

        let existing = ["a.txt".to_owned(), "b.txt".to_owned()];
        let plan = plan_explicit_renames(
            "op-cycle-swap",
            &[
                ("rA".into(), "a.txt".into(), "b.txt".into()),
                ("rB".into(), "b.txt".into(), "a.txt".into()),
            ],
            &existing,
        )
        .unwrap();
        assert!(plan.can_execute());
        // 2-循环必须自动拆分为 3 步（含安全临时中转）
        assert_eq!(plan.steps.len(), 3);
        assert!(plan.steps[0].is_temp_hop);
        assert!(plan.steps[2].is_temp_hop);

        let mut journal = BatchRenameJournal::open(&journal_path).unwrap();
        let outcome = execute_batch_rename(&work, &plan, &mut journal).unwrap();
        assert_eq!(outcome.status, BatchRenameStatus::Completed);
        assert_eq!(fs::read(work.join("b.txt")).unwrap(), b"content-A");
        assert_eq!(fs::read(work.join("a.txt")).unwrap(), b"content-B");

        // 重启后同 operation_id 不重复执行（否则会再次互换回原样！）
        let mut reopened = BatchRenameJournal::open(&journal_path).unwrap();
        let replay = execute_batch_rename(&work, &plan, &mut reopened).unwrap();
        assert_eq!(replay.status, BatchRenameStatus::Completed);
        assert_eq!(fs::read(work.join("b.txt")).unwrap(), b"content-A");
        assert_eq!(fs::read(work.join("a.txt")).unwrap(), b"content-B");

        // 逆序撤销完整还原两份文件内容
        let undone = undo_batch_rename(&work, "op-cycle-swap", &mut reopened).unwrap();
        assert_eq!(undone.status, BatchRenameStatus::RolledBack);
        assert_eq!(fs::read(work.join("a.txt")).unwrap(), b"content-A");
        assert_eq!(fs::read(work.join("b.txt")).unwrap(), b"content-B");
    }

    #[test]
    fn reports_partial_failure_without_overwriting_external_target_and_can_undo() {
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().join("work");
        fs::create_dir_all(&work).unwrap();
        fs::write(work.join("f1.txt"), b"one").unwrap();
        fs::write(work.join("f2.txt"), b"two").unwrap();

        let existing = ["f1.txt".to_owned(), "f2.txt".to_owned()];
        let plan = plan_explicit_renames(
            "op-partial",
            &[
                ("r1".into(), "f1.txt".into(), "g1.txt".into()),
                ("r2".into(), "f2.txt".into(), "g2.txt".into()),
            ],
            &existing,
        )
        .unwrap();
        assert!(plan.can_execute());

        // 预演之后、执行之前外部突然创建了 g2.txt
        fs::write(work.join("g2.txt"), b"external-newcomer").unwrap();

        let mut journal = BatchRenameJournal::in_memory();
        let outcome = execute_batch_rename(&work, &plan, &mut journal).unwrap();
        assert_eq!(outcome.status, BatchRenameStatus::PartialFailed);
        assert_eq!(outcome.completed_steps.len(), 1);
        let failed = outcome.failed_step.as_ref().unwrap();
        assert_eq!(failed.from, "f2.txt");
        assert_eq!(failed.to, "g2.txt");
        // 外部新增目标绝不被覆盖，f2.txt 也完整保留
        assert_eq!(fs::read(work.join("g2.txt")).unwrap(), b"external-newcomer");
        assert_eq!(fs::read(work.join("f2.txt")).unwrap(), b"two");
        assert_eq!(fs::read(work.join("g1.txt")).unwrap(), b"one");

        // 可对已完成的部分步骤执行逆序撤销，还原 f1.txt 且不影响外部 g2.txt
        let undone = undo_batch_rename(&work, "op-partial", &mut journal).unwrap();
        assert_eq!(undone.status, BatchRenameStatus::RolledBack);
        assert_eq!(fs::read(work.join("f1.txt")).unwrap(), b"one");
        assert_eq!(fs::read(work.join("f2.txt")).unwrap(), b"two");
        assert_eq!(fs::read(work.join("g2.txt")).unwrap(), b"external-newcomer");
    }

    #[test]
    fn handles_three_way_cycle_and_blocks_overwrite_on_undo_conflict() {
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().join("work");
        fs::create_dir_all(&work).unwrap();
        fs::write(work.join("x.txt"), b"X").unwrap();
        fs::write(work.join("y.txt"), b"Y").unwrap();
        fs::write(work.join("z.txt"), b"Z").unwrap();

        let existing = ["x.txt".to_owned(), "y.txt".to_owned(), "z.txt".to_owned()];
        let plan = plan_explicit_renames(
            "op-3cycle",
            &[
                ("rx".into(), "x.txt".into(), "y.txt".into()),
                ("ry".into(), "y.txt".into(), "z.txt".into()),
                ("rz".into(), "z.txt".into(), "x.txt".into()),
            ],
            &existing,
        )
        .unwrap();
        assert!(plan.can_execute());
        assert_eq!(plan.steps.len(), 4);

        let mut journal = BatchRenameJournal::in_memory();
        let outcome = execute_batch_rename(&work, &plan, &mut journal).unwrap();
        assert_eq!(outcome.status, BatchRenameStatus::Completed);
        assert_eq!(fs::read(work.join("y.txt")).unwrap(), b"X");
        assert_eq!(fs::read(work.join("z.txt")).unwrap(), b"Y");
        assert_eq!(fs::read(work.join("x.txt")).unwrap(), b"Z");

        let undone = undo_batch_rename(&work, "op-3cycle", &mut journal).unwrap();
        assert_eq!(undone.status, BatchRenameStatus::RolledBack);
        assert_eq!(fs::read(work.join("x.txt")).unwrap(), b"X");
        assert_eq!(fs::read(work.join("y.txt")).unwrap(), b"Y");
        assert_eq!(fs::read(work.join("z.txt")).unwrap(), b"Z");

        // 单链改名后若原名被外部新文件占用，撤销必须冲突并保留双方
        let chain_plan = plan_explicit_renames(
            "op-chain-conflict",
            &[("rx".into(), "x.txt".into(), "x_new.txt".into())],
            &existing,
        )
        .unwrap();
        execute_batch_rename(&work, &chain_plan, &mut journal).unwrap();
        fs::write(work.join("x.txt"), b"external-occupier").unwrap();
        assert_eq!(
            undo_batch_rename(&work, "op-chain-conflict", &mut journal).unwrap_err(),
            ProjectError::OpConflict
        );
        assert_eq!(fs::read(work.join("x.txt")).unwrap(), b"external-occupier");
        assert_eq!(fs::read(work.join("x_new.txt")).unwrap(), b"X");
    }
}
