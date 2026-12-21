//! v0.5 模板、可见性与跨入口隐私隔离核心模块（E01–E07）。
//!
//! 子模块划分：
//! - `visibility`：E01 可见性向下继承与导出预检、E02 显示与全屏演示模式；
//! - `export`：E03 画布安全导出（SVG / 独立离线 HTML / Markdown / `.fwcanvas` v1）；
//! - `dir_template`：E05 批量创建目录模板（变量、日期、连续补零编号、嵌套、条件、预演与安全撤销）；
//! - `project_template`：E04 画布模板与 E06 项目模板（去敏提取、占位保留、版本化 `.fwtemplate` 校验）。

pub mod dir_template;
pub mod export;
pub mod project_template;
pub mod visibility;

#[cfg(test)]
mod isolation_tests;

pub use dir_template::{
    apply_batch_dirs, preview_batch_dirs, undo_batch_dirs, BatchDirApplyResult, BatchDirPreview,
    DirConflict, DirConflictKind, DirEntryKind, DirTemplate, DirTemplateNode, PlannedDirEntry,
    RepeatRange, DIR_TEMPLATE_VERSION, MAX_REPEAT_COUNT, MAX_TEMPLATE_PATH_LEN,
};
pub use export::{
    export_canvas_exclusive, import_fwcanvas_json, CanvasExportFormat, CanvasExportResult,
    ExportScope, FwCanvasDocument, SanitizedCanvasNode, CANVAS_EXPORT_VERSION,
    FWCANVAS_FORMAT_VERSION,
};
pub use project_template::{
    apply_canvas_template, export_template_exclusive, export_template_json,
    extract_canvas_template, extract_project_template, import_template_json, AppliedCanvasTemplate,
    CanvasSkeleton, CanvasSkeletonNode, ImportedTemplate, ProjectDirectoryInput, ProjectFieldInput,
    ProjectReferenceInput, ProjectRuleInput, ProjectTemplateSource, ProjectTodoInput,
    TemplateFieldDefinition, TemplateKind, TemplatePackage, TemplatePlaceholder,
    TemplateRuleStructure, TemplateStage, TemplateTodo, TEMPLATE_FORMAT_VERSION,
};
pub use visibility::{
    build_presentation_deck, preflight_canvas_visibility, preflight_visibility_check,
    resolve_effective_visibility, stricter_visibility, CanvasEdge, CanvasNode, DisplayMode,
    DisplaySessionState, EffectiveVisibility, OutputCheckResult, OutputItem, OutputPolicy,
    PresentationDeck, PresentationSlide, Visibility, VisibilityPreflight,
};
