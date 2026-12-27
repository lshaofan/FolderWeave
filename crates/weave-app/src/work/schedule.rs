//! F02 排期、依赖环检测与项目进度计算（Q82、Q83、Q84）。
//!
//! 进度默认采用手动模式（`ProgressMode::Manual`）；四种自动计算模式均返回清晰的计算依据 `basis`，
//! 且绝不自动修改项目的 `LifecycleStatus`（即使进度达到 100% 也不擅自改为 `Completed`）。

use crate::project::ProjectError;
use crate::work::date_util::parse_iso_date_days;
use crate::work::tasks::WorkItem;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const PROGRESS_SUMMARY_VERSION: u32 = 1;

/// 项目统一生命周期状态（Q82），独立于业务阶段与进度百分比维护。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LifecycleStatus {
    #[default]
    NotStarted,
    InProgress,
    Paused,
    Completed,
    Cancelled,
    Archived,
}

/// 项目进度计算模式（Q83）：默认手动。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProgressMode {
    #[default]
    Manual,
    ByTaskCount,
    ByWeight,
    ByStage,
    BySubprojects,
}

/// 项目进度汇总（严格对齐 `tests/templates-work-v1.json#progressSummary`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressSummary {
    pub version: u32,
    pub mode: ProgressMode,
    pub percent: u8,
    pub lifecycle_status: LifecycleStatus,
    pub basis: String,
}

/// 按阶段计算进度时的阶段输入。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageProgress {
    pub name: String,
    pub completed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<u8>,
}

/// 按子项目汇总进度时的子项目输入。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubprojectProgress {
    pub id: String,
    pub name: String,
    pub percent: u8,
    #[serde(default)]
    pub weight: u32,
}

/// 依赖排期冲突记录：前置任务结束日期晚于后继任务开始日期，后者未填时使用截止日。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleConflict {
    pub predecessor_id: String,
    pub successor_id: String,
    pub predecessor_due_date: String,
    pub successor_start_date: String,
    /// 前置结束日超出后继开始日的天数（严格大于 0）。
    pub delay_days: u32,
}

/// 编辑器和独立项目共用同一个依赖图，只借用排期需要的字段。
pub struct ScheduleEntry<'a> {
    pub id: &'a str,
    pub dependencies: &'a [String],
    pub start_date: Option<&'a str>,
    pub due_date: Option<&'a str>,
}
fn entries(items: &[WorkItem]) -> Vec<ScheduleEntry<'_>> {
    items
        .iter()
        .map(|i| ScheduleEntry {
            id: &i.id,
            dependencies: &i.dependencies,
            start_date: i.start_date.as_deref(),
            due_date: i.due_date.as_deref(),
        })
        .collect()
}

/// 校验任务依赖图中是否存在自环或任意间接环（DFS 三色判环）。
/// 发现任意环时返回 `Err(ProjectError::ProjectCycle)`。
pub fn validate_dependencies(items: &[WorkItem]) -> Result<(), ProjectError> {
    validate_schedule_entries(&entries(items))
}

pub fn validate_schedule_entries(items: &[ScheduleEntry<'_>]) -> Result<(), ProjectError> {
    let mut index_by_id: HashMap<&str, usize> = HashMap::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        index_by_id.insert(item.id, idx);
    }

    // 0 = 未访问（白），1 = 访问中（灰），2 = 已完成（黑）
    let mut color = vec![0u8; items.len()];

    for start in 0..items.len() {
        if color[start] != 0 {
            continue;
        }
        // 显式栈迭代 DFS，避免超深依赖链触发栈溢出
        let mut stack: Vec<(usize, usize)> = vec![(start, 0)];
        color[start] = 1;

        while let Some((node, edge_idx)) = stack.last_mut() {
            let deps = items[*node].dependencies;
            if *edge_idx < deps.len() {
                let dep_id = deps[*edge_idx].as_str();
                *edge_idx += 1;
                if dep_id == items[*node].id {
                    return Err(ProjectError::ProjectCycle);
                }
                if let Some(&next) = index_by_id.get(dep_id) {
                    match color[next] {
                        1 => return Err(ProjectError::ProjectCycle),
                        0 => {
                            color[next] = 1;
                            stack.push((next, 0));
                        }
                        _ => {}
                    }
                }
            } else {
                color[*node] = 2;
                stack.pop();
            }
        }
    }
    Ok(())
}

/// 后继未设开始日时以截止日作为最晚可开始日。冲突返回实际比较的两端日期。
pub fn detect_schedule_conflicts(items: &[WorkItem]) -> Vec<ScheduleConflict> {
    entry_conflicts(&entries(items))
}

pub fn entry_conflicts(items: &[ScheduleEntry<'_>]) -> Vec<ScheduleConflict> {
    let by_id: HashMap<_, _> = items.iter().map(|i| (i.id, i)).collect();
    let mut conflicts = Vec::new();

    for successor in items {
        let Some(succ_start_str) = successor.start_date.or(successor.due_date) else {
            continue;
        };
        let Ok(succ_start_days) = parse_iso_date_days(succ_start_str) else {
            continue;
        };
        for pred_id in successor.dependencies {
            let Some(pred) = by_id.get(pred_id.as_str()) else {
                continue;
            };
            let Some(pred_due_str) = pred.due_date else {
                continue;
            };
            let Ok(pred_due_days) = parse_iso_date_days(pred_due_str) else {
                continue;
            };
            if pred_due_days > succ_start_days {
                conflicts.push(ScheduleConflict {
                    predecessor_id: pred.id.to_owned(),
                    successor_id: successor.id.to_owned(),
                    predecessor_due_date: pred_due_str.to_owned(),
                    successor_start_date: succ_start_str.to_owned(),
                    delay_days: (pred_due_days - succ_start_days) as u32,
                });
            }
        }
    }
    conflicts
}

/// 在卡片/列表/看板/时间轴/甘特视图中调整任务起止日期，并实时返回当前全部排期冲突。
pub fn reschedule_item(
    items: &mut [WorkItem],
    item_id: &str,
    start_date: Option<String>,
    due_date: Option<String>,
) -> Result<Vec<ScheduleConflict>, ProjectError> {
    let start_days = match &start_date {
        Some(s) => Some(parse_iso_date_days(s)?),
        None => None,
    };
    let due_days = match &due_date {
        Some(d) => Some(parse_iso_date_days(d)?),
        None => None,
    };
    if let (Some(s), Some(d)) = (start_days, due_days) {
        if s > d {
            return Err(ProjectError::InvalidMetadata);
        }
    }
    let target = items
        .iter_mut()
        .find(|i| i.id == item_id)
        .ok_or(ProjectError::InvalidMetadata)?;
    target.start_date = start_date;
    target.due_date = due_date;

    validate_dependencies(items)?;
    Ok(detect_schedule_conflicts(items))
}

/// 提取项目里程碑工作项（按截止日升序排序）。
pub fn list_milestones(items: &[WorkItem]) -> Vec<&WorkItem> {
    let mut milestones: Vec<&WorkItem> = items.iter().filter(|i| i.is_milestone).collect();
    milestones.sort_by(|a, b| a.due_date.cmp(&b.due_date).then_with(|| a.id.cmp(&b.id)));
    milestones
}

/// 计算项目进度汇总（严格保持传入的 `lifecycle_status` 不被自动修改）。
pub fn compute_progress(
    mode: ProgressMode,
    lifecycle_status: LifecycleStatus,
    manual_percent: u8,
    items: &[WorkItem],
    stages: &[StageProgress],
    subprojects: &[SubprojectProgress],
) -> Result<ProgressSummary, ProjectError> {
    compute_progress_from_tasks(
        mode,
        lifecycle_status,
        manual_percent,
        items.iter().map(|i| TaskProgress {
            completed: i.completed,
            progress: i.progress,
            weight: i.weight.unwrap_or(1),
        }),
        stages,
        subprojects,
    )
}

/// 工作台与独立项目共享计算口径，不必复制工作项附件、正文和历史。
#[derive(Clone, Copy)]
pub struct TaskProgress {
    pub completed: bool,
    pub progress: u8,
    pub weight: u32,
}

pub fn compute_progress_from_tasks(
    mode: ProgressMode,
    lifecycle_status: LifecycleStatus,
    manual_percent: u8,
    items: impl ExactSizeIterator<Item = TaskProgress>,
    stages: &[StageProgress],
    subprojects: &[SubprojectProgress],
) -> Result<ProgressSummary, ProjectError> {
    let task_count = items.len();
    if manual_percent > 100 {
        return Err(ProjectError::InvalidMetadata);
    }

    let (percent, basis) = match mode {
        ProgressMode::Manual => (manual_percent, "手动设定".to_owned()),
        ProgressMode::ByTaskCount => {
            if task_count == 0 {
                (0, "按任务数计算：暂无任务（0/0）".to_owned())
            } else {
                let total = task_count;
                let done = items.filter(|i| i.completed).count();
                let pct = ((done * 100 + total / 2) / total).min(100) as u8;
                (pct, format!("按任务数计算：已完成 {done}/{total} 项"))
            }
        }
        ProgressMode::ByWeight => {
            if task_count == 0 {
                (0, "按权重计算：暂无任务（总权重 0）".to_owned())
            } else {
                let mut total_weight: u64 = 0;
                let mut weighted_sum: u64 = 0;
                for item in items {
                    let w = u64::from(item.weight);
                    let item_pct = if item.completed {
                        100u64
                    } else {
                        u64::from(item.progress.min(100))
                    };
                    total_weight += w;
                    weighted_sum += w * item_pct;
                }
                if let Some(pct_u64) = (weighted_sum + total_weight / 2).checked_div(total_weight) {
                    let pct = pct_u64.min(100) as u8;
                    (
                        pct,
                        format!(
                            "按权重计算：加权完成 {pct}%（总权重 {total_weight}，共 {} 项）",
                            task_count
                        ),
                    )
                } else {
                    (0, "按权重计算：总权重为 0".to_owned())
                }
            }
        }
        ProgressMode::ByStage => {
            if stages.is_empty() {
                (0, "按阶段计算：未配置阶段（0/0）".to_owned())
            } else {
                let total = stages.len() as u64;
                let mut done_count = 0usize;
                let mut sum_pct: u64 = 0;
                for stage in stages {
                    if stage.completed {
                        done_count += 1;
                        sum_pct += 100;
                    } else {
                        sum_pct += u64::from(stage.percent.unwrap_or(0).min(100));
                    }
                }
                let pct = ((sum_pct + total / 2) / total).min(100) as u8;
                (
                    pct,
                    format!("按阶段计算：已完成 {done_count}/{} 阶段", stages.len()),
                )
            }
        }
        ProgressMode::BySubprojects => {
            if subprojects.is_empty() {
                (0, "按子项目计算：暂无子项目（0 个）".to_owned())
            } else {
                let mut total_weight: u64 = 0;
                let mut weighted_sum: u64 = 0;
                for sp in subprojects {
                    let w = u64::from(sp.weight.max(1));
                    total_weight += w;
                    weighted_sum += w * u64::from(sp.percent.min(100));
                }
                let pct = ((weighted_sum + total_weight / 2) / total_weight).min(100) as u8;
                (
                    pct,
                    format!(
                        "按子项目计算：汇总 {} 个子项目（加权进度 {pct}%）",
                        subprojects.len()
                    ),
                )
            }
        }
    };

    // 硬边界：绝不因进度到达 100% 或 >0% 而擅自改变 lifecycle_status！
    Ok(ProgressSummary {
        version: PROGRESS_SUMMARY_VERSION,
        mode,
        percent,
        lifecycle_status,
        basis,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::tasks::WorkItem;

    fn make_task(id: &str, start: Option<&str>, due: Option<&str>, deps: &[&str]) -> WorkItem {
        let mut item = WorkItem::new_todo(format!("任务-{id}")).unwrap();
        item.id = id.to_owned();
        item.start_date = start.map(str::to_owned);
        item.due_date = due.map(str::to_owned);
        item.dependencies = deps.iter().map(|s| (*s).to_owned()).collect();
        item
    }

    #[test]
    fn default_progress_mode_is_manual() {
        assert_eq!(ProgressMode::default(), ProgressMode::Manual);
    }

    #[test]
    fn validate_dependencies_rejects_self_and_indirect_cycles() {
        // 自环
        let self_cycle = vec![make_task("a", None, None, &["a"])];
        assert_eq!(
            validate_dependencies(&self_cycle),
            Err(ProjectError::ProjectCycle)
        );

        // 3 节点间接环 a -> b -> c -> a
        let indirect_cycle = vec![
            make_task("a", None, None, &["b"]),
            make_task("b", None, None, &["c"]),
            make_task("c", None, None, &["a"]),
        ];
        assert_eq!(
            validate_dependencies(&indirect_cycle),
            Err(ProjectError::ProjectCycle)
        );

        // 有向无环图（含菱形汇聚）通过
        let dag = vec![
            make_task("d", None, None, &["b", "c"]),
            make_task("b", None, None, &["a"]),
            make_task("c", None, None, &["a"]),
            make_task("a", None, None, &[]),
        ];
        assert_eq!(validate_dependencies(&dag), Ok(()));
    }

    #[test]
    fn detect_schedule_conflicts_reports_exact_day_diff() {
        let items = vec![
            make_task("pred", Some("2026-05-01"), Some("2026-05-10"), &[]),
            make_task(
                "succ-bad",
                Some("2026-05-07"),
                Some("2026-05-20"),
                &["pred"],
            ),
            make_task("succ-ok", Some("2026-05-10"), Some("2026-05-25"), &["pred"]),
        ];
        let conflicts = detect_schedule_conflicts(&items);
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].predecessor_id, "pred");
        assert_eq!(conflicts[0].successor_id, "succ-bad");
        assert_eq!(conflicts[0].delay_days, 3);
    }

    #[test]
    fn due_only_successors_use_the_due_date_unless_a_start_is_present() {
        let items = [
            make_task("pred", None, Some("2028-03-01"), &[]),
            make_task("same", None, Some("2028-03-01"), &["pred"]),
            make_task("early", None, Some("2028-02-28"), &["pred"]),
            make_task("range", Some("2028-02-29"), Some("2028-03-03"), &["pred"]),
        ];
        let rows = detect_schedule_conflicts(&items);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].successor_start_date, "2028-02-28");
        assert_eq!(rows[0].delay_days, 2);
        assert_eq!(rows[1].delay_days, 1);
    }

    #[test]
    fn four_auto_progress_modes_return_basis_and_never_change_lifecycle_status() {
        let mut t1 = make_task("t1", None, None, &[]);
        t1.completed = true;
        t1.weight = Some(30);
        let mut t2 = make_task("t2", None, None, &[]);
        t2.completed = true;
        t2.weight = Some(70);
        let all_done = vec![t1, t2];

        // 1. 按任务数 100%，生命周期仍保持 InProgress（绝不自动变 Completed！）
        let by_count = compute_progress(
            ProgressMode::ByTaskCount,
            LifecycleStatus::InProgress,
            0,
            &all_done,
            &[],
            &[],
        )
        .unwrap();
        assert_eq!(by_count.percent, 100);
        assert_eq!(by_count.lifecycle_status, LifecycleStatus::InProgress);
        assert!(by_count.basis.contains("2/2"));

        // 2. 按权重
        let mut w1 = make_task("w1", None, None, &[]);
        w1.completed = true;
        w1.weight = Some(20);
        let mut w2 = make_task("w2", None, None, &[]);
        w2.progress = 50;
        w2.weight = Some(80);
        let by_weight = compute_progress(
            ProgressMode::ByWeight,
            LifecycleStatus::Paused,
            0,
            &[w1, w2],
            &[],
            &[],
        )
        .unwrap();
        assert_eq!(by_weight.percent, 60);
        assert_eq!(by_weight.lifecycle_status, LifecycleStatus::Paused);
        assert!(by_weight.basis.contains("总权重 100"));

        // 3. 按阶段 100%，生命周期仍保持 InProgress
        let stages = vec![
            StageProgress {
                name: "方案".to_owned(),
                completed: true,
                percent: None,
            },
            StageProgress {
                name: "施工图".to_owned(),
                completed: true,
                percent: None,
            },
        ];
        let by_stage = compute_progress(
            ProgressMode::ByStage,
            LifecycleStatus::InProgress,
            0,
            &[],
            &stages,
            &[],
        )
        .unwrap();
        assert_eq!(by_stage.percent, 100);
        assert_eq!(by_stage.lifecycle_status, LifecycleStatus::InProgress);
        assert!(by_stage.basis.contains("2/2"));

        // 4. 按子项目 100%，生命周期仍保持 NotStarted
        let subs = vec![
            SubprojectProgress {
                id: "sp-1".to_owned(),
                name: "一期".to_owned(),
                percent: 100,
                weight: 1,
            },
            SubprojectProgress {
                id: "sp-2".to_owned(),
                name: "二期".to_owned(),
                percent: 100,
                weight: 3,
            },
        ];
        let by_sub = compute_progress(
            ProgressMode::BySubprojects,
            LifecycleStatus::NotStarted,
            0,
            &[],
            &[],
            &subs,
        )
        .unwrap();
        assert_eq!(by_sub.percent, 100);
        assert_eq!(by_sub.lifecycle_status, LifecycleStatus::NotStarted);
        assert!(by_sub.basis.contains("2 个子项目"));
    }

    #[test]
    fn reschedule_validates_dates_and_returns_conflicts() {
        let mut items = vec![
            make_task("a", Some("2026-06-01"), Some("2026-06-05"), &[]),
            make_task("b", Some("2026-06-06"), Some("2026-06-10"), &["a"]),
        ];
        let conflicts = reschedule_item(
            &mut items,
            "a",
            Some("2026-06-01".to_owned()),
            Some("2026-06-09".to_owned()),
        )
        .unwrap();
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].delay_days, 3);

        // 非法开始晚于结束被拒
        assert_eq!(
            reschedule_item(
                &mut items,
                "a",
                Some("2026-06-20".to_owned()),
                Some("2026-06-10".to_owned()),
            ),
            Err(ProjectError::InvalidMetadata)
        );
    }
}
