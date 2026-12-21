//! G06 双链解析、反链索引、文件/项目反查与局部/全空间知识图谱（Q75）。

use crate::knowledge::blocks::{Block, KnowledgePage, KnowledgeScope};
use crate::output_guard::Visibility;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LinkKind {
    WikiLink,
    Mention,
    FileRef,
    ProjectRef,
    LibraryRef,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GraphNodeKind {
    Page,
    Project,
    File,
    LibraryItem,
    Mention,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractedReferences {
    pub wiki_links: Vec<String>,
    pub mentions: Vec<String>,
}

/// 从正文中扫描所有 `[[目标页]]` 或 `[[目标页|显示名]]` 双链（去重并保持首次出现顺序）。
pub fn extract_wiki_links(text: &str) -> Vec<String> {
    let mut results = Vec::new();
    let mut seen = HashSet::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;

    while i + 1 < bytes.len() {
        if bytes[i] == b'[' && bytes[i + 1] == b'[' {
            let start = i + 2;
            if let Some(rel_end) = text[start..].find("]]") {
                let raw = &text[start..start + rel_end];
                if !raw.contains("[[") && !raw.contains('\n') {
                    let target = raw.split('|').next().unwrap_or("").trim();
                    if !target.is_empty() && seen.insert(target.to_owned()) {
                        results.push(target.to_owned());
                    }
                }
                i = start + rel_end + 2;
                continue;
            }
            break;
        }
        i += 1;
    }
    results
}

fn is_mention_boundary_before(ch: Option<char>) -> bool {
    match ch {
        None => true,
        Some(c) => {
            c.is_whitespace()
                || matches!(
                    c,
                    '(' | '['
                        | '{'
                        | ','
                        | ';'
                        | ':'
                        | '，'
                        | '。'
                        | '、'
                        | '（'
                        | '【'
                        | '《'
                        | '：'
                        | '；'
                        | '/'
                        | '"'
                        | '\''
                )
        }
    }
}

fn is_mention_body_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/')
}

/// 从正文中扫描 `@引用`（支持中英文、数字、`_`、`-`、`.`、`/`，自动排除邮箱地址如 `a@b.com`）。
pub fn extract_mentions(text: &str) -> Vec<String> {
    let mut results = Vec::new();
    let mut seen = HashSet::new();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut idx = 0usize;

    while idx < chars.len() {
        if chars[idx].1 == '@' {
            let prev = if idx == 0 {
                None
            } else {
                Some(chars[idx - 1].1)
            };
            if is_mention_boundary_before(prev) {
                let mut end_idx = idx + 1;
                while end_idx < chars.len() && is_mention_body_char(chars[end_idx].1) {
                    end_idx += 1;
                }
                if end_idx > idx + 1 {
                    let start_byte = chars[idx + 1].0;
                    let end_byte = if end_idx < chars.len() {
                        chars[end_idx].0
                    } else {
                        text.len()
                    };
                    let token = text[start_byte..end_byte].trim_end_matches(['.', '/']);
                    if !token.is_empty() && seen.insert(token.to_owned()) {
                        results.push(token.to_owned());
                    }
                }
                idx = end_idx;
                continue;
            }
        }
        idx += 1;
    }
    results
}

/// 递归提取块树中的所有 `[[双链]]` 与 `@引用`。
pub fn extract_links_from_blocks(blocks: &[Block]) -> ExtractedReferences {
    let mut wiki_links = Vec::new();
    let mut wiki_seen = HashSet::new();
    let mut mentions = Vec::new();
    let mut mention_seen = HashSet::new();

    for block in blocks {
        let mut texts = Vec::new();
        block.collect_plain_text(&mut texts);
        for segment in texts {
            for link in extract_wiki_links(&segment) {
                if wiki_seen.insert(link.clone()) {
                    wiki_links.push(link);
                }
            }
            for mention in extract_mentions(&segment) {
                if mention_seen.insert(mention.clone()) {
                    mentions.push(mention);
                }
            }
        }
    }

    ExtractedReferences {
        wiki_links,
        mentions,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BacklinkEntry {
    pub source_page_id: String,
    pub source_title: String,
    pub source_scope: KnowledgeScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_project_id: Option<String>,
    pub block_id: String,
    pub excerpt: String,
    pub kind: LinkKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeGraphNode {
    pub id: String,
    pub label: String,
    pub node_kind: GraphNodeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<KnowledgeScope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeGraphEdge {
    pub from: String,
    pub to: String,
    pub kind: LinkKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum GraphScope {
    Local { center_id: String, depth: usize },
    Space,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeGraph {
    pub scope: GraphScope,
    pub nodes: Vec<KnowledgeGraphNode>,
    pub edges: Vec<KnowledgeGraphEdge>,
}

#[derive(Clone, Debug)]
struct IndexedPage {
    id: String,
    title: String,
    scope: KnowledgeScope,
    project_id: Option<String>,
    source_project_id: Option<String>,
    visibility: Visibility,
    authorized: bool,
}

#[derive(Clone, Debug)]
struct RawBacklink {
    target_key: String,
    target_page_id: Option<String>,
    source_page_id: String,
    block_id: String,
    excerpt: String,
    kind: LinkKind,
}

/// 知识库双链与反链索引（支持页面改名别名保持反链、文件反查、项目反查与局部/全空间图谱）。
#[derive(Clone, Debug, Default)]
pub struct LinkIndex {
    pages: BTreeMap<String, IndexedPage>,
    /// 标题或历史别名（小写归一） -> 页面 ID
    alias_to_page_id: HashMap<String, String>,
    raw_links: Vec<RawBacklink>,
    /// (page_id, file_ref)
    explicit_file_links: Vec<(String, String)>,
    /// (page_id, project_id)
    explicit_project_links: Vec<(String, String)>,
}

impl LinkIndex {
    pub fn build_from_pages(pages: &[KnowledgePage]) -> Self {
        Self::build(pages, &HashMap::new(), &[], &[])
    }

    /// 构建完整双链与反链索引。
    /// - `aliases`：`page_id -> 历史标题列表`，用于保证页面改名后旧双链仍能命中反链（G06）。
    /// - `file_links`：`(page_id, file_record_id_or_path)` 显式文件关联。
    /// - `project_links`：`(page_id, project_id)` 显式项目关联。
    pub fn build(
        pages: &[KnowledgePage],
        aliases: &HashMap<String, Vec<String>>,
        file_links: &[(String, String)],
        project_links: &[(String, String)],
    ) -> Self {
        let mut index = Self {
            pages: BTreeMap::new(),
            alias_to_page_id: HashMap::new(),
            raw_links: Vec::new(),
            explicit_file_links: file_links.to_vec(),
            explicit_project_links: project_links.to_vec(),
        };

        for page in pages {
            index.pages.insert(
                page.id.clone(),
                IndexedPage {
                    id: page.id.clone(),
                    title: page.title.clone(),
                    scope: page.scope,
                    project_id: page.project_id.clone(),
                    source_project_id: page.source_project_id.clone(),
                    visibility: page.visibility,
                    authorized: page.authorized,
                },
            );
            index
                .alias_to_page_id
                .insert(page.id.to_lowercase(), page.id.clone());
            index
                .alias_to_page_id
                .insert(page.title.trim().to_lowercase(), page.id.clone());
            if let Some(old_titles) = aliases.get(&page.id) {
                for alias in old_titles {
                    let key = alias.trim().to_lowercase();
                    if !key.is_empty() {
                        index
                            .alias_to_page_id
                            .entry(key)
                            .or_insert_with(|| page.id.clone());
                    }
                }
            }
        }

        for page in pages {
            for block in &page.blocks {
                index.scan_block(page, block);
            }
        }

        index
    }

    fn scan_block(&mut self, page: &KnowledgePage, block: &Block) {
        let mut texts = Vec::new();
        block.collect_plain_text(&mut texts);
        for segment in texts {
            for target in extract_wiki_links(&segment) {
                let target_page_id = self.alias_to_page_id.get(&target.to_lowercase()).cloned();
                self.raw_links.push(RawBacklink {
                    target_key: target,
                    target_page_id,
                    source_page_id: page.id.clone(),
                    block_id: block.id.clone(),
                    excerpt: segment.clone(),
                    kind: LinkKind::WikiLink,
                });
            }
            for mention in extract_mentions(&segment) {
                let target_page_id = self.alias_to_page_id.get(&mention.to_lowercase()).cloned();
                self.raw_links.push(RawBacklink {
                    target_key: mention,
                    target_page_id,
                    source_page_id: page.id.clone(),
                    block_id: block.id.clone(),
                    excerpt: segment.clone(),
                    kind: LinkKind::Mention,
                });
            }
        }
        if let Some(path) = &block.attachment_path {
            if !path.is_empty() {
                self.raw_links.push(RawBacklink {
                    target_key: path.clone(),
                    target_page_id: None,
                    source_page_id: page.id.clone(),
                    block_id: block.id.clone(),
                    excerpt: block
                        .attachment_name
                        .clone()
                        .unwrap_or_else(|| block.text.clone()),
                    kind: LinkKind::FileRef,
                });
            }
        }
        for child in &block.children {
            self.scan_block(page, child);
        }
    }

    fn is_source_visible(page: &IndexedPage, include_private: bool) -> bool {
        if !page.authorized {
            return false;
        }
        include_private || page.visibility != Visibility::Private
    }

    /// 默认反链查询（排除未授权与 `Visibility::Private` 页面，防止无权引用泄漏标题）。
    pub fn backlinks_for(&self, target: &str) -> Vec<BacklinkEntry> {
        self.backlinks_for_with_visibility(target, false)
    }

    /// 按页面 ID、标题或历史别名查询反链，可控制是否包含私密页面。
    pub fn backlinks_for_with_visibility(
        &self,
        target: &str,
        include_private: bool,
    ) -> Vec<BacklinkEntry> {
        let needle_lower = target.trim().to_lowercase();
        if needle_lower.is_empty() {
            return Vec::new();
        }
        let resolved_target_id = self.alias_to_page_id.get(&needle_lower).cloned();
        let mut results = Vec::new();
        let mut seen = HashSet::new();

        for link in &self.raw_links {
            let matched = link.target_key.to_lowercase() == needle_lower
                || resolved_target_id
                    .as_deref()
                    .is_some_and(|tid| link.target_page_id.as_deref() == Some(tid));
            if !matched {
                continue;
            }
            let Some(source) = self.pages.get(&link.source_page_id) else {
                continue;
            };
            if !Self::is_source_visible(source, include_private) {
                continue;
            }
            // 不把页面自身作为自己的反链
            if resolved_target_id.as_deref() == Some(source.id.as_str()) {
                continue;
            }
            let dedup_key = (source.id.clone(), link.block_id.clone(), link.kind);
            if seen.insert(dedup_key) {
                results.push(BacklinkEntry {
                    source_page_id: source.id.clone(),
                    source_title: source.title.clone(),
                    source_scope: source.scope,
                    source_project_id: source
                        .project_id
                        .clone()
                        .or_else(|| source.source_project_id.clone()),
                    block_id: link.block_id.clone(),
                    excerpt: link.excerpt.clone(),
                    kind: link.kind,
                });
            }
        }
        results
    }

    /// 文件反查：查出所有通过 `@引用`、附件路径或显式文件关联引用了指定文件的知识页。
    pub fn backlinks_for_file(&self, file_ref: &str, include_private: bool) -> Vec<BacklinkEntry> {
        let needle = file_ref.trim().to_lowercase();
        if needle.is_empty() {
            return Vec::new();
        }
        let mut results = Vec::new();
        let mut seen = HashSet::new();

        for link in &self.raw_links {
            if link.target_key.to_lowercase() == needle
                || link
                    .target_key
                    .to_lowercase()
                    .ends_with(&format!("/{needle}"))
            {
                if let Some(source) = self.pages.get(&link.source_page_id) {
                    if Self::is_source_visible(source, include_private)
                        && seen.insert((source.id.clone(), link.block_id.clone()))
                    {
                        results.push(BacklinkEntry {
                            source_page_id: source.id.clone(),
                            source_title: source.title.clone(),
                            source_scope: source.scope,
                            source_project_id: source
                                .project_id
                                .clone()
                                .or_else(|| source.source_project_id.clone()),
                            block_id: link.block_id.clone(),
                            excerpt: link.excerpt.clone(),
                            kind: LinkKind::FileRef,
                        });
                    }
                }
            }
        }

        for (page_id, linked_file) in &self.explicit_file_links {
            if linked_file.to_lowercase() == needle {
                if let Some(source) = self.pages.get(page_id) {
                    if Self::is_source_visible(source, include_private)
                        && seen.insert((source.id.clone(), "explicit-file".to_owned()))
                    {
                        results.push(BacklinkEntry {
                            source_page_id: source.id.clone(),
                            source_title: source.title.clone(),
                            source_scope: source.scope,
                            source_project_id: source
                                .project_id
                                .clone()
                                .or_else(|| source.source_project_id.clone()),
                            block_id: "explicit-file".to_owned(),
                            excerpt: format!("关联文件：{linked_file}"),
                            kind: LinkKind::FileRef,
                        });
                    }
                }
            }
        }
        results
    }

    /// 项目反查：查出属于该项目、从该项目提升、或在正文中引用该项目的全部可见知识页。
    pub fn backlinks_for_project(
        &self,
        project_id: &str,
        include_private: bool,
    ) -> Vec<BacklinkEntry> {
        let needle = project_id.trim();
        if needle.is_empty() {
            return Vec::new();
        }
        let mut results = Vec::new();
        let mut seen_pages = HashSet::new();

        for page in self.pages.values() {
            if !Self::is_source_visible(page, include_private) {
                continue;
            }
            let belongs = page.project_id.as_deref() == Some(needle);
            let promoted_from = page.source_project_id.as_deref() == Some(needle);
            if (belongs || promoted_from) && seen_pages.insert(page.id.clone()) {
                results.push(BacklinkEntry {
                    source_page_id: page.id.clone(),
                    source_title: page.title.clone(),
                    source_scope: page.scope,
                    source_project_id: Some(needle.to_owned()),
                    block_id: if promoted_from {
                        "promoted-from-project".to_owned()
                    } else {
                        "project-scope".to_owned()
                    },
                    excerpt: if promoted_from {
                        format!("由项目 {needle} 提升至工作空间公共知识库")
                    } else {
                        format!("项目 {needle} 知识页")
                    },
                    kind: LinkKind::ProjectRef,
                });
            }
        }

        for (page_id, linked_project) in &self.explicit_project_links {
            if linked_project == needle {
                if let Some(page) = self.pages.get(page_id) {
                    if Self::is_source_visible(page, include_private)
                        && seen_pages.insert(page.id.clone())
                    {
                        results.push(BacklinkEntry {
                            source_page_id: page.id.clone(),
                            source_title: page.title.clone(),
                            source_scope: page.scope,
                            source_project_id: Some(needle.to_owned()),
                            block_id: "explicit-project".to_owned(),
                            excerpt: format!("关联项目：{needle}"),
                            kind: LinkKind::ProjectRef,
                        });
                    }
                }
            }
        }

        for link in &self.raw_links {
            if link.target_key == needle {
                if let Some(page) = self.pages.get(&link.source_page_id) {
                    if Self::is_source_visible(page, include_private)
                        && seen_pages.insert(page.id.clone())
                    {
                        results.push(BacklinkEntry {
                            source_page_id: page.id.clone(),
                            source_title: page.title.clone(),
                            source_scope: page.scope,
                            source_project_id: Some(needle.to_owned()),
                            block_id: link.block_id.clone(),
                            excerpt: link.excerpt.clone(),
                            kind: LinkKind::ProjectRef,
                        });
                    }
                }
            }
        }

        results
    }

    /// 全空间知识图谱（严格过滤未授权与私密节点，不泄漏无权引用标题）。
    pub fn space_graph(&self, include_private: bool) -> KnowledgeGraph {
        let mut nodes: BTreeMap<String, KnowledgeGraphNode> = BTreeMap::new();
        let mut edges: Vec<KnowledgeGraphEdge> = Vec::new();
        let mut edge_seen: HashSet<(String, String, LinkKind)> = HashSet::new();

        for page in self.pages.values() {
            if !Self::is_source_visible(page, include_private) {
                continue;
            }
            nodes.insert(
                page.id.clone(),
                KnowledgeGraphNode {
                    id: page.id.clone(),
                    label: page.title.clone(),
                    node_kind: GraphNodeKind::Page,
                    scope: Some(page.scope),
                    project_id: page
                        .project_id
                        .clone()
                        .or_else(|| page.source_project_id.clone()),
                },
            );
        }

        for link in &self.raw_links {
            let Some(source) = self.pages.get(&link.source_page_id) else {
                continue;
            };
            if !Self::is_source_visible(source, include_private) {
                continue;
            }

            let target_id = if let Some(tid) = &link.target_page_id {
                let Some(target_page) = self.pages.get(tid) else {
                    continue;
                };
                // 无权或私密目标页不暴露节点与标题（G06 验收项）
                if !Self::is_source_visible(target_page, include_private) {
                    continue;
                }
                tid.clone()
            } else {
                let virtual_id = match link.kind {
                    LinkKind::WikiLink => format!("target:{}", link.target_key),
                    LinkKind::Mention => format!("mention:{}", link.target_key),
                    LinkKind::FileRef => format!("file:{}", link.target_key),
                    LinkKind::ProjectRef => format!("project:{}", link.target_key),
                    LinkKind::LibraryRef => format!("library:{}", link.target_key),
                };
                let node_kind = match link.kind {
                    LinkKind::FileRef => GraphNodeKind::File,
                    LinkKind::ProjectRef => GraphNodeKind::Project,
                    LinkKind::LibraryRef => GraphNodeKind::LibraryItem,
                    LinkKind::Mention => GraphNodeKind::Mention,
                    LinkKind::WikiLink => GraphNodeKind::LibraryItem,
                };
                nodes
                    .entry(virtual_id.clone())
                    .or_insert_with(|| KnowledgeGraphNode {
                        id: virtual_id.clone(),
                        label: link.target_key.clone(),
                        node_kind,
                        scope: None,
                        project_id: None,
                    });
                virtual_id
            };

            if source.id != target_id
                && edge_seen.insert((source.id.clone(), target_id.clone(), link.kind))
            {
                edges.push(KnowledgeGraphEdge {
                    from: source.id.clone(),
                    to: target_id,
                    kind: link.kind,
                    label: Some(link.target_key.clone()),
                });
            }
        }

        KnowledgeGraph {
            scope: GraphScope::Space,
            nodes: nodes.into_values().collect(),
            edges,
        }
    }

    /// 局部知识图谱：以 `center_page_id` 为中心沿出边与入边 BFS 展开至 `depth` 跳。
    pub fn local_graph(
        &self,
        center_page_id: &str,
        depth: usize,
        include_private: bool,
    ) -> KnowledgeGraph {
        let full = self.space_graph(include_private);
        let node_map: HashMap<&str, &KnowledgeGraphNode> =
            full.nodes.iter().map(|n| (n.id.as_str(), n)).collect();

        if !node_map.contains_key(center_page_id) {
            return KnowledgeGraph {
                scope: GraphScope::Local {
                    center_id: center_page_id.to_owned(),
                    depth,
                },
                nodes: Vec::new(),
                edges: Vec::new(),
            };
        }

        let mut adjacency: HashMap<&str, Vec<&str>> = HashMap::new();
        for edge in &full.edges {
            adjacency
                .entry(edge.from.as_str())
                .or_default()
                .push(edge.to.as_str());
            adjacency
                .entry(edge.to.as_str())
                .or_default()
                .push(edge.from.as_str());
        }

        let mut visited: HashSet<&str> = HashSet::new();
        let mut queue: VecDeque<(&str, usize)> = VecDeque::new();
        visited.insert(center_page_id);
        queue.push_back((center_page_id, 0));

        while let Some((curr, dist)) = queue.pop_front() {
            if dist >= depth {
                continue;
            }
            if let Some(neighbors) = adjacency.get(curr) {
                for &next in neighbors {
                    if visited.insert(next) {
                        queue.push_back((next, dist + 1));
                    }
                }
            }
        }

        let nodes = full
            .nodes
            .iter()
            .filter(|n| visited.contains(n.id.as_str()))
            .cloned()
            .collect();
        let edges = full
            .edges
            .iter()
            .filter(|e| visited.contains(e.from.as_str()) && visited.contains(e.to.as_str()))
            .cloned()
            .collect();

        KnowledgeGraph {
            scope: GraphScope::Local {
                center_id: center_page_id.to_owned(),
                depth,
            },
            nodes,
            edges,
        }
    }
}

/// 同步刷新一组知识页的 `outgoing_links` 与 `backlink_count`。
pub fn sync_page_link_counts(pages: &mut [KnowledgePage]) {
    for page in pages.iter_mut() {
        page.refresh_outgoing_links();
    }
    let index = LinkIndex::build_from_pages(pages);
    for page in pages.iter_mut() {
        page.backlink_count = index.backlinks_for(&page.id).len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::knowledge::blocks::Block;

    #[test]
    fn extracts_wiki_links_and_mentions_without_email_false_positives() {
        let text = "参见 [[民用建筑设计统一标准]]、[[消防手册|消防]] 与 @图纸，邮件 contact@example.com 不算提及，还有 @GB-50352。";
        assert_eq!(
            extract_wiki_links(text),
            vec!["民用建筑设计统一标准", "消防手册"]
        );
        assert_eq!(extract_mentions(text), vec!["图纸", "GB-50352"]);
    }

    #[test]
    fn builds_backlinks_retains_after_rename_and_hides_private_titles() {
        let mut p1 = KnowledgePage::new(
            "p1",
            KnowledgeScope::Project,
            "新规范名称",
            vec![Block::paragraph("b1", "基准正文")],
        );
        p1.project_id = Some("proj-1".to_owned());

        let mut p2 = KnowledgePage::new(
            "p2",
            KnowledgeScope::Project,
            "核对记录",
            vec![Block::paragraph("b2", "引用 [[旧规范名称]] 和 @总平面.dwg")],
        );
        p2.project_id = Some("proj-1".to_owned());

        let mut p_secret = KnowledgePage::new(
            "p-secret",
            KnowledgeScope::Project,
            "机密底价测算",
            vec![Block::paragraph("b3", "内部参考 [[新规范名称]]")],
        );
        p_secret.visibility = Visibility::Private;

        let mut aliases = HashMap::new();
        aliases.insert("p1".to_owned(), vec!["旧规范名称".to_owned()]);

        let index = LinkIndex::build(
            &[p1, p2, p_secret],
            &aliases,
            &[("p2".to_owned(), "rec-dwg-1".to_owned())],
            &[],
        );

        // 1. 改名后通过别名保留反链，同时默认排除私密页面标题
        let backlinks = index.backlinks_for("p1");
        assert_eq!(backlinks.len(), 1);
        assert_eq!(backlinks[0].source_page_id, "p2");
        assert_eq!(backlinks[0].source_title, "核对记录");

        // 2. 文件反查与项目反查
        assert_eq!(index.backlinks_for_file("总平面.dwg", false).len(), 1);
        assert_eq!(index.backlinks_for_file("rec-dwg-1", false).len(), 1);
        assert_eq!(index.backlinks_for_project("proj-1", false).len(), 2);

        // 3. 局部图谱与全空间图谱分离，且不包含私密节点
        let space = index.space_graph(false);
        assert!(!space.nodes.iter().any(|n| n.id == "p-secret"));
        assert!(space.edges.iter().any(|e| e.from == "p2" && e.to == "p1"));

        let local = index.local_graph("p1", 1, false);
        assert!(local.nodes.iter().any(|n| n.id == "p1"));
        assert!(local.nodes.iter().any(|n| n.id == "p2"));
        assert!(!local.nodes.iter().any(|n| n.label == "总平面.dwg"));
    }
}
