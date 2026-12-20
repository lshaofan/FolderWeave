//! 收集条目属于工作空间。正文只留在本机库，投影不向列表发送附件。
mod source;
use crate::{
    graph::{CaptureFormat, Drawing, Edit as GraphEdit},
    workspace::{WorkspaceError as Error, WorkspaceStore},
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use source::Origin;
pub use source::Sources;
use std::collections::HashSet;
use uuid::Uuid;

const LIMIT: usize = 32 * 1024 * 1024;
const SCHEMA: &str =
    "CREATE TABLE inbox_v1 (space_id TEXT PRIMARY KEY, revision INTEGER, payload BLOB)";
type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Deserialize)]
#[serde(
    tag = "op",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Edit {
    Capture {
        format: CaptureFormat,
        content: String,
    },
    Source {
        tab_id: String,
        record_id: String,
    },
    Watch {
        tab_id: String,
        enabled: bool,
    },
    Classify {
        ids: Vec<String>,
        category: String,
    },
    Ignore {
        ids: Vec<String>,
    },
    Restore {
        ids: Vec<String>,
    },
    Reference {
        ids: Vec<String>,
        cursor: String,
        canvas_id: String,
        graph_revision: String,
        parent: Option<String>,
        generation: Option<String>,
    },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub version: u32,
    pub revision: String,
    pub can_edit: bool,
    pub watching: Vec<String>,
    pub items: Vec<Item>,
}
#[derive(Debug, Serialize)]
pub struct Item {
    pub id: String,
    pub state: State,
    pub format: CaptureFormat,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Pending,
    Classified,
    Ignored,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    state: State,
    format: CaptureFormat,
    content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    origin: Option<Origin>,
    #[serde(skip)]
    label: String,
}

fn valid_category(s: &str) -> bool {
    !s.contains(char::is_control) && (1..=80).contains(&s.chars().count()) && s.trim() == s
}
impl Entry {
    fn validate(&mut self) -> Result<()> {
        if self
            .category
            .as_deref()
            .is_some_and(|c| self.state != State::Classified || !valid_category(c))
            || !Uuid::try_parse(&self.id).is_ok_and(|u| !u.is_nil() && u.to_string() == self.id)
        {
            return Err(Error::StorageError);
        }
        if let Some(origin) = &self.origin {
            if !origin.valid()
                || !matches!(self.format, CaptureFormat::File | CaptureFormat::Folder)
                || !self.content.is_empty()
            {
                return Err(Error::StorageError);
            }
            return Ok(());
        }
        let mut drawing = Drawing::default();
        drawing
            .apply(
                GraphEdit::Capture {
                    parent: None,
                    format: self.format,
                    content: self.content.clone(),
                },
                None,
            )
            .map_err(|_| Error::InvalidQuery)?;
        self.label = drawing
            .nodes
            .pop()
            .and_then(|n| n.label)
            .ok_or(Error::InvalidQuery)?;
        Ok(())
    }
}

pub struct Inbox {
    session: String,
    space: String,
    revision: u64,
    can_edit: bool,
    entries: Vec<Entry>,
}

fn table_exists(db: &Connection) -> Result<bool> {
    let schema: Option<String> = db
        .query_row(
            "SELECT sql FROM main.sqlite_schema WHERE name='inbox_v1' COLLATE NOCASE",
            [],
            |r| r.get(0),
        )
        .optional()?;
    match schema.as_deref() {
        None => Ok(false),
        Some(SCHEMA) => Ok(true),
        _ => Err(Error::NewerFormat),
    }
}

fn read(db: &Connection, space: &str) -> Result<(u64, Vec<Entry>)> {
    if !table_exists(db)? {
        return Ok((0, vec![]));
    }
    let row: Option<(u64, Vec<u8>)> = db
        .query_row(
            "SELECT revision, CASE WHEN length(payload)<=?2 THEN payload END
         FROM main.inbox_v1 WHERE space_id=?1",
            params![space, LIMIT],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((revision, bytes)) = row else {
        return Ok((0, vec![]));
    };
    let mut entries: Vec<Entry> =
        serde_json::from_slice(&bytes).map_err(|_| Error::StorageError)?;
    let mut ids = HashSet::new();
    if revision == 0
        || entries
            .iter_mut()
            .any(|e| e.validate().is_err() || !ids.insert(e.id.clone()))
    {
        return Err(Error::StorageError);
    }
    Ok((revision, entries))
}

impl WorkspaceStore {
    pub fn inbox(&mut self, s: &str) -> Result<Inbox> {
        self.validate(s)?;
        let workspace = self.current()?;
        let (revision, entries) = read(&self.db, &workspace.active_id)?;
        Ok(Inbox {
            session: s.to_owned(),
            space: workspace.active_id,
            revision,
            can_edit: workspace.mode.can_organize(),
            entries,
        })
    }
}

impl Inbox {
    pub fn view(self, watching: Vec<String>) -> View {
        View {
            version: 1,
            revision: self.revision.to_string(),
            can_edit: self.can_edit,
            watching,
            items: self
                .entries
                .into_iter()
                .map(|e| Item {
                    id: e.id,
                    state: e.state,
                    format: e.format,
                    label: e.label,
                    category: e.category,
                })
                .collect(),
        }
    }
    pub fn check(&self, revision: &str) -> Result<()> {
        if !self.can_edit {
            return Err(Error::ReadOnly);
        }
        if self.revision.to_string() != revision || self.revision >= i64::MAX as u64 {
            return Err(Error::StaleRevision);
        }
        Ok(())
    }
    pub fn capture(&mut self, format: CaptureFormat, content: String) -> Result<()> {
        let mut entry = Entry {
            id: Uuid::new_v4().to_string(),
            state: State::Pending,
            format,
            content,
            category: None,
            origin: None,
            label: String::new(),
        };
        entry.validate()?;
        self.entries.push(entry);
        Ok(())
    }
    fn select(&self, ids: &[String], pending: bool) -> Result<Vec<usize>> {
        let unique: HashSet<_> = ids.iter().collect();
        if !(1..=100).contains(&ids.len()) || unique.len() != ids.len() {
            return Err(Error::StaleRevision);
        }
        let indices: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| unique.contains(&e.id) && (e.state == State::Pending) == pending)
            .map(|(i, _)| i)
            .collect();
        if ids.len() != indices.len() {
            return Err(Error::StaleRevision);
        }
        Ok(indices)
    }
    pub fn transition(
        &mut self,
        ids: &[String],
        state: State,
        category: Option<String>,
    ) -> Result<()> {
        let category = category.map(|s| s.trim().to_owned());
        if category
            .as_deref()
            .is_some_and(|c| state != State::Classified || !valid_category(c))
        {
            return Err(Error::InvalidName);
        }
        for index in self.select(ids, state != State::Pending)? {
            self.entries[index].state = state;
            self.entries[index].category = category.clone();
        }
        Ok(())
    }
    pub fn batch(&self, ids: &[String]) -> Result<Batch<'_>> {
        Ok(Batch {
            session: &self.session,
            space: &self.space,
            entries: self
                .select(ids, true)?
                .into_iter()
                .map(|i| &self.entries[i])
                .collect(),
        })
    }
    pub fn save(&self, store: &mut WorkspaceStore, s: &str) -> Result<()> {
        self.prepare(store, s)?.commit()
    }
    pub fn prepare<'a>(&self, store: &'a mut WorkspaceStore, s: &str) -> Result<Pending<'a>> {
        store.validate(s)?;
        if self.session != s {
            return Err(Error::StaleSession);
        }
        let current = store.current()?;
        if current.active_id != self.space || !current.mode.can_organize() {
            return Err(Error::ReadOnly);
        }
        let bytes = serde_json::to_vec(&self.entries).map_err(|_| Error::StorageError)?;
        if bytes.len() > LIMIT {
            return Err(Error::CatalogLimit);
        }
        let tx = store.db.transaction()?;
        if !table_exists(&tx)? {
            tx.execute(SCHEMA, [])?;
        }
        let changed = if self.revision == 0 {
            tx.execute(
                "INSERT INTO main.inbox_v1(space_id,revision,payload)
                 VALUES(?1,1,?2) ON CONFLICT DO NOTHING",
                params![self.space, bytes],
            )?
        } else {
            tx.execute(
                "UPDATE main.inbox_v1 SET revision=revision+1,payload=?2
                 WHERE space_id=?1 AND revision=?3",
                params![self.space, bytes, self.revision],
            )?
        };
        if changed != 1 {
            return Err(Error::StaleRevision);
        }
        Ok(Pending(tx))
    }
}

pub struct Pending<'a>(rusqlite::Transaction<'a>);
impl Pending<'_> {
    pub fn commit(self) -> Result<()> {
        Ok(self.0.commit()?)
    }
}
pub struct Batch<'a> {
    pub(crate) session: &'a str,
    pub(crate) space: &'a str,
    entries: Vec<&'a Entry>,
}
impl Batch<'_> {
    pub fn wanted(&self, root: &str) -> HashSet<String> {
        self.entries
            .iter()
            .filter_map(|e| e.origin.as_ref())
            .filter(|o| o.root == root)
            .map(|o| o.id.clone())
            .collect()
    }
    pub(crate) fn records(
        &self,
    ) -> impl Iterator<Item = (&str, CaptureFormat, &str, Option<(&str, &str, &str)>)> {
        self.entries.iter().map(|e| {
            (
                e.id.as_str(),
                e.format,
                e.content.as_str(),
                e.origin
                    .as_ref()
                    .map(|o| (o.root.as_str(), o.id.as_str(), o.evidence.as_str())),
            )
        })
    }
}

#[cfg(test)]
mod tests;
