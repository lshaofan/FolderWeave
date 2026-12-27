//! 独立画布只持有节点实例与主体身份。主体的名称和路径由本次授权临时解析。
use crate::project::ProjectError::{self, InvalidProject};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

mod capture;
pub mod private_image;
use capture::Capture;
pub use capture::{CaptureFormat, CaptureView};
mod style;
pub use style::{Anchor, Direction, EdgeStyle, Line, NodeStyle};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NodeKind {
    Project,
    Folder,
    File,
    FileReference,
    FolderReference,
    VersionGroup,
    Topic,
    Text,
    Note,
    Image,
    Video,
    Audio,
    WebLink,
    Todo,
    Knowledge,
    Library,
    Excerpt,
    CanvasReference,
    Group,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TargetKind {
    File,
    Folder,
    Project,
    Canvas,
    Smart,
}

impl NodeKind {
    pub fn target(self) -> Option<TargetKind> {
        use NodeKind::*;
        match self {
            File | FileReference | Image | Video | Audio => Some(TargetKind::File),
            Folder | FolderReference => Some(TargetKind::Folder),
            Project => Some(TargetKind::Project),
            CanvasReference => Some(TargetKind::Canvas),
            _ => None,
        }
    }
    fn inline(self) -> bool {
        use NodeKind::*;
        matches!(self, Topic | Text | Note | WebLink | Group)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EdgeKind {
    Hierarchy,
    Reference,
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edge {
    pub id: String,
    pub kind: EdgeKind,
    pub from: String,
    pub to: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<EdgeStyle>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Subject {
    // 来源包含工作空间和两侧根身份。仅凭项目 ID 相同的副本不能认领。
    pub source: String,
    pub kind: TargetKind,
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Node {
    pub id: String,
    pub kind: NodeKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<Subject>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<NodeStyle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capture: Option<Capture>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Drawing {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

fn uuid(id: &str) -> bool {
    Uuid::try_parse(id).is_ok_and(|u| !u.is_nil() && u.to_string() == id)
}
fn digest(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Drawing {
    pub fn validate(&self) -> Result<(), ProjectError> {
        let mut nodes = HashSet::new();
        for n in &self.nodes {
            if n.style.as_ref().is_some_and(|s| !s.valid())
                || !uuid(&n.id)
                || !nodes.insert(&n.id)
                || match &n.capture {
                    Some(data) => n.subject.is_some() || n.label.is_none() || !data.valid(n.kind),
                    None if n
                        .subject
                        .as_ref()
                        .is_some_and(|s| s.kind == TargetKind::Smart) =>
                    {
                        n.kind != NodeKind::Group || n.label.is_some()
                    }
                    None => {
                        n.kind.target() != n.subject.as_ref().map(|s| s.kind)
                            || n.kind.inline() != n.label.is_some()
                    }
                }
                || n.label.as_ref().is_some_and(|s| {
                    s.trim() != s
                        || s.chars().any(char::is_control)
                        || !(1..=200).contains(&s.chars().count())
                })
                || n.subject.as_ref().is_some_and(|s| {
                    !uuid(&s.id)
                        || !digest(&s.source)
                        || match s.kind {
                            TargetKind::File | TargetKind::Folder => {
                                !s.evidence.as_deref().is_some_and(digest)
                            }
                            _ => s.evidence.is_some(),
                        }
                })
            {
                return Err(InvalidProject);
            }
        }
        let mut edges = HashSet::new();
        let mut links = HashSet::new();
        for e in &self.edges {
            if e.style.as_ref().is_some_and(|s| !s.valid())
                || !uuid(&e.id)
                || !edges.insert(&e.id)
                || !links.insert((e.kind, &e.from, &e.to))
                || e.from == e.to
                || !nodes.contains(&e.from)
                || !nodes.contains(&e.to)
            {
                return Err(InvalidProject);
            }
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub enum Edit {
    Smart {
        id: String,
        parent: Option<String>,
    },
    Capture {
        parent: Option<String>,
        format: CaptureFormat,
        content: String,
    },
    Decorate {
        id: String,
        style: Option<NodeStyle>,
    },
    Revise {
        id: String,
        kind: EdgeKind,
        from: String,
        to: String,
        style: Option<EdgeStyle>,
    },
    Branch {
        parent: Option<String>,
        label: String,
    },
    Rename {
        id: String,
        label: String,
    },
    Add {
        kind: NodeKind,
        label: Option<String>,
        target: Option<String>,
    },
    Remove {
        id: String,
    },
    Connect {
        kind: EdgeKind,
        from: String,
        to: String,
    },
    Disconnect {
        id: String,
    },
}
impl Drawing {
    fn append(&mut self, node: Node, parent: Option<String>) {
        if let Some(from) = parent {
            self.edges.push(Edge {
                id: Uuid::new_v4().to_string(),
                style: None,
                kind: EdgeKind::Hierarchy,
                from,
                to: node.id.clone(),
            });
        }
        self.nodes.push(node);
    }

    pub(crate) fn apply(
        &mut self,
        edit: Edit,
        subject: Option<Subject>,
    ) -> Result<(), ProjectError> {
        let mut next = self.clone();
        match edit {
            Edit::Smart { id, parent } => {
                let subject = subject
                    .filter(|s| s.kind == TargetKind::Smart && s.id == id)
                    .ok_or(ProjectError::IdentityChanged)?;
                if parent.as_ref().is_some_and(|id| {
                    !next
                        .nodes
                        .iter()
                        .any(|n| n.id == *id && n.kind == NodeKind::Topic)
                }) {
                    return Err(InvalidProject);
                }
                next.append(
                    Node {
                        id: Uuid::new_v4().to_string(),
                        kind: NodeKind::Group,
                        label: None,
                        subject: Some(subject),
                        style: None,
                        capture: None,
                    },
                    parent,
                );
            }
            Edit::Capture {
                parent,
                format,
                content,
            } => {
                if parent.as_ref().is_some_and(|id| {
                    !next
                        .nodes
                        .iter()
                        .any(|n| n.id == *id && n.kind == NodeKind::Topic)
                }) {
                    return Err(InvalidProject);
                }
                next.append(format.node(content, subject)?, parent);
            }
            Edit::Decorate { id, style } => {
                let node = next
                    .nodes
                    .iter_mut()
                    .find(|n| n.id == id)
                    .ok_or(InvalidProject)?;
                node.style = style.filter(|s| *s != NodeStyle::default());
            }
            Edit::Revise {
                id,
                kind,
                from,
                to,
                style,
            } => {
                let edge = next
                    .edges
                    .iter_mut()
                    .find(|e| e.id == id)
                    .ok_or(InvalidProject)?;
                *edge = Edge {
                    id,
                    kind,
                    from,
                    to,
                    style: style.filter(|s| *s != EdgeStyle::default()),
                };
            }

            Edit::Branch { parent, label } => next.append(
                Node {
                    id: Uuid::new_v4().to_string(),
                    style: None,
                    capture: None,
                    kind: NodeKind::Topic,
                    label: Some(label.trim().to_owned()),
                    subject: None,
                },
                parent,
            ),
            Edit::Rename { id, label } => {
                let node = next
                    .nodes
                    .iter_mut()
                    .find(|n| n.id == id && n.kind.inline() && n.subject.is_none())
                    .ok_or(InvalidProject)?;
                node.label = Some(label.trim().to_owned());
            }
            Edit::Add {
                kind,
                label,
                target,
            } => {
                if target.is_some() != subject.is_some() {
                    return Err(ProjectError::IdentityChanged);
                }
                next.nodes.push(Node {
                    id: Uuid::new_v4().to_string(),
                    style: None,
                    kind,
                    capture: None,
                    label: label.map(|s| s.trim().to_owned()),
                    subject,
                });
            }
            Edit::Remove { id } => {
                let i = next
                    .nodes
                    .iter()
                    .position(|n| n.id == id)
                    .ok_or(InvalidProject)?;
                next.nodes.remove(i);
                next.edges.retain(|e| e.from != id && e.to != id);
            }
            Edit::Connect { kind, from, to } => next.edges.push(Edge {
                id: Uuid::new_v4().to_string(),
                style: None,
                kind,
                from,
                to,
            }),
            Edit::Disconnect { id } => {
                let i = next
                    .edges
                    .iter()
                    .position(|e| e.id == id)
                    .ok_or(InvalidProject)?;
                next.edges.remove(i);
            }
        }
        next.validate()?;
        *self = next;
        Ok(())
    }
}
#[cfg(test)]
#[path = "graph/tests.rs"]
mod tests;

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Ready,
    Placeholder,
    Unavailable,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordSource {
    pub tab_id: String,
    pub record_id: String,
}

#[derive(Debug, Serialize)]
pub struct NodeView {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<RecordSource>,
    #[serde(rename = "smartId", skip_serializing_if = "Option::is_none")]
    pub smart_id: Option<String>,
    pub id: String,
    pub kind: NodeKind,
    pub label: Option<String>,
    pub state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<NodeStyle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capture: Option<CaptureView>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Graph {
    pub version: u32,
    pub revision: String,
    pub can_save: bool,
    pub nodes: Vec<NodeView>,
    pub edges: Vec<Edge>,
}

#[derive(Debug, Serialize)]
pub struct Target {
    pub id: String,
    pub kind: TargetKind,
    pub path: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Targets {
    pub version: u32,
    pub targets: Vec<Target>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Location {
    pub version: u32,
    pub tab_id: String,
    pub path: Vec<String>,
    pub canvas_id: Option<String>,
}

impl Edit {
    pub fn target_tab(&self) -> Option<&str> {
        self.target_token()?.split_once('.').map(|p| p.0)
    }

    pub(crate) fn target_token(&self) -> Option<&str> {
        match self {
            Self::Capture {
                format: CaptureFormat::File | CaptureFormat::Folder,
                content,
                ..
            } => Some(content),
            Self::Add {
                target: Some(token),
                ..
            } => Some(token),
            _ => None,
        }
    }
}
