//! G03/G04 块编辑知识页、多级页面树、项目知识提升与 Markdown 双向转换（Q20、Q74、Q76）。

use crate::knowledge::graph_links::extract_links_from_blocks;
use crate::output_guard::Visibility;
use crate::project::ProjectError;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

pub const KNOWLEDGE_PAGE_VERSION: u32 = 1;
pub const LOSSY_TOGGLE_DEGRADED: &str = "折叠块已降级为标准引用块";
pub const LOSSY_CALLOUT_DEGRADED: &str = "提示块已降级为标准引用块";
pub const LOSSY_MEDIA_DEGRADED: &str = "影音块已降级为附件链接";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KnowledgeScope {
    Project,
    Space,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BlockType {
    Heading,
    Paragraph,
    Quote,
    Checklist,
    Table,
    Code,
    Formula,
    Callout,
    Toggle,
    Attachment,
    Divider,
    Image,
    Audio,
    Video,
    BulletList,
    OrderedList,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Block {
    pub id: String,
    #[serde(rename = "type")]
    pub block_type: BlockType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    #[serde(default)]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub callout_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collapsed: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment_mime: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Block>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, String>,
}

impl Block {
    pub fn heading(id: impl Into<String>, level: u8, text: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            block_type: BlockType::Heading,
            level: Some(level),
            text: text.into(),
            checked: None,
            language: None,
            callout_kind: None,
            collapsed: None,
            rows: Vec::new(),
            attachment_path: None,
            attachment_name: None,
            attachment_mime: None,
            children: Vec::new(),
            metadata: BTreeMap::new(),
        }
    }

    pub fn paragraph(id: impl Into<String>, text: impl Into<String>) -> Self {
        Self::simple(id, BlockType::Paragraph, text)
    }

    pub fn quote(id: impl Into<String>, text: impl Into<String>) -> Self {
        Self::simple(id, BlockType::Quote, text)
    }

    pub fn checklist(id: impl Into<String>, text: impl Into<String>, checked: bool) -> Self {
        let mut block = Self::simple(id, BlockType::Checklist, text);
        block.checked = Some(checked);
        block
    }

    pub fn table(id: impl Into<String>, rows: Vec<Vec<String>>) -> Self {
        let mut block = Self::simple(id, BlockType::Table, "");
        block.rows = rows;
        block
    }

    pub fn code(
        id: impl Into<String>,
        language: impl Into<String>,
        text: impl Into<String>,
    ) -> Self {
        let mut block = Self::simple(id, BlockType::Code, text);
        let lang = language.into();
        if !lang.is_empty() {
            block.language = Some(lang);
        }
        block
    }

    pub fn formula(id: impl Into<String>, text: impl Into<String>) -> Self {
        Self::simple(id, BlockType::Formula, text)
    }

    pub fn callout(
        id: impl Into<String>,
        callout_kind: impl Into<String>,
        text: impl Into<String>,
    ) -> Self {
        let mut block = Self::simple(id, BlockType::Callout, text);
        block.callout_kind = Some(callout_kind.into());
        block
    }

    pub fn toggle(id: impl Into<String>, summary: impl Into<String>, children: Vec<Block>) -> Self {
        let mut block = Self::simple(id, BlockType::Toggle, summary);
        block.collapsed = Some(true);
        block.children = children;
        block
    }

    pub fn attachment(
        id: impl Into<String>,
        name: impl Into<String>,
        path: impl Into<String>,
        mime: Option<String>,
    ) -> Self {
        let name = name.into();
        let mut block = Self::simple(id, BlockType::Attachment, name.clone());
        block.attachment_name = Some(name);
        block.attachment_path = Some(path.into());
        block.attachment_mime = mime;
        block
    }

    pub fn divider(id: impl Into<String>) -> Self {
        Self::simple(id, BlockType::Divider, "")
    }

    pub fn simple(id: impl Into<String>, block_type: BlockType, text: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            block_type,
            level: None,
            text: text.into(),
            checked: None,
            language: None,
            callout_kind: None,
            collapsed: None,
            rows: Vec::new(),
            attachment_path: None,
            attachment_name: None,
            attachment_mime: None,
            children: Vec::new(),
            metadata: BTreeMap::new(),
        }
    }

    /// 递归收集该块及其子块、表格单元格中的全部纯文本片段。
    pub fn collect_plain_text(&self, out: &mut Vec<String>) {
        if !self.text.is_empty() {
            out.push(self.text.clone());
        }
        for row in &self.rows {
            for cell in row {
                if !cell.is_empty() {
                    out.push(cell.clone());
                }
            }
        }
        if let Some(name) = &self.attachment_name {
            if !name.is_empty() && name != &self.text {
                out.push(name.clone());
            }
        }
        for child in &self.children {
            child.collect_plain_text(out);
        }
    }
}

fn default_true() -> bool {
    true
}

fn is_true(value: &bool) -> bool {
    *value
}

fn default_public_visibility() -> Visibility {
    Visibility::Public
}

fn is_public_visibility(value: &Visibility) -> bool {
    *value == Visibility::Public
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgePage {
    pub version: u32,
    pub id: String,
    pub scope: KnowledgeScope,
    pub title: String,
    pub blocks: Vec<Block>,
    pub outgoing_links: Vec<String>,
    pub backlink_count: usize,
    pub history_count: usize,
    #[serde(default = "default_true")]
    pub auto_save_current: bool,
    #[serde(default)]
    pub auto_backup_enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_project_id: Option<String>,
    #[serde(
        default = "default_public_visibility",
        skip_serializing_if = "is_public_visibility"
    )]
    pub visibility: Visibility,
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub authorized: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted_at_ms: Option<u64>,
}

impl KnowledgePage {
    /// 创建 v1 知识页：默认开启当前内容自动保存，保持周期自动备份默认关闭（Q78）。
    pub fn new(
        id: impl Into<String>,
        scope: KnowledgeScope,
        title: impl Into<String>,
        blocks: Vec<Block>,
    ) -> Self {
        let outgoing_links = extract_links_from_blocks(&blocks).wiki_links;
        Self {
            version: KNOWLEDGE_PAGE_VERSION,
            id: id.into(),
            scope,
            title: title.into(),
            blocks,
            outgoing_links,
            backlink_count: 0,
            history_count: 1,
            auto_save_current: true,
            auto_backup_enabled: false,
            parent_id: None,
            project_id: None,
            source_project_id: None,
            visibility: Visibility::Public,
            authorized: true,
            tags: Vec::new(),
            updated_at_ms: None,
            deleted_at_ms: None,
        }
    }

    /// 重新扫描块内容并刷新出链列表。
    pub fn refresh_outgoing_links(&mut self) {
        self.outgoing_links = extract_links_from_blocks(&self.blocks).wiki_links;
    }

    /// 提取页面所有块的纯文本，用于搜索与摘要。
    pub fn plain_text(&self) -> String {
        let mut parts = Vec::new();
        for block in &self.blocks {
            block.collect_plain_text(&mut parts);
        }
        parts.join("\n")
    }
}

/// 统一斜杠菜单项（G04）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlashMenuItem {
    pub command: &'static str,
    pub label: &'static str,
    pub block_type: BlockType,
}

pub fn slash_menu_items() -> Vec<SlashMenuItem> {
    vec![
        SlashMenuItem {
            command: "/h1",
            label: "一级标题",
            block_type: BlockType::Heading,
        },
        SlashMenuItem {
            command: "/text",
            label: "正文段落",
            block_type: BlockType::Paragraph,
        },
        SlashMenuItem {
            command: "/quote",
            label: "引用",
            block_type: BlockType::Quote,
        },
        SlashMenuItem {
            command: "/todo",
            label: "待办清单",
            block_type: BlockType::Checklist,
        },
        SlashMenuItem {
            command: "/table",
            label: "表格",
            block_type: BlockType::Table,
        },
        SlashMenuItem {
            command: "/code",
            label: "代码块",
            block_type: BlockType::Code,
        },
        SlashMenuItem {
            command: "/math",
            label: "公式块",
            block_type: BlockType::Formula,
        },
        SlashMenuItem {
            command: "/callout",
            label: "提示块",
            block_type: BlockType::Callout,
        },
        SlashMenuItem {
            command: "/toggle",
            label: "折叠块",
            block_type: BlockType::Toggle,
        },
        SlashMenuItem {
            command: "/file",
            label: "附件",
            block_type: BlockType::Attachment,
        },
        SlashMenuItem {
            command: "/image",
            label: "图片",
            block_type: BlockType::Image,
        },
        SlashMenuItem {
            command: "/audio",
            label: "音频",
            block_type: BlockType::Audio,
        },
        SlashMenuItem {
            command: "/video",
            label: "视频",
            block_type: BlockType::Video,
        },
        SlashMenuItem {
            command: "/divider",
            label: "分割线",
            block_type: BlockType::Divider,
        },
    ]
}

/// 校验单个知识页的版本、标题与块结构。
pub fn validate_page(page: &KnowledgePage) -> Result<(), ProjectError> {
    if page.version > KNOWLEDGE_PAGE_VERSION {
        return Err(ProjectError::NewerFormat);
    }
    if page.version == 0 {
        return Err(ProjectError::InvalidMetadata);
    }
    let trimmed = page.title.trim();
    if trimmed.is_empty() || page.title.chars().any(char::is_control) {
        return Err(ProjectError::InvalidName);
    }
    if page.id.trim().is_empty() {
        return Err(ProjectError::InvalidMetadata);
    }
    for block in &page.blocks {
        validate_block(block)?;
    }
    Ok(())
}

fn validate_block(block: &Block) -> Result<(), ProjectError> {
    if block.id.trim().is_empty() {
        return Err(ProjectError::InvalidMetadata);
    }
    if block.block_type == BlockType::Heading {
        let level = block.level.unwrap_or(1);
        if !(1..=6).contains(&level) {
            return Err(ProjectError::InvalidMetadata);
        }
    }
    for child in &block.children {
        validate_block(child)?;
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageTreeNode {
    pub page_id: String,
    pub title: String,
    pub children: Vec<PageTreeNode>,
}

/// 校验多级页面父子结构：拒绝缺失父节点与任意环路（自环或多跳环）。
pub fn validate_page_hierarchy(pages: &[KnowledgePage]) -> Result<(), ProjectError> {
    let mut parent_map: HashMap<&str, Option<&str>> = HashMap::with_capacity(pages.len());
    for page in pages {
        if parent_map
            .insert(page.id.as_str(), page.parent_id.as_deref())
            .is_some()
        {
            return Err(ProjectError::AlreadyExists);
        }
    }

    for page in pages {
        let mut cursor = page.parent_id.as_deref();
        let mut seen: HashSet<&str> = HashSet::new();
        seen.insert(page.id.as_str());
        while let Some(pid) = cursor {
            if !seen.insert(pid) {
                return Err(ProjectError::ProjectCycle);
            }
            let Some(&next_parent) = parent_map.get(pid) else {
                return Err(ProjectError::MissingAncestor);
            };
            cursor = next_parent;
        }
    }
    Ok(())
}

/// 安全变更页面父级：提交前校验祖先存在性与防循环。
pub fn set_page_parent(
    pages: &mut [KnowledgePage],
    page_id: &str,
    new_parent_id: Option<&str>,
) -> Result<(), ProjectError> {
    let Some(idx) = pages.iter().position(|p| p.id == page_id) else {
        return Err(ProjectError::InvalidMetadata);
    };
    if let Some(pid) = new_parent_id {
        if pid == page_id {
            return Err(ProjectError::ProjectCycle);
        }
        if !pages.iter().any(|p| p.id == pid) {
            return Err(ProjectError::MissingAncestor);
        }
    }
    let old_parent = pages[idx].parent_id.clone();
    pages[idx].parent_id = new_parent_id.map(str::to_owned);
    if let Err(err) = validate_page_hierarchy(pages) {
        pages[idx].parent_id = old_parent;
        return Err(err);
    }
    Ok(())
}

/// 构建多级页面树（按输入顺序保留同级排序）。
pub fn build_page_tree(pages: &[KnowledgePage]) -> Result<Vec<PageTreeNode>, ProjectError> {
    validate_page_hierarchy(pages)?;
    let mut children_by_parent: HashMap<Option<&str>, Vec<&KnowledgePage>> = HashMap::new();
    for page in pages {
        children_by_parent
            .entry(page.parent_id.as_deref())
            .or_default()
            .push(page);
    }

    fn build_branch(
        parent: Option<&str>,
        children_by_parent: &HashMap<Option<&str>, Vec<&KnowledgePage>>,
    ) -> Vec<PageTreeNode> {
        let Some(items) = children_by_parent.get(&parent) else {
            return Vec::new();
        };
        items
            .iter()
            .map(|page| PageTreeNode {
                page_id: page.id.clone(),
                title: page.title.clone(),
                children: build_branch(Some(page.id.as_str()), children_by_parent),
            })
            .collect()
    }

    Ok(build_branch(None, &children_by_parent))
}

/// 拖拽重排知识页内的块顺序。
pub fn reorder_blocks(
    page: &mut KnowledgePage,
    from_index: usize,
    to_index: usize,
) -> Result<(), ProjectError> {
    if from_index >= page.blocks.len() || to_index >= page.blocks.len() {
        return Err(ProjectError::InvalidMetadata);
    }
    if from_index == to_index {
        return Ok(());
    }
    let block = page.blocks.remove(from_index);
    page.blocks.insert(to_index, block);
    Ok(())
}

/// Q20：将项目级知识页提升至工作空间公共库，保留来源项目关联且不破坏原有结构。
pub fn promote_page_to_space(
    page: &KnowledgePage,
    source_project_id: &str,
) -> Result<KnowledgePage, ProjectError> {
    validate_page(page)?;
    let trimmed_project = source_project_id.trim();
    if trimmed_project.is_empty() {
        return Err(ProjectError::InvalidMetadata);
    }
    let mut promoted = page.clone();
    promoted.scope = KnowledgeScope::Space;
    promoted.source_project_id = Some(
        page.source_project_id
            .clone()
            .or_else(|| page.project_id.clone())
            .unwrap_or_else(|| trimmed_project.to_owned()),
    );
    // 提升为工作空间公共知识后不再绑定单一项目作用域，但通过 source_project_id 保留来源追溯。
    promoted.project_id = None;
    promoted.parent_id = None;
    Ok(promoted)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkdownExport {
    pub markdown: String,
    pub lossy_conversions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkdownImport {
    pub title: String,
    pub blocks: Vec<Block>,
    pub outgoing_links: Vec<String>,
    pub lossy_conversions: Vec<String>,
}

fn push_unique_lossy(list: &mut Vec<String>, msg: &str) {
    if !list.iter().any(|existing| existing == msg) {
        list.push(msg.to_owned());
    }
}

/// 将块列表序列化为标准 Markdown，并记录所有有损降级说明。
pub fn blocks_to_markdown(blocks: &[Block]) -> MarkdownExport {
    let mut segments = Vec::new();
    let mut lossy_conversions = Vec::new();
    for block in blocks {
        segments.push(render_block_markdown(block, &mut lossy_conversions));
    }
    MarkdownExport {
        markdown: segments.join("\n\n"),
        lossy_conversions,
    }
}

/// 将知识页序列化为 Markdown。
pub fn page_to_markdown(page: &KnowledgePage) -> MarkdownExport {
    blocks_to_markdown(&page.blocks)
}

fn render_block_markdown(block: &Block, lossy: &mut Vec<String>) -> String {
    match block.block_type {
        BlockType::Heading => {
            let level = block.level.unwrap_or(1).clamp(1, 6) as usize;
            format!("{} {}", "#".repeat(level), block.text)
        }
        BlockType::Paragraph => block.text.clone(),
        BlockType::Quote => quote_lines(&block.text),
        BlockType::Checklist => {
            let mark = if block.checked.unwrap_or(false) {
                "x"
            } else {
                " "
            };
            format!("- [{mark}] {}", block.text)
        }
        BlockType::BulletList => format!("- {}", block.text),
        BlockType::OrderedList => format!("1. {}", block.text),
        BlockType::Table => render_table_markdown(block),
        BlockType::Code => {
            let lang = block.language.as_deref().unwrap_or("");
            format!("```{lang}\n{}\n```", block.text)
        }
        BlockType::Formula => format!("$$\n{}\n$$", block.text),
        BlockType::Callout => {
            push_unique_lossy(lossy, LOSSY_CALLOUT_DEGRADED);
            let kind = block
                .callout_kind
                .as_deref()
                .unwrap_or("NOTE")
                .to_ascii_uppercase();
            let mut body = format!("> [!{kind}]\n{}", quote_lines(&block.text));
            for child in &block.children {
                let child_md = render_block_markdown(child, lossy);
                body.push('\n');
                body.push_str(&quote_lines(&child_md));
            }
            body
        }
        BlockType::Toggle => {
            push_unique_lossy(lossy, LOSSY_TOGGLE_DEGRADED);
            let mut lines = vec![format!("> **{}**", block.text)];
            for child in &block.children {
                let child_md = render_block_markdown(child, lossy);
                lines.push(quote_lines(&child_md));
            }
            lines.join("\n>\n")
        }
        BlockType::Attachment => {
            let name = block
                .attachment_name
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(block.text.as_str());
            let path = block.attachment_path.as_deref().unwrap_or("");
            format!("[{name}]({path})")
        }
        BlockType::Image => {
            let alt = block
                .attachment_name
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(block.text.as_str());
            let path = block.attachment_path.as_deref().unwrap_or("");
            format!("![{alt}]({path})")
        }
        BlockType::Audio | BlockType::Video => {
            push_unique_lossy(lossy, LOSSY_MEDIA_DEGRADED);
            let name = block
                .attachment_name
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(block.text.as_str());
            let path = block.attachment_path.as_deref().unwrap_or("");
            format!("[{name}]({path})")
        }
        BlockType::Divider => "---".to_owned(),
    }
}

fn quote_lines(text: &str) -> String {
    if text.is_empty() {
        return ">".to_owned();
    }
    text.lines()
        .map(|line| format!("> {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn render_table_markdown(block: &Block) -> String {
    if block.rows.is_empty() {
        return block.text.clone();
    }
    let col_count = block.rows.iter().map(Vec::len).max().unwrap_or(0);
    if col_count == 0 {
        return block.text.clone();
    }
    let format_row = |cells: &[String]| -> String {
        let mut padded = Vec::with_capacity(col_count);
        for i in 0..col_count {
            padded.push(cells.get(i).map_or("", String::as_str));
        }
        format!("| {} |", padded.join(" | "))
    };
    let mut lines = Vec::with_capacity(block.rows.len() + 1);
    lines.push(format_row(&block.rows[0]));
    lines.push(format!("| {} |", vec!["---"; col_count].join(" | ")));
    for row in block.rows.iter().skip(1) {
        lines.push(format_row(row));
    }
    lines.join("\n")
}

/// 将标准 Markdown 反向解析为块结构，支持标题、代码、公式、表格、清单、提示块、折叠块与附件。
pub fn markdown_to_blocks(markdown: &str) -> MarkdownImport {
    let lines: Vec<&str> = markdown.lines().collect();
    let mut blocks = Vec::new();
    let mut lossy_conversions = Vec::new();
    let mut first_heading: Option<String> = None;
    let mut next_id = 1usize;
    let mut i = 0usize;

    let mut alloc_id = || {
        let id = format!("b{next_id}");
        next_id += 1;
        id
    };

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        // 1. 围栏代码块
        if let Some(rest) = trimmed.strip_prefix("```") {
            let lang = rest.trim().to_owned();
            i += 1;
            let mut code_lines = Vec::new();
            while i < lines.len() && !lines[i].trim().starts_with("```") {
                code_lines.push(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            blocks.push(Block::code(alloc_id(), lang, code_lines.join("\n")));
            continue;
        }

        // 2. 块级公式 $$ ... $$
        if trimmed == "$$" {
            i += 1;
            let mut formula_lines = Vec::new();
            while i < lines.len() && lines[i].trim() != "$$" {
                formula_lines.push(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            blocks.push(Block::formula(alloc_id(), formula_lines.join("\n")));
            continue;
        }

        // 3. HTML <details> 折叠块
        if trimmed.eq_ignore_ascii_case("<details>") {
            i += 1;
            let mut summary = String::new();
            let mut body_lines = Vec::new();
            while i < lines.len() && !lines[i].trim().eq_ignore_ascii_case("</details>") {
                let inner = lines[i].trim();
                if let Some(s) = inner
                    .strip_prefix("<summary>")
                    .and_then(|s| s.strip_suffix("</summary>"))
                {
                    summary = s.trim().to_owned();
                } else if !inner.is_empty() {
                    body_lines.push(lines[i]);
                }
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            let child_blocks = if body_lines.is_empty() {
                Vec::new()
            } else {
                vec![Block::paragraph(alloc_id(), body_lines.join("\n"))]
            };
            blocks.push(Block::toggle(alloc_id(), summary, child_blocks));
            continue;
        }

        // 4. 分割线
        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            blocks.push(Block::divider(alloc_id()));
            i += 1;
            continue;
        }

        // 5. 标题 # .. ######
        if let Some((level, text)) = parse_heading_line(trimmed) {
            if first_heading.is_none() && level == 1 {
                first_heading = Some(text.to_owned());
            }
            blocks.push(Block::heading(alloc_id(), level, text));
            i += 1;
            continue;
        }

        // 6. 表格（含分隔行）
        if trimmed.starts_with('|')
            && i + 1 < lines.len()
            && is_table_separator_line(lines[i + 1].trim())
        {
            let mut rows = vec![parse_table_row(trimmed)];
            i += 2;
            while i < lines.len() && lines[i].trim().starts_with('|') {
                rows.push(parse_table_row(lines[i].trim()));
                i += 1;
            }
            blocks.push(Block::table(alloc_id(), rows));
            continue;
        }

        // 7. 引用块 / 提示块（> [!KIND]）
        if trimmed.starts_with('>') {
            let mut q_lines = Vec::new();
            while i < lines.len() && lines[i].trim().starts_with('>') {
                let stripped = lines[i]
                    .trim()
                    .strip_prefix('>')
                    .unwrap_or("")
                    .trim_start_matches(' ');
                q_lines.push(stripped);
                i += 1;
            }
            if let Some(kind) = q_lines
                .first()
                .and_then(|first| first.strip_prefix("[!"))
                .and_then(|rest| rest.strip_suffix(']'))
                .filter(|k| !k.is_empty())
            {
                let body = q_lines[1..].join("\n");
                blocks.push(Block::callout(alloc_id(), kind.to_ascii_lowercase(), body));
            } else {
                blocks.push(Block::quote(alloc_id(), q_lines.join("\n")));
            }
            continue;
        }

        // 8. 清单项 - [ ] / - [x]
        if let Some((checked, text)) = parse_checklist_line(trimmed) {
            blocks.push(Block::checklist(alloc_id(), text, checked));
            i += 1;
            continue;
        }

        // 9. 无序列表
        if let Some(text) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            blocks.push(Block::simple(alloc_id(), BlockType::BulletList, text));
            i += 1;
            continue;
        }

        // 10. 有序列表
        if let Some(text) = parse_ordered_list_line(trimmed) {
            blocks.push(Block::simple(alloc_id(), BlockType::OrderedList, text));
            i += 1;
            continue;
        }

        // 11. 独立图片 ![alt](path)
        if let Some((alt, path)) = parse_standalone_image(trimmed) {
            let mut block = Block::simple(alloc_id(), BlockType::Image, alt);
            block.attachment_name = Some(alt.to_owned());
            block.attachment_path = Some(path.to_owned());
            blocks.push(block);
            i += 1;
            continue;
        }

        // 12. 独立附件链接 [name](path)
        if let Some((name, path)) = parse_standalone_link(trimmed) {
            if path.starts_with("attachments/")
                || path.starts_with("./attachments/")
                || path.starts_with("../attachments/")
            {
                blocks.push(Block::attachment(alloc_id(), name, path, None));
                i += 1;
                continue;
            }
        }

        // 13. 普通段落（合并连续非空非特殊行）
        let mut para_lines = vec![line];
        i += 1;
        while i < lines.len() {
            let next = lines[i].trim();
            if next.is_empty()
                || next.starts_with('#')
                || next.starts_with('>')
                || next.starts_with("```")
                || next == "$$"
                || next == "---"
                || next == "***"
                || next == "___"
                || parse_checklist_line(next).is_some()
                || next.starts_with("- ")
                || next.starts_with("* ")
                || parse_ordered_list_line(next).is_some()
                || next.starts_with('|')
                || next.eq_ignore_ascii_case("<details>")
            {
                break;
            }
            para_lines.push(lines[i]);
            i += 1;
        }
        let para_text = para_lines.join("\n");
        if para_text.contains("<script") {
            push_unique_lossy(&mut lossy_conversions, "已按纯文本保留内联 HTML 片段");
        }
        blocks.push(Block::paragraph(alloc_id(), para_text));
    }

    let outgoing_links = extract_links_from_blocks(&blocks).wiki_links;
    let title = first_heading.unwrap_or_else(|| "未命名知识页".to_owned());
    MarkdownImport {
        title,
        blocks,
        outgoing_links,
        lossy_conversions,
    }
}

fn parse_heading_line(line: &str) -> Option<(u8, &str)> {
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = line[hashes..].strip_prefix(' ')?;
    Some((hashes as u8, rest.trim()))
}

fn parse_checklist_line(line: &str) -> Option<(bool, &str)> {
    if let Some(rest) = line
        .strip_prefix("- [x] ")
        .or_else(|| line.strip_prefix("- [X] "))
    {
        return Some((true, rest));
    }
    if let Some(rest) = line.strip_prefix("- [ ] ") {
        return Some((false, rest));
    }
    None
}

fn parse_ordered_list_line(line: &str) -> Option<&str> {
    let digits = line.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 {
        return None;
    }
    line[digits..].strip_prefix(". ")
}

fn is_table_separator_line(line: &str) -> bool {
    if !line.starts_with('|') {
        return false;
    }
    let cells = parse_table_row(line);
    !cells.is_empty()
        && cells
            .iter()
            .all(|cell| !cell.is_empty() && cell.chars().all(|c| matches!(c, '-' | ':' | ' ')))
}

fn parse_table_row(line: &str) -> Vec<String> {
    let trimmed = line.trim().trim_matches('|');
    trimmed
        .split('|')
        .map(|cell| cell.trim().to_owned())
        .collect()
}

fn parse_standalone_image(line: &str) -> Option<(&str, &str)> {
    let rest = line.strip_prefix("![")?;
    let (alt, after) = rest.split_once("](")?;
    let path = after.strip_suffix(')')?;
    if path.is_empty() || path.contains(')') {
        return None;
    }
    Some((alt, path))
}

fn parse_standalone_link(line: &str) -> Option<(&str, &str)> {
    if line.starts_with("![") {
        return None;
    }
    let rest = line.strip_prefix('[')?;
    let (name, after) = rest.split_once("](")?;
    let path = after.strip_suffix(')')?;
    if path.is_empty() || path.contains(')') {
        return None;
    }
    Some((name, path))
}

/// G04：离线附件可读性检查结果（损坏或缺失资源只提示，不阻断页面结构读取）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentHealth {
    pub block_id: String,
    pub path: String,
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

pub fn check_block_attachments(page: &KnowledgePage, base_dir: &Path) -> Vec<AttachmentHealth> {
    let mut results = Vec::new();
    for block in &page.blocks {
        collect_attachment_health(block, base_dir, &mut results);
    }
    results
}

fn collect_attachment_health(block: &Block, base_dir: &Path, out: &mut Vec<AttachmentHealth>) {
    if matches!(
        block.block_type,
        BlockType::Attachment | BlockType::Image | BlockType::Audio | BlockType::Video
    ) {
        let raw_path = block.attachment_path.as_deref().unwrap_or("");
        if raw_path.is_empty() || raw_path.contains("..") || Path::new(raw_path).is_absolute() {
            out.push(AttachmentHealth {
                block_id: block.id.clone(),
                path: raw_path.to_owned(),
                available: false,
                reason: Some("非法或越界附件路径".to_owned()),
            });
        } else {
            let full = base_dir.join(raw_path);
            match std::fs::symlink_metadata(&full) {
                Ok(meta) if meta.is_file() && meta.len() > 0 => out.push(AttachmentHealth {
                    block_id: block.id.clone(),
                    path: raw_path.to_owned(),
                    available: true,
                    reason: None,
                }),
                Ok(meta) if meta.is_file() => out.push(AttachmentHealth {
                    block_id: block.id.clone(),
                    path: raw_path.to_owned(),
                    available: false,
                    reason: Some("附件为空或已损坏".to_owned()),
                }),
                Ok(_) => out.push(AttachmentHealth {
                    block_id: block.id.clone(),
                    path: raw_path.to_owned(),
                    available: false,
                    reason: Some("附件目标不是常规文件".to_owned()),
                }),
                Err(_) => out.push(AttachmentHealth {
                    block_id: block.id.clone(),
                    path: raw_path.to_owned(),
                    available: false,
                    reason: Some("离线附件缺失".to_owned()),
                }),
            }
        }
    }
    for child in &block.children {
        collect_attachment_health(child, base_dir, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_nested_page_tree_and_rejects_cycles() {
        let root = KnowledgePage::new("p-root", KnowledgeScope::Project, "总纲", vec![]);
        let mut child = KnowledgePage::new("p-child", KnowledgeScope::Project, "消防", vec![]);
        child.parent_id = Some("p-root".to_owned());
        let mut grand = KnowledgePage::new("p-grand", KnowledgeScope::Project, "疏散通道", vec![]);
        grand.parent_id = Some("p-child".to_owned());

        let mut pages = vec![root, child, grand];
        let tree = build_page_tree(&pages).unwrap();
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].page_id, "p-root");
        assert_eq!(tree[0].children[0].page_id, "p-child");
        assert_eq!(tree[0].children[0].children[0].page_id, "p-grand");

        // 企图将根节点挂到孙节点下 -> 拒绝环路并保持原树不变
        assert_eq!(
            set_page_parent(&mut pages, "p-root", Some("p-grand")).unwrap_err(),
            ProjectError::ProjectCycle
        );
        assert_eq!(pages[0].parent_id, None);

        // 企图挂到不存在的父节点 -> 拒绝
        assert_eq!(
            set_page_parent(&mut pages, "p-child", Some("ghost")).unwrap_err(),
            ProjectError::MissingAncestor
        );
    }

    #[test]
    fn promotes_project_page_to_space_preserving_origin_project() {
        let mut page = KnowledgePage::new(
            "p-note",
            KnowledgeScope::Project,
            "结构荷载复核",
            vec![Block::paragraph("b1", "参见 [[GB 50009]]")],
        );
        page.project_id = Some("proj-alpha".to_owned());

        let promoted = promote_page_to_space(&page, "proj-alpha").unwrap();
        assert_eq!(promoted.scope, KnowledgeScope::Space);
        assert_eq!(promoted.source_project_id.as_deref(), Some("proj-alpha"));
        assert_eq!(promoted.project_id, None);
        assert_eq!(promoted.outgoing_links, vec!["GB 50009"]);
    }

    #[test]
    fn markdown_roundtrip_records_toggle_and_callout_lossy_conversions() {
        let blocks = vec![
            Block::heading("b1", 1, "设计评审"),
            Block::paragraph("b2", "引用 [[规范A]] 与 @图纸"),
            Block::checklist("b3", "核对楼梯宽度", true),
            Block::table(
                "b4",
                vec![
                    vec!["项目".into(), "指标".into()],
                    vec!["疏散宽度".into(), "1.2m".into()],
                ],
            ),
            Block::code("b5", "rust", "fn main() {}"),
            Block::formula("b6", "E = mc^2"),
            Block::toggle(
                "b7",
                "展开查看细节",
                vec![Block::paragraph("b7-1", "内部细则")],
            ),
            Block::callout("b8", "warning", "注意耐火极限"),
            Block::attachment(
                "b9",
                "平面图.pdf",
                "attachments/plan.pdf",
                Some("application/pdf".into()),
            ),
            Block::divider("b10"),
        ];

        let exported = blocks_to_markdown(&blocks);
        assert!(exported
            .lossy_conversions
            .contains(&LOSSY_TOGGLE_DEGRADED.to_owned()));
        assert!(exported
            .lossy_conversions
            .contains(&LOSSY_CALLOUT_DEGRADED.to_owned()));
        assert!(exported.markdown.contains("# 设计评审"));
        assert!(exported.markdown.contains("- [x] 核对楼梯宽度"));
        assert!(exported.markdown.contains("| 项目 | 指标 |"));
        assert!(exported.markdown.contains("```rust\nfn main() {}\n```"));
        assert!(exported.markdown.contains("$$\nE = mc^2\n$$"));
        assert!(exported
            .markdown
            .contains("[平面图.pdf](attachments/plan.pdf)"));

        let imported = markdown_to_blocks(&exported.markdown);
        assert_eq!(imported.title, "设计评审");
        assert_eq!(imported.outgoing_links, vec!["规范A"]);
        assert!(imported
            .blocks
            .iter()
            .any(|b| b.block_type == BlockType::Table && b.rows.len() == 2));
        assert!(imported
            .blocks
            .iter()
            .any(|b| b.block_type == BlockType::Code && b.language.as_deref() == Some("rust")));
        assert!(imported
            .blocks
            .iter()
            .any(|b| b.block_type == BlockType::Formula && b.text == "E = mc^2"));
        assert!(imported
            .blocks
            .iter()
            .any(|b| b.block_type == BlockType::Callout));
        assert!(imported
            .blocks
            .iter()
            .any(|b| b.block_type == BlockType::Attachment));
    }

    #[test]
    fn reorders_blocks_and_checks_offline_attachments() {
        let dir = tempfile::tempdir().unwrap();
        let attach_dir = dir.path().join("attachments");
        std::fs::create_dir_all(&attach_dir).unwrap();
        std::fs::write(attach_dir.join("ok.pdf"), b"%PDF-1.7").unwrap();
        std::fs::write(attach_dir.join("empty.pdf"), b"").unwrap();

        let mut page = KnowledgePage::new(
            "p1",
            KnowledgeScope::Project,
            "附件检查",
            vec![
                Block::attachment("a1", "ok.pdf", "attachments/ok.pdf", None),
                Block::attachment("a2", "empty.pdf", "attachments/empty.pdf", None),
                Block::attachment("a3", "missing.pdf", "attachments/missing.pdf", None),
            ],
        );
        reorder_blocks(&mut page, 2, 0).unwrap();
        assert_eq!(page.blocks[0].id, "a3");

        let health = check_block_attachments(&page, dir.path());
        assert_eq!(health.len(), 3);
        assert!(!health[0].available);
        assert!(health[1].available);
        assert!(!health[2].available);
    }
}
