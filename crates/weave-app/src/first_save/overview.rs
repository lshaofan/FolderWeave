use super::*;
use crate::{
    organization::OrganizationView,
    overview::{Overview, OverviewAction, OverviewEdit, OverviewMode},
    project::ProjectError::*,
};
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};

type Tabs<'a> = &'a [(&'a Browser, &'a str, &'a str)];
const SCHEMA: &str = "CREATE TABLE overview_v1 (space_id TEXT, root_key TEXT, revision TEXT, view TEXT, canvas TEXT, PRIMARY KEY(space_id, root_key))";

#[derive(Default)]
struct Preference {
    revision: String,
    view: Option<OverviewMode>,
    canvas: Option<String>,
}

fn load(db: &Connection, space: &str, key: &str) -> Result<Preference> {
    let row = db
        .query_row(
            "SELECT revision,view,canvas FROM overview_v1 WHERE space_id=?1 AND root_key=?2",
            [space, key],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get(2)?,
                ))
            },
        )
        .optional()
        .map_err(|_| StorageError)?;
    let Some((revision, view, canvas)) = row else {
        return Ok(Preference::default());
    };
    let view = view
        .map(|text| serde_json::from_str(&text))
        .transpose()
        .map_err(|_| StorageError)?;
    Ok(Preference {
        revision,
        view,
        canvas,
    })
}

fn preferences(db: &Connection, space: &str, key: &str) -> Result<(Preference, Preference)> {
    let schema: Option<String> = db
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE name='overview_v1' COLLATE NOCASE",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| StorageError)?;
    match schema.as_deref() {
        None => Ok(Default::default()),
        Some(SCHEMA) => Ok((load(db, space, "")?, load(db, space, key)?)),
        _ => Err(NewerFormat),
    }
}

impl WorkspaceStore {
    pub fn overview(
        &mut self,
        session: &str,
        cursor: &str,
        tabs: Tabs<'_>,
        edit: Option<OverviewEdit>,
    ) -> Result<(Overview, OrganizationView)> {
        let owner = self.project_scope(session).map_err(|_| StorageChanged)?;
        let snap = owner.snapshot(cursor, tabs)?;
        let key = &snap.root.key;
        let (mut default, mut local) = preferences(&self.db, &owner.space, key)?;
        let canvases = snap.canvases;
        let revision = |default: &Preference, local: &Preference| {
            migration::hex(
                &Sha256::new()
                    .chain_update(b"overview/v1")
                    .chain_update(&snap.view.owner_revision)
                    .chain_update(&default.revision)
                    .chain_update([0])
                    .chain_update(&local.revision)
                    .finalize(),
            )
        };
        local.canvas = local
            .canvas
            .filter(|id| canvases.iter().any(|c| c.id == *id));
        if let Some(edit) = edit {
            if edit.version != 1 {
                return Err(NewerFormat);
            }
            if edit.revision != revision(&default, &local) {
                return Err(StorageChanged);
            }
            let (target, preference) = match edit.action {
                OverviewAction::Default { view } => {
                    default.view = Some(view);
                    ("", &mut default)
                }
                OverviewAction::Select { view } => {
                    local.view = Some(view);
                    local.canvas = None;
                    (key.as_str(), &mut local)
                }
                OverviewAction::Reset {} => {
                    local = Preference::default();
                    (key.as_str(), &mut local)
                }
                OverviewAction::Canvas { id } => {
                    if !canvases.iter().any(|c| c.id == id) {
                        return Err(StorageChanged);
                    }
                    local.canvas = Some(id);
                    (key.as_str(), &mut local)
                }
            };
            preference.revision = Uuid::new_v4().to_string();
            let view = preference
                .view
                .map(|v| serde_json::to_string(&v))
                .transpose()
                .map_err(|_| StorageError)?;
            // 工作空间由单一宿主排他持有。复位保留新修订，拒绝重放复位前的选择。
            let tx = self.db.transaction().map_err(|_| StorageError)?;
            if !tx
                .table_exists(None, "overview_v1")
                .map_err(|_| StorageError)?
            {
                tx.execute(SCHEMA, []).map_err(|_| StorageError)?;
            }
            tx.execute(
                "INSERT INTO overview_v1 VALUES (?1, ?2, ?3, ?4, ?5)
                ON CONFLICT(space_id,root_key) DO UPDATE SET revision=excluded.revision,view=excluded.view,canvas=excluded.canvas",
                params![owner.space, target, preference.revision, view, preference.canvas],
            ).map_err(|_| StorageError)?;
            if owner.snapshot(cursor, tabs)?.view.owner_revision != snap.view.owner_revision {
                return Err(StorageChanged);
            }
            tx.commit().map_err(|_| StorageError)?;
        }
        Ok((
            Overview {
                version: 1,
                revision: revision(&default, &local),
                project_id: snap.view.project_id.clone(),
                can_create: snap.view.project_id.is_some() && snap.view.can_save,
                default_view: default.view.unwrap_or_default(),
                remembered: local.view,
                canvas_id: local.canvas,
                canvases,
            },
            snap.view,
        ))
    }
}

impl ProjectScope {
    pub fn create_canvas(
        &self,
        cursor: &str,
        tabs: Tabs<'_>,
        revision: &str,
        name: &str,
    ) -> Result<()> {
        let name = project::validate_topic(name).map_err(|_| InvalidName)?;
        self.edit_canvases(
            cursor,
            tabs,
            revision,
            |canvases| {
                canvases.push(crate::overview::Canvas {
                    drawing: Default::default(),
                    id: Uuid::new_v4().to_string(),
                    name: name.to_owned(),
                });
                Ok(())
            },
            || Ok(()),
        )
    }
    pub(super) fn edit_canvases(
        &self,
        cursor: &str,
        tabs: Tabs<'_>,
        revision: &str,
        edit: impl FnOnce(&mut Vec<crate::overview::Canvas>) -> Result<()>,
        check: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let snap = self.snapshot(cursor, tabs)?;
        if !snap.view.can_save || snap.view.project_id.is_none() {
            return Err(ReadOnly);
        }
        if snap.view.owner_revision != revision {
            return Err(StorageChanged);
        }
        let private = self.private_parent(&snap.root, true)?.for_write()?;
        let _lock = migration::lock(&private)?;
        let (parent, path) = match snap.view.storage {
            StorageHint::Project => (&snap.root.dir, LOCAL),
            StorageHint::Private => (&private, snap.root.key.as_str()),
        };
        let image = project::image::Image::at(parent, path)?.ok_or(StorageChanged)?;
        let mut data = project::database::decode(&image.db)?;
        edit(&mut data.canvases)?;
        let bytes = project::database::encode(
            &image.project,
            data.record.as_ref(),
            data.metadata.as_ref(),
            &data.canvases,
            data.snapshots.as_ref(),
            CanvasLimit,
        )?;
        project::publish::replace_database(parent, path, &image, &bytes, || {
            let latest = self.snapshot(cursor, tabs)?;
            if !latest.view.can_save
                || latest.view.owner_revision != revision
                || migration::identity(&self.private_parent(&latest.root, false)?.for_write()?)?
                    != migration::identity(&private)?
            {
                return Err(StorageChanged);
            }
            check()
        })
    }
}
