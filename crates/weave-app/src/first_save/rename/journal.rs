//! 待确认计划仅属于本次宿主连接，旧会话、其他窗口或复制的项目均不能恢复写权限。
use super::*;
use rusqlite::{params, Connection, OptionalExtension};

pub(super) fn offer(db: &Connection, plan: &Plan) -> Result<()> {
    db.execute_batch(
        "CREATE TEMP TABLE IF NOT EXISTS rename_offers_v1(id TEXT PRIMARY KEY, plan TEXT);
        DELETE FROM temp.rename_offers_v1 WHERE rowid NOT IN
        (SELECT rowid FROM temp.rename_offers_v1 ORDER BY rowid DESC LIMIT 63);",
    )
    .map_err(|_| StorageError)?;
    db.execute(
        "INSERT INTO temp.rename_offers_v1 VALUES (?1, ?2)",
        [
            &plan.id,
            &serde_json::to_string(plan).map_err(|_| StorageError)?,
        ],
    )
    .map_err(|_| StorageError)?;
    Ok(())
}

fn sql(error: rusqlite::Error) -> ProjectError {
    match error.sqlite_error_code() {
        Some(rusqlite::ErrorCode::DiskFull) => InsufficientSpace,
        _ => StorageError,
    }
}

pub(super) fn take(db: &Connection, token: &str) -> Result<Plan> {
    let data: String = db
        .query_row(
            "DELETE FROM temp.rename_offers_v1 WHERE id=?1 RETURNING plan",
            [token],
            |row| row.get(0),
        )
        .map_err(|_| StorageChanged)?;
    let plan: Plan = serde_json::from_str(&data).map_err(|_| StorageChanged)?;
    if !plan.valid() || plan.id != token {
        return Err(StorageChanged);
    }
    Ok(plan)
}

// 工作空间库由本机宿主排他持有。只有通过预演和当前授权复核后才允许创建持久记录。
pub(super) fn begin(db: &mut Connection, plan: &Plan) -> Result<()> {
    let tx = db.transaction().map_err(sql)?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS rename_operations_v1(
        id TEXT PRIMARY KEY, space_id TEXT, root_key TEXT, project_id TEXT,
        plan TEXT, state TEXT, started INTEGER, undone_by TEXT);
        CREATE INDEX IF NOT EXISTS rename_scope_v1 ON rename_operations_v1(space_id,root_key,project_id);").map_err(sql)?;
    // 留出未完成项的恢复入口。达到上限后仍准许退回已核验的中间项。
    let pending: u32 = tx.query_row("SELECT count(*) FROM rename_operations_v1 WHERE space_id=?1
        AND root_key=?2 AND project_id=?3 AND undone_by IS NULL AND state IN ('pending','intermediate')",
        params![plan.scope.space, plan.scope.root, plan.scope.project], |row| row.get(0)).map_err(sql)?;
    if pending >= 64 && plan.rollback_target.is_none() {
        return Err(CatalogLimit);
    }
    tx.execute("INSERT INTO rename_operations_v1 VALUES (?1, ?2, ?3, ?4, ?5, 'pending', unixepoch(), NULL)",
        params![plan.id, plan.scope.space, plan.scope.root, plan.scope.project, serde_json::to_string(plan).map_err(|_| StorageError)?]).map_err(sql)?;
    tx.commit().map_err(sql)
}

pub(super) fn finish(db: &mut Connection, plan: &Plan, state: &str) -> Result<()> {
    let tx = db.transaction().map_err(sql)?;
    let updated = tx
        .execute(
            "UPDATE rename_operations_v1 SET state=?1 WHERE id=?2 AND space_id=?3
        AND root_key=?4 AND project_id=?5 AND state IN ('pending','intermediate')",
            params![
                state,
                plan.id,
                plan.scope.space,
                plan.scope.root,
                plan.scope.project
            ],
        )
        .map_err(sql)?;
    if updated != 1 {
        return Err(StorageChanged);
    }
    if let Some(original) = &plan.undo_of {
        if state == "completed" {
            let changed = tx.execute("UPDATE rename_operations_v1 SET undone_by=?1 WHERE id=?2 AND space_id=?3
                AND root_key=?4 AND project_id=?5 AND undone_by IS NULL AND state IN ('completed','intermediate')",
                params![plan.id, original, plan.scope.space, plan.scope.root, plan.scope.project]).map_err(sql)?;
            if changed != 1 {
                return Err(StorageChanged);
            }
        }
    }
    // 结果和变更水位同时提交。保留完整旧负载供下一次重扫沿用原件编号，拒绝旧扫描发布。
    tx.execute(
        "UPDATE catalogs_v1 SET revision=revision+1 WHERE space_id=?1 AND root_key=?2",
        [&plan.scope.space, &plan.scope.root],
    )
    .map_err(sql)?;
    tx.commit().map_err(sql)
}

pub(super) struct Saved {
    pub plan: Plan,
    pub state: String,
    pub undone: bool,
}

fn decode(row: &rusqlite::Row) -> rusqlite::Result<Saved> {
    let plan: String = row.get(0)?;
    let plan: Plan = serde_json::from_str(&plan).map_err(|_| rusqlite::Error::InvalidQuery)?;
    if !plan.valid() || plan.id != row.get::<_, String>(2)? {
        return Err(rusqlite::Error::InvalidQuery);
    }
    let state: String = row.get(1)?;
    if !matches!(
        state.as_str(),
        "pending" | "intermediate" | "completed" | "stopped" | "conflict"
    ) {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(Saved {
        plan,
        state,
        undone: row.get::<_, Option<String>>(3)?.is_some(),
    })
}

pub(super) fn get(db: &Connection, scope: &Scope, id: &str) -> Result<Option<Saved>> {
    if !db.table_exists(None, "rename_operations_v1").map_err(sql)? {
        return Ok(None);
    }
    let saved = db.query_row("SELECT plan,state,id,undone_by FROM rename_operations_v1 WHERE space_id=?1 AND root_key=?2 AND project_id=?3 AND id=?4",
        params![scope.space, scope.root, scope.project, id], decode).optional().map_err(sql)?;
    if saved.as_ref().is_some_and(|item| item.plan.scope != *scope) {
        return Err(StorageChanged);
    }
    Ok(saved)
}

pub(super) fn list(db: &Connection, scope: &Scope) -> Result<Vec<Saved>> {
    if !db.table_exists(None, "rename_operations_v1").map_err(sql)? {
        return Ok(vec![]);
    }
    // 最近 512 项之外，另保留所有未完成的原件动作。按原始顺序补记反向记录。
    let mut statement = db
        .prepare(
            "SELECT plan,state,id,undone_by FROM rename_operations_v1
        WHERE space_id=?1 AND root_key=?2 AND project_id=?3 AND (
            (undone_by IS NULL AND state IN ('pending','intermediate'))
            OR rowid IN (SELECT rowid FROM rename_operations_v1
                WHERE space_id=?1 AND root_key=?2 AND project_id=?3 ORDER BY rowid DESC LIMIT 512)
        ) ORDER BY rowid DESC",
        )
        .map_err(sql)?;
    let items = statement
        .query_map(params![scope.space, scope.root, scope.project], decode)
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(sql)?;
    if items.iter().any(|item| item.plan.scope != *scope) {
        return Err(StorageChanged);
    }
    Ok(items)
}

pub(super) fn mark_middle(db: &Connection, plan: &Plan) -> Result<()> {
    if db
        .execute(
            "UPDATE rename_operations_v1 SET state='intermediate' WHERE id=?1 AND state='pending'",
            [&plan.id],
        )
        .map_err(sql)?
        != 1
    {
        return Err(StorageChanged);
    }
    Ok(())
}
