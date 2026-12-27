//! 仅保存在已授权窗口内的可重建索引。原件正文、命中数和摘要不写入目录快照。
pub mod query;
use crate::browser::catalog::{CatalogError, CatalogView, Entry};
use crate::browser::search::{SearchReader, TextGrant};
use crate::metadata::{Kind, MetadataView};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};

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
    pub rank: u32,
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

pub const MAX_INDEX_BYTES: usize = 32 * 1024 * 1024;

/// 每个窗口共享一个额度。建立中、已发布及被并发读取的索引都占用额度，
/// 最后一位持有者释放时归还。失败和取消沿用相同的释放路径。
#[derive(Clone, Default)]
pub struct IndexBudget(Arc<AtomicUsize>);
struct Charge {
    budget: IndexBudget,
    bytes: usize,
}
impl Charge {
    fn add(&mut self, n: usize) -> Result<(), CatalogError> {
        self.budget
            .0
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
                used.checked_add(n).filter(|sum| *sum <= MAX_INDEX_BYTES)
            })
            .map_err(|_| CatalogError::CatalogLimit)?;
        self.bytes += n;
        Ok(())
    }
}
impl Drop for Charge {
    fn drop(&mut self) {
        self.budget.0.fetch_sub(self.bytes, Ordering::Relaxed);
    }
}

pub struct Index {
    pub revision: String,
    tab_id: String,
    root: String,
    charge: Charge,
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
        IndexBudget::default().build(tab_id, root, view, attributes, text, cancelled)
    }
}

impl IndexBudget {
    pub fn build(
        &self,
        tab_id: String,
        root: String,
        view: CatalogView,
        attributes: Attributes,
        text: Option<(&TextGrant, &SearchReader)>,
        cancelled: &AtomicBool,
    ) -> Result<Index, CatalogError> {
        if let Some((grant, reader)) = text {
            if !grant.valid(reader)? {
                return Err(CatalogError::RescanRequired);
            }
        }
        let mut index = Index {
            revision: view.revision,
            tab_id,
            root,
            charge: Charge {
                budget: self.clone(),
                bytes: 0,
            },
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
            index
                .charge
                .add(fields.iter().map(|(_, v)| v.len()).sum())?;
            index.documents.push(Document {
                entry,
                fields,
                body,
            });
        }
        Ok(index)
    }
}

impl Index {
    /// 只给本次索引中在位的记录附加备注，不新增可检索条目或修改目录元数据。
    pub fn add_record_notes(
        &mut self,
        mut notes: HashMap<String, String>,
        cancelled: &AtomicBool,
    ) -> Result<(), CatalogError> {
        for doc in &mut self.documents {
            if notes.is_empty() {
                break;
            }
            check(cancelled)?;
            if let Some(note) = notes.remove(&doc.entry.id) {
                self.charge.add(note.len())?;
                doc.fields.push(("note", note));
            }
        }
        Ok(())
    }

    /// 调用者先重新核验相同授权和文件凭据。只复用已建索引的字段，绝不在此打开原件。
    pub fn reuse_indexed_body(
        &mut self,
        source: &Self,
        cancelled: &AtomicBool,
    ) -> Result<(), CatalogError> {
        if self.revision != source.revision {
            return Err(CatalogError::RescanRequired);
        }
        let by_id: HashMap<_, _> = source
            .documents
            .iter()
            .filter(|d| d.body.is_some())
            .map(|d| (&d.entry.id, d))
            .collect();
        for d in &mut self.documents {
            check(cancelled)?;
            if let Some(previous) = by_id.get(&d.entry.id).filter(|doc| doc.entry == d.entry) {
                if let Some((_, text)) = previous.fields.iter().find(|(name, _)| *name == "body") {
                    self.charge.add(text.len())?;
                    d.fields.push(("body", text.clone()));
                }
            }
        }
        Ok(())
    }

    pub fn append(
        &self,
        view: &mut SearchView,
        query: Option<&query::Query>,
        cancelled: &AtomicBool,
    ) -> Result<(), CatalogError> {
        self.append_if(view, query, cancelled, |_| true)
    }

    /// 只按同代目录的完整记录计数和排名，不为未返回的命中重新打开目录。
    /// 宿主在发布及回跳前仍须检查监听代次、授权，并逐件核验实际返回项。
    pub fn append_verified(
        &self,
        view: &mut SearchView,
        query: &query::Query,
        cancelled: &AtomicBool,
        files: &crate::browser::graph::GraphFiles,
    ) -> Result<bool, CatalogError> {
        let mut records = HashMap::with_capacity(files.entries.len().min(self.documents.len()));
        if !self.documents.is_empty() {
            for r in &files.entries {
                check(cancelled)?;
                if files.searchable_record(&self.revision, r) {
                    records.insert(r.entry.id.as_str(), &r.entry);
                }
            }
        }
        let mut partial = false;
        self.append_if(view, Some(query), cancelled, |e| {
            let valid = e.id == "root" || records.get(e.id.as_str()).is_some_and(|r| *r == e);
            partial |= !valid;
            valid
        })?;
        Ok(partial)
    }

    fn append_if(
        &self,
        view: &mut SearchView,
        query: Option<&query::Query>,
        cancelled: &AtomicBool,
        mut permitted: impl FnMut(&Entry) -> bool,
    ) -> Result<(), CatalogError> {
        view.bytes += self.charge.bytes;
        if view.bytes > MAX_INDEX_BYTES {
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
            check(cancelled)?;
            if !permitted(e) {
                continue;
            }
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
    /// 复核返回的已索引原件仍可读取。只校验同一文件的权限与元数据，不读取正文。
    pub fn check_returned_text(
        &self,
        browser: &crate::browser::Browser,
        ids: &std::collections::HashSet<String>,
    ) -> Result<(), CatalogError> {
        browser.search_proof(
            self.documents
                .iter()
                .filter(|d| d.body.is_some() && ids.contains(&d.entry.id))
                .map(|d| (&d.entry, d.body.as_ref())),
            &AtomicBool::new(false),
        )?;
        Ok(())
    }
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
