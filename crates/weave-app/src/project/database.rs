//! SQLite 只接触内存副本，不通过外部路径打开库或在原目录创建旁路文件。
use super::{Project, ProjectError, ProjectError::*};
use crate::{
    metadata::Catalog, organization::Record, overview::Canvas, snapshots::SnapshotCatalog,
};
use rusqlite::{config::DbConfig, params, Connection, MAIN_DB};

const DB_VERSION: u32 = 1;
const SCHEMA: &str = "CREATE TABLE project (id TEXT, format_version INTEGER, topic TEXT)";

const ORGANIZATION: &str = "CREATE TABLE organization (data TEXT)";
const METADATA: &str = "CREATE TABLE metadata (data TEXT)";
const CAPTURES: &str = "CREATE TABLE graph_captures_v1 (canvas TEXT, node TEXT, content BLOB)";
const SNAPSHOTS: &str = "CREATE TABLE snapshots_v1 (data TEXT)";
const GRAPHS: &str = "CREATE TABLE graphs_v1 (canvas TEXT, data TEXT)";
const CANVASES: &str = "CREATE TABLE canvases_v1 (id TEXT, name TEXT)";

pub(crate) struct Contents {
    pub project: Project,
    pub record: Option<Record>,
    pub metadata: Option<Catalog>,
    pub canvases: Vec<Canvas>,
    pub snapshots: Option<SnapshotCatalog>,
}

pub(crate) fn encode(
    project: &Project,
    record: Option<&Record>,
    metadata: Option<&Catalog>,
    canvases: &[Canvas],
    snapshots: Option<&SnapshotCatalog>,
    over_limit: ProjectError,
) -> Result<Vec<u8>, ProjectError> {
    let data = record
        .map(|record| {
            record.validate()?;
            serde_json::to_string(record).map_err(|_| InvalidOrganization)
        })
        .transpose()?;
    let extra = metadata.map(Catalog::encode).transpose()?;
    let snapshot_data = snapshots
        .map(|catalog| {
            catalog.validate(metadata)?;
            catalog.encode()
        })
        .transpose()?;
    let (bytes, fits) = build(
        project,
        data.as_deref(),
        extra.as_deref(),
        canvases,
        snapshot_data.as_deref(),
    )
    .map_err(|_| StorageError)?;
    if !fits {
        return Err(over_limit);
    }
    Ok(bytes)
}

fn build(
    project: &Project,
    data: Option<&str>,
    metadata: Option<&str>,
    canvases: &[Canvas],
    snapshots: Option<&str>,
) -> rusqlite::Result<(Vec<u8>, bool)> {
    let db = Connection::open_in_memory()?;
    db.pragma_update(None, "user_version", DB_VERSION)?;
    db.execute(SCHEMA, [])?;
    db.execute(
        "INSERT INTO project (id, format_version, topic) VALUES (?1, ?2, ?3)",
        params![project.id, project.format_version, project.topic],
    )?;
    if let Some(data) = data {
        db.execute(ORGANIZATION, [])?;
        db.execute("INSERT INTO organization (data) VALUES (?1)", [data])?;
    }
    if let Some(data) = metadata {
        db.execute(METADATA, [])?;
        db.execute("INSERT INTO metadata (data) VALUES (?1)", [data])?;
    }
    if !canvases.is_empty() {
        db.execute(CANVASES, [])?;
        let mut insert = db.prepare("INSERT INTO canvases_v1 (id,name) VALUES (?1,?2)")?;
        for canvas in canvases {
            insert.execute(params![canvas.id, canvas.name])?;
        }
    }
    if canvases.iter().any(|c| !c.drawing.nodes.is_empty()) {
        db.execute(GRAPHS, [])?;
        let mut insert = db.prepare("INSERT INTO graphs_v1 VALUES (?1,?2)")?;
        for canvas in canvases.iter().filter(|c| !c.drawing.nodes.is_empty()) {
            let data = serde_json::to_string(&canvas.drawing)
                .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
            insert.execute(params![canvas.id, data])?;
        }
    }
    let mut captures = canvases
        .iter()
        .flat_map(|c| {
            c.drawing
                .nodes
                .iter()
                .filter_map(move |n| Some((&c.id, &n.id, &n.capture.as_ref()?.bytes)))
        })
        .peekable();
    if captures.peek().is_some() {
        db.execute(CAPTURES, [])?;
        let mut insert = db.prepare("INSERT INTO graph_captures_v1 VALUES (?1,?2,?3)")?;
        for (canvas, node, bytes) in captures {
            insert.execute(params![canvas, node, bytes.as_ref()])?;
        }
    }
    if let Some(data) = snapshots {
        db.execute(SNAPSHOTS, [])?;
        db.execute("INSERT INTO snapshots_v1 (data) VALUES (?1)", [data])?;
    }
    let bytes = db.serialize(MAIN_DB)?.to_vec();
    let fits = within_budget(&db, bytes.len())?;
    Ok((bytes, fits))
}

// 使用随应用编译的 SQLite dbstat 计算附件独占页，不能用逻辑内容长度推测页开销。
fn within_budget(db: &Connection, len: usize) -> rusqlite::Result<bool> {
    if len <= super::DATABASE_LIMIT {
        return Ok(true);
    }
    if len > super::IMAGE_LIMIT {
        return Ok(false);
    }
    let attachments: usize = db.query_one(
        "SELECT coalesce(sum(pgsize),0) FROM dbstat WHERE name='graph_captures_v1'",
        [],
        |row| row.get(0),
    )?;
    Ok(len
        .checked_sub(attachments)
        .is_some_and(|size| size <= super::DATABASE_LIMIT))
}

fn hydrate(db: &Connection, canvases: &mut [Canvas]) -> Result<(), ProjectError> {
    let mut expected = std::collections::HashMap::new();
    for c in canvases {
        for n in &mut c.drawing.nodes {
            if let Some(capture) = &mut n.capture {
                expected.insert((c.id.clone(), n.id.clone()), capture);
            }
        }
    }
    if expected.is_empty() {
        return Err(InvalidProject);
    }
    let mut statement = db
        .prepare("SELECT canvas,node,content FROM graph_captures_v1")
        .map_err(|_| InvalidProject)?;
    let mut rows = statement.query([]).map_err(|_| InvalidProject)?;
    while let Some(row) = rows.next().map_err(|_| InvalidProject)? {
        let canvas: String = row.get(0).map_err(|_| InvalidProject)?;
        let node: String = row.get(1).map_err(|_| InvalidProject)?;
        let capture = expected.remove(&(canvas, node)).ok_or(InvalidProject)?;
        let bytes = row
            .get_ref(2)
            .map_err(|_| InvalidProject)?
            .as_blob()
            .map_err(|_| InvalidProject)?;
        capture.bytes = bytes.into();
    }
    if !expected.is_empty() {
        return Err(InvalidProject);
    }
    Ok(())
}

pub(crate) fn decode(bytes: &[u8]) -> Result<Contents, ProjectError> {
    decode_for_version(bytes, DB_VERSION)
}

pub(crate) fn decode_for_version(
    bytes: &[u8],
    expected_version: u32,
) -> Result<Contents, ProjectError> {
    if !bytes.starts_with(b"SQLite format 3\0") {
        return Err(InvalidProject);
    }
    let mut db = Connection::open_in_memory().map_err(|_| StorageError)?;
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)
        .map_err(|_| StorageError)?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY; PRAGMA query_only=ON;")
        .map_err(|_| StorageError)?;
    db.deserialize_read_exact(MAIN_DB, bytes, bytes.len(), true)
        .map_err(|_| InvalidProject)?;
    let version: u32 = db
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(|_| InvalidProject)?;
    if version > DB_VERSION {
        return Err(NewerFormat);
    }
    let mut schema = db
        .prepare("SELECT sql FROM sqlite_schema ORDER BY rowid LIMIT 8")
        .map_err(|_| InvalidProject)?;
    let tables = schema
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|_| InvalidProject)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| InvalidProject)?;
    let has_snapshots = tables.last().is_some_and(|t| t == SNAPSHOTS);
    let tables = &tables[..tables.len() - usize::from(has_snapshots)];
    let has_captures = tables.last().is_some_and(|t| t == CAPTURES);
    let tables = &tables[..tables.len() - usize::from(has_captures)];
    let has_graphs = tables.last().is_some_and(|t| t == GRAPHS);
    let tables = &tables[..tables.len() - usize::from(has_graphs)];
    let has_canvases = tables.last().is_some_and(|t| t == CANVASES);
    let tables = &tables[..tables.len() - usize::from(has_canvases)];
    if version != expected_version
        || !(tables == [SCHEMA]
            || tables == [SCHEMA, ORGANIZATION]
            || tables == [SCHEMA, METADATA]
            || tables == [SCHEMA, ORGANIZATION, METADATA])
    {
        return Err(InvalidProject);
    }
    let page_size: usize = db
        .pragma_query_value(None, "page_size", |r| r.get(0))
        .map_err(|_| InvalidProject)?;
    let pages: usize = db
        .pragma_query_value(None, "page_count", |r| r.get(0))
        .map_err(|_| InvalidProject)?;
    if page_size.checked_mul(pages) != Some(bytes.len()) {
        return Err(InvalidProject);
    }
    let check: String = db
        .query_one("PRAGMA quick_check(1)", [], |r| r.get(0))
        .map_err(|_| InvalidProject)?;
    if check != "ok" || !within_budget(&db, bytes.len()).map_err(|_| InvalidProject)? {
        return Err(InvalidProject);
    }
    let project = db
        .query_one("SELECT id, format_version, topic FROM project", [], |row| {
            Ok(Project {
                id: row.get(0)?,
                format_version: row.get(1)?,
                topic: row.get(2)?,
            })
        })
        .map_err(|_| InvalidProject)?;
    let record = if tables.get(1).is_some_and(|t| t == ORGANIZATION) {
        let data: String = db
            .query_one("SELECT data FROM organization", [], |r| r.get(0))
            .map_err(|_| InvalidProject)?;
        let record: Record = serde_json::from_str(&data).map_err(|_| InvalidProject)?;
        record.validate()?;
        if record.parent_id.as_ref() == Some(&project.id) {
            return Err(ProjectCycle);
        }
        Some(record)
    } else {
        None
    };
    let metadata = if tables.last().is_some_and(|t| t == METADATA) {
        let data: String = db
            .query_one("SELECT data FROM metadata", [], |r| r.get(0))
            .map_err(|_| InvalidProject)?;
        Some(Catalog::parse(&data, Some(&project.id))?)
    } else {
        None
    };
    let mut canvases = Vec::new();
    if has_canvases {
        let mut select = db
            .prepare("SELECT id,name FROM canvases_v1 ORDER BY rowid")
            .map_err(|_| InvalidProject)?;
        let mut ids = std::collections::HashSet::new();
        let rows = select
            .query_map([], |r| {
                Ok(Canvas {
                    drawing: Default::default(),
                    id: r.get(0)?,
                    name: r.get(1)?,
                })
            })
            .map_err(|_| InvalidProject)?;
        for row in rows {
            let canvas = row.map_err(|_| InvalidProject)?;
            let id = uuid::Uuid::parse_str(&canvas.id).map_err(|_| InvalidProject)?;
            if id.is_nil()
                || id.to_string() != canvas.id
                || !ids.insert(id)
                || super::validate_topic(&canvas.name) != Ok(canvas.name.as_str())
            {
                return Err(InvalidProject);
            }
            canvases.push(canvas);
        }
        if canvases.is_empty() {
            return Err(InvalidProject);
        }
    }
    if has_graphs {
        let mut query = db
            .prepare("SELECT canvas,data FROM graphs_v1")
            .map_err(|_| InvalidProject)?;
        let rows = query
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|_| InvalidProject)?;
        let mut seen = false;
        for row in rows {
            let (id, data) = row.map_err(|_| InvalidProject)?;
            let canvas = canvases
                .iter_mut()
                .find(|c| c.id == id && c.drawing.nodes.is_empty())
                .ok_or(InvalidProject)?;
            let drawing: crate::graph::Drawing =
                serde_json::from_str(&data).map_err(|_| InvalidProject)?;
            if drawing.nodes.is_empty() {
                return Err(InvalidProject);
            }
            canvas.drawing = drawing;
            seen = true;
        }
        if !seen {
            return Err(InvalidProject);
        }
    }
    if has_captures {
        hydrate(&db, &mut canvases)?;
    }
    for canvas in &canvases {
        canvas.drawing.validate()?;
    }
    let snapshots = if has_snapshots {
        let data: String = db
            .query_one("SELECT data FROM snapshots_v1", [], |r| r.get(0))
            .map_err(|_| InvalidProject)?;
        Some(SnapshotCatalog::parse(&data, metadata.as_ref())?)
    } else {
        None
    };
    Ok(Contents {
        project,
        record,
        metadata,
        canvases,
        snapshots,
    })
}
