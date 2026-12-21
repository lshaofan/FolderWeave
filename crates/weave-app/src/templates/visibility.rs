//! E01 可见性继承与导出预检、E02 显示与全屏演示模式（Q101、Q139、Q140）。
//!
//! 规则：
//! - 可见性严格序：`Public < Internal < Private`；
//! - 父主题或父目录向下传递限制，子节点不可放宽父级限制；
//! - 导出与演示预检复用 `crate::output_guard`，严格拦截直接或多跳引用未解锁私密节点；
//! - 全屏演示默认排除所有有效可见性为 `Private` 与 `Internal` 的节点，隐去绝对路径与内部备注。

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

pub use crate::output_guard::{
    check_output, OutputCheckResult, OutputItem, OutputPolicy, Visibility, META_ABSOLUTE_PATH,
    META_GPS, META_INTERNAL_NOTES, OUTPUT_CHECK_VERSION, REASON_PRIVATE_REFERENCE_LEAK,
    REASON_REVOKED_OR_UNKNOWN_SOURCE, REASON_TARGET_OCCUPIED,
};

fn default_public() -> Visibility {
    Visibility::Public
}

fn default_true() -> bool {
    true
}

/// 画布与项目主题树中的统一节点表示。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanvasNode {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default = "default_public")]
    pub visibility: Visibility,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<String>,
    #[serde(default = "default_true")]
    pub authorized: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub internal_notes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    #[serde(default)]
    pub has_gps: bool,
    #[serde(default = "default_true")]
    pub is_final: bool,
    #[serde(default)]
    pub x: i32,
    #[serde(default)]
    pub y: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
}

impl CanvasNode {
    /// 构造默认公开且已授权的常规节点。
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            parent_id: None,
            title: title.into(),
            kind: "topic".to_owned(),
            visibility: Visibility::Public,
            references: Vec::new(),
            authorized: true,
            summary: None,
            internal_notes: None,
            source_path: None,
            has_gps: false,
            is_final: true,
            x: 0,
            y: 0,
            style: None,
        }
    }
}

/// 画布节点间的连线或逻辑关系。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanvasEdge {
    pub id: String,
    pub from_id: String,
    pub to_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default)]
    pub kind: String,
}

/// 节点经过父级向下继承后的有效可见性。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectiveVisibility {
    pub node_id: String,
    pub declared: Visibility,
    pub effective: Visibility,
    pub inherited: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inherited_from: Option<String>,
}

/// 导出/演示预检的详细统计结果。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisibilityPreflight {
    pub check: OutputCheckResult,
    pub excluded_private_count: usize,
    pub excluded_internal_count: usize,
    pub effective_visibilities: HashMap<String, EffectiveVisibility>,
}

/// E02 显示模式。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DisplayMode {
    #[default]
    Normal,
    Focus,
    Reading,
    Presentation,
}

/// 全屏演示的单页脱敏幻灯片。
/// 结构上不包含原始路径与内部备注字段，确保私密信息不会进入演示数据。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentationSlide {
    pub order: usize,
    pub node_id: String,
    pub title: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    pub visibility: Visibility,
}

/// 全屏演示队列结果。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentationDeck {
    pub mode: DisplayMode,
    pub slides: Vec<PresentationSlide>,
    pub excluded_private_count: usize,
    pub excluded_internal_count: usize,
    pub stripped_paths: bool,
    pub stripped_internal_notes: bool,
    pub blocked_reasons: Vec<String>,
}

/// 显示模式会话状态，支持进入专注/阅读/演示并恢复原布局。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplaySessionState {
    pub current_mode: DisplayMode,
    pub previous_mode: DisplayMode,
    pub custom_order: Vec<String>,
    pub active_slide_index: usize,
}

impl Default for DisplaySessionState {
    fn default() -> Self {
        Self {
            current_mode: DisplayMode::Normal,
            previous_mode: DisplayMode::Normal,
            custom_order: Vec::new(),
            active_slide_index: 0,
        }
    }
}

impl DisplaySessionState {
    /// 切换到指定显示模式，同时记录退出后要恢复的原始模式。
    pub fn enter_mode(&mut self, mode: DisplayMode) {
        if self.current_mode != mode {
            self.previous_mode = self.current_mode;
            self.current_mode = mode;
            if mode == DisplayMode::Presentation {
                self.active_slide_index = 0;
            }
        }
    }

    /// 退出当前专注/阅读/演示模式，恢复切换前的模式。
    pub fn exit_to_previous(&mut self) {
        self.current_mode = self.previous_mode;
        self.active_slide_index = 0;
    }

    /// 演示翻至下一页。
    pub fn next_slide(&mut self, total_slides: usize) {
        if total_slides > 0 && self.active_slide_index + 1 < total_slides {
            self.active_slide_index += 1;
        }
    }

    /// 演示返回上一页。
    pub fn prev_slide(&mut self) {
        if self.active_slide_index > 0 {
            self.active_slide_index -= 1;
        }
    }
}

pub(crate) fn visibility_rank(visibility: Visibility) -> u8 {
    match visibility {
        Visibility::Public => 0,
        Visibility::Internal => 1,
        Visibility::Private => 2,
    }
}

fn stricter(a: Visibility, b: Visibility) -> Visibility {
    if visibility_rank(a) >= visibility_rank(b) {
        a
    } else {
        b
    }
}

/// E01 可见性向下继承解析器。
///
/// 规则：
/// - 父主题或父目录为 `Private` 时，所有后代节点自动继承 `Private`；
/// - 父主题或父目录为 `Internal` 时，普通后代节点自动继承 `Internal`；
/// - 子节点永远不能放宽父级可见性限制；
/// - 遇到异常的父子环时安全收敛，不发生无限递归，且取环上最严格可见性。
pub fn resolve_effective_visibility(nodes: &[CanvasNode]) -> HashMap<String, EffectiveVisibility> {
    let by_id: HashMap<&str, &CanvasNode> = nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut resolved: HashMap<String, EffectiveVisibility> = HashMap::with_capacity(nodes.len());

    for node in nodes {
        let mut best_vis = node.visibility;
        let mut best_source: Option<String> = None;
        let mut seen: HashSet<&str> = HashSet::new();
        seen.insert(node.id.as_str());

        let mut cursor = node.parent_id.as_deref();
        while let Some(pid) = cursor {
            if !seen.insert(pid) {
                // 出现父子环时停止向上追溯，已收集环上所有祖先的最严格可见性。
                break;
            }
            let Some(&parent) = by_id.get(pid) else {
                break;
            };
            if visibility_rank(parent.visibility) > visibility_rank(best_vis) {
                best_vis = parent.visibility;
                best_source = Some(parent.id.clone());
            }
            cursor = parent.parent_id.as_deref();
        }

        let inherited = best_vis != node.visibility;
        resolved.insert(
            node.id.clone(),
            EffectiveVisibility {
                node_id: node.id.clone(),
                declared: node.visibility,
                effective: best_vis,
                inherited,
                inherited_from: if inherited { best_source } else { None },
            },
        );
    }

    resolved
}

/// 剥离文本中可能混入的绝对路径（POSIX 常见根目录、Windows 盘符路径、UNC 共享路径）。
pub(crate) fn redact_embedded_paths(input: &str) -> (String, bool) {
    let mut changed = false;
    let mut result = String::with_capacity(input.len());

    for (idx, line) in input.split('\n').enumerate() {
        if idx > 0 {
            result.push('\n');
        }
        let mut first_token = true;
        for token in line.split(' ') {
            if !first_token {
                result.push(' ');
            }
            first_token = false;
            if looks_like_absolute_path(token) {
                result.push_str("[已脱敏路径]");
                changed = true;
            } else {
                result.push_str(token);
            }
        }
    }

    (result, changed)
}

pub(crate) fn looks_like_absolute_path(token: &str) -> bool {
    let trimmed = token.trim_matches(|c: char| {
        matches!(
            c,
            '"' | '\'' | '(' | ')' | '[' | ']' | ',' | ';' | '，' | '。' | '；' | '（' | '）'
        )
    });
    if trimmed.len() < 3 {
        return false;
    }
    // Windows 盘符路径，如 C:\foo 或 D:/bar
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        return true;
    }
    // UNC 路径，如 \\server\share
    if trimmed.starts_with("\\\\") && trimmed.len() > 3 {
        return true;
    }
    // POSIX 常见绝对路径前缀
    const POSIX_ROOTS: &[&str] = &[
        "/Users/",
        "/home/",
        "/Volumes/",
        "/private/",
        "/var/",
        "/tmp/",
        "/etc/",
        "/opt/",
        "/mnt/",
        "/root/",
        "/Applications/",
    ];
    POSIX_ROOTS.iter().any(|prefix| trimmed.starts_with(prefix))
}

fn build_output_catalog(
    nodes: &[CanvasNode],
    edges: &[CanvasEdge],
    effective_map: &HashMap<String, EffectiveVisibility>,
) -> Vec<OutputItem> {
    let mut edge_refs: HashMap<&str, Vec<String>> = HashMap::new();
    for edge in edges {
        edge_refs
            .entry(edge.from_id.as_str())
            .or_default()
            .push(edge.to_id.clone());
    }

    nodes
        .iter()
        .map(|node| {
            let eff = effective_map
                .get(&node.id)
                .map_or(node.visibility, |item| item.effective);
            let mut refs = node.references.clone();
            if let Some(extra) = edge_refs.get(node.id.as_str()) {
                for target in extra {
                    if !refs.iter().any(|r| r == target) {
                        refs.push(target.clone());
                    }
                }
            }
            let summary_has_path = node
                .summary
                .as_deref()
                .is_some_and(|s| redact_embedded_paths(s).1);
            let title_has_path = redact_embedded_paths(&node.title).1;

            OutputItem {
                id: node.id.clone(),
                label: node.title.clone(),
                visibility: eff,
                references: refs,
                authorized: node.authorized,
                has_absolute_path: node.source_path.is_some() || summary_has_path || title_has_path,
                has_gps: node.has_gps,
                has_internal_notes: node
                    .internal_notes
                    .as_deref()
                    .is_some_and(|n| !n.trim().is_empty()),
                is_final: node.is_final,
            }
        })
        .collect()
}

/// 对带层级和连线的节点集合执行 E01 可见性继承与输出预检。
///
/// 会先在全图计算继承后的有效可见性，再委托 `output_guard::check_output`
/// 完成撤权校验、私密/内部排除计数以及多跳私密引用阻断。
pub fn preflight_canvas_visibility(
    nodes: &[CanvasNode],
    edges: &[CanvasEdge],
    selected_ids: Option<&[String]>,
    policy: &OutputPolicy,
    target_already_exists: bool,
) -> VisibilityPreflight {
    let effective_map = resolve_effective_visibility(nodes);
    let catalog = build_output_catalog(nodes, edges, &effective_map);

    let target_ids: Vec<String> = match selected_ids {
        Some(ids) => ids.to_vec(),
        None => nodes.iter().map(|n| n.id.clone()).collect(),
    };

    let mut excluded_private_count = 0usize;
    let mut excluded_internal_count = 0usize;
    let node_index: HashMap<&str, &CanvasNode> = nodes.iter().map(|n| (n.id.as_str(), n)).collect();

    for id in &target_ids {
        let Some(&node) = node_index.get(id.as_str()) else {
            continue;
        };
        if !node.authorized {
            continue;
        }
        let eff = effective_map
            .get(id)
            .map_or(node.visibility, |entry| entry.effective);
        match eff {
            Visibility::Private if !policy.allow_private => excluded_private_count += 1,
            Visibility::Internal if !policy.allow_internal => excluded_internal_count += 1,
            _ => {}
        }
    }

    let check = check_output(&target_ids, &catalog, policy, target_already_exists);
    VisibilityPreflight {
        check,
        excluded_private_count,
        excluded_internal_count,
        effective_visibilities: effective_map,
    }
}

/// 便捷入口：无额外连线时的 E01 导出预检。
pub fn preflight_visibility_check(
    nodes: &[CanvasNode],
    selected_ids: Option<&[String]>,
    policy: &OutputPolicy,
    target_already_exists: bool,
) -> OutputCheckResult {
    preflight_canvas_visibility(nodes, &[], selected_ids, policy, target_already_exists).check
}

/// 判断某节点沿 `references` 多跳是否会触及未解锁私密节点或未知/撤权来源。
fn node_reference_violations(
    start_node: &CanvasNode,
    node_index: &HashMap<&str, &CanvasNode>,
    effective_map: &HashMap<String, EffectiveVisibility>,
    unlocked_private: bool,
) -> Vec<&'static str> {
    let mut violations: Vec<&'static str> = Vec::new();
    let mut visited: HashSet<&str> = HashSet::new();
    let mut queue: VecDeque<&str> = VecDeque::new();

    for ref_id in &start_node.references {
        if visited.insert(ref_id.as_str()) {
            queue.push_back(ref_id.as_str());
        }
    }

    while let Some(ref_id) = queue.pop_front() {
        let Some(&target) = node_index.get(ref_id) else {
            if !violations.contains(&REASON_REVOKED_OR_UNKNOWN_SOURCE) {
                violations.push(REASON_REVOKED_OR_UNKNOWN_SOURCE);
            }
            continue;
        };
        if !target.authorized && !violations.contains(&REASON_REVOKED_OR_UNKNOWN_SOURCE) {
            violations.push(REASON_REVOKED_OR_UNKNOWN_SOURCE);
        }
        let eff = effective_map
            .get(ref_id)
            .map_or(target.visibility, |entry| entry.effective);
        if eff == Visibility::Private
            && !unlocked_private
            && !violations.contains(&REASON_PRIVATE_REFERENCE_LEAK)
        {
            violations.push(REASON_PRIVATE_REFERENCE_LEAK);
        }
        for next_ref in &target.references {
            if visited.insert(next_ref.as_str()) {
                queue.push_back(next_ref.as_str());
            }
        }
    }

    violations
}

/// E02 构建全屏演示幻灯片序列。
///
/// - 默认（`unlocked_private == false`）排除所有有效可见性为 `Private` 与 `Internal` 的节点；
/// - 隐去全部绝对路径与内部备注；
/// - 严格拦截直接或多跳引用未解锁私密节点的普通节点，避免在演示界面泄漏私密来源；
/// - 优先按 `custom_order` 顺序排布，未列出的允许节点按原序接续。
pub fn build_presentation_deck(
    nodes: &[CanvasNode],
    custom_order: &[String],
    unlocked_private: bool,
) -> PresentationDeck {
    let effective_map = resolve_effective_visibility(nodes);
    let node_index: HashMap<&str, &CanvasNode> = nodes.iter().map(|n| (n.id.as_str(), n)).collect();

    let mut excluded_private_count = 0usize;
    let mut excluded_internal_count = 0usize;
    let mut blocked_reasons: Vec<String> = Vec::new();
    let mut eligible_ids: HashSet<&str> = HashSet::new();
    let mut stripped_internal_notes = false;

    for node in nodes {
        if !node.authorized {
            if !blocked_reasons
                .iter()
                .any(|r| r == REASON_REVOKED_OR_UNKNOWN_SOURCE)
            {
                blocked_reasons.push(REASON_REVOKED_OR_UNKNOWN_SOURCE.to_owned());
            }
            continue;
        }

        let eff = effective_map
            .get(&node.id)
            .map_or(node.visibility, |entry| entry.effective);

        match eff {
            Visibility::Private if !unlocked_private => {
                excluded_private_count += 1;
                continue;
            }
            Visibility::Internal => {
                excluded_internal_count += 1;
                continue;
            }
            _ => {}
        }

        // 检查纳入节点是否存在多跳私密或撤权引用泄漏
        let violations =
            node_reference_violations(node, &node_index, &effective_map, unlocked_private);
        if !violations.is_empty() {
            for reason in violations {
                if !blocked_reasons.iter().any(|r| r == reason) {
                    blocked_reasons.push(reason.to_owned());
                }
            }
            continue;
        }

        if node
            .internal_notes
            .as_deref()
            .is_some_and(|n| !n.trim().is_empty())
        {
            stripped_internal_notes = true;
        }
        eligible_ids.insert(node.id.as_str());
    }

    // 组合最终展示顺序：先按 custom_order，再补剩余允许节点
    let mut ordered_ids: Vec<&str> = Vec::with_capacity(eligible_ids.len());
    let mut emitted: HashSet<&str> = HashSet::with_capacity(eligible_ids.len());

    for id in custom_order {
        if eligible_ids.contains(id.as_str()) && emitted.insert(id.as_str()) {
            ordered_ids.push(id.as_str());
        }
    }
    for node in nodes {
        if eligible_ids.contains(node.id.as_str()) && emitted.insert(node.id.as_str()) {
            ordered_ids.push(node.id.as_str());
        }
    }

    let slides: Vec<PresentationSlide> = ordered_ids
        .into_iter()
        .enumerate()
        .filter_map(|(idx, id)| {
            let &node = node_index.get(id)?;
            let eff = effective_map
                .get(id)
                .map_or(node.visibility, |entry| entry.effective);
            let (clean_title, _) = redact_embedded_paths(&node.title);
            let clean_summary = node.summary.as_deref().map(|s| redact_embedded_paths(s).0);
            Some(PresentationSlide {
                order: idx + 1,
                node_id: node.id.clone(),
                title: clean_title,
                kind: node.kind.clone(),
                summary: clean_summary,
                visibility: eff,
            })
        })
        .collect();

    // 演示模式强制开启路径脱敏
    let stripped_paths = true;

    PresentationDeck {
        mode: DisplayMode::Presentation,
        slides,
        excluded_private_count,
        excluded_internal_count,
        stripped_paths,
        stripped_internal_notes,
        blocked_reasons,
    }
}

/// 计算两个可见性中的更严格限制（供跨模块复用）。
pub fn stricter_visibility(a: Visibility, b: Visibility) -> Visibility {
    stricter(a, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node_with(id: &str, parent: Option<&str>, vis: Visibility, refs: &[&str]) -> CanvasNode {
        let mut n = CanvasNode::new(id, format!("标题-{id}"));
        n.parent_id = parent.map(ToOwned::to_owned);
        n.visibility = vis;
        n.references = refs.iter().map(|s| (*s).to_owned()).collect();
        n
    }

    #[test]
    fn inherits_strictest_visibility_downward_and_prevents_relaxation() {
        let nodes = vec![
            node_with("root-pub", None, Visibility::Public, &[]),
            node_with("branch-int", Some("root-pub"), Visibility::Internal, &[]),
            // 子节点声明 Public，但父节点是 Internal -> 必须继承 Internal
            node_with(
                "leaf-under-int",
                Some("branch-int"),
                Visibility::Public,
                &[],
            ),
            // 子节点声明 Private，比父节点更严格 -> 保持 Private
            node_with(
                "priv-under-int",
                Some("branch-int"),
                Visibility::Private,
                &[],
            ),
            // 私密节点下的孙节点即使声明 Public 或 Internal -> 必须继承 Private
            node_with(
                "leaf-under-priv",
                Some("priv-under-int"),
                Visibility::Public,
                &[],
            ),
            node_with(
                "int-under-priv",
                Some("priv-under-int"),
                Visibility::Internal,
                &[],
            ),
        ];

        let map = resolve_effective_visibility(&nodes);
        assert_eq!(map["root-pub"].effective, Visibility::Public);
        assert!(!map["root-pub"].inherited);

        assert_eq!(map["branch-int"].effective, Visibility::Internal);
        assert!(!map["branch-int"].inherited);

        assert_eq!(map["leaf-under-int"].effective, Visibility::Internal);
        assert!(map["leaf-under-int"].inherited);
        assert_eq!(
            map["leaf-under-int"].inherited_from.as_deref(),
            Some("branch-int")
        );

        assert_eq!(map["priv-under-int"].effective, Visibility::Private);
        assert!(!map["priv-under-int"].inherited);

        assert_eq!(map["leaf-under-priv"].effective, Visibility::Private);
        assert!(map["leaf-under-priv"].inherited);
        assert_eq!(
            map["leaf-under-priv"].inherited_from.as_deref(),
            Some("priv-under-int")
        );

        assert_eq!(map["int-under-priv"].effective, Visibility::Private);
        assert!(map["int-under-priv"].inherited);
    }

    #[test]
    fn handles_cyclic_parent_links_without_hanging_or_relaxing() {
        let nodes = vec![
            node_with("a", Some("b"), Visibility::Public, &[]),
            node_with("b", Some("a"), Visibility::Private, &[]),
        ];
        let map = resolve_effective_visibility(&nodes);
        assert_eq!(map["a"].effective, Visibility::Private);
        assert_eq!(map["b"].effective, Visibility::Private);
    }

    #[test]
    fn preflight_blocks_multi_hop_reference_to_inherited_private_child() {
        let nodes = vec![
            node_with("pub-entry", None, Visibility::Public, &["pub-mid"]),
            node_with("pub-mid", None, Visibility::Public, &["inherited-priv"]),
            node_with("priv-folder", None, Visibility::Private, &[]),
            // 自身声明 Public，因继承变成 Private
            node_with(
                "inherited-priv",
                Some("priv-folder"),
                Visibility::Public,
                &[],
            ),
        ];

        let check = preflight_visibility_check(
            &nodes,
            Some(&["pub-entry".to_owned()]),
            &OutputPolicy::default(),
            false,
        );
        assert!(!check.allowed);
        assert_eq!(check.blocked_reasons, [REASON_PRIVATE_REFERENCE_LEAK]);
    }

    #[test]
    fn presentation_deck_excludes_private_internal_strips_paths_and_honors_custom_order() {
        let mut pub1 = node_with("p1", None, Visibility::Public, &[]);
        pub1.title = "方案总图".into();
        pub1.source_path = Some("/Users/alice/secret/plan.dwg".into());
        pub1.internal_notes = Some("内部报价勿展示".into());
        pub1.summary = Some("参考原件 /Users/alice/secret/plan.dwg 审查要点".into());

        let mut pub2 = node_with("p2", None, Visibility::Public, &[]);
        pub2.title = "立面效果图".into();

        let int1 = node_with("i1", None, Visibility::Internal, &[]);
        let priv_root = node_with("s1", None, Visibility::Private, &[]);
        let priv_child = node_with("s2", Some("s1"), Visibility::Public, &[]);

        // 即使 custom_order 显式包含 s1/s2/i1，演示模式也必须过滤
        let order = vec![
            "s1".into(),
            "p2".into(),
            "i1".into(),
            "s2".into(),
            "p1".into(),
        ];
        let deck =
            build_presentation_deck(&[pub1, pub2, int1, priv_root, priv_child], &order, false);

        assert_eq!(deck.mode, DisplayMode::Presentation);
        assert_eq!(deck.excluded_private_count, 2);
        assert_eq!(deck.excluded_internal_count, 1);
        assert!(deck.stripped_paths);
        assert!(deck.stripped_internal_notes);
        assert!(deck.blocked_reasons.is_empty());

        let ids: Vec<&str> = deck.slides.iter().map(|s| s.node_id.as_str()).collect();
        assert_eq!(ids, vec!["p2", "p1"]);
        assert_eq!(deck.slides[0].order, 1);
        assert_eq!(deck.slides[1].order, 2);

        let serialized = serde_json::to_string(&deck).unwrap();
        assert!(!serialized.contains("/Users/alice/secret/plan.dwg"));
        assert!(!serialized.contains("内部报价勿展示"));
        assert!(!serialized.contains("s1"));
        assert!(!serialized.contains("s2"));
        assert!(!serialized.contains("i1"));
    }

    #[test]
    fn display_session_restores_previous_mode_on_exit() {
        let mut session = DisplaySessionState::default();
        assert_eq!(session.current_mode, DisplayMode::Normal);

        session.enter_mode(DisplayMode::Reading);
        assert_eq!(session.current_mode, DisplayMode::Reading);
        assert_eq!(session.previous_mode, DisplayMode::Normal);

        session.enter_mode(DisplayMode::Presentation);
        assert_eq!(session.current_mode, DisplayMode::Presentation);
        assert_eq!(session.previous_mode, DisplayMode::Reading);
        session.next_slide(3);
        assert_eq!(session.active_slide_index, 1);
        session.prev_slide();
        assert_eq!(session.active_slide_index, 0);

        session.exit_to_previous();
        assert_eq!(session.current_mode, DisplayMode::Reading);
    }
}
