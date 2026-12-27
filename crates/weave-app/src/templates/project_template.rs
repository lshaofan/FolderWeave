//! E04 画布模板 & E06 项目模板（Q46、Q85、Q139）。
//!
//! - `TemplatePackage` 严格对齐 `tests/templates-work-v1.json#templatePackage`；
//! - 提取模板时默认剥离真实文件引用、绝对路径、联系方式/金额等敏感字段值，并排除私密/内部节点；
//! - 支持画布模板骨架应用到新项目（过期或原文件引用显式保留为占位）；
//! - 支持版本化 `.fwtemplate` JSON 导出与导入校验：拒绝未知高版本 `NewerFormat`，
//!   且绝不因导入自动执行任何本地规则。

use crate::output_guard::Visibility;
use crate::project::{validate_topic, ProjectError};
use crate::templates::visibility::{
    looks_like_absolute_path, redact_embedded_paths, resolve_effective_visibility, CanvasEdge,
    CanvasNode,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const TEMPLATE_FORMAT_VERSION: u32 = 1;

/// 模板类型：画布模板或项目模板。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TemplateKind {
    Canvas,
    Project,
}

/// 项目阶段定义。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateStage {
    pub name: String,
    pub order: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// 自定义字段定义（仅保留结构，绝不带出敏感字段值）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateFieldDefinition {
    pub key: String,
    pub label: String,
    pub field_type: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
}

/// 画布模板中的脱敏骨架节点。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanvasSkeletonNode {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    pub title: String,
    pub kind: String,
    #[serde(default)]
    pub is_placeholder: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder_hint: Option<String>,
    pub x: i32,
    pub y: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
}

/// 画布模板骨架（仅保留结构、连线、布局与样式，无真实文件与个人数据）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanvasSkeleton {
    pub nodes: Vec<CanvasSkeletonNode>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edges: Vec<CanvasEdge>,
}

/// 模板默认待办项（已剥离真实文件引用与联系人敏感信息）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateTodo {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    #[serde(default)]
    pub priority: String,
}

/// 模板保留的本地整理规则结构（导入后默认停用，绝不自动执行）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateRuleStructure {
    pub id: String,
    pub name: String,
    pub condition_expr: String,
    pub action_kind: String,
    /// 导入与提取时强制为 `false`，需要用户手动启用确认。
    #[serde(default)]
    pub auto_execute: bool,
}

/// 未接通的审查、资料引用等占位说明，防止导入或提取时静默丢弃。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplatePlaceholder {
    pub kind: String,
    pub label: String,
    pub reason: String,
}

/// 版本化 `.fwtemplate` 模板包，严格对齐 `tests/templates-work-v1.json#templatePackage`。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplatePackage {
    pub version: u32,
    pub kind: TemplateKind,
    pub name: String,
    pub stripped_real_files: bool,
    pub stripped_sensitive_fields: bool,
    #[serde(default)]
    pub directories: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stages: Vec<TemplateStage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub field_definitions: Vec<TemplateFieldDefinition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas_skeleton: Option<CanvasSkeleton>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub default_todos: Vec<TemplateTodo>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rule_structures: Vec<TemplateRuleStructure>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub preserved_placeholders: Vec<TemplatePlaceholder>,
}

/// 提取项目模板时的自定义字段输入（可能包含真实项目的敏感值）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectFieldInput {
    pub key: String,
    pub label: String,
    pub field_type: String,
    pub required: bool,
    pub sensitive: bool,
    pub value: Option<String>,
    pub options: Vec<String>,
}

/// 提取项目模板时的目录条目输入。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectDirectoryInput {
    pub relative_path: String,
    pub visibility: Visibility,
}

/// 提取项目模板时的待办输入。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectTodoInput {
    pub title: String,
    pub stage: Option<String>,
    pub priority: String,
    pub visibility: Visibility,
    pub linked_file_path: Option<String>,
    pub assignee_contact: Option<String>,
}

/// 提取项目模板时的本地规则输入。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectRuleInput {
    pub id: String,
    pub name: String,
    pub condition_expr: String,
    pub action_kind: String,
    pub auto_execute: bool,
}

/// 提取项目模板时的资料/审查/外部引用输入。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectReferenceInput {
    pub kind: String,
    pub label: String,
    pub visibility: Visibility,
    pub source_path: Option<String>,
}

/// 提取项目模板的完整源输入。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectTemplateSource {
    pub name: String,
    pub directories: Vec<ProjectDirectoryInput>,
    pub stages: Vec<TemplateStage>,
    pub fields: Vec<ProjectFieldInput>,
    pub canvas_nodes: Vec<CanvasNode>,
    pub canvas_edges: Vec<CanvasEdge>,
    pub todos: Vec<ProjectTodoInput>,
    pub rules: Vec<ProjectRuleInput>,
    pub external_references: Vec<ProjectReferenceInput>,
}

/// 应用画布模板到目标项目后的结果。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppliedCanvasTemplate {
    pub nodes: Vec<CanvasNode>,
    pub edges: Vec<CanvasEdge>,
    pub placeholder_node_ids: Vec<String>,
}

/// `.fwtemplate` 导入校验结果。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedTemplate {
    pub package: TemplatePackage,
    /// 恒为 `false`：导入模板绝不自动执行任何本地规则。
    pub rules_executed: bool,
    pub pending_rule_confirmation: usize,
    pub placeholder_count: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TemplateHeader {
    version: u32,
}

fn is_file_like_node_kind(kind: &str) -> bool {
    matches!(
        kind.to_ascii_lowercase().as_str(),
        "file" | "filereference" | "file_reference" | "attachment" | "sourceexcerpt"
    )
}

fn is_sensitive_text(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    const SENSITIVE_KEYWORDS: &[&str] = &[
        "amount", "price", "cost", "budget", "salary", "currency", "phone", "mobile", "tel",
        "email", "wechat", "contact", "bank", "card", "idcard", "金额", "成本", "报价", "预算",
        "底价", "电话", "手机", "邮箱", "微信", "联系", "账户", "银行",
    ];
    if SENSITIVE_KEYWORDS.iter().any(|kw| lower.contains(kw)) {
        return true;
    }
    if text.contains('@') && text.contains('.') {
        return true;
    }
    if text.contains('¥') || text.contains('￥') || text.contains('$') {
        return true;
    }
    // 连续 11 位数字（疑似手机号/证件号）
    let mut digits = 0usize;
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            digits += 1;
            if digits >= 11 {
                return true;
            }
        } else {
            digits = 0;
        }
    }
    false
}

fn sanitize_template_text(input: &str) -> String {
    let (without_paths, _) = redact_embedded_paths(input);
    let mut out_tokens = Vec::new();
    for token in without_paths.split_whitespace() {
        if looks_like_absolute_path(token) {
            out_tokens.push("[已脱敏路径]");
        } else if token.contains('@') && token.contains('.') {
            out_tokens.push("[已脱敏联系方式]");
        } else if token.contains('¥') || token.contains('￥') || token.contains('$') {
            out_tokens.push("[已脱敏金额]");
        } else {
            // 检查是否为纯数字长串（手机号等）
            let digit_count = token.chars().filter(char::is_ascii_digit).count();
            if digit_count >= 11 && digit_count == token.chars().count() {
                out_tokens.push("[已脱敏联系方式]");
            } else {
                out_tokens.push(token);
            }
        }
    }
    out_tokens.join(" ")
}

fn validate_template_dir(dir: &str) -> bool {
    if dir.is_empty()
        || dir.starts_with('/')
        || dir.starts_with('\\')
        || dir.contains('\\')
        || looks_like_absolute_path(dir)
    {
        return false;
    }
    for seg in dir.split('/') {
        if seg.is_empty()
            || seg == "."
            || seg == ".."
            || seg.ends_with(' ')
            || seg.ends_with('.')
            || seg.chars().any(|c| {
                c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\\')
            })
        {
            return false;
        }
    }
    true
}

fn extract_canvas_skeleton(nodes: &[CanvasNode], edges: &[CanvasEdge]) -> CanvasSkeleton {
    let effective_map = resolve_effective_visibility(nodes);
    let mut included_ids: HashSet<&str> = HashSet::new();
    let mut skeleton_nodes: Vec<CanvasSkeletonNode> = Vec::new();

    for node in nodes {
        if !node.authorized {
            continue;
        }
        let eff = effective_map
            .get(&node.id)
            .map_or(node.visibility, |entry| entry.effective);
        // 模板提取绝不带出 Private 或 Internal 节点
        if eff != Visibility::Public {
            continue;
        }
        included_ids.insert(node.id.as_str());
    }

    for node in nodes {
        if !included_ids.contains(node.id.as_str()) {
            continue;
        }
        let has_real_file = node.source_path.is_some() || is_file_like_node_kind(&node.kind);
        let clean_title = if has_real_file {
            format!("[文件占位] {}", sanitize_template_text(&node.title))
        } else {
            sanitize_template_text(&node.title)
        };
        let parent_id = node
            .parent_id
            .as_deref()
            .filter(|pid| included_ids.contains(pid))
            .map(ToOwned::to_owned);

        skeleton_nodes.push(CanvasSkeletonNode {
            id: node.id.clone(),
            parent_id,
            title: clean_title,
            kind: if has_real_file {
                "placeholder".to_owned()
            } else {
                node.kind.clone()
            },
            is_placeholder: has_real_file,
            placeholder_hint: if has_real_file {
                Some("原文件引用已在提取模板时剥离，请在新项目中重新关联".to_owned())
            } else {
                None
            },
            x: node.x,
            y: node.y,
            style: node.style.clone(),
        });
    }

    let skeleton_edges: Vec<CanvasEdge> = edges
        .iter()
        .filter(|e| {
            included_ids.contains(e.from_id.as_str()) && included_ids.contains(e.to_id.as_str())
        })
        .map(|e| CanvasEdge {
            id: e.id.clone(),
            from_id: e.from_id.clone(),
            to_id: e.to_id.clone(),
            label: e.label.as_deref().map(sanitize_template_text),
            kind: e.kind.clone(),
        })
        .collect();

    CanvasSkeleton {
        nodes: skeleton_nodes,
        edges: skeleton_edges,
    }
}

/// E04 从画布提取去敏后的画布模板（默认剥离真实文件引用、绝对路径、内部备注与私密节点）。
pub fn extract_canvas_template(
    name: &str,
    nodes: &[CanvasNode],
    edges: &[CanvasEdge],
) -> Result<TemplatePackage, ProjectError> {
    let clean_name = validate_topic(name)?;
    let skeleton = extract_canvas_skeleton(nodes, edges);

    Ok(TemplatePackage {
        version: TEMPLATE_FORMAT_VERSION,
        kind: TemplateKind::Canvas,
        name: clean_name.to_owned(),
        stripped_real_files: true,
        stripped_sensitive_fields: true,
        directories: Vec::new(),
        stages: Vec::new(),
        field_definitions: Vec::new(),
        canvas_skeleton: Some(skeleton),
        default_todos: Vec::new(),
        rule_structures: Vec::new(),
        preserved_placeholders: Vec::new(),
    })
}

/// E04 将画布模板应用到另一项目，生成独立节点 ID 并保留结构、连线、样式及过期/文件引用占位。
pub fn apply_canvas_template(
    pkg: &TemplatePackage,
    id_prefix: &str,
) -> Result<AppliedCanvasTemplate, ProjectError> {
    if pkg.version > TEMPLATE_FORMAT_VERSION {
        return Err(ProjectError::NewerFormat);
    }
    if pkg.version == 0 {
        return Err(ProjectError::InvalidProject);
    }
    let Some(skeleton) = pkg.canvas_skeleton.as_ref() else {
        return Err(ProjectError::InvalidProject);
    };

    let prefix = id_prefix.trim();
    if prefix.is_empty() || prefix.chars().any(char::is_control) {
        return Err(ProjectError::InvalidName);
    }

    let mut id_map: HashMap<&str, String> = HashMap::with_capacity(skeleton.nodes.len());
    for (idx, node) in skeleton.nodes.iter().enumerate() {
        id_map.insert(node.id.as_str(), format!("{prefix}-node-{}", idx + 1));
    }

    let mut nodes = Vec::with_capacity(skeleton.nodes.len());
    let mut placeholder_node_ids = Vec::new();

    for sk_node in &skeleton.nodes {
        let new_id = id_map[sk_node.id.as_str()].clone();
        let new_parent = sk_node
            .parent_id
            .as_deref()
            .and_then(|pid| id_map.get(pid).cloned());
        if sk_node.is_placeholder {
            placeholder_node_ids.push(new_id.clone());
        }
        let mut node = CanvasNode::new(new_id, sk_node.title.clone());
        node.parent_id = new_parent;
        node.kind = sk_node.kind.clone();
        node.summary = sk_node.placeholder_hint.clone();
        node.x = sk_node.x;
        node.y = sk_node.y;
        node.style = sk_node.style.clone();
        nodes.push(node);
    }

    let mut edges = Vec::new();
    for (idx, edge) in skeleton.edges.iter().enumerate() {
        if let (Some(from_id), Some(to_id)) = (
            id_map.get(edge.from_id.as_str()),
            id_map.get(edge.to_id.as_str()),
        ) {
            edges.push(CanvasEdge {
                id: format!("{prefix}-edge-{}", idx + 1),
                from_id: from_id.clone(),
                to_id: to_id.clone(),
                label: edge.label.clone(),
                kind: edge.kind.clone(),
            });
        }
    }

    Ok(AppliedCanvasTemplate {
        nodes,
        edges,
        placeholder_node_ids,
    })
}

/// E06 从现有项目提取去敏后的项目模板。
///
/// 默认强制执行：
/// - `stripped_real_files: true`（剥离全部真实文件引用与绝对路径）；
/// - `stripped_sensitive_fields: true`（剥离联系方式、金额、成本等敏感字段值，仅保留字段定义）；
/// - 排除所有私密/内部目录、私密/内部画布节点与私密待办；
/// - 保留阶段、自定义字段定义、安全目录结构、画布骨架、默认待办、规则结构（强制关闭自动执行）
///   与未接通外部引用的安全占位。
pub fn extract_project_template(
    source: &ProjectTemplateSource,
) -> Result<TemplatePackage, ProjectError> {
    let clean_name = validate_topic(&source.name)?;

    // 1. 仅保留公开且合法相对路径的目录结构
    let mut directories = Vec::new();
    let mut seen_dirs = HashSet::new();
    for dir in &source.directories {
        if dir.visibility != Visibility::Public {
            continue;
        }
        let trimmed = dir.relative_path.trim().trim_end_matches('/');
        if validate_template_dir(trimmed) && seen_dirs.insert(trimmed.to_owned()) {
            directories.push(trimmed.to_owned());
        }
    }

    // 2. 阶段定义按顺序保留
    let mut stages = source.stages.clone();
    stages.sort_by_key(|s| s.order);

    // 3. 字段定义仅保留 schema（绝不带出具体字段值，哪怕字段未显式标 sensitive）
    let field_definitions: Vec<TemplateFieldDefinition> = source
        .fields
        .iter()
        .map(|f| {
            let safe_options: Vec<String> = if f.sensitive
                || is_sensitive_text(&f.key)
                || is_sensitive_text(&f.label)
                || is_sensitive_text(&f.field_type)
            {
                Vec::new()
            } else {
                f.options
                    .iter()
                    .map(|opt| sanitize_template_text(opt))
                    .collect()
            };
            TemplateFieldDefinition {
                key: f.key.clone(),
                label: f.label.clone(),
                field_type: f.field_type.clone(),
                required: f.required,
                options: safe_options,
            }
        })
        .collect();

    // 4. 画布骨架（若源项目无画布节点则保持 None，兼容最小契约）
    let canvas_skeleton = if source.canvas_nodes.is_empty() {
        None
    } else {
        Some(extract_canvas_skeleton(
            &source.canvas_nodes,
            &source.canvas_edges,
        ))
    };

    // 5. 默认待办（排除私密与内部待办，剥离真实文件路径与联系人）
    let default_todos: Vec<TemplateTodo> = source
        .todos
        .iter()
        .filter(|t| t.visibility == Visibility::Public)
        .map(|t| TemplateTodo {
            title: sanitize_template_text(&t.title),
            stage: t.stage.clone(),
            priority: t.priority.clone(),
        })
        .collect();

    // 6. 规则结构（强制关闭 auto_execute，剥离规则条件中可能混入的绝对路径）
    let rule_structures: Vec<TemplateRuleStructure> = source
        .rules
        .iter()
        .map(|r| TemplateRuleStructure {
            id: r.id.clone(),
            name: sanitize_template_text(&r.name),
            condition_expr: sanitize_template_text(&r.condition_expr),
            action_kind: r.action_kind.clone(),
            auto_execute: false,
        })
        .collect();

    // 7. 未接通的审查、资料引用转为安全占位，不静默丢弃且绝不暴露私密与真实路径
    let preserved_placeholders: Vec<TemplatePlaceholder> = source
        .external_references
        .iter()
        .filter(|r| r.visibility == Visibility::Public)
        .map(|r| TemplatePlaceholder {
            kind: r.kind.clone(),
            label: sanitize_template_text(&r.label),
            reason: "外部引用已在模板提取时转为占位，应用模板后可按需重新关联".to_owned(),
        })
        .collect();

    Ok(TemplatePackage {
        version: TEMPLATE_FORMAT_VERSION,
        kind: TemplateKind::Project,
        name: clean_name.to_owned(),
        stripped_real_files: true,
        stripped_sensitive_fields: true,
        directories,
        stages,
        field_definitions,
        canvas_skeleton,
        default_todos,
        rule_structures,
        preserved_placeholders,
    })
}

/// 将模板包序列化为版本化 `.fwtemplate` JSON 字节。
pub fn export_template_json(pkg: &TemplatePackage) -> Result<Vec<u8>, ProjectError> {
    if pkg.version == 0 || pkg.version > TEMPLATE_FORMAT_VERSION {
        return Err(if pkg.version > TEMPLATE_FORMAT_VERSION {
            ProjectError::NewerFormat
        } else {
            ProjectError::InvalidProject
        });
    }
    validate_topic(&pkg.name)?;
    serde_json::to_vec_pretty(pkg).map_err(|_| ProjectError::StorageError)
}

/// 将 `.fwtemplate` 排他写入本地文件（绝不覆盖已有文件）。
pub fn export_template_exclusive(
    pkg: &TemplatePackage,
    dest_dir: &Path,
    filename: &str,
) -> Result<PathBuf, ProjectError> {
    if filename.is_empty()
        || filename.len() > 255
        || filename == "."
        || filename == ".."
        || filename.ends_with(' ')
        || filename.ends_with('.')
        || filename.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
    {
        return Err(ProjectError::InvalidName);
    }

    let bytes = export_template_json(pkg)?;
    let dir_meta = fs::symlink_metadata(dest_dir)?;
    if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
        return Err(ProjectError::InvalidProject);
    }

    let target = dest_dir.join(filename);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(|err| {
            if err.kind() == io::ErrorKind::AlreadyExists {
                ProjectError::AlreadyExists
            } else {
                err.into()
            }
        })?;

    if let Err(err) = file.write_all(&bytes).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&target);
        return Err(err.into());
    }
    Ok(target)
}

/// 导入并校验 `.fwtemplate` JSON。
///
/// 安全保证：
/// - 未知高版本拒绝导入并返回 `ProjectError::NewerFormat`；
/// - 校验模板名称与目录相对路径安全（拒绝路径穿越与绝对路径）；
/// - 强制将所有规则 `auto_execute` 重置为 `false`，绝不因导入自动执行任何规则。
pub fn import_template_json(bytes: &[u8]) -> Result<ImportedTemplate, ProjectError> {
    let header: TemplateHeader =
        serde_json::from_slice(bytes).map_err(|_| ProjectError::InvalidProject)?;
    if header.version > TEMPLATE_FORMAT_VERSION {
        return Err(ProjectError::NewerFormat);
    }
    if header.version == 0 {
        return Err(ProjectError::InvalidProject);
    }

    let mut pkg: TemplatePackage =
        serde_json::from_slice(bytes).map_err(|_| ProjectError::InvalidProject)?;
    validate_topic(&pkg.name)?;

    for dir in &pkg.directories {
        if !validate_template_dir(dir) {
            return Err(ProjectError::InvalidName);
        }
    }

    // 强制关闭全部规则的自动执行标记，确保导入模板只登记结构、零自动执行。
    for rule in &mut pkg.rule_structures {
        rule.auto_execute = false;
    }

    let pending_rule_confirmation = pkg.rule_structures.len();
    let placeholder_count = pkg.preserved_placeholders.len()
        + pkg
            .canvas_skeleton
            .as_ref()
            .map_or(0, |s| s.nodes.iter().filter(|n| n.is_placeholder).count());

    Ok(ImportedTemplate {
        package: pkg,
        rules_executed: false,
        pending_rule_confirmation,
        placeholder_count,
    })
}

/// 项目模板只交换相对天数，不保存来源项目的实际日期。
pub fn template_offset(base: &str, date: &str) -> Result<i64, ProjectError> {
    use crate::work::date_util::parse_iso_date_days;
    Ok(parse_iso_date_days(date)? - parse_iso_date_days(base)?)
}
pub fn template_date(base: &str, offset: i64) -> Result<String, ProjectError> {
    use crate::work::date_util::{civil_from_days, format_ymd, parse_iso_date_days};
    let days = parse_iso_date_days(base)?
        .checked_add(offset)
        .filter(|d| (0..=2_932_896).contains(d))
        .ok_or(ProjectError::InvalidMetadata)?;
    let (y, m, d) = civil_from_days(days);
    Ok(format_ymd(y, m, d))
}

#[cfg(test)]
mod tests {
    #[test]
    fn relative_project_dates_preserve_leap_days_and_reject_out_of_range_shifts() {
        let offset = template_offset("2028-02-26", "2028-03-08").unwrap();
        assert_eq!(offset, 11);
        assert_eq!(template_date("2029-02-26", offset).unwrap(), "2029-03-09");
        assert_eq!(template_date("2028-03-01", -1).unwrap(), "2028-02-29");
        assert!(template_offset("2027-02-29", "2028-03-01").is_err());
        assert!(template_date("1970-01-01", -1).is_err());
        assert!(template_date("9999-12-31", 1).is_err());
        assert!(template_date("2028-03-01", i64::MAX).is_err());
    }

    use super::*;
    use serde_json::Value;

    #[test]
    fn matches_templates_work_v1_template_package_contract() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../../tests/templates-work-v1.json")).unwrap();
        let source = ProjectTemplateSource {
            name: "建筑方案标准模板".into(),
            directories: vec![
                ProjectDirectoryInput {
                    relative_path: "01-设计图纸".into(),
                    visibility: Visibility::Public,
                },
                ProjectDirectoryInput {
                    relative_path: "02-审查意见".into(),
                    visibility: Visibility::Public,
                },
                ProjectDirectoryInput {
                    relative_path: "03-对外交付".into(),
                    visibility: Visibility::Public,
                },
                ProjectDirectoryInput {
                    relative_path: "99-私密财务底稿".into(),
                    visibility: Visibility::Private,
                },
            ],
            ..ProjectTemplateSource::default()
        };

        let pkg = extract_project_template(&source).unwrap();
        assert_eq!(
            serde_json::to_value(&pkg).unwrap(),
            fixture["templatePackage"]
        );
    }

    #[test]
    fn strips_real_files_paths_contacts_and_amounts_when_extracting_project_template() {
        let mut pub_topic = CanvasNode::new("t1", "方案主线");
        pub_topic.x = 100;
        pub_topic.y = 60;

        let mut file_node = CanvasNode::new("f1", "总平图纸.dwg");
        file_node.parent_id = Some("t1".into());
        file_node.kind = "file".into();
        file_node.source_path = Some("/Users/owner/Clients/secret-project/总平图纸.dwg".into());
        file_node.internal_notes = Some("内部复核底价 ¥1200000".into());

        let mut priv_node = CanvasNode::new("p1", "私密合同底价");
        priv_node.visibility = Visibility::Private;

        let source = ProjectTemplateSource {
            name: "工程咨询模板".into(),
            directories: vec![
                ProjectDirectoryInput {
                    relative_path: "01-图纸".into(),
                    visibility: Visibility::Public,
                },
                ProjectDirectoryInput {
                    relative_path: "/Users/owner/escaped".into(),
                    visibility: Visibility::Public,
                },
                ProjectDirectoryInput {
                    relative_path: "../escape".into(),
                    visibility: Visibility::Public,
                },
            ],
            stages: vec![
                TemplateStage {
                    name: "施工图".into(),
                    order: 2,
                    color: Some("#2563eb".into()),
                },
                TemplateStage {
                    name: "方案".into(),
                    order: 1,
                    color: Some("#16a34a".into()),
                },
            ],
            fields: vec![
                ProjectFieldInput {
                    key: "contract_amount".into(),
                    label: "合同金额".into(),
                    field_type: "currency".into(),
                    required: true,
                    sensitive: true,
                    value: Some("¥3,850,000".into()),
                    options: vec![],
                },
                ProjectFieldInput {
                    key: "client_phone".into(),
                    label: "甲方联系电话".into(),
                    field_type: "text".into(),
                    required: false,
                    sensitive: false, // 即使调用方漏标 sensitive，也不带出值
                    value: Some("13800138000 / boss@client.example".into()),
                    options: vec!["13800138000".into()],
                },
            ],
            canvas_nodes: vec![pub_topic, file_node, priv_node],
            canvas_edges: vec![CanvasEdge {
                id: "e1".into(),
                from_id: "t1".into(),
                to_id: "f1".into(),
                label: Some("包含图纸".into()),
                kind: "hierarchy".into(),
            }],
            todos: vec![
                ProjectTodoInput {
                    title: "联系 13800138000 确认 /Users/owner/doc.pdf 定稿".into(),
                    stage: Some("方案".into()),
                    priority: "high".into(),
                    visibility: Visibility::Public,
                    linked_file_path: Some("/Users/owner/doc.pdf".into()),
                    assignee_contact: Some("boss@client.example".into()),
                },
                ProjectTodoInput {
                    title: "私密结算审批".into(),
                    stage: Some("施工图".into()),
                    priority: "high".into(),
                    visibility: Visibility::Private,
                    linked_file_path: None,
                    assignee_contact: None,
                },
            ],
            rules: vec![ProjectRuleInput {
                id: "r1".into(),
                name: "自动归档图纸".into(),
                condition_expr: "ext=dwg".into(),
                action_kind: "suggest_tag".into(),
                auto_execute: true, // 提取后必须被强制改为 false
            }],
            external_references: vec![
                ProjectReferenceInput {
                    kind: "standard".into(),
                    label: "建筑防火规范 GB50016".into(),
                    visibility: Visibility::Public,
                    source_path: Some("/Volumes/NAS/standards/gb50016.pdf".into()),
                },
                ProjectReferenceInput {
                    kind: "review".into(),
                    label: "私密内部审计意见".into(),
                    visibility: Visibility::Private,
                    source_path: None,
                },
            ],
        };

        let pkg = extract_project_template(&source).unwrap();
        assert!(pkg.stripped_real_files);
        assert!(pkg.stripped_sensitive_fields);
        assert_eq!(pkg.directories, vec!["01-图纸"]);
        assert_eq!(pkg.stages[0].name, "方案");
        assert_eq!(pkg.stages[1].name, "施工图");
        assert_eq!(pkg.field_definitions.len(), 2);
        assert_eq!(pkg.default_todos.len(), 1);
        assert_eq!(pkg.rule_structures.len(), 1);
        assert!(!pkg.rule_structures[0].auto_execute);
        assert_eq!(pkg.preserved_placeholders.len(), 1);

        let raw = export_template_json(&pkg).unwrap();
        let text = String::from_utf8(raw.clone()).unwrap();
        assert!(!text.contains("/Users/owner/"));
        assert!(!text.contains("/Volumes/NAS/"));
        assert!(!text.contains("3,850,000"));
        assert!(!text.contains("1200000"));
        assert!(!text.contains("13800138000"));
        assert!(!text.contains("boss@client.example"));
        assert!(!text.contains("私密合同底价"));
        assert!(!text.contains("私密结算审批"));
        assert!(!text.contains("私密内部审计意见"));

        // 导入校验：规则不自动执行，保留占位计数
        let imported = import_template_json(&raw).unwrap();
        assert!(!imported.rules_executed);
        assert_eq!(imported.pending_rule_confirmation, 1);
        assert!(!imported.package.rule_structures[0].auto_execute);
        assert_eq!(imported.placeholder_count, 2); // 1 个外部引用占位 + 1 个文件节点占位
    }

    #[test]
    fn rejects_newer_template_format_and_disables_auto_execute_on_import() {
        let future = r#"{"version": 2, "kind": "project", "name": "未来模板", "strippedRealFiles": true, "strippedSensitiveFields": true, "directories": []}"#.as_bytes();
        assert_eq!(
            import_template_json(future).unwrap_err(),
            ProjectError::NewerFormat
        );

        // 即使外部篡改 .fwtemplate 把 autoExecute 改成 true，导入也必须强制复位为 false
        let tampered = r#"{
          "version": 1,
          "kind": "project",
          "name": "外部导入模板",
          "strippedRealFiles": true,
          "strippedSensitiveFields": true,
          "directories": ["01-收文"],
          "ruleStructures": [{
            "id": "r-ext",
            "name": "外部规则",
            "conditionExpr": "ext=pdf",
            "actionKind": "move",
            "autoExecute": true
          }]
        }"#
        .as_bytes();
        let imported = import_template_json(tampered).unwrap();
        assert!(!imported.rules_executed);
        assert!(!imported.package.rule_structures[0].auto_execute);
    }

    #[test]
    fn canvas_template_applies_to_new_project_with_fresh_ids_and_placeholders() {
        let mut root = CanvasNode::new("orig-root", "项目导图");
        root.style = Some("theme-pine".into());
        let mut file_ref = CanvasNode::new("orig-file", "施工合同.pdf");
        file_ref.parent_id = Some("orig-root".into());
        file_ref.kind = "fileReference".into();
        file_ref.source_path = Some("C:\\Secret\\施工合同.pdf".into());

        let pkg = extract_canvas_template(
            "通用评审画布",
            &[root, file_ref],
            &[CanvasEdge {
                id: "orig-e1".into(),
                from_id: "orig-root".into(),
                to_id: "orig-file".into(),
                label: Some("依据".into()),
                kind: "reference".into(),
            }],
        )
        .unwrap();

        let applied = apply_canvas_template(&pkg, "proj-b").unwrap();
        assert_eq!(applied.nodes.len(), 2);
        assert_eq!(applied.edges.len(), 1);
        assert_eq!(applied.placeholder_node_ids.len(), 1);
        assert!(applied.nodes.iter().all(|n| n.id.starts_with("proj-b-")));
        assert!(applied.nodes.iter().all(|n| n.source_path.is_none()));
        assert_eq!(applied.edges[0].from_id, applied.nodes[0].id);
        assert_eq!(applied.edges[0].to_id, applied.nodes[1].id);
    }

    #[test]
    fn export_template_exclusive_never_overwrites_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let pkg =
            extract_canvas_template("唯一模板", &[CanvasNode::new("n1", "主干")], &[]).unwrap();

        let path = export_template_exclusive(&pkg, dir.path(), "tpl.fwtemplate").unwrap();
        let original = fs::read(&path).unwrap();

        let err = export_template_exclusive(&pkg, dir.path(), "tpl.fwtemplate").unwrap_err();
        assert_eq!(err, ProjectError::AlreadyExists);
        assert_eq!(fs::read(&path).unwrap(), original);
    }
}
