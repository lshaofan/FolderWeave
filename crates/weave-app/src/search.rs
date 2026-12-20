//! 仅保存在已授权窗口内的可重建索引。原件正文、命中数和摘要不写入目录快照。
pub mod query;
use crate::browser::catalog::{CatalogError, CatalogView, Entry};
use crate::browser::search::{SearchReader, TextGrant};
use crate::metadata::{Kind, MetadataView};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub tab_id: String,
    pub record_id: String,
    pub root: String,
    pub path: Vec<String>,
    pub kind: String,
    pub size: Option<u64>,
    pub source: &'static str,
    pub excerpt: String,
    pub ranges: Vec<[usize; 2]>,
    #[serde(skip)]
    rank: u32,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scope {
    pub tab_id: String,
    pub path: Vec<String>,
    pub types: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchView {
    pub version: u32,
    pub revision: String,
    pub paused: bool,
    pub workspace_paused: bool,
    pub cleared: bool,
    pub bytes: usize,
    pub indexed: usize,
    pub total: usize,
    pub hits: Vec<Hit>,
    pub scopes: Vec<Scope>,
}

impl Default for SearchView {
    fn default() -> Self {
        Self {
            version: 1,
            revision: String::new(),
            paused: false,
            workspace_paused: false,
            cleared: false,
            bytes: 0,
            indexed: 0,
            total: 0,
            hits: Vec::new(),
            scopes: Vec::new(),
        }
    }
}

struct Document {
    body: Option<crate::browser::catalog::records::FileStamp>,
    entry: Entry,
    fields: Vec<(&'static str, String)>,
}

#[derive(Default)]
pub struct Attributes {
    pub metadata: Vec<MetadataView>,
    pub project: Vec<(&'static str, String)>,
}

pub struct Index {
    pub revision: String,
    tab_id: String,
    root: String,
    bytes: usize,
    documents: Vec<Document>,
}

pub fn check(cancelled: &AtomicBool) -> Result<(), CatalogError> {
    if cancelled.load(Ordering::Acquire) {
        return Err(CatalogError::Cancelled);
    }
    Ok(())
}

impl Index {
    pub fn build(
        tab_id: String,
        root: String,
        view: CatalogView,
        attributes: Attributes,
        text: Option<(&TextGrant, &SearchReader)>,
        cancelled: &AtomicBool,
    ) -> Result<Self, CatalogError> {
        if let Some((grant, reader)) = text {
            if !grant.valid(reader)? {
                return Err(CatalogError::RescanRequired);
            }
        }
        let mut index = Self {
            revision: view.revision,
            tab_id,
            root,
            bytes: 0,
            documents: vec![],
        };
        let mut assigned = assigned_fields(attributes.metadata);
        for entry in view.records.into_iter().filter(|e| e.state == "present") {
            check(cancelled)?;
            let Some(name) = entry.path.last() else {
                continue;
            };
            let mut fields = vec![
                ("name", name.clone()),
                ("path", format!("{}/{}", index.root, entry.path.join("/"))),
                (
                    "basic",
                    match entry.size {
                        Some(size) => format!("file 文件 {size} B"),
                        None => "folder 目录 文件夹".into(),
                    },
                ),
            ];
            fields.extend(attributes.project.iter().cloned());
            fields.extend(assigned.remove(&entry.id).unwrap_or_default());
            let mut body = None;
            if let Some((grant, reader)) = text {
                if let Some((value, stamp)) = grant.text(reader, &entry)? {
                    fields.push(("body", value));
                    body = Some(stamp);
                }
            }
            index.bytes += fields.iter().map(|(_, v)| v.len()).sum::<usize>();
            if index.bytes > 32 * 1024 * 1024 {
                return Err(CatalogError::CatalogLimit);
            }
            index.documents.push(Document {
                entry,
                fields,
                body,
            });
        }
        Ok(index)
    }

    pub fn append(
        &self,
        view: &mut SearchView,
        query: Option<&query::Query>,
        cancelled: &AtomicBool,
    ) -> Result<(), CatalogError> {
        view.bytes += self.bytes;
        if view.bytes > 32 * 1024 * 1024 {
            return Err(CatalogError::CatalogLimit);
        }
        view.indexed += self.documents.len();
        let Some(query) = query else { return Ok(()) };
        for doc in &self.documents {
            check(cancelled)?;
            let e = &doc.entry;
            let Some(found) = query.matches(e, &self.root, &doc.fields, cancelled)? else {
                continue;
            };
            view.total += 1;
            // 跨根保留最好的 100 项。相同优先级按标签顺序和目录的稳定顺序排列。
            let at = view.hits.partition_point(|hit| hit.rank <= found.rank);
            if at < 100 {
                view.hits.insert(
                    at,
                    Hit {
                        tab_id: self.tab_id.clone(),
                        record_id: e.id.clone(),
                        root: self.root.clone(),
                        path: e.path.clone(),
                        kind: e.kind.clone(),
                        size: e.size,
                        source: found.source,
                        excerpt: found.excerpt,
                        ranges: found.ranges,
                        rank: found.rank,
                    },
                );
                view.hits.truncate(100);
            }
        }
        Ok(())
    }
}

#[derive(Debug, serde::Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Edit {
    Workspace {
        revision: String,
        paused: bool,
    },
    Text {
        revision: String,
        cursor: String,
        scope: Target,
        types: Vec<String>,
    },
    Pause {
        revision: String,
    },
    Resume {
        revision: String,
    },
    Clear {
        revision: String,
    },
    Rebuild {
        revision: String,
    },
}
impl Edit {
    pub fn revision(&self) -> &str {
        match self {
            Self::Workspace { revision, .. }
            | Self::Text { revision, .. }
            | Self::Pause { revision }
            | Self::Resume { revision }
            | Self::Clear { revision }
            | Self::Rebuild { revision } => revision,
        }
    }
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Target {
    Root,
    Current,
}

type Fields = Vec<(&'static str, String)>;

fn assigned_fields(metadata: Vec<MetadataView>) -> HashMap<String, Fields> {
    let mut map = HashMap::new();
    for view in metadata {
        let tags = view
            .tags
            .into_iter()
            .map(|tag| (tag.id, tag.name))
            .collect::<HashMap<_, _>>();
        let definitions = view
            .fields
            .into_iter()
            .map(|f| (f.id, (f.name, f.kind)))
            .collect::<HashMap<_, _>>();
        for assignment in view.assignments {
            let fields = map.entry(assignment.record_id).or_insert_with(Vec::new);
            for id in assignment.tag_ids {
                if let Some(name) = tags.get(&id) {
                    fields.push(("tag", name.clone()));
                }
            }
            for (id, values) in assignment.values {
                let Some((name, kind)) = definitions.get(&id) else {
                    continue;
                };
                for value in values {
                    fields.push(("attr", query::attribute_key(name, &value)));
                    match kind {
                        Kind::Text | Kind::Multiline => fields.push(("note", value)),
                        Kind::Boolean => {
                            let labels = match value.as_str() {
                                "true" => ["是", "Yes"],
                                "false" => ["否", "No"],
                                _ => continue,
                            };
                            for label in labels {
                                fields.push(("attr", query::attribute_key(name, label)));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    map
}

impl Index {
    pub fn proof(
        &self,
        browser: &crate::browser::Browser,
        cancelled: &AtomicBool,
    ) -> Result<[u8; 32], CatalogError> {
        browser.search_proof(
            self.documents
                .iter()
                .map(|doc| (&doc.entry, doc.body.as_ref())),
            cancelled,
        )
    }
}
