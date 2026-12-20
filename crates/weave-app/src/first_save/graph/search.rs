//! 在本窗口已经核验的画布投影中匹配，不把附件正文、失联名称或历史命中加入索引。
use super::*;
use crate::graph::{EdgeKind, NodeKind};
use serde::Deserialize;
use unicode_normalization::UnicodeNormalization;

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Target {
    pub tab_id: String,
    pub canvas_id: String,
    pub node_id: Option<String>,
    pub edge_id: Option<String>,
    pub revision: String,
}
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SavedTopic {
    pub tab_id: String,
    pub canvas_id: String,
    pub node_id: String,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    tab_id: String,
    canvas_id: String,
    revision: String,
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    node_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    edge_id: Option<String>,
    label: String,
    detail: String,
}
#[derive(Serialize, Debug)]
pub struct Results {
    version: u32,
    pub hits: Vec<Hit>,
    pub truncated: bool,
}

#[derive(PartialEq, Eq)]
struct Key {
    source_tab: Option<String>,
    kind: TargetKind,
    id: String,
    evidence: Option<String>,
}
#[derive(Deserialize, Debug, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub enum DirectoryKind {
    Backlinks,
    Attachments,
}

pub struct Directory {
    pub tab_id: String,
    pub record_id: String,
    pub revision: String,
    pub kind: DirectoryKind,
}

impl Directory {
    fn matching_nodes<'a>(&self, g: &'a Graph, page: &'a GraphPage) -> HashSet<&'a str> {
        let origins: HashSet<_> = g
            .nodes
            .iter()
            .filter(|n| {
                n.state == State::Ready
                    && n.source.as_ref().is_some_and(|source| {
                        source.tab_id == self.tab_id && source.record_id == self.record_id
                    })
            })
            .map(|n| n.id.as_str())
            .collect();
        match self.kind {
            DirectoryKind::Backlinks => origins,
            DirectoryKind::Attachments => {
                let children: HashSet<_> = g
                    .edges
                    .iter()
                    .filter(|e| e.kind == EdgeKind::Hierarchy && origins.contains(e.from.as_str()))
                    .map(|e| e.to.as_str())
                    .collect();
                page.drawing
                    .nodes
                    .iter()
                    .filter(|n| {
                        children.contains(n.id.as_str())
                            && (n.kind.target() == Some(TargetKind::File) || n.capture.is_some())
                    })
                    .map(|n| n.id.as_str())
                    .collect()
            }
        }
    }
}

pub struct Search {
    directory: Option<Directory>,
    query: String,
    pub backlinks: Option<Target>,
    pub exact: Option<Target>,
    saved: Option<Vec<SavedTopic>>,
    origin: Option<Key>,
    pub results: Results,
}

fn normalize(s: &str) -> String {
    s.nfc().collect::<String>().to_lowercase()
}

impl Search {
    pub fn new(
        query: &str,
        backlinks: Option<Target>,
        exact: Option<Target>,
        saved: Option<Vec<SavedTopic>>,
    ) -> std::result::Result<Self, WorkspaceError> {
        if query.len() > 4096
            || saved.as_ref().is_some_and(|items| {
                items.len() > 256 || !query.is_empty() || exact.is_some() || backlinks.is_some()
            })
            || backlinks.is_some() && exact.is_some()
            || backlinks
                .as_ref()
                .is_some_and(|t| t.node_id.is_none() || t.edge_id.is_some())
            || exact
                .as_ref()
                .is_some_and(|t| t.node_id.is_some() && t.edge_id.is_some())
        {
            return Err(WorkspaceError::InvalidQuery);
        }
        Ok(Self {
            directory: None,
            query: normalize(query.trim()),
            backlinks,
            exact,
            saved,
            origin: None,
            results: Results {
                version: 1,
                hits: vec![],
                truncated: false,
            },
        })
    }
    pub fn for_directory(directory: Directory) -> std::result::Result<Self, WorkspaceError> {
        let mut search = Self::new("", None, None, None)?;
        search.directory = Some(directory);
        Ok(search)
    }

    pub fn directory(&self) -> Option<&Directory> {
        self.directory.as_ref()
    }

    pub fn includes(&self, tab: &str, canvas: Option<&str>) -> bool {
        let matches = |t: &str, c: &str| tab == t && canvas.is_none_or(|id| id == c);
        self.exact
            .as_ref()
            .is_none_or(|t| matches(&t.tab_id, &t.canvas_id))
            && self
                .saved
                .as_ref()
                .is_none_or(|items| items.iter().any(|t| matches(&t.tab_id, &t.canvas_id)))
    }
    pub fn identify(
        &mut self,
        page: &GraphPage,
        g: &Graph,
        locations: &HashMap<String, Location>,
    ) -> Result<()> {
        let target = self.backlinks.as_ref().ok_or(InvalidProject)?;
        let node = target.node_id.as_deref().ok_or(InvalidProject)?;
        if target.canvas_id != page.canvas
            || target.revision != g.revision
            || !g
                .nodes
                .iter()
                .any(|n| n.id == node && n.state == State::Ready)
        {
            return Err(IdentityChanged);
        }
        self.origin = page.key(node, locations);
        Ok(())
    }
    pub fn collect(
        &mut self,
        page: &GraphPage,
        tab: &str,
        cursor: &str,
        g: &Graph,
        locations: &HashMap<String, Location>,
    ) {
        let Some((_, name)) = page
            .sources
            .get(cursor)
            .and_then(|source| source.canvases.iter().find(|(id, _)| id == &page.canvas))
        else {
            return;
        };
        if self.exact.as_ref().is_some_and(|t| {
            t.tab_id != tab || t.canvas_id != page.canvas || t.revision != g.revision
        }) {
            return;
        }
        let detail = format!("{} / {name}", page.owner.details.name);
        let mut push = |kind: &'static str,
                        label: &str,
                        node: Option<&str>,
                        edge: Option<&str>,
                        extra: &str| {
            if let Some(items) = &self.saved {
                if kind != "topic"
                    || !items.iter().any(|t| {
                        t.tab_id == tab
                            && t.canvas_id == page.canvas
                            && Some(t.node_id.as_str()) == node
                    })
                {
                    return;
                }
            } else if let Some(target) = &self.exact {
                if target.node_id.as_deref() != node || target.edge_id.as_deref() != edge {
                    return;
                }
            } else if self.backlinks.is_none() && self.directory.is_none() {
                if self.query.is_empty() && !matches!(kind, "canvas" | "topic") {
                    return;
                }
                if !normalize(label).contains(&self.query)
                    && !normalize(extra).contains(&self.query)
                {
                    return;
                }
            }
            if self.results.hits.len() == 256 {
                self.results.truncated = true;
                return;
            }
            self.results.hits.push(Hit {
                tab_id: tab.into(),
                canvas_id: page.canvas.clone(),
                revision: g.revision.clone(),
                kind,
                node_id: node.map(str::to_owned),
                edge_id: edge.map(str::to_owned),
                label: label.into(),
                detail: detail.clone(),
            })
        };
        if let Some(directory) = &self.directory {
            let matches = directory.matching_nodes(g, page);
            for n in &g.nodes {
                if n.state == State::Ready && matches.contains(n.id.as_str()) {
                    if let Some(label) = n.label.as_deref() {
                        push("node", label, Some(&n.id), None, "");
                    }
                }
            }
            return;
        }
        if self.backlinks.is_none() {
            push("canvas", name, None, None, "")
        }
        let mut visible = HashMap::new();
        let mut linked = HashSet::new();
        for n in &g.nodes {
            let Some(label) = n.label.as_deref().filter(|_| n.state == State::Ready) else {
                continue;
            };
            visible.insert(n.id.as_str(), label);
            if let Some(t) = &self.backlinks {
                if t.tab_id == tab
                    && t.canvas_id == page.canvas
                    && t.node_id.as_deref() == Some(&n.id)
                {
                    linked.insert(n.id.as_str());
                    continue;
                }
                if self.origin.is_none() || page.key(&n.id, locations) != self.origin {
                    continue;
                }
                linked.insert(n.id.as_str());
            }
            push(
                if n.kind == NodeKind::Topic {
                    "topic"
                } else {
                    "node"
                },
                label,
                Some(&n.id),
                None,
                n.style
                    .as_ref()
                    .and_then(|s| s.tag.as_deref())
                    .unwrap_or_default(),
            );
        }
        for e in &g.edges {
            if self.backlinks.is_some() && !linked.contains(e.to.as_str()) {
                continue;
            }
            let (Some(from), Some(to)) = (visible.get(e.from.as_str()), visible.get(e.to.as_str()))
            else {
                continue;
            };
            let endpoints = format!("{from} → {to}");
            let label = e
                .style
                .as_ref()
                .and_then(|s| s.label.as_deref())
                .filter(|s| !s.is_empty())
                .unwrap_or(&endpoints);
            push("edge", label, None, Some(&e.id), &endpoints);
        }
    }
}

impl GraphPage {
    // 跨项目不能比较项目私有的来源摘要。用本次核验过的来源标签、记录及身份证据比较。
    fn key(&self, id: &str, locations: &HashMap<String, Location>) -> Option<Key> {
        let sub = self
            .drawing
            .nodes
            .iter()
            .find(|n| n.id == id)?
            .subject
            .as_ref()?;
        let source_tab = if sub.kind == TargetKind::Smart {
            None
        } else {
            Some(locations.get(id)?.tab_id.clone())
        };
        Some(Key {
            source_tab,
            kind: sub.kind,
            id: sub.id.clone(),
            evidence: sub.evidence.clone(),
        })
    }
}
