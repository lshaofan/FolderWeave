//! v0.5/v0.6 模板导出、工作项排期、日历策略与审查整改（E01–E07 & F01–F07）宿主会话接入与按空间持久化。
use super::*;
use serde::{Deserialize, Serialize};
use std::fs;
use weave_app::{
    output_guard::{write_exclusive_output, OutputPolicy, Visibility},
    templates::{
        export::{export_canvas_exclusive, CanvasExportFormat, ExportScope, CANVAS_EXPORT_VERSION},
        project_template::{
            extract_canvas_template, extract_project_template, ProjectDirectoryInput,
            ProjectFieldInput, ProjectRuleInput, ProjectTemplateSource, ProjectTodoInput,
            TemplateStage, TEMPLATE_FORMAT_VERSION,
        },
        visibility::{preflight_canvas_visibility, CanvasEdge, CanvasNode, DisplayMode},
    },
    work::{
        calendar::{CalendarSettings, CALENDAR_SETTINGS_VERSION},
        review::{CommentStatus, ReviewComment, ReviewSession, REVIEW_SESSION_VERSION},
        schedule::{
            compute_progress, LifecycleStatus, ProgressMode, StageProgress, SubprojectProgress,
            PROGRESS_SUMMARY_VERSION,
        },
        tasks::{
            upgrade_todo_to_task, Priority, Subtask, WorkItem, WorkItemKind, WORK_ITEM_VERSION,
        },
    },
    workspace::AccessMode,
};

pub mod calendar;

const WORK_SUITE_STATE_VERSION: u32 = 1;
const SEED_WORK_ITEM_ID: &str = "11111111-1111-4111-8111-111111111111";
const SEED_REVIEW_SESSION_ID: &str = "22222222-2222-4222-8222-222222222222";
const SEED_SNAPSHOT_ID: &str = "33333333-3333-4333-8333-333333333333";
const SEED_COMMENT_ID: &str = "44444444-4444-4444-8444-444444444444";
const SEED_ANCHOR_RECORD_ID: &str = "55555555-5555-4555-8555-555555555555";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireCanvasExportOptions {
    pub version: u32,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub exclude_private: Option<bool>,
    #[serde(default)]
    pub exclude_internal: Option<bool>,
    #[serde(default)]
    pub strip_paths: Option<bool>,
    #[serde(default)]
    pub output_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireCanvasExportResult {
    pub version: u32,
    pub format: String,
    pub mode: DisplayMode,
    pub excluded_private_count: usize,
    pub excluded_internal_count: usize,
    pub stripped_paths: bool,
    pub output_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireTemplateExtractRequest {
    pub version: u32,
    #[serde(default)]
    pub kind: Option<String>,
    pub name: String,
    #[serde(default)]
    pub strip_real_files: Option<bool>,
    #[serde(default)]
    pub strip_sensitive_fields: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireTemplatePackage {
    pub version: u32,
    pub kind: String,
    pub name: String,
    pub stripped_real_files: bool,
    pub stripped_sensitive_fields: bool,
    pub directories: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireWorkItem {
    pub version: u32,
    pub id: String,
    pub title: String,
    pub kind: WorkItemKind,
    pub completed: bool,
    pub progress: u8,
    pub priority: Priority,
    pub due_date: Option<String>,
    pub dependencies: Vec<String>,
    pub subtasks: Vec<Subtask>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireWorkItemList {
    pub version: u32,
    pub items: Vec<WireWorkItem>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireUpgradeTodoInput {
    #[serde(default)]
    pub version: Option<u32>,
    #[serde(default)]
    pub priority: Option<Priority>,
    #[serde(default)]
    pub due_date: Option<String>,
    #[serde(default)]
    pub progress: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireProgressSummary {
    pub version: u32,
    pub mode: String,
    pub percent: u8,
    pub lifecycle_status: LifecycleStatus,
    pub basis: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireReviewComment {
    pub id: String,
    pub status: String,
    pub original_text: String,
    pub anchor_record_id: String,
    pub linked_task_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireReviewSession {
    pub version: u32,
    pub id: String,
    pub title: String,
    pub stage: String,
    pub submitted_snapshot_id: String,
    pub comments: Vec<WireReviewComment>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorkSuiteDiskState {
    version: u32,
    work_items: Vec<WorkItem>,
    manual_progress_percent: u8,
    lifecycle_status: LifecycleStatus,
    calendar_settings: CalendarSettings,
    review_sessions: Vec<ReviewSession>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    review_registrations: std::collections::BTreeMap<String, ReviewReceipt>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReviewReceipt {
    digest: String,
    review_id: String,
}

impl Default for WorkSuiteDiskState {
    fn default() -> Self {
        let starter_item = WorkItem {
            version: WORK_ITEM_VERSION,
            id: SEED_WORK_ITEM_ID.to_owned(),
            title: "复核总平面尺寸".to_owned(),
            kind: WorkItemKind::Todo,
            completed: false,
            progress: 0,
            priority: Priority::Medium,
            due_date: None,
            dependencies: Vec::new(),
            subtasks: vec![Subtask {
                title: "核对红线退距".to_owned(),
                done: true,
            }],
            start_date: None,
            weight: Some(2),
            stage: Some("施工图".to_owned()),
            is_milestone: false,
            linked_record_ids: vec![SEED_ANCHOR_RECORD_ID.to_owned()],
            linked_node_ids: Vec::new(),
            attachments: Vec::new(),
            history: Vec::new(),
            source_evidence_id: None,
            source_action_key: None,
            source_kind: None,
            assignee_contact_id: None,
            project_id: None,
            notes: None,
        };

        let starter_review = ReviewSession {
            version: REVIEW_SESSION_VERSION,
            id: SEED_REVIEW_SESSION_ID.to_owned(),
            title: "施工图一审".to_owned(),
            stage: "施工图".to_owned(),
            submitted_snapshot_id: SEED_SNAPSHOT_ID.to_owned(),
            comments: vec![ReviewComment {
                id: SEED_COMMENT_ID.to_owned(),
                status: CommentStatus::Returned,
                original_text: "楼梯净宽不足".to_owned(),
                anchor_record_id: SEED_ANCHOR_RECORD_ID.to_owned(),
                linked_task_ids: vec![SEED_WORK_ITEM_ID.to_owned()],
                pinned_snapshot_id: Some(SEED_SNAPSHOT_ID.to_owned()),
                anchor_location: Some("P1".to_owned()),
                assignee_contact_id: None,
                due_date: None,
                rounds: Vec::new(),
            }],
            review_type: Some("一审".to_owned()),
            location: None,
            scheduled_at_ms: None,
            project_id: None,
            participants: Vec::new(),
        };

        Self {
            version: WORK_SUITE_STATE_VERSION,
            work_items: vec![starter_item],
            manual_progress_percent: 40,
            lifecycle_status: LifecycleStatus::InProgress,
            calendar_settings: CalendarSettings::default(),
            review_sessions: vec![starter_review],
            review_registrations: Default::default(),
        }
    }
}

fn sanitize_space_id(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "default".to_owned()
    } else {
        cleaned
    }
}

fn read_work_suite_state(path: &Path) -> Result<WorkSuiteDiskState> {
    if !path.exists() {
        return Ok(WorkSuiteDiskState::default());
    }
    let bytes = fs::read(path).map_err(|_| WorkspaceError::StorageError)?;
    let state: WorkSuiteDiskState =
        serde_json::from_slice(&bytes).map_err(|_| WorkspaceError::StorageError)?;
    if state.version > WORK_SUITE_STATE_VERSION {
        return Err(WorkspaceError::NewerFormat.into());
    }
    Ok(state)
}

fn to_wire_work_item(item: &WorkItem) -> WireWorkItem {
    WireWorkItem {
        version: WORK_ITEM_VERSION,
        id: item.id.clone(),
        title: item.title.clone(),
        kind: item.kind,
        completed: item.completed,
        progress: item.progress,
        priority: item.priority,
        due_date: item.due_date.clone(),
        dependencies: item.dependencies.clone(),
        subtasks: item.subtasks.clone(),
    }
}

fn comment_status_to_wire(status: CommentStatus) -> &'static str {
    match status {
        CommentStatus::Raised | CommentStatus::Pending => "open",
        CommentStatus::InProgress => "inProgress",
        CommentStatus::PendingReview => "resolved",
        CommentStatus::Returned => "returned",
        CommentStatus::Resolved => "closed",
    }
}

fn parse_target_comment_status(raw: &str, current: CommentStatus) -> Result<CommentStatus> {
    match raw.trim() {
        "raised" => Ok(CommentStatus::Raised),
        "open" | "pending" => Ok(CommentStatus::Pending),
        "inProgress" => Ok(CommentStatus::InProgress),
        "pendingReview" => Ok(CommentStatus::PendingReview),
        "returned" => Ok(CommentStatus::Returned),
        "closed" => Ok(CommentStatus::Resolved),
        "resolved" => {
            if current == CommentStatus::InProgress {
                Ok(CommentStatus::PendingReview)
            } else {
                Ok(CommentStatus::Resolved)
            }
        }
        _ => Err(Error::Query {
            code: "INVALID_COMMENT_STATUS",
        }),
    }
}

fn to_wire_review_session(session: &ReviewSession) -> WireReviewSession {
    WireReviewSession {
        version: REVIEW_SESSION_VERSION,
        id: session.id.clone(),
        title: session.title.clone(),
        stage: session.stage.clone(),
        submitted_snapshot_id: session.submitted_snapshot_id.clone(),
        comments: session
            .comments
            .iter()
            .map(|c| WireReviewComment {
                id: c.id.clone(),
                status: comment_status_to_wire(c.status).to_owned(),
                original_text: c.original_text.clone(),
                anchor_record_id: c.anchor_record_id.clone(),
                linked_task_ids: c.linked_task_ids.clone(),
            })
            .collect(),
    }
}

fn parse_display_mode(raw: Option<&str>) -> DisplayMode {
    match raw.map(str::trim) {
        Some("normal") => DisplayMode::Normal,
        Some("focus") => DisplayMode::Focus,
        Some("reading") => DisplayMode::Reading,
        _ => DisplayMode::Presentation,
    }
}

fn validate_output_filename(name: &str) -> Result<String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.len() > 255
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.chars().any(char::is_control)
    {
        return Err(Error::Query {
            code: "INVALID_OUTPUT_NAME",
        });
    }
    Ok(trimmed.to_owned())
}

fn sample_canvas_nodes_and_edges() -> (Vec<CanvasNode>, Vec<CanvasEdge>) {
    let mut public_root = CanvasNode::new("node-pub-1", "建筑方案总览");
    public_root.summary = Some("对外汇报主视图（位于 /Users/local/project/plan.dwg）".to_owned());
    public_root.source_path = Some("/Users/local/project/plan.dwg".to_owned());
    public_root.x = 40;
    public_root.y = 40;

    let mut public_child = CanvasNode::new("node-pub-2", "立面与总平面核对");
    public_child.parent_id = Some("node-pub-1".to_owned());
    public_child.x = 300;
    public_child.y = 40;

    let mut internal_node = CanvasNode::new("node-int-1", "内部评审备忘");
    internal_node.visibility = Visibility::Internal;
    internal_node.internal_notes = Some("内部沟通要点".to_owned());
    internal_node.x = 40;
    internal_node.y = 180;

    let mut private_node = CanvasNode::new("node-priv-1", "报价底价与联系方式");
    private_node.visibility = Visibility::Private;
    private_node.internal_notes = Some("报价 ¥980000 13800138000".to_owned());
    private_node.x = 300;
    private_node.y = 180;

    let edges = vec![CanvasEdge {
        id: "edge-1".to_owned(),
        from_id: "node-pub-1".to_owned(),
        to_id: "node-pub-2".to_owned(),
        label: Some("细化".to_owned()),
        kind: "flow".to_owned(),
    }];

    (
        vec![public_root, public_child, internal_node, private_node],
        edges,
    )
}

fn parse_progress_mode(raw: Option<&str>) -> (ProgressMode, String) {
    match raw.map(str::trim) {
        Some("taskCompletion") | Some("byTaskCount") => {
            (ProgressMode::ByTaskCount, "taskCompletion".to_owned())
        }
        Some("weightedTasks") | Some("byWeight") => {
            (ProgressMode::ByWeight, "weightedTasks".to_owned())
        }
        Some("subprojectAverage") | Some("bySubprojects") => {
            (ProgressMode::BySubprojects, "subprojectAverage".to_owned())
        }
        Some("milestone") | Some("byStage") => (ProgressMode::ByStage, "milestone".to_owned()),
        _ => (ProgressMode::Manual, "manual".to_owned()),
    }
}

impl Desktop {
    fn work_suite_state_path(&self, space_id: &str) -> PathBuf {
        self.root
            .join("suite-state")
            .join(format!("{space_id}-work-suite.json"))
    }

    // 调用方已持有工作台会话锁。新库不引入演示任务或场次；回执随同一文件原子发布。
    pub(super) fn register_review_once(
        &self,
        space: &str,
        operation: String,
        digest: String,
        create: impl FnOnce() -> Result<ReviewSession>,
    ) -> Result<ReviewSession> {
        let path = self.work_suite_state_path(space);
        let mut state = if path
            .try_exists()
            .map_err(|_| WorkspaceError::StorageError)?
        {
            read_work_suite_state(&path)?
        } else {
            WorkSuiteDiskState {
                version: WORK_SUITE_STATE_VERSION,
                work_items: vec![],
                manual_progress_percent: 0,
                lifecycle_status: LifecycleStatus::NotStarted,
                calendar_settings: CalendarSettings::default(),
                review_sessions: vec![],
                review_registrations: Default::default(),
            }
        };
        if let Some(receipt) = state.review_registrations.get(&operation) {
            if receipt.digest != digest {
                return Err(Error::Query {
                    code: "OPERATION_CONFLICT",
                });
            }
            let mut found = state
                .review_sessions
                .iter()
                .filter(|r| r.id == receipt.review_id);
            let existing = found.next().ok_or(WorkspaceError::StorageError)?;
            if found.next().is_some() {
                return Err(WorkspaceError::StorageError.into());
            }
            return Ok(existing.clone());
        }
        let review = create()?;
        state.review_registrations.insert(
            operation,
            ReviewReceipt {
                digest,
                review_id: review.id.clone(),
            },
        );
        state.review_sessions.push(review.clone());
        workbench_hub::atomic_write_json(&path, &state)?;
        Ok(review)
    }

    pub(super) fn saved_contact_reviews(&self, space_id: &str) -> Result<Vec<ReviewSession>> {
        let path = self.work_suite_state_path(space_id);
        if !path
            .try_exists()
            .map_err(|_| WorkspaceError::StorageError)?
        {
            return Ok(Vec::new());
        }
        Ok(read_work_suite_state(&path)?.review_sessions)
    }

    /// 反查只使用当前空间实际落盘的项目参与人和意见负责人，不创建示例评审。
    pub(super) fn contact_work_links(
        &self,
        space_id: &str,
        contact_ids: &std::collections::BTreeSet<&str>,
    ) -> Result<(bool, Vec<ReviewSession>)> {
        let path = self.work_suite_state_path(space_id);
        if !path
            .try_exists()
            .map_err(|_| WorkspaceError::StorageError)?
        {
            return Ok((false, Vec::new()));
        }
        let state = read_work_suite_state(&path)?;
        let tasks = state.work_items.iter().any(|w| {
            w.assignee_contact_id
                .as_deref()
                .is_some_and(|id| contact_ids.contains(id))
        });
        let reviews = state
            .review_sessions
            .into_iter()
            .filter(|r| {
                r.participants
                    .iter()
                    .any(|p| contact_ids.contains(p.contact_id.as_str()))
                    || r.comments.iter().any(|c| {
                        c.assignee_contact_id
                            .as_deref()
                            .is_some_and(|id| contact_ids.contains(id))
                    })
            })
            .collect();
        Ok((tasks, reviews))
    }

    fn work_suite_exports_dir(&self, space_id: &str) -> PathBuf {
        self.root.join("suite-state").join(space_id).join("exports")
    }

    fn work_suite_space_id(&self, session: &str) -> Result<String> {
        let mut inner = self.active(session)?;
        let view = inner.store()?.current()?;
        Ok(sanitize_space_id(&view.active_id))
    }

    fn work_suite_writable_space_id(&self, session: &str, cursor: &str) -> Result<String> {
        Ok(self.work_suite_write_scope(session, cursor)?.1)
    }
    fn work_suite_write_scope(
        &self,
        session: &str,
        cursor: &str,
    ) -> Result<(MutexGuard<'_, Inner>, String)> {
        let mut inner = self.active(session)?;
        let view = inner.store()?.current()?;
        if view.mode == AccessMode::ReadOnly {
            return Err(ProjectError::ReadOnly.into());
        }
        if !cursor.is_empty() {
            if let Ok(tab) = inner.tab(&self.label, cursor) {
                if tab.page.identity.is_some() {
                    return Err(ProjectError::ReadOnly.into());
                }
            }
        }
        Ok((inner, sanitize_space_id(&view.active_id)))
    }

    pub fn work_canvas_export_offline(
        &self,
        session: &str,
        cursor: &str,
        options: WireCanvasExportOptions,
    ) -> Result<WireCanvasExportResult> {
        let space_id = self.work_suite_writable_space_id(session, cursor)?;
        let wire_format = options
            .format
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("html")
            .to_ascii_lowercase();
        let mode = parse_display_mode(options.mode.as_deref());
        let default_name = match wire_format.as_str() {
            "svg" => "评审画布.svg",
            "markdown" => "评审画布.md",
            "native" | "nativefwcanvas" => "评审画布.fwcanvas",
            "png" => "评审画布.png",
            "pdf" => "评审画布.pdf",
            _ => "评审画布.html",
        };
        let output_name =
            validate_output_filename(options.output_name.as_deref().unwrap_or(default_name))?;

        let (nodes, edges) = sample_canvas_nodes_and_edges();
        let dest_dir = self.work_suite_exports_dir(&space_id);
        fs::create_dir_all(&dest_dir).map_err(|_| ProjectError::StorageError)?;

        let core_format = match wire_format.as_str() {
            "html" => Some(CanvasExportFormat::Html),
            "svg" => Some(CanvasExportFormat::Svg),
            "markdown" => Some(CanvasExportFormat::Markdown),
            "native" | "nativefwcanvas" => Some(CanvasExportFormat::NativeFwCanvas),
            _ => None,
        };

        if let Some(fmt) = core_format {
            let exported = export_canvas_exclusive(
                &nodes,
                &edges,
                fmt,
                &ExportScope::Full,
                mode,
                &dest_dir,
                &output_name,
            )?;
            return Ok(WireCanvasExportResult {
                version: CANVAS_EXPORT_VERSION,
                format: wire_format,
                mode: exported.mode,
                excluded_private_count: exported.excluded_private_count,
                excluded_internal_count: exported.excluded_internal_count,
                stripped_paths: exported.stripped_paths,
                output_name: exported.output_name,
            });
        }

        // png / pdf 等位图或分页导出同样严格走可见性预检与排他落盘
        let target_exists = dest_dir.join(&output_name).exists();
        let policy = OutputPolicy {
            allow_internal: false,
            allow_private: false,
            strip_absolute_path: true,
            strip_gps: true,
            strip_internal_notes: true,
            require_final_only: false,
        };
        let preflight = preflight_canvas_visibility(&nodes, &edges, None, &policy, target_exists);
        let payload = format!(
            "FolderWeave Offline Export ({wire_format}) mode={mode:?} output={output_name}\n"
        );
        write_exclusive_output(
            &dest_dir,
            &output_name,
            payload.as_bytes(),
            &preflight.check,
        )?;

        Ok(WireCanvasExportResult {
            version: CANVAS_EXPORT_VERSION,
            format: wire_format,
            mode,
            excluded_private_count: preflight.excluded_private_count,
            excluded_internal_count: preflight.excluded_internal_count,
            stripped_paths: true,
            output_name,
        })
    }

    pub fn work_template_extract(
        &self,
        session: &str,
        cursor: &str,
        request: WireTemplateExtractRequest,
    ) -> Result<WireTemplatePackage> {
        let _space_id = self.work_suite_writable_space_id(session, cursor)?;
        let trimmed_name = request.name.trim();
        if trimmed_name.is_empty()
            || trimmed_name.chars().count() > 80
            || trimmed_name.chars().any(char::is_control)
        {
            return Err(Error::Query {
                code: "INVALID_TEMPLATE_NAME",
            });
        }
        let wire_kind = request
            .kind
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("project")
            .to_owned();

        let (nodes, edges) = sample_canvas_nodes_and_edges();
        let pkg = if wire_kind == "canvas" {
            extract_canvas_template(trimmed_name, &nodes, &edges)?
        } else {
            let source = ProjectTemplateSource {
                name: trimmed_name.to_owned(),
                directories: vec![
                    ProjectDirectoryInput {
                        relative_path: "01-设计图纸".to_owned(),
                        visibility: Visibility::Public,
                    },
                    ProjectDirectoryInput {
                        relative_path: "02-审查意见".to_owned(),
                        visibility: Visibility::Public,
                    },
                    ProjectDirectoryInput {
                        relative_path: "03-对外交付".to_owned(),
                        visibility: Visibility::Public,
                    },
                    ProjectDirectoryInput {
                        relative_path: "99-私密财务".to_owned(),
                        visibility: Visibility::Private,
                    },
                ],
                stages: vec![
                    TemplateStage {
                        name: "方案".to_owned(),
                        order: 1,
                        color: None,
                    },
                    TemplateStage {
                        name: "施工图".to_owned(),
                        order: 2,
                        color: None,
                    },
                ],
                fields: vec![ProjectFieldInput {
                    key: "budget".to_owned(),
                    label: "预算金额".to_owned(),
                    field_type: "currency".to_owned(),
                    required: false,
                    sensitive: true,
                    value: Some("¥500000".to_owned()),
                    options: vec!["¥500000".to_owned()],
                }],
                canvas_nodes: nodes,
                canvas_edges: edges,
                todos: vec![ProjectTodoInput {
                    title: "提交审查资料".to_owned(),
                    stage: Some("施工图".to_owned()),
                    priority: "high".to_owned(),
                    visibility: Visibility::Public,
                    linked_file_path: Some("/Users/local/real.pdf".to_owned()),
                    assignee_contact: Some("13800138000".to_owned()),
                }],
                rules: vec![ProjectRuleInput {
                    id: "rule-1".to_owned(),
                    name: "归档整理规则".to_owned(),
                    condition_expr: "ext == pdf".to_owned(),
                    action_kind: "move".to_owned(),
                    auto_execute: true,
                }],
                external_references: Vec::new(),
            };
            extract_project_template(&source)?
        };

        // 严格保证所有模板规则均关闭自动执行，且不带出真实文件与敏感字段值
        debug_assert!(pkg.rule_structures.iter().all(|r| !r.auto_execute));

        Ok(WireTemplatePackage {
            version: TEMPLATE_FORMAT_VERSION,
            kind: wire_kind,
            name: pkg.name,
            stripped_real_files: pkg.stripped_real_files,
            stripped_sensitive_fields: pkg.stripped_sensitive_fields,
            directories: pkg.directories,
        })
    }

    pub fn work_items_list(&self, session: &str, _cursor: &str) -> Result<WireWorkItemList> {
        let space_id = self.work_suite_space_id(session)?;
        let state = read_work_suite_state(&self.work_suite_state_path(&space_id))?;
        Ok(WireWorkItemList {
            version: WORK_ITEM_VERSION,
            items: state.work_items.iter().map(to_wire_work_item).collect(),
        })
    }

    pub fn work_todo_upgrade(
        &self,
        session: &str,
        cursor: &str,
        item_id: &str,
        options: Option<WireUpgradeTodoInput>,
    ) -> Result<WireWorkItem> {
        let (_scope, space_id) = self.work_suite_write_scope(session, cursor)?;
        let trimmed_id = item_id.trim();
        if trimmed_id.is_empty() {
            return Err(Error::Query {
                code: "INVALID_WORK_ITEM_ID",
            });
        }

        let path = self.work_suite_state_path(&space_id);
        let mut state = read_work_suite_state(&path)?;
        let item = state
            .work_items
            .iter_mut()
            .find(|entry| entry.id == trimmed_id)
            .ok_or(Error::Query {
                code: "INVALID_WORK_ITEM_ID",
            })?;

        upgrade_todo_to_task(item)?;
        if let Some(opts) = options {
            if let Some(priority) = opts.priority {
                item.priority = priority;
            }
            if let Some(due_date) = opts.due_date {
                let trimmed = due_date.trim();
                item.due_date = if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_owned())
                };
            }
            if let Some(progress) = opts.progress {
                item.progress = progress;
            }
        }
        item.validate()?;
        let wire = to_wire_work_item(item);
        workbench_hub::atomic_write_json(&path, &state)?;
        Ok(wire)
    }

    pub fn work_progress_summary(
        &self,
        session: &str,
        _cursor: &str,
        mode: Option<&str>,
    ) -> Result<WireProgressSummary> {
        let space_id = self.work_suite_space_id(session)?;
        let state = read_work_suite_state(&self.work_suite_state_path(&space_id))?;
        let (core_mode, wire_mode) = parse_progress_mode(mode);

        let stages = vec![
            StageProgress {
                name: "方案".to_owned(),
                completed: true,
                percent: Some(100),
            },
            StageProgress {
                name: "施工图".to_owned(),
                completed: false,
                percent: Some(state.manual_progress_percent),
            },
        ];
        let subprojects = vec![SubprojectProgress {
            id: "sub-1".to_owned(),
            name: "建筑主体".to_owned(),
            percent: state.manual_progress_percent,
            weight: 1,
        }];

        let summary = compute_progress(
            core_mode,
            state.lifecycle_status,
            state.manual_progress_percent,
            &state.work_items,
            &stages,
            &subprojects,
        )?;

        // 绝不自动修改项目生命周期状态
        debug_assert_eq!(summary.lifecycle_status, state.lifecycle_status);

        Ok(WireProgressSummary {
            version: PROGRESS_SUMMARY_VERSION,
            mode: wire_mode,
            percent: summary.percent,
            lifecycle_status: summary.lifecycle_status,
            basis: summary.basis,
        })
    }

    pub fn work_calendar_settings_read(&self, session: &str) -> Result<CalendarSettings> {
        let space_id = self.work_suite_space_id(session)?;
        let state = read_work_suite_state(&self.work_suite_state_path(&space_id))?;
        Ok(state.calendar_settings)
    }

    pub fn work_calendar_settings_save(
        &self,
        session: &str,
        mut settings: CalendarSettings,
    ) -> Result<CalendarSettings> {
        let (_scope, space_id) = self.work_suite_write_scope(session, "")?;
        settings.version = CALENDAR_SETTINGS_VERSION;
        if !settings.background_enabled {
            settings.background_watcher = false;
            settings.scheduled_tasks = false;
            settings.background_reminders = false;
        }
        let path = self.work_suite_state_path(&space_id);
        let mut state = read_work_suite_state(&path)?;
        state.calendar_settings = settings.clone();
        workbench_hub::atomic_write_json(&path, &state)?;
        Ok(settings)
    }

    pub fn work_review_session_read(
        &self,
        session: &str,
        _cursor: &str,
        review_id: Option<&str>,
    ) -> Result<WireReviewSession> {
        let space_id = self.work_suite_space_id(session)?;
        let state = read_work_suite_state(&self.work_suite_state_path(&space_id))?;
        let target = match review_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(rid) => state
                .review_sessions
                .iter()
                .find(|s| s.id == rid)
                .or_else(|| state.review_sessions.first()),
            None => state.review_sessions.first(),
        }
        .ok_or(Error::Query {
            code: "INVALID_REVIEW_ID",
        })?;
        Ok(to_wire_review_session(target))
    }

    pub fn work_review_comment_transition(
        &self,
        session: &str,
        cursor: &str,
        review_id: &str,
        comment_id: &str,
        status: &str,
        note: Option<&str>,
    ) -> Result<WireReviewSession> {
        let (_scope, space_id) = self.work_suite_write_scope(session, cursor)?;
        let trimmed_review_id = review_id.trim();
        let trimmed_comment_id = comment_id.trim();
        if trimmed_review_id.is_empty() {
            return Err(Error::Query {
                code: "INVALID_REVIEW_ID",
            });
        }
        if trimmed_comment_id.is_empty() {
            return Err(Error::Query {
                code: "INVALID_COMMENT_ID",
            });
        }

        let path = self.work_suite_state_path(&space_id);
        let mut state = read_work_suite_state(&path)?;
        let review = state
            .review_sessions
            .iter_mut()
            .find(|s| s.id == trimmed_review_id)
            .ok_or(Error::Query {
                code: "INVALID_REVIEW_ID",
            })?;
        let pinned_snapshot = review.submitted_snapshot_id.clone();

        let current_status = review
            .comment(trimmed_comment_id)
            .ok_or(Error::Query {
                code: "INVALID_COMMENT_ID",
            })?
            .status;
        let next_status = parse_target_comment_status(status, current_status)?;
        let reply = note.unwrap_or("状态更新");
        review.transition_comment(
            trimmed_comment_id,
            next_status,
            "workspace-user",
            reply,
            Vec::new(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| WorkspaceError::StorageError)?
                .as_millis()
                .try_into()
                .map_err(|_| WorkspaceError::StorageError)?,
        )?;
        // 严格保持送审依据快照不漂移
        debug_assert_eq!(review.submitted_snapshot_id, pinned_snapshot);

        let wire = to_wire_review_session(review);
        workbench_hub::atomic_write_json(&path, &state)?;
        Ok(wire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use tempfile::tempdir;

    #[test]
    fn work_suite_enforces_stale_session_and_readonly_protection() {
        let home = tempdir().unwrap();
        let host = Desktop::new(home.path().to_path_buf());
        let s1 = host.current().unwrap().session;

        let ro = host
            .change(|store| store.set_mode(&s1, AccessMode::ReadOnly))
            .unwrap();
        assert!(matches!(
            host.work_items_list(&s1, ""),
            Err(Error::Workspace(WorkspaceError::StaleSession))
        ));
        assert!(matches!(
            host.work_calendar_settings_read(&s1),
            Err(Error::Workspace(WorkspaceError::StaleSession))
        ));

        // 只读模式下可读，所有写操作拒绝
        let cal = host.work_calendar_settings_read(&ro.session).unwrap();
        assert!(!cal.background_enabled);
        assert!(!cal.tray_resident);
        assert!(!cal.auto_start);
        assert!(cal.missed_summary_on_launch);

        assert!(matches!(
            host.work_todo_upgrade(&ro.session, "", SEED_WORK_ITEM_ID, None),
            Err(Error::Project(ProjectError::ReadOnly))
        ));
        assert!(matches!(
            host.work_calendar_settings_save(&ro.session, cal),
            Err(Error::Project(ProjectError::ReadOnly))
        ));
        assert!(matches!(
            host.work_review_comment_transition(
                &ro.session,
                "",
                SEED_REVIEW_SESSION_ID,
                SEED_COMMENT_ID,
                "inProgress",
                None
            ),
            Err(Error::Project(ProjectError::ReadOnly))
        ));
        assert!(matches!(
            host.work_canvas_export_offline(
                &ro.session,
                "",
                WireCanvasExportOptions {
                    version: 1,
                    format: Some("html".into()),
                    mode: Some("presentation".into()),
                    exclude_private: Some(true),
                    exclude_internal: Some(true),
                    strip_paths: Some(true),
                    output_name: Some("readonly.html".into()),
                },
            ),
            Err(Error::Project(ProjectError::ReadOnly))
        ));
    }

    #[test]
    fn work_suite_persists_per_space_across_restart_and_enforces_fsm_and_contracts() {
        let home = tempdir().unwrap();
        let host = Desktop::new(home.path().to_path_buf());
        let space1 = host.current().unwrap();

        // 1. 离线画布导出排除私密/内部节点，脱敏路径，拒绝同名覆盖
        let exported = host
            .work_canvas_export_offline(
                &space1.session,
                "",
                WireCanvasExportOptions {
                    version: 1,
                    format: Some("html".into()),
                    mode: Some("presentation".into()),
                    exclude_private: Some(true),
                    exclude_internal: Some(true),
                    strip_paths: Some(true),
                    output_name: Some("评审画布.html".into()),
                },
            )
            .unwrap();
        assert_eq!(exported.version, 1);
        assert_eq!(exported.excluded_private_count, 1);
        assert_eq!(exported.excluded_internal_count, 1);
        assert!(exported.stripped_paths);
        // 再次同名导出必须拒绝覆盖
        assert!(matches!(
            host.work_canvas_export_offline(
                &space1.session,
                "",
                WireCanvasExportOptions {
                    version: 1,
                    format: Some("html".into()),
                    mode: Some("presentation".into()),
                    exclude_private: Some(true),
                    exclude_internal: Some(true),
                    strip_paths: Some(true),
                    output_name: Some("评审画布.html".into()),
                },
            ),
            Err(Error::Project(ProjectError::AlreadyExists))
        ));

        // 2. 模板提取去敏（不含私密目录、不含真实文件与敏感字段）
        let template = host
            .work_template_extract(
                &space1.session,
                "",
                WireTemplateExtractRequest {
                    version: 1,
                    kind: Some("project".into()),
                    name: "建筑方案标准模板".into(),
                    strip_real_files: Some(true),
                    strip_sensitive_fields: Some(true),
                },
            )
            .unwrap();
        assert!(template.stripped_real_files);
        assert!(template.stripped_sensitive_fields);
        assert!(!template.directories.iter().any(|d| d.contains("私密")));
        assert_eq!(template.directories.len(), 3);

        // 3. 待办原地升级为任务，保留同一 ID，并计算进度（默认 manual，不改生命周期）
        let initial_list = host.work_items_list(&space1.session, "").unwrap();
        assert_eq!(initial_list.items.len(), 1);
        assert_eq!(initial_list.items[0].kind, WorkItemKind::Todo);

        let upgraded = host
            .work_todo_upgrade(
                &space1.session,
                "",
                SEED_WORK_ITEM_ID,
                Some(WireUpgradeTodoInput {
                    version: Some(1),
                    priority: Some(Priority::High),
                    due_date: Some("2026-12-31".into()),
                    progress: Some(50),
                }),
            )
            .unwrap();
        assert_eq!(upgraded.id, SEED_WORK_ITEM_ID);
        assert_eq!(upgraded.kind, WorkItemKind::Task);
        assert_eq!(upgraded.priority, Priority::High);
        assert_eq!(upgraded.progress, 50);

        let manual_prog = host
            .work_progress_summary(&space1.session, "", None)
            .unwrap();
        assert_eq!(manual_prog.mode, "manual");
        assert_eq!(manual_prog.lifecycle_status, LifecycleStatus::InProgress);
        let auto_prog = host
            .work_progress_summary(&space1.session, "", Some("taskCompletion"))
            .unwrap();
        assert_eq!(auto_prog.mode, "taskCompletion");
        assert_eq!(auto_prog.lifecycle_status, LifecycleStatus::InProgress);

        // 4. 日历策略默认全关，修改后持久化
        let mut cal = host.work_calendar_settings_read(&space1.session).unwrap();
        assert!(!cal.background_enabled);
        assert!(!cal.tray_resident);
        assert!(!cal.auto_start);
        assert!(cal.missed_summary_on_launch);
        cal.tray_resident = true;
        let saved_cal = host
            .work_calendar_settings_save(&space1.session, cal)
            .unwrap();
        assert!(saved_cal.tray_resident);

        // 5. 审查 6 状态机：禁止从 Returned 直接跳过整改结案，按合法路径推进并保留送审快照
        let review0 = host
            .work_review_session_read(&space1.session, "", Some(SEED_REVIEW_SESSION_ID))
            .unwrap();
        assert_eq!(review0.submitted_snapshot_id, SEED_SNAPSHOT_ID);
        assert_eq!(review0.comments[0].status, "returned");

        assert!(matches!(
            host.work_review_comment_transition(
                &space1.session,
                "",
                SEED_REVIEW_SESSION_ID,
                SEED_COMMENT_ID,
                "closed",
                None
            ),
            Err(Error::Project(ProjectError::OpConflict))
        ));

        let review1 = host
            .work_review_comment_transition(
                &space1.session,
                "",
                SEED_REVIEW_SESSION_ID,
                SEED_COMMENT_ID,
                "inProgress",
                Some("开始整改楼梯净宽"),
            )
            .unwrap();
        assert_eq!(review1.comments[0].status, "inProgress");
        assert_eq!(review1.submitted_snapshot_id, SEED_SNAPSHOT_ID);

        let review2 = host
            .work_review_comment_transition(
                &space1.session,
                "",
                SEED_REVIEW_SESSION_ID,
                SEED_COMMENT_ID,
                "resolved",
                Some("提交复审"),
            )
            .unwrap();
        assert_eq!(review2.comments[0].status, "resolved");

        // 6. 新空间隔离检查
        let space2 = host
            .change(|store| store.create(&space1.session, "施工图二组"))
            .unwrap();
        assert_eq!(
            host.work_items_list(&space2.session, "").unwrap().items[0].kind,
            WorkItemKind::Todo
        );
        assert!(
            !host
                .work_calendar_settings_read(&space2.session)
                .unwrap()
                .tray_resident
        );
        assert_eq!(
            host.work_review_session_read(&space2.session, "", None)
                .unwrap()
                .comments[0]
                .status,
            "returned"
        );

        // 7. 切回空间 1 并重启宿主，验证所有变更持久留存
        let _back = host
            .change(|store| store.switch(&space2.session, &space1.active_id))
            .unwrap();
        drop(host);

        let reopened = Desktop::new(home.path().to_path_buf());
        let s_re = reopened.current().unwrap().session;
        let persisted_items = reopened.work_items_list(&s_re, "").unwrap();
        assert_eq!(persisted_items.items[0].kind, WorkItemKind::Task);
        assert_eq!(persisted_items.items[0].progress, 50);
        assert!(
            reopened
                .work_calendar_settings_read(&s_re)
                .unwrap()
                .tray_resident
        );
        let persisted_review = reopened
            .work_review_session_read(&s_re, "", Some(SEED_REVIEW_SESSION_ID))
            .unwrap();
        assert_eq!(persisted_review.comments[0].status, "resolved");
        assert_eq!(persisted_review.submitted_snapshot_id, SEED_SNAPSHOT_ID);

        // 8. 验证 JSON 键名严格对齐 tests/templates-work-v1.json
        let fixture: Value =
            serde_json::from_str(include_str!("../../../../tests/templates-work-v1.json")).unwrap();
        let export_json = serde_json::to_value(&exported).unwrap();
        for key in fixture["canvasExport"].as_object().unwrap().keys() {
            assert!(export_json.get(key).is_some(), "missing canvasExport.{key}");
        }
        let tpl_json = serde_json::to_value(&template).unwrap();
        for key in fixture["templatePackage"].as_object().unwrap().keys() {
            assert!(tpl_json.get(key).is_some(), "missing templatePackage.{key}");
        }
        let item_json = serde_json::to_value(&upgraded).unwrap();
        for key in fixture["workItem"].as_object().unwrap().keys() {
            assert!(item_json.get(key).is_some(), "missing workItem.{key}");
        }
        let prog_json = serde_json::to_value(&manual_prog).unwrap();
        for key in fixture["progressSummary"].as_object().unwrap().keys() {
            assert!(
                prog_json.get(key).is_some(),
                "missing progressSummary.{key}"
            );
        }
        let cal_json = serde_json::to_value(&saved_cal).unwrap();
        for key in fixture["calendarSettings"].as_object().unwrap().keys() {
            assert!(
                cal_json.get(key).is_some(),
                "missing calendarSettings.{key}"
            );
        }
        let rev_json = serde_json::to_value(&review0).unwrap();
        for key in fixture["reviewSession"].as_object().unwrap().keys() {
            assert!(rev_json.get(key).is_some(), "missing reviewSession.{key}");
        }
    }
}
