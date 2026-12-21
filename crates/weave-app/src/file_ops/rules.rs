//! C12 本地整理规则引擎（Q69）。
//!
//! 自动规则默认关闭（`auto_enabled = false`）。
//! 按规则优先级降序评估条件；凡涉及原件写操作（复制/移动/改名模板）的计划条目强制标记
//! `requires_original_confirmation = true`，未获二次确认拒绝执行；执行期失败项逐条保留不吞错。

use crate::project::ProjectError;
use serde::{Deserialize, Serialize};

pub const RULE_ENGINE_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleEngineConfig {
    pub version: u32,
    pub auto_enabled: bool,
}

impl Default for RuleEngineConfig {
    fn default() -> Self {
        Self {
            version: RULE_ENGINE_VERSION,
            auto_enabled: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum RuleCondition {
    Ext(String),
    NameContains(String),
    MinSize(u64),
    MaxSize(u64),
    HasTag(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum RuleAction {
    AddTag(String),
    AddToCanvas(String),
    CopyToFolder(Vec<String>),
    MoveToFolder(Vec<String>),
    RenameTemplate(String),
}

impl RuleAction {
    /// 是否属于直接触碰或派生原件的高风险磁盘操作，需要用户显式二次确认。
    pub fn mutates_original(&self) -> bool {
        matches!(
            self,
            Self::CopyToFolder(_) | Self::MoveToFolder(_) | Self::RenameTemplate(_)
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalRule {
    pub id: String,
    pub name: String,
    /// 优先级数值越大越先评估；同优先级按 `id` 字典序稳定排列。
    pub priority: i32,
    pub match_all: bool,
    pub conditions: Vec<RuleCondition>,
    pub actions: Vec<RuleAction>,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleTargetItem {
    pub record_id: String,
    pub name: String,
    pub size: u64,
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RulePlanEntry {
    pub record_id: String,
    pub item_name: String,
    pub rule_id: String,
    pub rule_name: String,
    pub priority: i32,
    pub actions: Vec<RuleAction>,
    pub requires_original_confirmation: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RulePlan {
    pub auto_enabled: bool,
    pub entries: Vec<RulePlanEntry>,
    pub requires_original_confirmation: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleActionOutcome {
    pub record_id: String,
    pub rule_id: String,
    pub action: RuleAction,
    pub succeeded: bool,
    pub error: Option<ProjectError>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleExecutionReport {
    pub succeeded_count: usize,
    pub failed_count: usize,
    pub outcomes: Vec<RuleActionOutcome>,
}

impl RuleExecutionReport {
    pub fn has_failures(&self) -> bool {
        self.failed_count > 0
    }
}

fn file_extension_lower(name: &str) -> Option<String> {
    let dot_idx = name.rfind('.')?;
    if dot_idx == 0 || dot_idx + 1 >= name.len() {
        return None;
    }
    Some(name[dot_idx + 1..].to_lowercase())
}

fn matches_condition(item: &RuleTargetItem, cond: &RuleCondition) -> bool {
    match cond {
        RuleCondition::Ext(expected) => {
            let normalized = expected.trim().trim_start_matches('.').to_lowercase();
            !normalized.is_empty()
                && file_extension_lower(&item.name).is_some_and(|ext| ext == normalized)
        }
        RuleCondition::NameContains(needle) => {
            !needle.is_empty() && item.name.to_lowercase().contains(&needle.to_lowercase())
        }
        RuleCondition::MinSize(min) => item.size >= *min,
        RuleCondition::MaxSize(max) => item.size <= *max,
        RuleCondition::HasTag(tag) => item.tags.iter().any(|existing| existing == tag),
    }
}

fn matches_rule(item: &RuleTargetItem, rule: &LocalRule) -> bool {
    if !rule.enabled || rule.conditions.is_empty() || rule.actions.is_empty() {
        return false;
    }
    if rule.match_all {
        rule.conditions
            .iter()
            .all(|cond| matches_condition(item, cond))
    } else {
        rule.conditions
            .iter()
            .any(|cond| matches_condition(item, cond))
    }
}

/// 按规则优先级降序（同优先级按 `id` 升序）评估候选对象并产出预演计划。
pub fn plan_rules(
    config: &RuleEngineConfig,
    rules: &[LocalRule],
    items: &[RuleTargetItem],
) -> RulePlan {
    let mut active_rules: Vec<&LocalRule> = rules
        .iter()
        .filter(|rule| rule.enabled && !rule.conditions.is_empty() && !rule.actions.is_empty())
        .collect();
    active_rules.sort_by(|a, b| b.priority.cmp(&a.priority).then_with(|| a.id.cmp(&b.id)));

    let mut entries = Vec::new();
    for item in items {
        for rule in &active_rules {
            if matches_rule(item, rule) {
                let requires_confirm = rule.actions.iter().any(RuleAction::mutates_original);
                entries.push(RulePlanEntry {
                    record_id: item.record_id.clone(),
                    item_name: item.name.clone(),
                    rule_id: rule.id.clone(),
                    rule_name: rule.name.clone(),
                    priority: rule.priority,
                    actions: rule.actions.clone(),
                    requires_original_confirmation: requires_confirm,
                });
            }
        }
    }

    let requires_original_confirmation = entries
        .iter()
        .any(|entry| entry.requires_original_confirmation);

    RulePlan {
        auto_enabled: config.auto_enabled,
        entries,
        requires_original_confirmation,
    }
}

/// 执行规则预演计划：
/// - 若为自动触发且 `plan.auto_enabled == false`，直接返回 `ReadOnly` 拒绝执行；
/// - 若包含任何原件操作（复制/移动/改名模板）且 `original_confirmed == false`，直接返回 `ConfirmMetadata` 拒绝执行；
/// - 执行过程中单个动作失败不会被吞掉，全部记录在 `RuleExecutionReport` 中供界面展示与人工处理。
pub fn execute_rule_plan<F>(
    plan: &RulePlan,
    is_auto_trigger: bool,
    original_confirmed: bool,
    mut executor: F,
) -> Result<RuleExecutionReport, ProjectError>
where
    F: FnMut(&RulePlanEntry, &RuleAction) -> Result<(), ProjectError>,
{
    if is_auto_trigger && !plan.auto_enabled {
        return Err(ProjectError::ReadOnly);
    }
    if plan.requires_original_confirmation && !original_confirmed {
        return Err(ProjectError::ConfirmMetadata);
    }

    let mut outcomes = Vec::new();
    let mut succeeded_count = 0usize;
    let mut failed_count = 0usize;

    for entry in &plan.entries {
        for action in &entry.actions {
            match executor(entry, action) {
                Ok(()) => {
                    succeeded_count += 1;
                    outcomes.push(RuleActionOutcome {
                        record_id: entry.record_id.clone(),
                        rule_id: entry.rule_id.clone(),
                        action: action.clone(),
                        succeeded: true,
                        error: None,
                    });
                }
                Err(err) => {
                    failed_count += 1;
                    outcomes.push(RuleActionOutcome {
                        record_id: entry.record_id.clone(),
                        rule_id: entry.rule_id.clone(),
                        action: action.clone(),
                        succeeded: false,
                        error: Some(err),
                    });
                }
            }
        }
    }

    Ok(RuleExecutionReport {
        succeeded_count,
        failed_count,
        outcomes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_auto_disabled_and_sorts_by_priority() {
        let cfg = RuleEngineConfig::default();
        assert_eq!(cfg.version, 1);
        assert!(!cfg.auto_enabled);

        let rules = [
            LocalRule {
                id: "low".into(),
                name: "低优先级标注".into(),
                priority: 10,
                match_all: false,
                conditions: vec![RuleCondition::Ext("pdf".into())],
                actions: vec![RuleAction::AddTag("PDF".into())],
                enabled: true,
            },
            LocalRule {
                id: "high".into(),
                name: "高优先级归档".into(),
                priority: 100,
                match_all: true,
                conditions: vec![
                    RuleCondition::Ext(".PDF".into()),
                    RuleCondition::NameContains("合同".into()),
                    RuleCondition::MinSize(100),
                    RuleCondition::MaxSize(10_000),
                    RuleCondition::HasTag("已审核".into()),
                ],
                actions: vec![RuleAction::AddToCanvas("合同画布".into())],
                enabled: true,
            },
            LocalRule {
                id: "disabled".into(),
                name: "已停用规则".into(),
                priority: 999,
                match_all: false,
                conditions: vec![RuleCondition::Ext("pdf".into())],
                actions: vec![RuleAction::MoveToFolder(vec!["归档".into()])],
                enabled: false,
            },
        ];
        let items = [RuleTargetItem {
            record_id: "r1".into(),
            name: "2026_施工合同.PDF".into(),
            size: 2048,
            tags: vec!["已审核".into()],
        }];

        let plan = plan_rules(&cfg, &rules, &items);
        assert!(!plan.auto_enabled);
        assert!(!plan.requires_original_confirmation);
        assert_eq!(plan.entries.len(), 2);
        assert_eq!(plan.entries[0].rule_id, "high");
        assert_eq!(plan.entries[1].rule_id, "low");

        // 自动触发在默认关闭状态下拒绝执行
        assert_eq!(
            execute_rule_plan(&plan, true, false, |_, _| Ok(())).unwrap_err(),
            ProjectError::ReadOnly
        );
    }

    #[test]
    fn enforces_original_confirmation_and_preserves_failures_without_swallowing() {
        let cfg = RuleEngineConfig::default();
        let rules = [
            LocalRule {
                id: "move-rule".into(),
                name: "移动定稿".into(),
                priority: 50,
                match_all: true,
                conditions: vec![RuleCondition::Ext("dwg".into())],
                actions: vec![
                    RuleAction::AddTag("图纸".into()),
                    RuleAction::MoveToFolder(vec!["定稿".into()]),
                    RuleAction::RenameTemplate("FINAL_{name}".into()),
                ],
                enabled: true,
            },
            LocalRule {
                id: "copy-rule".into(),
                name: "备份大文件".into(),
                priority: 40,
                match_all: false,
                conditions: vec![RuleCondition::MinSize(5000)],
                actions: vec![RuleAction::CopyToFolder(vec!["副本".into()])],
                enabled: true,
            },
        ];
        let items = [RuleTargetItem {
            record_id: "r-dwg".into(),
            name: "总平图.dwg".into(),
            size: 8000,
            tags: Vec::new(),
        }];

        let plan = plan_rules(&cfg, &rules, &items);
        assert!(plan.requires_original_confirmation);
        assert!(plan
            .entries
            .iter()
            .all(|e| e.requires_original_confirmation));

        // 未二次确认时必须拒绝执行，且不调用任何执行器回调
        let mut called = 0usize;
        let err = execute_rule_plan(&plan, false, false, |_, _| {
            called += 1;
            Ok(())
        })
        .unwrap_err();
        assert_eq!(err, ProjectError::ConfirmMetadata);
        assert_eq!(called, 0);

        // 二次确认后执行：失败项保留在报告中，绝不吞错
        let report = execute_rule_plan(&plan, false, true, |_, action| match action {
            RuleAction::MoveToFolder(_) => Err(ProjectError::AlreadyExists),
            _ => Ok(()),
        })
        .unwrap();
        assert!(report.has_failures());
        assert_eq!(report.succeeded_count, 3);
        assert_eq!(report.failed_count, 1);
        let failure = report.outcomes.iter().find(|o| !o.succeeded).unwrap();
        assert_eq!(failure.error, Some(ProjectError::AlreadyExists));
        assert_eq!(failure.rule_id, "move-rule");
    }
}
