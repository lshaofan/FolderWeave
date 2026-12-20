use super::*;
use crate::browser::{catalog::records::Record, graph::GraphFiles, Browser};
use std::collections::HashMap;

// 一条在位记录可以对应同一工作空间重连前的多个编号。编号只用于查找，展示仍核对原件证据。
fn source_ids(record: &Record) -> impl Iterator<Item = &String> {
    std::iter::once(&record.entry.id).chain(record.space_ids())
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Origin {
    pub root: String,
    pub id: String,
    pub evidence: String,
}
impl Origin {
    pub fn valid(&self) -> bool {
        let digest = |s: &str| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit());
        digest(&self.root)
            && digest(&self.evidence)
            && Uuid::parse_str(&self.id).is_ok_and(|u| !u.is_nil() && u.to_string() == self.id)
    }
    fn new(files: &GraphFiles, r: &Record) -> Self {
        Self {
            root: files.root_key().to_owned(),
            id: r.space_record_id.as_ref().unwrap_or(&r.entry.id).clone(),
            evidence: GraphFiles::evidence(r),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Sources {
    version: u32,
    pub entries: Vec<Source>,
}
#[derive(Debug, Serialize)]
pub struct Source {
    pub id: String,
    path: Vec<String>,
    kind: String,
}

impl GraphFiles {
    pub fn inbox_sources(&self, name: &str, kind: &str) -> Result<Sources> {
        if !matches!(kind, "file" | "folder") {
            return Err(Error::InvalidQuery);
        }
        let entries = self
            .entries
            .iter()
            .filter(|r| {
                r.entry.kind == kind
                    && (name.is_empty() || r.entry.path.last().is_some_and(|n| n == name))
            })
            .map(|r| Source {
                id: r.entry.id.clone(),
                kind: r.entry.kind.clone(),
                path: r.entry.path.clone(),
            })
            .collect();
        let result = Sources {
            version: 1,
            entries,
        };
        if serde_json::to_vec(&result)
            .map_err(|_| Error::StorageError)?
            .len()
            > 16 * 1024 * 1024
        {
            return Err(Error::CatalogLimit);
        }
        Ok(result)
    }
}

impl Inbox {
    pub fn add_source(&mut self, files: &GraphFiles, record: &str) -> Result<()> {
        let r = files
            .entries
            .iter()
            .find(|r| r.entry.id == record && files.verified(r))
            .ok_or(Error::StaleRevision)?;
        let origin = Origin::new(files, r);
        if self
            .entries
            .iter()
            .filter(|e| e.state == State::Pending)
            .filter_map(|e| e.origin.as_ref())
            .any(|o| {
                o.root == origin.root
                    && o.evidence == origin.evidence
                    && source_ids(r).any(|id| id == &o.id)
            })
        {
            return Err(Error::DuplicateName);
        }
        let format = if r.entry.kind == "file" {
            CaptureFormat::File
        } else {
            CaptureFormat::Folder
        };
        self.entries.push(Entry {
            id: Uuid::new_v4().to_string(),
            state: State::Pending,
            format,
            origin: Some(origin),
            content: String::new(),
            category: None,
            label: String::new(),
        });
        Ok(())
    }

    // 仅在已授权标签重建文件名。离线、失联或规则变化时保留条目但不暴露旧名。
    pub fn project_labels(&mut self, store: &mut WorkspaceStore, s: &str, b: &Browser) {
        let Ok(root) = b.root_key() else { return };
        let wanted: HashSet<_> = self
            .entries
            .iter()
            .filter_map(|e| e.origin.as_ref())
            .filter(|o| o.root == root)
            .map(|o| o.id.clone())
            .collect();
        if wanted.is_empty() {
            return;
        }
        let Ok((rev, _)) = store.catalog_base(s, &root) else {
            return;
        };
        let Ok(files) = b
            .graph_catalog(store, s, &rev.to_string())
            .and_then(|c| c.resolve(Some(&wanted)))
        else {
            return;
        };
        let names: HashMap<_, _> = files
            .entries
            .iter()
            .filter(|r| files.verified(r))
            .flat_map(|r| {
                let evidence = GraphFiles::evidence(r);
                source_ids(r)
                    .filter(|id| wanted.contains(*id))
                    .map(move |id| ((id.clone(), evidence.clone()), r.entry.path.last()))
            })
            .collect();
        for entry in &mut self.entries {
            if let Some(o) = entry.origin.as_ref().filter(|o| o.root == root) {
                if let Some(Some(name)) = names.get(&(o.id.clone(), o.evidence.clone())) {
                    entry.label = (*name).clone()
                }
            }
        }
    }
}

impl GraphFiles {
    pub fn inbox_baseline(&self) -> HashSet<String> {
        self.entries
            .iter()
            .filter(|r| r.entry.kind == "file")
            .flat_map(source_ids)
            .cloned()
            .collect()
    }
}
impl Inbox {
    pub fn accumulate(&mut self, files: &GraphFiles, seen: &HashSet<String>) -> Result<bool> {
        let prior: HashSet<_> = self
            .entries
            .iter()
            .filter_map(|entry| entry.origin.as_ref())
            .filter(|o| o.root == files.root_key())
            .map(|o| o.id.clone())
            .collect();
        let before = self.entries.len();
        for r in &files.entries {
            if r.entry.kind != "file"
                || source_ids(r).any(|id| seen.contains(id) || prior.contains(id))
            {
                continue;
            }
            if !files.verified(r) {
                return Err(Error::StaleRevision);
            }
            self.entries.push(Entry {
                id: Uuid::new_v4().to_string(),
                state: State::Pending,
                format: CaptureFormat::File,
                origin: Some(Origin::new(files, r)),
                content: String::new(),
                category: None,
                label: String::new(),
            });
        }
        Ok(self.entries.len() != before)
    }
}
