//! 首次建库只发布已完整提交的私有库。已有库（包括空文件）始终走校验与恢复。
use super::{new_id, Result, WorkspaceError};
use rusqlite::{Connection, OpenFlags, TransactionBehavior};
use std::{fs, io, path::Path, time::Duration};
use tempfile::NamedTempFile;

impl From<io::Error> for WorkspaceError {
    fn from(_: io::Error) -> Self {
        Self::StorageError
    }
}

pub(super) fn open(dir: &Path) -> Result<Connection> {
    fs::create_dir_all(dir)?;
    if !fs::symlink_metadata(dir)?.is_dir() {
        return Err(WorkspaceError::StorageError);
    }
    let dir = dir.canonicalize()?;
    let path = dir.join("workspaces.db");
    let exists = regular_file(&path)?;
    for file in [
        "workspaces.db-journal",
        "workspaces.db-wal",
        "workspaces.db-shm",
    ] {
        if regular_file(&dir.join(file))? && !exists {
            return Err(WorkspaceError::StorageError);
        }
    }
    if !exists {
        initialize(&dir, &path)?;
    }
    // 连接整个生命周期排他持有应用库，避免第二个宿主继续使用旧授权。
    let mut db = connect(&path)?;
    db.busy_timeout(Duration::ZERO)?;
    db.execute_batch("PRAGMA locking_mode = EXCLUSIVE; PRAGMA trusted_schema = OFF;")?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Exclusive)?;
    let version = tx.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))?;
    let application = tx.query_row("PRAGMA application_id", [], |row| row.get::<_, i64>(0))?;
    if (application, version) != (0x46575753, 1) {
        return Err(WorkspaceError::StorageError);
    }
    tx.commit()?;
    Ok(db)
}

fn regular_file(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        _ => Err(WorkspaceError::StorageError),
    }
}

fn connect(path: &Path) -> Result<Connection> {
    Ok(Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?)
}

fn initialize(dir: &Path, path: &Path) -> Result<()> {
    let candidate = NamedTempFile::new_in(dir)?.into_temp_path();
    let mut db = connect(&candidate)?;
    let tx = db.transaction()?;
    tx.execute_batch(
        "CREATE TABLE spaces(id TEXT PRIMARY KEY, name TEXT, mode TEXT);
         CREATE TABLE selection(active_id TEXT);
         CREATE TABLE projects(
             space_id TEXT, project_id TEXT, title TEXT,
             PRIMARY KEY(space_id, project_id)
         );
         CREATE INDEX project_titles ON projects(space_id, title);
         PRAGMA application_id = 0x46575753;
         PRAGMA user_version = 1;",
    )?;
    let id = new_id();
    tx.execute(
        "INSERT INTO spaces VALUES (?1, '默认工作空间', 'organize')",
        [&id],
    )?;
    tx.execute("INSERT INTO selection VALUES (?1)", [&id])?;
    tx.commit()?;
    db.close().map_err(|_| WorkspaceError::StorageError)?;
    candidate
        .persist_noclobber(path)
        .map_err(|_| WorkspaceError::StorageError)
}
