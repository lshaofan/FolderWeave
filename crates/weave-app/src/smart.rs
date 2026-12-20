//! 智能文件夹只保存表达式。授权、索引和结果仍由调用窗口的搜索会话维护。
use crate::search::query::Query;
use crate::workspace::{WorkspaceError, WorkspaceStore};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

type Result<T> = std::result::Result<T, WorkspaceError>;
const LIMIT: usize = 4 * 1024 * 1024;
// 保留首版建表语句的空白。SQLite 记录到 sqlite_schema 时去掉 IF NOT EXISTS。
const SCHEMA: &str = "CREATE TABLE smart_folders_v1 (
            space_id TEXT PRIMARY KEY, revision INTEGER, payload BLOB)";

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub query: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub version: u32,
    pub revision: String,
    pub can_edit: bool,
    pub folders: Vec<Folder>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Edit {
    Create {
        revision: String,
        name: String,
        query: String,
    },
    Update {
        revision: String,
        id: String,
        name: String,
        query: String,
    },
    Remove {
        revision: String,
        id: String,
    },
}

impl Edit {
    fn revision(&self) -> &str {
        match self {
            Self::Create { revision, .. }
            | Self::Update { revision, .. }
            | Self::Remove { revision, .. } => revision,
        }
    }
}

fn name_key(name: &str) -> String {
    name.nfc().collect::<String>().to_lowercase()
}

fn valid_name(name: &str) -> bool {
    !name.contains(char::is_control) && (1..=64).contains(&name.trim().chars().count())
}

fn checked_folder(folders: &[Folder], id: String, name: String, query: String) -> Result<Folder> {
    let trimmed = name.trim();
    if !valid_name(&name) {
        return Err(WorkspaceError::InvalidName);
    }
    let key = name_key(trimmed);
    if folders
        .iter()
        .any(|f| f.id != id && name_key(&f.name) == key)
    {
        return Err(WorkspaceError::DuplicateName);
    }
    if query.trim().is_empty() {
        return Err(WorkspaceError::InvalidQuery);
    }
    Query::parse(&query).map_err(|code| match code {
        "INVALID_REGEX" => WorkspaceError::InvalidRegex,
        _ => WorkspaceError::InvalidQuery,
    })?;
    Ok(Folder {
        id,
        name: trimmed.to_owned(),
        query,
    })
}

fn read(db: &Connection, space: &str) -> Result<(u64, Vec<Folder>)> {
    let schema: Option<String> = db
        .query_row(
            "SELECT sql FROM main.sqlite_schema WHERE name='smart_folders_v1' COLLATE NOCASE",
            [],
            |r| r.get(0),
        )
        .optional()?;
    match schema.as_deref() {
        None => return Ok((0, vec![])),
        Some(SCHEMA) => {}
        _ => return Err(WorkspaceError::NewerFormat),
    }
    let row: Option<(u64, Vec<u8>)> = db
        .query_row(
            "SELECT revision, CASE WHEN length(payload) <= ?2 THEN payload END
         FROM main.smart_folders_v1 WHERE space_id=?1",
            params![space, LIMIT],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((revision, bytes)) = row else {
        return Ok((0, vec![]));
    };
    let folders: Vec<Folder> =
        serde_json::from_slice(&bytes).map_err(|_| WorkspaceError::StorageError)?;
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    // 不为列表预编译每条正则。保存和调用时分别沿用搜索解析器的语法和预算。
    if revision == 0
        || folders.iter().any(|f| {
            !Uuid::try_parse(&f.id).is_ok_and(|id| !id.is_nil() && id.to_string() == f.id)
                || !ids.insert(&f.id)
                || !valid_name(&f.name)
                || f.name.trim() != f.name
                || !names.insert(name_key(&f.name))
                || f.query.trim().is_empty()
                || f.query.len() > Query::MAX_BYTES
        })
    {
        return Err(WorkspaceError::StorageError);
    }
    Ok((revision, folders))
}

impl WorkspaceStore {
    pub fn smart_current(&mut self, session: &str) -> Result<View> {
        self.validate(session)?;
        let workspace = self.current()?;
        let (revision, folders) = read(&self.db, &workspace.active_id)?;
        Ok(View {
            version: 1,
            revision: revision.to_string(),
            can_edit: workspace.mode.can_organize(),
            folders,
        })
    }

    pub fn smart_apply(&mut self, session: &str, edit: Edit) -> Result<View> {
        self.validate(session)?;
        let workspace = self.current()?;
        if !workspace.mode.can_organize() {
            return Err(WorkspaceError::ReadOnly);
        }
        let tx = self.db.transaction()?;
        let (current, mut folders) = read(&tx, &workspace.active_id)?;
        if current.to_string() != edit.revision() || current >= i64::MAX as u64 {
            return Err(WorkspaceError::StaleRevision);
        }
        let position = |id: &str| {
            folders
                .iter()
                .position(|item| item.id == id)
                .ok_or(WorkspaceError::StaleRevision)
        };
        match edit {
            Edit::Create { name, query, .. } => folders.push(checked_folder(
                &folders,
                Uuid::new_v4().to_string(),
                name,
                query,
            )?),
            Edit::Update {
                id, name, query, ..
            } => {
                let at = position(&id)?;
                folders[at] = checked_folder(&folders, id, name, query)?;
            }
            Edit::Remove { id, .. } => {
                folders.remove(position(&id)?);
            }
        }
        let payload = serde_json::to_vec(&folders).map_err(|_| WorkspaceError::StorageError)?;
        if payload.len() > LIMIT {
            return Err(WorkspaceError::CatalogLimit);
        }
        let revision = current + 1;
        if current == 0 && !tx.table_exists(Some("main"), "smart_folders_v1")? {
            tx.execute(SCHEMA, [])?;
        }
        let changed = tx.execute(
            "INSERT INTO main.smart_folders_v1(space_id, revision, payload) VALUES (?1, ?2, ?3)
             ON CONFLICT(space_id) DO UPDATE SET revision=excluded.revision, payload=excluded.payload",
            params![workspace.active_id, revision, payload])?;
        if changed != 1 {
            return Err(WorkspaceError::StorageError);
        }
        tx.commit()?;
        Ok(View {
            version: 1,
            revision: revision.to_string(),
            can_edit: true,
            folders,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smart_corrupt_identity_cannot_be_displayed_or_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = WorkspaceStore::open(dir.path()).unwrap();
        let s = store.current().unwrap().session;
        let create = |rev: &str, name: &str| Edit::Create {
            revision: rev.into(),
            name: name.into(),
            query: "tag:设计".into(),
        };
        store.smart_apply(&s, create("0", "合成")).unwrap();
        let corrupt = br#"[{"id":"bad","name":"example","query":"ext:txt"}]"#;
        store
            .db
            .execute(
                "UPDATE smart_folders_v1 SET payload=?1",
                [corrupt.as_slice()],
            )
            .unwrap();
        assert!(matches!(
            store.smart_current(&s),
            Err(WorkspaceError::StorageError)
        ));
        assert!(matches!(
            store.smart_apply(&s, create("1", "另一条")),
            Err(WorkspaceError::StorageError)
        ));
    }

    #[test]
    fn smart_interrupted_save_does_not_claim_success_or_advance_revision() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = WorkspaceStore::open(dir.path()).unwrap();
        let s = store.current().unwrap().session;
        let create = |rev: &str, name: &str| Edit::Create {
            revision: rev.into(),
            name: name.into(),
            query: "tag:设计".into(),
        };
        store.smart_apply(&s, create("0", "已保存")).unwrap();
        store
            .db
            .execute_batch(
                "CREATE TEMP TRIGGER interrupt_smart BEFORE UPDATE ON smart_folders_v1
             BEGIN SELECT RAISE(IGNORE); END;",
            )
            .unwrap();
        assert!(matches!(
            store.smart_apply(&s, create("1", "未写入")),
            Err(WorkspaceError::StorageError)
        ));
        drop(store);
        let mut store = WorkspaceStore::open(dir.path()).unwrap();
        let s = store.current().unwrap().session;
        let view = store.smart_current(&s).unwrap();
        assert_eq!(view.revision, "1");
        assert_eq!(view.folders.len(), 1);
        assert_eq!(view.folders[0].name, "已保存");
        assert_eq!(
            store.smart_apply(&s, create("1", "重试")).unwrap().revision,
            "2"
        );
    }

    #[test]
    fn smart_original_v1_table_still_accepts_edits() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = WorkspaceStore::open(dir.path()).unwrap();
        let current = store.current().unwrap();
        store
            .db
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS smart_folders_v1 (
            space_id TEXT PRIMARY KEY, revision INTEGER, payload BLOB)",
            )
            .unwrap();
        let saved = store
            .smart_apply(
                &current.session,
                Edit::Create {
                    revision: "0".into(),
                    name: "已核对".into(),
                    query: "tag:已核对".into(),
                },
            )
            .unwrap();
        assert_eq!(saved.revision, "1");
        assert_eq!(
            store.smart_current(&current.session).unwrap().folders[0].name,
            "已核对"
        );
    }

    #[test]
    fn smart_unknown_schema_refuses_writes_and_preserves_prior_values() {
        for schema in [
            "CREATE TABLE smart_folders_v1 (space_id TEXT PRIMARY KEY, payload BLOB, revision INTEGER)",
            "CREATE TABLE smart_folders_v1 (space_id TEXT PRIMARY KEY, revision INTEGER, payload BLOB, future TEXT)",
            "CREATE TABLE smart_folders_v1 (space_id TEXT PRIMARY KEY, revision INTEGER, payload ANY)",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let mut store = WorkspaceStore::open(dir.path()).unwrap();
            let current = store.current().unwrap();
            store.db.execute_batch(schema).unwrap();
            store.db.execute(
                "INSERT INTO smart_folders_v1(space_id, revision, payload) VALUES(?1, 7, ?2)",
                params![current.active_id, b"[]".as_slice()],
            ).unwrap();
            let result = store.smart_apply(&current.session, Edit::Create{
                revision: "7".into(), name: "新查询".into(), query: "tag:设计".into()
            });
            let unchanged: bool = store.db.query_one(
                "SELECT revision=7 AND payload=?1 FROM smart_folders_v1 WHERE space_id=?2",
                params![b"[]".as_slice(), current.active_id], |r| r.get(0)
            ).unwrap();
            assert!(unchanged, "{schema}: {result:?}");
            assert!(matches!(result, Err(WorkspaceError::NewerFormat)));
            assert!(matches!(store.smart_current(&current.session), Err(WorkspaceError::NewerFormat)));
        }
    }
}
