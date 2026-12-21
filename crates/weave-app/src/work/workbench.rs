//! F09 可定制工作台（Q96）。
//!
//! - 支持隐藏/重排 8 个实际业务模块（最近项目、当天待办、临期任务、待审意见、收藏、近期交付、失联及异常、快速便笺）。
//! - 支持切换默认首页；按工作空间严格隔离卡片数据，不串空间；空数据时提供可直接开始的空态。
//! - 严禁任何营销卡片、推广横幅或装饰性统计指标。

use crate::project::ProjectError;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const WORKBENCH_LAYOUT_VERSION: u32 = 1;

/// 工作台支持的 8 个实际功能模块（不含任何营销或装饰统计）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkbenchModuleKind {
    RecentProjects,
    TodayTodos,
    UpcomingTasks,
    PendingReviews,
    Favorites,
    RecentDeliveries,
    HealthAnomalies,
    QuickNotes,
}

impl WorkbenchModuleKind {
    /// 默认模块顺序。
    pub const ALL_DEFAULT: [Self; 8] = [
        Self::RecentProjects,
        Self::TodayTodos,
        Self::UpcomingTasks,
        Self::PendingReviews,
        Self::Favorites,
        Self::RecentDeliveries,
        Self::HealthAnomalies,
        Self::QuickNotes,
    ];

    pub fn empty_hint(self) -> &'static str {
        match self {
            Self::RecentProjects => "暂无最近项目，可直接打开文件夹或新建项目开始",
            Self::TodayTodos => "今天暂无待办事项",
            Self::UpcomingTasks => "近期暂无临期任务",
            Self::PendingReviews => "暂无待审或待整改意见",
            Self::Favorites => "暂无收藏项",
            Self::RecentDeliveries => "暂无近期交付记录",
            Self::HealthAnomalies => "当前空间无失联文件或备份异常",
            Self::QuickNotes => "暂无快速便笺，随时记录想法",
        }
    }
}

/// 可切换的默认首页入口（Q96 / F09）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DefaultHomeView {
    #[default]
    Workbench,
    Projects,
    LastProject,
    TodoCenter,
    Calendar,
}

/// 单个工作台模块的显隐与排序配置。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchModuleConfig {
    pub kind: WorkbenchModuleKind,
    pub visible: bool,
    pub order: usize,
}

/// 工作台布局配置（按工作空间独立保存）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchLayout {
    pub version: u32,
    pub workspace_id: String,
    pub default_home: DefaultHomeView,
    pub modules: Vec<WorkbenchModuleConfig>,
}

impl WorkbenchLayout {
    pub fn default_for_workspace(workspace_id: impl Into<String>) -> Result<Self, ProjectError> {
        let ws = workspace_id.into();
        if ws.trim().is_empty() {
            return Err(ProjectError::InvalidMetadata);
        }
        let modules = WorkbenchModuleKind::ALL_DEFAULT
            .iter()
            .enumerate()
            .map(|(order, &kind)| WorkbenchModuleConfig {
                kind,
                visible: true,
                order,
            })
            .collect();
        Ok(Self {
            version: WORKBENCH_LAYOUT_VERSION,
            workspace_id: ws.trim().to_owned(),
            default_home: DefaultHomeView::Workbench,
            modules,
        })
    }

    /// 切换默认首页。
    pub fn set_default_home(&mut self, home: DefaultHomeView) {
        self.default_home = home;
    }

    /// 隐藏或显示指定模块。
    pub fn set_module_visibility(&mut self, kind: WorkbenchModuleKind, visible: bool) {
        if let Some(m) = self.modules.iter_mut().find(|m| m.kind == kind) {
            m.visible = visible;
        }
    }

    /// 按指定顺序重排全部 8 个模块（拒绝重复或缺失模块）。
    pub fn reorder_modules(&mut self, ordered: &[WorkbenchModuleKind]) -> Result<(), ProjectError> {
        if ordered.len() != WorkbenchModuleKind::ALL_DEFAULT.len() {
            return Err(ProjectError::InvalidMetadata);
        }
        let mut seen = HashSet::with_capacity(ordered.len());
        for &kind in ordered {
            if !seen.insert(kind) {
                return Err(ProjectError::InvalidMetadata);
            }
        }
        for (idx, &kind) in ordered.iter().enumerate() {
            if let Some(cfg) = self.modules.iter_mut().find(|m| m.kind == kind) {
                cfg.order = idx;
            }
        }
        self.modules.sort_by_key(|m| m.order);
        Ok(())
    }

    /// 将指定模块移动到目标索引位置。
    pub fn move_module(
        &mut self,
        kind: WorkbenchModuleKind,
        target_index: usize,
    ) -> Result<(), ProjectError> {
        if target_index >= self.modules.len() {
            return Err(ProjectError::InvalidMetadata);
        }
        self.modules.sort_by_key(|m| m.order);
        let current = self
            .modules
            .iter()
            .position(|m| m.kind == kind)
            .ok_or(ProjectError::InvalidMetadata)?;
        let item = self.modules.remove(current);
        self.modules.insert(target_index, item);
        for (idx, cfg) in self.modules.iter_mut().enumerate() {
            cfg.order = idx;
        }
        Ok(())
    }

    /// 返回当前可见且按顺序排列的模块列表。
    pub fn visible_modules(&self) -> Vec<WorkbenchModuleKind> {
        let mut sorted: Vec<&WorkbenchModuleConfig> =
            self.modules.iter().filter(|m| m.visible).collect();
        sorted.sort_by_key(|m| m.order);
        sorted.into_iter().map(|m| m.kind).collect()
    }

    /// 恢复默认模块顺序、全部可见与默认首页。
    pub fn reset_default(&mut self) {
        self.default_home = DefaultHomeView::Workbench;
        self.modules = WorkbenchModuleKind::ALL_DEFAULT
            .iter()
            .enumerate()
            .map(|(order, &kind)| WorkbenchModuleConfig {
                kind,
                visible: true,
                order,
            })
            .collect();
    }
}

/// 归属到特定工作空间的条目摘要。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchEntry {
    pub workspace_id: String,
    pub module: WorkbenchModuleKind,
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
}

/// 渲染给前端的单个模块卡片视图。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchSection {
    pub kind: WorkbenchModuleKind,
    pub entries: Vec<WorkbenchEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_hint: Option<String>,
}

/// 工作台视图快照（严格按工作空间过滤，空数据直接可用）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchSnapshot {
    pub workspace_id: String,
    pub default_home: DefaultHomeView,
    pub sections: Vec<WorkbenchSection>,
}

/// 按当前工作空间与布局构建工作台快照：
/// - 严格过滤其他空间的条目，防止切换空间串卡片；
/// - 仅保留可见模块并按用户自定义顺序排列；
/// - 无条目时提供清晰空态提示，空数据可直接开始。
pub fn build_workbench_snapshot(
    layout: &WorkbenchLayout,
    all_entries: &[WorkbenchEntry],
) -> WorkbenchSnapshot {
    let sections = layout
        .visible_modules()
        .into_iter()
        .map(|kind| {
            let entries: Vec<WorkbenchEntry> = all_entries
                .iter()
                .filter(|e| e.workspace_id == layout.workspace_id && e.module == kind)
                .cloned()
                .collect();
            let empty_hint = if entries.is_empty() {
                Some(kind.empty_hint().to_owned())
            } else {
                None
            };
            WorkbenchSection {
                kind,
                entries,
                empty_hint,
            }
        })
        .collect();

    WorkbenchSnapshot {
        workspace_id: layout.workspace_id.clone(),
        default_home: layout.default_home,
        sections,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_supports_hide_reorder_and_switch_default_home() {
        let mut layout = WorkbenchLayout::default_for_workspace("ws-main").unwrap();
        assert_eq!(layout.default_home, DefaultHomeView::Workbench);
        assert_eq!(layout.visible_modules().len(), 8);

        layout.set_default_home(DefaultHomeView::TodoCenter);
        assert_eq!(layout.default_home, DefaultHomeView::TodoCenter);

        layout.set_module_visibility(WorkbenchModuleKind::Favorites, false);
        layout
            .move_module(WorkbenchModuleKind::QuickNotes, 0)
            .unwrap();

        let visible = layout.visible_modules();
        assert_eq!(visible.len(), 7);
        assert_eq!(visible[0], WorkbenchModuleKind::QuickNotes);
        assert!(!visible.contains(&WorkbenchModuleKind::Favorites));

        // 非法重排（重复或缺失）被拒绝
        assert_eq!(
            layout.reorder_modules(&[WorkbenchModuleKind::QuickNotes]),
            Err(ProjectError::InvalidMetadata)
        );
    }

    #[test]
    fn snapshot_isolates_workspaces_and_provides_empty_states() {
        let layout_a = WorkbenchLayout::default_for_workspace("ws-a").unwrap();
        let layout_b = WorkbenchLayout::default_for_workspace("ws-b").unwrap();

        let entries = vec![
            WorkbenchEntry {
                workspace_id: "ws-a".to_owned(),
                module: WorkbenchModuleKind::TodayTodos,
                id: "t-1".to_owned(),
                title: "空间A待办".to_owned(),
                subtitle: None,
            },
            WorkbenchEntry {
                workspace_id: "ws-b".to_owned(),
                module: WorkbenchModuleKind::RecentDeliveries,
                id: "del-1".to_owned(),
                title: "空间B交付包".to_owned(),
                subtitle: None,
            },
        ];

        let snap_a = build_workbench_snapshot(&layout_a, &entries);
        // 空间 A 仅包含空间 A 条目，不包含空间 B 卡片
        let a_todos = snap_a
            .sections
            .iter()
            .find(|s| s.kind == WorkbenchModuleKind::TodayTodos)
            .unwrap();
        assert_eq!(a_todos.entries.len(), 1);
        assert!(a_todos.empty_hint.is_none());

        let a_deliveries = snap_a
            .sections
            .iter()
            .find(|s| s.kind == WorkbenchModuleKind::RecentDeliveries)
            .unwrap();
        assert!(a_deliveries.entries.is_empty());
        assert!(a_deliveries.empty_hint.is_some());

        let a_health = snap_a
            .sections
            .iter()
            .find(|s| s.kind == WorkbenchModuleKind::HealthAnomalies)
            .unwrap();
        assert!(a_health.entries.is_empty());
        assert!(a_health.empty_hint.is_some());

        // 空数据空间 B 也能直接渲染全模块空态
        let snap_b_empty = build_workbench_snapshot(&layout_b, &[]);
        assert_eq!(snap_b_empty.sections.len(), 8);
        assert!(snap_b_empty
            .sections
            .iter()
            .all(|s| s.entries.is_empty() && s.empty_hint.is_some()));
    }
}
