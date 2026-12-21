//! v0.7 知识库、双链图谱、外部 Markdown 目录与两库贯通核心模块（G03–G09）。
//!
//! 子模块划分：
//! - `blocks`：G03/G04 块编辑知识页、多级页面树（防循环）、项目知识提升与 Markdown 双向转换；
//! - `history`：G05 当前内容默认自动保存、周期自动备份默认关、命名版本比较、恢复前留底、回收站与异常草稿恢复；
//! - `graph_links`：G06 `[[目标页]]` 与 `@引用` 解析、反链索引、文件/项目反查及局部/全空间知识图谱；
//! - `external_md`：G07 外部 Markdown 默认只读、第三方配置目录保护与写回前 SHA-256 冲突检测；
//! - `export`：G08 整库排他导出（层级 Markdown + 附件副本 + 相对链接重写 + 完整性核验 + 有损降级清单）；
//! - `unified`：G09 跨项目文件、资料条目与知识页统一检索、引用反查（默认隔离 `Visibility::Private`）与知识转待办。

pub mod blocks;
pub mod export;
pub mod external_md;
pub mod graph_links;
pub mod history;
pub mod unified;

pub use blocks::{
    blocks_to_markdown, build_page_tree, check_block_attachments, markdown_to_blocks,
    page_to_markdown, promote_page_to_space, reorder_blocks, set_page_parent, slash_menu_items,
    validate_page, validate_page_hierarchy, AttachmentHealth, Block, BlockType, KnowledgePage,
    KnowledgeScope, MarkdownExport, MarkdownImport, PageTreeNode, SlashMenuItem,
    KNOWLEDGE_PAGE_VERSION, LOSSY_CALLOUT_DEGRADED, LOSSY_MEDIA_DEGRADED, LOSSY_TOGGLE_DEGRADED,
};
pub use export::{
    export_knowledge_bundle_exclusive, export_page_html, preview_export_lossy_conversions,
    verify_exported_bundle, ExportAttachment, KnowledgeBundleVerification, KnowledgeExportFormat,
    KnowledgeExportResult, KNOWLEDGE_EXPORT_VERSION,
};
pub use external_md::{
    delete_external_markdown, is_protected_config_path, list_external_markdown_files,
    read_external_markdown, sha256_hex, validate_external_rel_path, write_external_markdown,
    ExternalMarkdownConfig, ExternalMarkdownDoc, ExternalWriteConflict, ExternalWriteOutcome,
    ALWAYS_PROTECTED_CONFIG_DIRS, EXTERNAL_MARKDOWN_VERSION,
};
pub use graph_links::{
    extract_links_from_blocks, extract_mentions, extract_wiki_links, sync_page_link_counts,
    BacklinkEntry, ExtractedReferences, GraphNodeKind, GraphScope, KnowledgeGraph,
    KnowledgeGraphEdge, KnowledgeGraphNode, LinkIndex, LinkKind,
};
pub use history::{
    compare_version_snapshots, load_crash_draft_from_dir, persist_crash_draft_to_dir, BlockDiff,
    BlockDiffKind, CrashDraft, KnowledgeHistoryStore, KnowledgeVersion, RestoreOutcome,
    TrashedPage, VersionComparison, VersionKind, KNOWLEDGE_HISTORY_VERSION,
};
pub use unified::{
    extract_todos_from_page, reverse_lookup_unified, search_unified, KnowledgeTodoDraft,
    LibraryItemSummary, ProjectFileSummary, UnifiedHitKind, UnifiedReferenceLookup,
    UnifiedSearchHit, UnifiedSearchResult,
};

#[cfg(test)]
mod contract_tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn aligns_strictly_with_library_knowledge_v1_contract() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../../tests/library-knowledge-v1.json"))
                .unwrap();

        // 1. knowledgePage 双向契约完全对齐
        let mut page = KnowledgePage::new(
            "22222222-2222-4222-8222-222222222222",
            KnowledgeScope::Project,
            "设计规范核对笔记",
            vec![
                Block::heading("b1", 1, "消防疏散"),
                Block::paragraph("b2", "参见 [[民用建筑设计统一标准]] 与 @图纸"),
            ],
        );
        page.backlink_count = 1;
        page.history_count = 2;

        assert_eq!(
            serde_json::to_value(&page).unwrap(),
            fixture["knowledgePage"]
        );
        let parsed_page: KnowledgePage =
            serde_json::from_value(fixture["knowledgePage"].clone()).unwrap();
        assert_eq!(parsed_page, page);

        // 2. externalMarkdown 双向契约完全对齐（默认配置即严格匹配 Q77 冻结默认值）
        let ext_cfg = ExternalMarkdownConfig::default();
        assert_eq!(
            serde_json::to_value(&ext_cfg).unwrap(),
            fixture["externalMarkdown"]
        );
        let parsed_ext: ExternalMarkdownConfig =
            serde_json::from_value(fixture["externalMarkdown"].clone()).unwrap();
        assert_eq!(parsed_ext, ext_cfg);

        // 3. knowledgeExport 双向契约完全对齐（真实整库导出结果匹配 fixture）
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("bundle");
        let p1 = KnowledgePage::new(
            "p1",
            KnowledgeScope::Space,
            "民用建筑设计统一标准",
            vec![
                Block::heading("h1", 1, "消防疏散"),
                Block::toggle(
                    "t1",
                    "展开条文说明",
                    vec![Block::paragraph("t1-p", "详见 [[设计规范核对笔记]]")],
                ),
            ],
        );
        let p2 = KnowledgePage::new(
            "p2",
            KnowledgeScope::Project,
            "设计规范核对笔记",
            vec![
                Block::paragraph("p2-b1", "参见 [[民用建筑设计统一标准]]"),
                Block::attachment("p2-b2", "疏散图.png", "attachments/plan.png", None),
            ],
        );
        let att = ExportAttachment::public("att-1", "plan.png", b"PNG".to_vec());
        let export_result = export_knowledge_bundle_exclusive(&[p1, p2], &[att], &dest).unwrap();

        assert_eq!(
            serde_json::to_value(&export_result).unwrap(),
            fixture["knowledgeExport"]
        );
        let parsed_export: KnowledgeExportResult =
            serde_json::from_value(fixture["knowledgeExport"].clone()).unwrap();
        assert_eq!(parsed_export, export_result);
    }
}
