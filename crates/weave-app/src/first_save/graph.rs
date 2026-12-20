use super::*;
use crate::{
    browser::graph::GraphFiles,
    graph::{
        Drawing, Edit, Graph, Location, NodeView, RecordSource, State, Subject, Target, TargetKind,
        Targets,
    },
    organization::OrganizationView,
    project::ProjectError::*,
};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

type Tabs<'a> = &'a [(&'a Browser, &'a str, &'a str)];

pub struct GraphPage {
    pub owner: OrganizationView,
    canvas: String,
    drawing: Drawing,
    revision: String,
    sources: HashMap<String, Source>,
    temporary: bool,
    smart_scope: String,
    smart_names: HashMap<String, String>,
}

struct Source {
    scope: String,
    project: Option<(String, String)>,
    changes: HashMap<(String, String), (String, String)>,
    // 候选仅需名称与身份，不让其他项目的图和附件常驻当前视图。
    canvases: Vec<(String, String)>,
}

pub struct Grant<'a> {
    pub cursor: &'a str,
    pub tab_id: &'a str,
    pub files: Option<&'a GraphFiles>,
}

struct Candidate<'a> {
    subject: Subject,
    path: &'a [String],
    label: &'a str,
    record: Option<&'a crate::browser::catalog::records::Record>,
}

impl Source {
    // 其他项目仍保存旧主体。只在已授权的来源和新旧证据同时匹配时解析，不写引用方。
    fn record_id<'a>(&'a self, prior: &'a Subject) -> &'a str {
        prior
            .evidence
            .as_ref()
            .and_then(|before| self.changes.get(&(prior.id.clone(), before.clone())))
            .map_or(&prior.id, |(id, _)| id)
    }

    fn accepts(&self, prior: &Subject, item: &Candidate<'_>) -> bool {
        let current = &item.subject;
        if prior == current {
            return true;
        }
        let (Some(before), Some(after), Some(record)) =
            (&prior.evidence, &current.evidence, item.record)
        else {
            return false;
        };
        if prior.source != self.scope || current.source != self.scope || prior.kind != current.kind
        {
            return false;
        }
        let matches = |id: &str| {
            self.changes
                .get(&(id.to_owned(), before.clone()))
                .is_some_and(|(new_id, proof)| new_id == &record.entry.id && proof == after)
        };
        let same_record =
            record.entry.id == prior.id || record.space_ids().any(|id| id == &prior.id);
        matches(&prior.id) || (same_record && (before == after || matches(&record.entry.id)))
    }

    fn candidates<'a>(
        &'a self,
        files: Option<&'a GraphFiles>,
    ) -> impl Iterator<Item = Candidate<'a>> {
        let make = |kind, id: &String, label: &'a String| Candidate {
            subject: Subject {
                source: self.scope.clone(),
                kind,
                id: id.clone(),
                evidence: None,
            },
            label,
            path: std::slice::from_ref(label),
            record: None,
        };
        self.project
            .iter()
            .map(move |(id, title)| make(TargetKind::Project, id, title))
            .chain(
                self.canvases
                    .iter()
                    .map(move |(id, name)| make(TargetKind::Canvas, id, name)),
            )
            .chain(files.into_iter().flat_map(|f| &f.entries).filter_map(|r| {
                let id = r.space_record_id.as_ref().unwrap_or(&r.entry.id);
                Some(Candidate {
                    subject: Subject {
                        source: self.scope.clone(),
                        kind: if r.entry.kind == "file" {
                            TargetKind::File
                        } else {
                            TargetKind::Folder
                        },
                        id: id.clone(),
                        evidence: Some(GraphFiles::evidence(r)),
                    },
                    label: r.entry.path.last()?,
                    path: &r.entry.path,
                    record: Some(r),
                })
            }))
    }
}

impl Candidate<'_> {
    fn valid(&self, files: Option<&GraphFiles>) -> bool {
        self.record
            .is_none_or(|r| files.is_some_and(|f| f.verified(r)))
    }
    fn token(&self, tab: &str, revision: &str) -> String {
        let hash = Sha256::new()
            .chain_update(revision)
            .chain_update(serde_json::to_vec(&self.subject).expect("引用身份可序列化"))
            .chain_update(serde_json::to_vec(self.path).expect("相对路径可序列化"))
            .finalize();
        format!("{tab}.{}", migration::hex(&hash))
    }
}

pub(super) fn source_scope(
    space: &str,
    owner_root: &str,
    owner: &str,
    source_root: &str,
    source: &str,
) -> String {
    migration::hex(
        &Sha256::new()
            .chain_update(b"graph/source/v1")
            .chain_update(space)
            .chain_update(owner_root)
            .chain_update(owner)
            .chain_update(source_root)
            .chain_update(source)
            .finalize(),
    )
}

impl ProjectScope {
    pub fn graph_page(&self, cursor: &str, tabs: Tabs<'_>, canvas: &str) -> Result<GraphPage> {
        let snap = self.snapshot(cursor, tabs)?;
        let mut view = snap.view;
        let owner = view.project_id.as_ref().ok_or(InvalidProject)?;
        let mut drawing = snap
            .canvases
            .into_iter()
            .find(|c| c.id == canvas)
            .ok_or(StorageChanged)?
            .drawing;
        if snap.temporary {
            // 仅在内存重定向两类副本自身就能证明的主体，绝不替文件或外部对象恢复授权。
            let old = self.binding(&snap.root, owner)?.ok_or(IdentityChanged)?;
            let self_sources = self.self_sources(owner, &old)?;
            let to = source_scope(&self.space, &snap.root.key, owner, &snap.root.key, owner);
            for subject in drawing
                .nodes
                .iter_mut()
                .filter_map(|node| node.subject.as_mut())
            {
                if matches!(subject.kind, TargetKind::Canvas | TargetKind::Project)
                    && self_sources.contains(&subject.source)
                {
                    subject.source.clone_from(&to);
                }
            }
        }
        let revision = migration::hex(
            &Sha256::new()
                .chain_update(b"graph/v1")
                .chain_update(&view.owner_revision)
                .chain_update(canvas)
                .finalize(),
        );
        let mut sources = HashMap::new();
        for &(browser, key, _) in tabs {
            let Ok(root) = browser.graph_root() else {
                continue;
            };
            let Ok((_, data)) = self.project_data(&root) else {
                continue;
            };
            if key != cursor
                && (snap.temporary
                    || data
                        .as_ref()
                        .is_some_and(|p| !matches!(self.binding(&root, &p.project.id), Ok(None))))
            {
                continue;
            }
            let mut canvases = vec![];
            let changes = data
                .as_ref()
                .filter(|_| !snap.temporary)
                .and_then(|d| d.metadata.as_ref())
                .map(|m| m.bindings.source_changes(&root.key))
                .unwrap_or_default();
            let project = data.map(|data| {
                canvases = data.canvases.into_iter().map(|c| (c.id, c.name)).collect();
                (
                    data.project.id,
                    data.record.map_or(data.project.topic, |r| r.details.name),
                )
            });
            let scope = source_scope(
                &self.space,
                &snap.root.key,
                owner,
                &root.key,
                project.as_ref().map_or("", |p| &p.0),
            );
            sources.insert(
                key.to_owned(),
                Source {
                    scope,
                    project,
                    changes,
                    canvases,
                },
            );
        }
        // 目录名为空白时不能用作组织标签，但仍须与其他窗口的副本比较身份。
        view.choices = sources
            .iter()
            .filter(|(key, _)| key.as_str() != cursor)
            .map(|(key, source)| crate::organization::Choice {
                cursor: key.clone(),
                label: String::new(),
                project_id: source.project.as_ref().map(|p| p.0.clone()),
                parent_id: None,
                details: None,
            })
            .collect();
        Ok(GraphPage {
            owner: view,
            canvas: canvas.to_owned(),
            drawing,
            revision,
            sources,
            temporary: snap.temporary,
            smart_scope: migration::hex(
                &Sha256::new()
                    .chain_update(b"graph/smart/v1")
                    .chain_update(&self.space)
                    .finalize(),
            ),
            smart_names: HashMap::new(),
        })
    }
}

impl GraphPage {
    // 本机库只为本次投影提供名称。存储只保留作用域摘要和查询身份。
    pub fn resolve_smart(&mut self, store: &mut WorkspaceStore, session: &str) {
        if self.temporary {
            return;
        }
        if let Ok(view) = store.smart_current(session) {
            if self.drawing.nodes.iter().any(|n| {
                n.subject
                    .as_ref()
                    .is_some_and(|s| s.kind == TargetKind::Smart)
            }) {
                self.revision = migration::hex(
                    &Sha256::new()
                        .chain_update(&self.revision)
                        .chain_update(&view.revision)
                        .finalize(),
                );
            }
            self.smart_names = view.folders.into_iter().map(|f| (f.id, f.name)).collect();
        }
    }
    pub fn restrict(&mut self, mut conflicts: HashSet<String>) {
        if self.temporary {
            // 临时副本已在构造时严格限制为自己的根。外部重号不能隐藏本图的自引用。
            self.owner.can_save = false;
            return;
        }
        let mut ids = HashSet::new();
        for source in self.sources.values() {
            if let Some((id, _)) = &source.project {
                if !ids.insert(id) {
                    conflicts.insert(id.clone());
                }
            }
        }
        if self
            .owner
            .project_id
            .as_ref()
            .is_some_and(|id| conflicts.contains(id))
        {
            self.owner.can_save = false;
            self.sources.clear();
        } else {
            self.sources.retain(|_, source| {
                source
                    .project
                    .as_ref()
                    .is_none_or(|(id, _)| !conflicts.contains(id))
            });
        }
    }

    pub fn permits(&self, cursor: &str) -> bool {
        self.sources.contains_key(cursor)
    }

    fn image_subject(&self, revision: &str, node: &str) -> Result<&Subject> {
        if revision != self.revision {
            return Err(StorageChanged);
        }
        self.drawing
            .nodes
            .iter()
            .find(|n| n.id == node)
            .and_then(|n| n.subject.as_ref())
            .filter(|s| s.kind == TargetKind::File)
            .ok_or(IdentityChanged)
    }

    pub fn image_origin(&self, revision: &str, node: &str) -> Result<(String, String)> {
        let subject = self.image_subject(revision, node)?;
        let (cursor, source) = self
            .sources
            .iter()
            .find(|(_, source)| source.scope == subject.source)
            .ok_or(IdentityChanged)?;
        Ok((cursor.clone(), source.record_id(subject).to_owned()))
    }

    // 空间内的引用 ID 与当前目录记录 ID 可能不同，必须经完整主体匹配再读取。
    pub fn image_record(
        &self,
        revision: &str,
        node: &str,
        cursor: &str,
        files: &GraphFiles,
    ) -> Result<String> {
        let subject = self.image_subject(revision, node)?;
        let source = self.sources.get(cursor).ok_or(IdentityChanged)?;
        source
            .candidates(Some(files))
            .find(|c| source.accepts(subject, c) && c.valid(Some(files)))
            .and_then(|c| c.record)
            .map(|r| r.entry.id.clone())
            .ok_or(IdentityChanged)
    }

    pub fn references(&self, cursor: &str) -> HashSet<String> {
        let Some(source) = self.sources.get(cursor) else {
            return HashSet::new();
        };
        self.drawing
            .nodes
            .iter()
            .filter_map(|n| n.subject.as_ref())
            .filter(|sub| sub.source == source.scope && sub.evidence.is_some())
            .map(|sub| source.record_id(sub).to_owned())
            .collect()
    }

    pub fn targets(&self, grant: &Grant<'_>) -> Result<Targets> {
        let source = self.sources.get(grant.cursor).ok_or(IdentityChanged)?;
        let targets = source
            .candidates(grant.files)
            .map(|candidate| Target {
                id: candidate.token(grant.tab_id, &self.revision),
                kind: candidate.subject.kind,
                path: candidate.path.to_vec(),
            })
            .collect();
        let answer = Targets {
            version: 1,
            targets,
        };
        if serde_json::to_vec(&answer)
            .map_err(|_| InvalidProject)?
            .len()
            > 16 * 1024 * 1024
        {
            return Err(CanvasLimit);
        }
        Ok(answer)
    }

    pub fn render(&self, grants: &[Grant<'_>]) -> (Graph, HashMap<String, Location>) {
        self.project_nodes(grants, true)
    }

    // 检索只需身份和标签，不转换附件正文或为图片构造 base64。
    pub fn render_search(&self, grants: &[Grant<'_>]) -> (Graph, HashMap<String, Location>) {
        self.project_nodes(grants, false)
    }

    fn project_nodes(
        &self,
        grants: &[Grant<'_>],
        include_captures: bool,
    ) -> (Graph, HashMap<String, Location>) {
        let mut locations = HashMap::new();
        let mut labels = HashMap::new();
        for grant in grants {
            let Some(source) = self.sources.get(grant.cursor) else {
                continue;
            };
            let mut wanted: HashMap<_, Vec<_>> = HashMap::new();
            for node in &self.drawing.nodes {
                if let Some(sub) = &node.subject {
                    if sub.source == source.scope {
                        wanted
                            .entry(source.record_id(sub))
                            .or_default()
                            .push((sub, &node.id))
                    }
                }
            }
            if wanted.is_empty() {
                continue;
            }
            for item in source.candidates(grant.files) {
                let alternate = item
                    .record
                    .into_iter()
                    .flat_map(|r| std::iter::once(&r.entry.id).chain(r.space_ids()))
                    .filter(|id| *id != &item.subject.id);
                let mut nodes = std::iter::once(&item.subject.id)
                    .chain(alternate)
                    .filter_map(|id| wanted.get(id.as_str()))
                    .flatten()
                    .peekable();
                if nodes.peek().is_none() || !item.valid(grant.files) {
                    continue;
                }
                for &(sub, id) in nodes {
                    if !source.accepts(sub, &item) {
                        continue;
                    }
                    let record = item.record.map(|r| RecordSource {
                        tab_id: grant.tab_id.into(),
                        record_id: r.entry.id.clone(),
                    });
                    labels.insert(id, (item.label.to_owned(), record));
                    locations.insert(
                        id.clone(),
                        Location {
                            version: 1,
                            tab_id: grant.tab_id.into(),
                            path: if item.record.is_some() {
                                item.path.to_vec()
                            } else {
                                vec![]
                            },
                            canvas_id: (sub.kind == TargetKind::Canvas).then(|| sub.id.clone()),
                        },
                    );
                }
            }
        }
        let mut unavailable = HashSet::new();
        let nodes = self
            .drawing
            .nodes
            .iter()
            .map(|n| {
                let smart = n
                    .subject
                    .as_ref()
                    .filter(|s| s.kind == TargetKind::Smart && s.source == self.smart_scope)
                    .and_then(|s| self.smart_names.get(&s.id).map(|name| (&s.id, name)));
                let (resolved, source) = labels.remove(&n.id).unzip();
                let label = smart
                    .map(|(_, name)| name.clone())
                    .or_else(|| n.label.clone())
                    .or(resolved);
                let state = if label.is_some() {
                    State::Ready
                } else if n.subject.is_some() {
                    unavailable.insert(n.id.as_str());
                    State::Unavailable
                } else {
                    State::Placeholder
                };
                NodeView {
                    source: source.flatten(),
                    smart_id: smart.map(|(id, _)| id.clone()),
                    id: n.id.clone(),
                    kind: n.kind,
                    label,
                    style: if state == State::Unavailable {
                        None
                    } else {
                        n.style.clone()
                    },
                    state,
                    capture: n
                        .capture
                        .as_ref()
                        .filter(|_| include_captures)
                        .map(|data| data.view()),
                }
            })
            .collect();
        // 只脱敏本次授权投影，不修改原始边，避免撤权后显露关联文字或取消隐藏。
        let mut edges = self.drawing.edges.clone();
        for edge in &mut edges {
            if unavailable.contains(edge.from.as_str()) || unavailable.contains(edge.to.as_str()) {
                edge.redact_label();
            }
        }
        (
            Graph {
                version: 1,
                revision: self.revision.clone(),
                can_save: self.owner.can_save,
                nodes,
                edges,
            },
            locations,
        )
    }

    pub fn save(
        &self,
        scope: &ProjectScope,
        tabs: Tabs<'_>,
        cursor: &str,
        revision: &str,
        edit: Edit,
        grant: Option<Grant<'_>>,
    ) -> Result<()> {
        if !self.owner.can_save {
            return Err(ReadOnly);
        }
        if self.revision != revision {
            return Err(StorageChanged);
        }
        let mut selected = None;
        if let Some(token) = edit.target_token() {
            let grant = grant.as_ref().ok_or(IdentityChanged)?;
            let source = self.sources.get(grant.cursor).ok_or(IdentityChanged)?;
            let item = source
                .candidates(grant.files)
                .find(|c| c.token(grant.tab_id, &self.revision) == token)
                .ok_or(IdentityChanged)?;
            if !item.valid(grant.files) {
                return Err(IdentityChanged);
            }
            selected = Some(item);
        }
        let mut drawing = self.drawing.clone();
        let subject = if let Edit::Smart { id, .. } = &edit {
            if !self.smart_names.contains_key(id) {
                return Err(IdentityChanged);
            }
            Some(Subject {
                source: self.smart_scope.clone(),
                id: id.clone(),
                kind: TargetKind::Smart,
                evidence: None,
            })
        } else {
            selected.as_ref().map(|c| c.subject.clone())
        };
        drawing.apply(edit, subject)?;
        scope.edit_canvases(
            cursor,
            tabs,
            &self.owner.owner_revision,
            |canvases| {
                let canvas = canvases
                    .iter_mut()
                    .find(|c| c.id == self.canvas)
                    .ok_or(StorageChanged)?;
                canvas.drawing = drawing;
                Ok(())
            },
            || {
                if let (Some(item), Some(grant)) = (&selected, &grant) {
                    let fresh = scope.graph_page(cursor, tabs, &self.canvas)?;
                    let source = fresh.sources.get(grant.cursor).ok_or(IdentityChanged)?;
                    if source.scope != item.subject.source
                        || !item.valid(grant.files)
                        || fresh.owner.revision != self.owner.revision
                    {
                        return Err(IdentityChanged);
                    }
                }
                Ok(())
            },
        )
    }
}

impl GraphPage {
    pub fn tracks(&self, cursor: &str) -> bool {
        self.sources.get(cursor).is_some_and(|source| {
            self.drawing.nodes.iter().any(|n| {
                n.subject
                    .as_ref()
                    .is_some_and(|sub| sub.source == source.scope)
            })
        })
    }
}

impl ProjectScope {
    pub fn graph_watch(
        &self,
        browser: &Browser,
        home: &std::path::Path,
        signal: std::sync::Arc<dyn Fn() + Send + Sync>,
    ) -> Result<crate::browser::catalog::GraphWatch> {
        let root = browser.graph_root().map_err(Root)?;
        let view = self.current(&root)?;
        let mut private = None;
        if view.project.is_some() && view.storage == StorageHint::Private {
            let dir = self
                .private_parent(&root, false)?
                .dir
                .ok_or(StorageChanged)?;
            let path = home
                .join("spaces")
                .join(&self.space)
                .join("projects")
                .join(&root.location);
            let observed = Dir::open_ambient_dir(&path, cap_std::ambient_authority())?;
            if migration::identity(&observed)? != migration::identity(&dir)? {
                return Err(StorageChanged);
            }
            private = Some(path);
        }
        crate::browser::catalog::GraphWatch::new(browser, private.as_deref(), signal)
            .map_err(|_| StorageChanged)
    }
}

mod inbox;

pub mod search;
