//! 应用私有的工作空间登记簿。宿主只持有一个实例，所有窗口共享它。
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::path::Path;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AccessMode {
    Organize,
    Manage,
    ReadOnly,
}

impl AccessMode {
    pub fn can_organize(self) -> bool {
        matches!(self, Self::Organize | Self::Manage)
    }
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Workspace {
    pub id: String,
    pub name: String,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceView {
    pub session: String,
    pub active_id: String,
    pub spaces: Vec<Workspace>,
    pub mode: AccessMode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WorkspaceError {
    StaleSession,
    StaleRevision,
    DraftPending,
    InvalidLayout,
    InvalidName,
    DuplicateName,
    ReadOnly,
    CatalogLimit,
    InvalidQuery,
    InvalidRegex,
    NewerFormat,
    UnknownSpace,
    TargetExists,
    StorageError,
}

type Result<T> = std::result::Result<T, WorkspaceError>;

impl From<rusqlite::Error> for WorkspaceError {
    fn from(_: rusqlite::Error) -> Self {
        Self::StorageError
    }
}

pub struct WorkspaceStore {
    pub(crate) home: cap_std::fs::Dir,
    pub(crate) db: Connection,
    session: String,
    pub(crate) session_active: std::sync::Arc<std::sync::RwLock<bool>>,
    grants: space_file::Grants,
    temporary: catalog::TemporaryCatalogs,
}

fn new_id() -> String {
    Uuid::new_v4().to_string()
}

impl WorkspaceStore {
    /// 仅由宿主传入应用私有目录，不接受浏览目录或 IPC 路径。
    pub fn open(dir: &Path) -> Result<Self> {
        let db = storage::open(dir)?;
        let session = new_id();
        Self::read_view(&db, session.clone())?;
        let home = cap_std::fs::Dir::open_ambient_dir(dir, cap_std::ambient_authority())?;
        Ok(Self {
            db,
            session,
            home,
            session_active: std::sync::Arc::new(std::sync::RwLock::new(true)),
            grants: space_file::Grants::default(),
            temporary: Default::default(),
        })
    }

    pub fn current(&mut self) -> Result<WorkspaceView> {
        Self::read_view(&self.db, self.session.clone())
    }

    fn read_view(db: &Connection, session: String) -> Result<WorkspaceView> {
        let (active_id, mode): (String, String) = db.query_one(
            "SELECT id, mode FROM selection LEFT JOIN spaces ON active_id = id",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let mode = match mode.as_str() {
            "organize" => AccessMode::Organize,
            "manage" => AccessMode::Manage,
            "readOnly" => AccessMode::ReadOnly,
            _ => return Err(WorkspaceError::StorageError),
        };
        let spaces = db
            .prepare("SELECT id, name FROM spaces ORDER BY rowid")?
            .query_map([], |row| {
                Ok(Workspace {
                    id: row.get(0)?,
                    name: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(WorkspaceView {
            session,
            active_id,
            spaces,
            mode,
        })
    }

    pub fn validate(&mut self, session: &str) -> Result<()> {
        if session != self.session {
            return Err(WorkspaceError::StaleSession);
        }
        Ok(())
    }

    pub fn create(&mut self, session: &str, name: &str) -> Result<WorkspaceView> {
        self.change(session, |db| {
            let name = name.trim();
            if name.is_empty() || name.chars().count() > 64 || name.contains(char::is_control) {
                return Err(WorkspaceError::InvalidName);
            }
            if db
                .prepare("SELECT 1 FROM spaces WHERE name = ?1")?
                .exists([name])?
            {
                return Err(WorkspaceError::DuplicateName);
            }
            let id = new_id();
            db.execute(
                "INSERT INTO spaces VALUES (?1, ?2, 'organize')",
                [&id, name],
            )?;
            db.execute("UPDATE selection SET active_id = ?1", [&id])?;
            Ok(())
        })
    }

    pub fn switch(&mut self, session: &str, id: &str) -> Result<WorkspaceView> {
        self.change(session, |db| {
            if !db
                .prepare("SELECT 1 FROM spaces WHERE id = ?1")?
                .exists([id])?
            {
                return Err(WorkspaceError::UnknownSpace);
            }
            db.execute("UPDATE selection SET active_id = ?1", [id])?;
            Ok(())
        })
    }

    pub fn set_mode(&mut self, session: &str, mode: AccessMode) -> Result<WorkspaceView> {
        self.change(session, |db| {
            let mode = match mode {
                AccessMode::Organize => "organize",
                AccessMode::Manage => "manage",
                AccessMode::ReadOnly => "readOnly",
            };
            db.execute(
                "UPDATE spaces SET mode = ?1 WHERE id = (SELECT active_id FROM selection)",
                [mode],
            )?;
            Ok(())
        })
    }

    // 提交前读取候选结果，拒绝或中断时保留原空间和会话。
    fn change(
        &mut self,
        session: &str,
        apply: impl FnOnce(&Connection) -> Result<()>,
    ) -> Result<WorkspaceView> {
        self.validate(session)?;
        let tx = self.db.transaction()?;
        apply(&tx)?;
        let view = Self::read_view(&tx, new_id())?;
        // 项目作用域可独立于工作空间借用存在。会话切换与身份发布互斥，失败仍保留旧授权。
        let mut active = self
            .session_active
            .write()
            .map_err(|_| WorkspaceError::StorageError)?;
        tx.commit()?;
        *active = false;
        drop(active);
        self.session_active = std::sync::Arc::new(std::sync::RwLock::new(true));
        self.session.clone_from(&view.session);
        self.grants = space_file::Grants::default();
        self.temporary.clear();
        Ok(view)
    }
}

pub mod catalog;
pub mod layout;
pub mod space_file;
mod storage;

#[cfg(test)]
mod tests;

#[test]
fn manage_is_explicit_per_workspace_and_preserves_metadata_permissions() {
    let home = tempfile::tempdir().unwrap();
    let mut db = WorkspaceStore::open(home.path()).unwrap();
    let original = db.current().unwrap();
    assert_eq!(original.mode, AccessMode::Organize);
    let full = db
        .set_mode(
            &original.session,
            serde_json::from_str("\"manage\"").unwrap(),
        )
        .unwrap();
    assert_eq!(serde_json::to_value(full.mode).unwrap(), "manage");
    assert_eq!(
        db.validate(&original.session),
        Err(WorkspaceError::StaleSession)
    );
    let other = db.create(&full.session, "资料").unwrap();
    assert_eq!(other.mode, AccessMode::Organize);
    let prior = db.switch(&other.session, &original.active_id).unwrap();
    assert_eq!(prior.mode, full.mode);
    let locked = db.set_mode(&prior.session, AccessMode::ReadOnly).unwrap();
    assert_eq!(locked.mode, AccessMode::ReadOnly);
    assert!(db.validate(&prior.session).is_err());
}
