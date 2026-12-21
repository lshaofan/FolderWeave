//! G09 两库（资料库 + 知识库）与项目联合检索、跨库引用反查与知识转待办（Q20、Q62、Q75、Q140）。

use crate::knowledge::blocks::{Block, BlockType, KnowledgePage, KnowledgeScope};
use crate::knowledge::graph_links::{BacklinkEntry, LinkIndex};
use crate::output_guard::Visibility;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectFileSummary {
    pub project_id: String,
    pub project_name: String,
    pub record_id: String,
    pub path: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excerpt: Option<String>,
    #[serde(default = "default_public_visibility")]
    pub visibility: Visibility,
    #[serde(default = "default_true")]
    pub authorized: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryItemSummary {
    pub id: String,
    pub scope: KnowledgeScope,
    pub title: String,
    pub category: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard_code: Option<String>,
    pub validity: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub referenced_project_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default = "default_public_visibility")]
    pub visibility: Visibility,
    #[serde(default = "default_true")]
    pub authorized: bool,
}

fn default_public_visibility() -> Visibility {
    Visibility::Public
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UnifiedHitKind {
    ProjectFile,
    LibraryItem,
    KnowledgePage,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnifiedSearchHit {
    pub id: String,
    pub kind: UnifiedHitKind,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<KnowledgeScope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    pub excerpt: String,
    pub score: u32,
    pub visibility: Visibility,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub referenced_by_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnifiedSearchResult {
    pub query: String,
    pub hits: Vec<UnifiedSearchHit>,
    pub excluded_private_count: usize,
    pub excluded_unauthorized_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnifiedReferenceLookup {
    pub target: String,
    pub referencing_projects: Vec<String>,
    pub referencing_pages: Vec<BacklinkEntry>,
    pub referencing_library_ids: Vec<String>,
}

/// G09：从知识页清单块提取的待办草稿（用于贯通 v0.6 待办中心）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeTodoDraft {
    pub source_page_id: String,
    pub source_block_id: String,
    pub title: String,
    pub completed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
}

/// 统一检索器：跨项目文件、资料库条目与知识页联合检索与引用反查。
/// - 默认（`include_private == false`）严格排除所有 `Visibility::Private` 对象，绝不泄漏标题、摘要、ID 或反链；
/// - 任何 `authorized == false` 的对象立即屏蔽，确保撤权后旧摘要与提示不可见（G09）。
pub fn search_unified(
    query: &str,
    projects: &[ProjectFileSummary],
    library_summaries: &[LibraryItemSummary],
    knowledge_pages: &[KnowledgePage],
    include_private: bool,
) -> UnifiedSearchResult {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let mut hits = Vec::new();
    let mut excluded_private_count = 0usize;
    let mut excluded_unauthorized_count = 0usize;

    // 仅基于授权且可见的知识页构建反链索引，杜绝私密/无权引用泄漏到公开命中结果中。
    let visible_pages: Vec<KnowledgePage> = knowledge_pages
        .iter()
        .filter(|page| {
            page.authorized && (include_private || page.visibility != Visibility::Private)
        })
        .cloned()
        .collect();
    let link_index = LinkIndex::build_from_pages(&visible_pages);

    // 1. 项目文件检索
    for file in projects {
        if !file.authorized {
            excluded_unauthorized_count += 1;
            continue;
        }
        if file.visibility == Visibility::Private && !include_private {
            excluded_private_count += 1;
            continue;
        }
        let body = format!(
            "{} {} {} {}",
            file.project_name,
            file.path,
            file.tags.join(" "),
            file.excerpt.as_deref().unwrap_or("")
        );
        if let Some(score) = score_match(&tokens, &file.title, &file.tags, &body) {
            let mut refs: Vec<String> = link_index
                .backlinks_for_file(&file.record_id, include_private)
                .into_iter()
                .chain(link_index.backlinks_for_file(&file.title, include_private))
                .map(|b| b.source_page_id)
                .collect();
            dedup_preserve(&mut refs);
            hits.push(UnifiedSearchHit {
                id: file.record_id.clone(),
                kind: UnifiedHitKind::ProjectFile,
                title: file.title.clone(),
                scope: Some(KnowledgeScope::Project),
                project_id: Some(file.project_id.clone()),
                excerpt: file
                    .excerpt
                    .clone()
                    .unwrap_or_else(|| format!("{}/{}", file.project_name, file.path)),
                score,
                visibility: file.visibility,
                referenced_by_ids: refs,
            });
        }
    }

    // 2. 资料库条目检索
    for item in library_summaries {
        if !item.authorized {
            excluded_unauthorized_count += 1;
            continue;
        }
        if item.visibility == Visibility::Private && !include_private {
            excluded_private_count += 1;
            continue;
        }
        let code = item.standard_code.as_deref().unwrap_or("");
        let body = format!(
            "{} {} {} {}",
            item.category,
            code,
            item.validity,
            item.tags.join(" ")
        );
        if let Some(score) = score_match(&tokens, &item.title, &item.tags, &body) {
            let mut refs = item.referenced_project_ids.clone();
            for bl in link_index
                .backlinks_for_with_visibility(&item.title, include_private)
                .into_iter()
                .chain(link_index.backlinks_for_with_visibility(&item.id, include_private))
            {
                refs.push(bl.source_page_id);
            }
            dedup_preserve(&mut refs);

            let excerpt = if code.is_empty() {
                format!("{} · {}", item.category, item.validity)
            } else {
                format!("{code} · {} · {}", item.category, item.validity)
            };
            hits.push(UnifiedSearchHit {
                id: item.id.clone(),
                kind: UnifiedHitKind::LibraryItem,
                title: item.title.clone(),
                scope: Some(item.scope),
                project_id: None,
                excerpt,
                score,
                visibility: item.visibility,
                referenced_by_ids: refs,
            });
        }
    }

    // 3. 知识页检索
    for page in knowledge_pages {
        if !page.authorized {
            excluded_unauthorized_count += 1;
            continue;
        }
        if page.visibility == Visibility::Private && !include_private {
            excluded_private_count += 1;
            continue;
        }
        let plain = page.plain_text();
        let body = format!(
            "{} {} {}",
            plain,
            page.outgoing_links.join(" "),
            page.tags.join(" ")
        );
        if let Some(score) = score_match(&tokens, &page.title, &page.tags, &body) {
            let mut refs: Vec<String> = link_index
                .backlinks_for_with_visibility(&page.id, include_private)
                .into_iter()
                .map(|b| b.source_page_id)
                .collect();
            dedup_preserve(&mut refs);
            let excerpt = plain
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or(&page.title)
                .chars()
                .take(120)
                .collect();
            hits.push(UnifiedSearchHit {
                id: page.id.clone(),
                kind: UnifiedHitKind::KnowledgePage,
                title: page.title.clone(),
                scope: Some(page.scope),
                project_id: page
                    .project_id
                    .clone()
                    .or_else(|| page.source_project_id.clone()),
                excerpt,
                score,
                visibility: page.visibility,
                referenced_by_ids: refs,
            });
        }
    }

    hits.sort_by(|a, b| {
        Reverse(a.score)
            .cmp(&Reverse(b.score))
            .then_with(|| a.kind.cmp(&b.kind))
            .then_with(|| a.id.cmp(&b.id))
    });

    UnifiedSearchResult {
        query: query.to_owned(),
        hits,
        excluded_private_count,
        excluded_unauthorized_count,
    }
}

/// 跨项目、资料库与知识库统一引用反查（同样严格屏蔽私密与未授权来源）。
pub fn reverse_lookup_unified(
    target: &str,
    projects: &[ProjectFileSummary],
    library_summaries: &[LibraryItemSummary],
    knowledge_pages: &[KnowledgePage],
    include_private: bool,
) -> UnifiedReferenceLookup {
    let needle = target.trim();
    let needle_lower = needle.to_lowercase();

    let visible_pages: Vec<KnowledgePage> = knowledge_pages
        .iter()
        .filter(|page| {
            page.authorized && (include_private || page.visibility != Visibility::Private)
        })
        .cloned()
        .collect();
    let link_index = LinkIndex::build_from_pages(&visible_pages);

    let mut referencing_pages = link_index.backlinks_for_with_visibility(needle, include_private);
    for file_bl in link_index.backlinks_for_file(needle, include_private) {
        if !referencing_pages
            .iter()
            .any(|b| b.source_page_id == file_bl.source_page_id && b.block_id == file_bl.block_id)
        {
            referencing_pages.push(file_bl);
        }
    }

    let mut referencing_projects = Vec::new();
    let mut referencing_library_ids = Vec::new();

    for item in library_summaries {
        if !item.authorized || (item.visibility == Visibility::Private && !include_private) {
            continue;
        }
        let matches_target = item.id.to_lowercase() == needle_lower
            || item.title.to_lowercase() == needle_lower
            || item
                .standard_code
                .as_deref()
                .is_some_and(|code| code.to_lowercase() == needle_lower);
        if matches_target {
            for pid in &item.referenced_project_ids {
                referencing_projects.push(pid.clone());
            }
        }
        if item
            .referenced_project_ids
            .iter()
            .any(|pid| pid.to_lowercase() == needle_lower)
        {
            referencing_library_ids.push(item.id.clone());
        }
    }

    for file in projects {
        if !file.authorized || (file.visibility == Visibility::Private && !include_private) {
            continue;
        }
        if file
            .excerpt
            .as_deref()
            .is_some_and(|text| text.to_lowercase().contains(&needle_lower))
            || file
                .tags
                .iter()
                .any(|tag| tag.to_lowercase() == needle_lower)
        {
            referencing_projects.push(file.project_id.clone());
        }
    }

    dedup_preserve(&mut referencing_projects);
    dedup_preserve(&mut referencing_library_ids);

    UnifiedReferenceLookup {
        target: needle.to_owned(),
        referencing_projects,
        referencing_pages,
        referencing_library_ids,
    }
}

/// 从知识页中的清单块提取待办草稿，贯通知识库与工作项系统。
pub fn extract_todos_from_page(page: &KnowledgePage) -> Vec<KnowledgeTodoDraft> {
    let mut drafts = Vec::new();
    collect_checklist_todos(
        &page.id,
        page.project_id
            .as_deref()
            .or(page.source_project_id.as_deref()),
        &page.blocks,
        &mut drafts,
    );
    drafts
}

fn collect_checklist_todos(
    page_id: &str,
    project_id: Option<&str>,
    blocks: &[Block],
    out: &mut Vec<KnowledgeTodoDraft>,
) {
    for block in blocks {
        if block.block_type == BlockType::Checklist && !block.text.trim().is_empty() {
            out.push(KnowledgeTodoDraft {
                source_page_id: page_id.to_owned(),
                source_block_id: block.id.clone(),
                title: block.text.trim().to_owned(),
                completed: block.checked.unwrap_or(false),
                project_id: project_id.map(str::to_owned),
            });
        }
        if !block.children.is_empty() {
            collect_checklist_todos(page_id, project_id, &block.children, out);
        }
    }
}

fn score_match(tokens: &[String], title: &str, tags: &[String], body: &str) -> Option<u32> {
    if tokens.is_empty() {
        return Some(1);
    }
    let title_lower = title.to_lowercase();
    let tags_lower: Vec<String> = tags.iter().map(|t| t.to_lowercase()).collect();
    let body_lower = body.to_lowercase();

    let mut total_score = 0u32;
    for token in tokens {
        let mut token_score = 0u32;
        if title_lower == *token {
            token_score += 100;
        } else if title_lower.starts_with(token) {
            token_score += 60;
        } else if title_lower.contains(token) {
            token_score += 40;
        }
        if tags_lower.iter().any(|tag| tag.contains(token)) {
            token_score += 25;
        }
        if body_lower.contains(token) {
            token_score += 15;
        }
        if token_score == 0 {
            return None;
        }
        total_score += token_score;
    }
    Some(total_score)
}

fn dedup_preserve(items: &mut Vec<String>) {
    let mut seen = HashSet::new();
    items.retain(|item| seen.insert(item.clone()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unified_search_combines_three_domains_and_never_leaks_private_or_unauthorized() {
        let projects = vec![
            ProjectFileSummary {
                project_id: "proj-1".into(),
                project_name: "医院门诊楼".into(),
                record_id: "file-1".into(),
                path: "图纸/消防疏散平面.dwg".into(),
                title: "消防疏散平面.dwg".into(),
                tags: vec!["消防".into()],
                excerpt: Some("引用 GB 50352-2019 疏散宽度要求".into()),
                visibility: Visibility::Public,
                authorized: true,
            },
            ProjectFileSummary {
                project_id: "proj-1".into(),
                project_name: "医院门诊楼".into(),
                record_id: "file-priv".into(),
                path: "商务/消防报价底价.xlsx".into(),
                title: "消防报价底价.xlsx".into(),
                tags: vec!["消防".into()],
                excerpt: Some("私密底价 888 万".into()),
                visibility: Visibility::Private,
                authorized: true,
            },
            ProjectFileSummary {
                project_id: "proj-2".into(),
                project_name: "已撤权项目".into(),
                record_id: "file-revoked".into(),
                path: "消防记录.pdf".into(),
                title: "消防记录.pdf".into(),
                tags: vec![],
                excerpt: Some("消防旧摘要".into()),
                visibility: Visibility::Public,
                authorized: false,
            },
        ];

        let library = vec![
            LibraryItemSummary {
                id: "lib-1".into(),
                scope: KnowledgeScope::Space,
                title: "民用建筑设计统一标准".into(),
                category: "standard".into(),
                standard_code: Some("GB 50352-2019".into()),
                validity: "active".into(),
                referenced_project_ids: vec!["proj-1".into(), "proj-3".into()],
                tags: vec!["消防".into(), "规范".into()],
                visibility: Visibility::Public,
                authorized: true,
            },
            LibraryItemSummary {
                id: "lib-priv".into(),
                scope: KnowledgeScope::Space,
                title: "内部消防底价表".into(),
                category: "finance".into(),
                standard_code: None,
                validity: "active".into(),
                referenced_project_ids: vec!["proj-1".into()],
                tags: vec!["消防".into()],
                visibility: Visibility::Private,
                authorized: true,
            },
        ];

        let mut public_page = KnowledgePage::new(
            "page-1",
            KnowledgeScope::Project,
            "设计规范核对笔记",
            vec![
                Block::heading("b1", 1, "消防疏散"),
                Block::paragraph("b2", "参见 [[民用建筑设计统一标准]] 与 @消防疏散平面.dwg"),
                Block::checklist("b3", "复核二层消防楼梯净宽", false),
            ],
        );
        public_page.project_id = Some("proj-1".into());

        let mut private_page = KnowledgePage::new(
            "page-priv",
            KnowledgeScope::Project,
            "私密消防审查底稿",
            vec![Block::paragraph("bp1", "私密引用 [[民用建筑设计统一标准]]")],
        );
        private_page.visibility = Visibility::Private;

        let res = search_unified(
            "消防",
            &projects,
            &library,
            &[public_page.clone(), private_page.clone()],
            false,
        );
        // 仅命中 3 条公开且已授权记录，3 条私密对象 + 1 条已撤权对象全部拦截
        assert_eq!(res.hits.len(), 3);
        assert_eq!(res.excluded_private_count, 3);
        assert_eq!(res.excluded_unauthorized_count, 1);
        assert!(!res.hits.iter().any(|h| h.id == "file-priv"
            || h.id == "lib-priv"
            || h.id == "page-priv"
            || h.id == "file-revoked"));

        // 资料库命中项上的反链同样绝不能包含私密知识页 ID
        let lib_hit = res.hits.iter().find(|h| h.id == "lib-1").unwrap();
        assert!(lib_hit.referenced_by_ids.contains(&"page-1".to_owned()));
        assert!(!lib_hit.referenced_by_ids.contains(&"page-priv".to_owned()));

        // 联合引用反查
        let lookup = reverse_lookup_unified(
            "民用建筑设计统一标准",
            &projects,
            &library,
            &[public_page.clone(), private_page],
            false,
        );
        assert_eq!(lookup.referencing_projects, vec!["proj-1", "proj-3"]);
        assert_eq!(lookup.referencing_pages.len(), 1);
        assert_eq!(lookup.referencing_pages[0].source_page_id, "page-1");

        // 知识页清单块转待办
        let todos = extract_todos_from_page(&public_page);
        assert_eq!(todos.len(), 1);
        assert_eq!(todos[0].title, "复核二层消防楼梯净宽");
        assert_eq!(todos[0].project_id.as_deref(), Some("proj-1"));
        assert!(!todos[0].completed);
    }
}
