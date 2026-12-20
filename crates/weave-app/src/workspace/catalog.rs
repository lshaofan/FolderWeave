//! 只维护本机登记信息，不打开项目或原件。标题索引随登记事务更新，可由登记表重建。
//! 此处所有接口仅供 Rust 用例调用，不向前端暴露查询或写入能力。
use super::{Result, WorkspaceError, WorkspaceStore};
use rusqlite::{params, OptionalExtension};
use std::sync::{Arc, Mutex, Weak};

type Transient = Mutex<(u64, Vec<u8>)>;
pub(crate) type TemporaryGrant = Arc<Mutex<Option<Arc<Transient>>>>;
pub(super) type TemporaryCatalogs = std::collections::HashMap<String, Weak<Transient>>;

impl WorkspaceStore {
    // 授权持有索引，工作空间仅按根保留弱引用。最后一个窗口关闭立即释放负载。
    pub(crate) fn catalog_scope(
        &mut self,
        root: &str,
        temporary: bool,
        grant: &TemporaryGrant,
    ) -> Result<()> {
        let mut held = grant.lock().map_err(|_| WorkspaceError::StorageError)?;
        self.temporary.retain(|_, weak| weak.strong_count() > 0);
        if temporary {
            let catalog = self
                .temporary
                .get(root)
                .and_then(Weak::upgrade)
                .unwrap_or_default();
            self.temporary
                .insert(root.to_owned(), Arc::downgrade(&catalog));
            *held = Some(catalog);
        } else {
            self.temporary.remove(root);
            *held = None;
        }
        Ok(())
    }

    fn temporary_catalog(&self, root: &str) -> Result<Option<Arc<Transient>>> {
        self.temporary
            .get(root)
            .map(|weak| weak.upgrade().ok_or(WorkspaceError::StaleRevision))
            .transpose()
    }
}

impl WorkspaceStore {
    pub fn register_project(&mut self, session: &str, id: &str, title: &str) -> Result<()> {
        self.validate(session)?;
        self.db.execute(
            "INSERT INTO projects(space_id, project_id, title)
             VALUES ((SELECT active_id FROM selection), ?1, ?2)
             ON CONFLICT(space_id, project_id) DO UPDATE SET title = excluded.title",
            [id, title],
        )?;
        Ok(())
    }

    pub fn registered_projects(&mut self, session: &str) -> Result<Vec<String>> {
        self.validate(session)?;
        let rows = self
            .db
            .prepare(
                "SELECT project_id FROM projects
             WHERE space_id = (SELECT active_id FROM selection) ORDER BY project_id",
            )?
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// 命中数与前 50 个标题来自同一授权范围和快照。
    pub fn search_titles(&mut self, session: &str, query: &str) -> Result<(u64, Vec<String>)> {
        self.validate(session)?;
        let mut stmt = self.db.prepare(
            "SELECT count(*) OVER (), title FROM projects INDEXED BY project_titles
             WHERE space_id = (SELECT active_id FROM selection) AND instr(title, ?1) > 0
             ORDER BY title LIMIT 50",
        )?;
        let mut rows = stmt.query([query])?;
        let mut count = 0;
        let mut titles = Vec::new();
        while let Some(row) = rows.next()? {
            count = row.get(0)?;
            titles.push(row.get(1)?);
        }
        Ok((count, titles))
    }
}

fn current_revision(db: &rusqlite::Connection, root: &str) -> Result<u64> {
    Ok(db
        .query_row(
            "SELECT revision FROM catalogs_v1
         WHERE space_id=(SELECT active_id FROM selection) AND root_key=?1",
            [root],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or_default())
}

// 本机快照按空间与授权根隔离。扫描的匹配与序列化在宿主锁外完成。
impl WorkspaceStore {
    /// 其他窗口可能在扫描完成与保存业务数据之间提交新的位置或身份。
    pub fn validate_catalog_revision(
        &mut self,
        session: &str,
        root: &str,
        expected: &str,
    ) -> Result<()> {
        self.validate(session)?;
        if let Some(cache) = self.temporary_catalog(root)? {
            let current = cache.lock().map_err(|_| WorkspaceError::StorageError)?.0;
            return if current > 0 && current.to_string() == expected {
                Ok(())
            } else {
                Err(WorkspaceError::StaleRevision)
            };
        }
        if !self.db.table_exists(None, "catalogs_v1")? {
            return Err(WorkspaceError::StaleRevision);
        }
        let current = current_revision(&self.db, root)?;
        if current == 0 || current.to_string() != expected {
            return Err(WorkspaceError::StaleRevision);
        }
        Ok(())
    }

    pub(crate) fn catalog_base(&mut self, session: &str, root: &str) -> Result<(u64, Vec<u8>)> {
        self.validate(session)?;
        if let Some(cache) = self.temporary_catalog(root)? {
            let data = cache.lock().map_err(|_| WorkspaceError::StorageError)?;
            return Ok(data.clone());
        }
        if !self.db.table_exists(None, "catalogs_v1")? {
            return Ok((0, vec![]));
        }
        Ok(self
            .db
            .query_row(
                "SELECT revision, CASE WHEN length(payload)<=?2 THEN payload END FROM catalogs_v1
             WHERE space_id=(SELECT active_id FROM selection) AND root_key=?1",
                params![root, crate::browser::catalog::SNAPSHOT_LIMIT],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .unwrap_or_default())
    }

    pub(crate) fn publish_catalog(
        &mut self,
        session: &str,
        root: &str,
        expected: u64,
        payload: Option<&[u8]>,
    ) -> Result<()> {
        self.validate(session)?;
        if let Some(cache) = self.temporary_catalog(root)? {
            let mut data = cache.lock().map_err(|_| WorkspaceError::StorageError)?;
            if data.0 != expected {
                return Err(WorkspaceError::StaleRevision);
            }
            if let Some(bytes) = payload {
                *data = (expected + 1, bytes.to_vec());
            }
            return Ok(());
        }
        let tx = self.db.transaction()?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS catalogs_v1 (
            space_id TEXT, root_key TEXT, revision INTEGER, payload BLOB,
            PRIMARY KEY (space_id, root_key))",
        )?;
        let revision = current_revision(&tx, root)?;
        if revision != expected {
            return Err(WorkspaceError::StaleRevision);
        }
        if let Some(payload) = payload {
            tx.execute(
                "INSERT INTO catalogs_v1 VALUES ((SELECT active_id FROM selection), ?1, ?2, ?3)
                 ON CONFLICT(space_id, root_key) DO UPDATE
                 SET revision=excluded.revision, payload=excluded.payload",
                params![root, expected + 1, payload],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}
