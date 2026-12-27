//! 复用项目组织的授权快照、迁移锁和发布流程。空间定义只进本机工作空间库。
use super::*;
use crate::{
    metadata::{Catalog, MetadataAccess, MetadataEdit, MetadataView, Scope, SPACE_LIMIT},
    project::ProjectError::*,
};
use rusqlite::{Connection, OptionalExtension};
use sha2::{Digest, Sha256};

const SPACE_SCHEMA: &str = "CREATE TABLE metadata_v1 (space_id TEXT PRIMARY KEY, data TEXT)";

pub(super) fn load_space(db: &Connection, space: &str) -> Result<Option<String>> {
    let schema: Option<String> = db
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE name='metadata_v1' COLLATE NOCASE",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| StorageError)?;
    let Some(schema) = schema else {
        return Ok(None);
    };
    if schema != SPACE_SCHEMA {
        return Err(NewerFormat);
    }
    let data = db
        .query_row(
            "SELECT CASE WHEN length(CAST(data AS BLOB)) <= ?2 THEN data END
         FROM metadata_v1 WHERE space_id=?1",
            rusqlite::params![space, SPACE_LIMIT],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| InvalidMetadata)?;
    Ok(data)
}

fn revision(owner: &str, scope: Scope, space: Option<&str>) -> String {
    migration::hex(
        &Sha256::new()
            .chain_update(owner)
            .chain_update([scope as u8])
            .chain_update(space.unwrap_or_default())
            .finalize(),
    )
}

impl WorkspaceStore {
    pub fn metadata_current(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
        scope: Scope,
    ) -> Result<MetadataView> {
        self.read_metadata(session, browser, cursor, scope, false)?
            .ok_or(InvalidProject)
    }

    /// 只读聚合不登记新项目，也不让临时身份获得持久项目的标签。
    pub fn existing_metadata(
        &mut self,
        session: &str,
        browser: &Browser,
        scope: Scope,
    ) -> Result<Option<MetadataView>> {
        self.read_metadata(session, browser, browser.cursor(), scope, true)
    }

    fn read_metadata(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
        scope: Scope,
        preview: bool,
    ) -> Result<Option<MetadataView>> {
        let mut owner = self.project_scope(session).map_err(|_| StorageChanged)?;
        owner.preview_only = preview;
        let tabs = [(browser, cursor, "")];
        let snap = owner.snapshot(cursor, &tabs)?;
        if preview && snap.temporary {
            return Err(IdentityChanged);
        }
        let Some(project) = snap.view.project_id else {
            return Ok(None);
        };
        let data = if snap.temporary {
            None
        } else {
            load_space(&self.db, &owner.space)?
        };
        let revision = revision(&snap.view.owner_revision, scope, data.as_deref());
        let mut view = match scope {
            Scope::Project => {
                return Ok(Some(snap.metadata.unwrap_or_default().view(
                    project,
                    revision,
                    snap.view.can_save,
                    scope,
                )))
            }
            Scope::Space => data
                .as_deref()
                .map(|text| Catalog::parse(text, None))
                .transpose()?
                .unwrap_or_default()
                .view(project, revision, snap.view.can_save, scope),
        };
        if data.is_some() {
            self.space_aliases(session, &snap.root.key, snap.metadata.as_ref())?
                .project_view(&mut view)?;
        }
        Ok(Some(view))
    }

    pub fn metadata_apply(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
        edit: MetadataEdit,
        access: MetadataAccess<'_>,
    ) -> Result<MetadataView> {
        let owner = self.project_scope(session).map_err(|_| StorageChanged)?;
        let tabs = [(browser, cursor, "")];
        let snap = owner.snapshot(cursor, &tabs)?;
        let project = snap.view.project_id.ok_or(InvalidProject)?;
        if !snap.view.can_save {
            return Err(ReadOnly);
        }
        let scope = edit.scope;
        let data = load_space(&self.db, &owner.space)?;
        if edit.revision != revision(&snap.view.owner_revision, scope, data.as_deref()) {
            return Err(StorageChanged);
        }
        let space = data
            .as_deref()
            .map(|text| Catalog::parse(text, None))
            .transpose()?
            .unwrap_or_default();
        let local = snap.metadata.unwrap_or_default();
        let (mut catalog, other) = match scope {
            Scope::Project => (local, space),
            Scope::Space => (space, local),
        };
        let recheck = || {
            let latest = owner.snapshot(cursor, &tabs)?;
            if !latest.view.can_save || latest.view.owner_revision != snap.view.owner_revision {
                return Err(StorageChanged);
            }
            Ok(())
        };
        match scope {
            Scope::Space => {
                let aliases = self.space_aliases(session, &snap.root.key, Some(&other))?;
                aliases.apply(&mut catalog, edit, &project, access, &other)?;
                let bytes = catalog.encode()?;
                if bytes.len() > SPACE_LIMIT {
                    return Err(InvalidMetadata);
                }
                // 先按同一份别名证据生成回执。旧值冲突时不开始写入，也不消耗撤销记录。
                let mut receipt = catalog.view(
                    project,
                    revision(&snap.view.owner_revision, scope, Some(&bytes)),
                    snap.view.can_save,
                    scope,
                );
                aliases.project_view(&mut receipt)?;
                let tx = self.db.transaction().map_err(|_| StorageError)?;
                if load_space(&tx, &owner.space)? != data {
                    return Err(StorageChanged);
                }
                if !tx
                    .table_exists(None, "metadata_v1")
                    .map_err(|_| StorageError)?
                {
                    tx.execute(SPACE_SCHEMA, []).map_err(|_| StorageError)?;
                }
                tx.execute(
                    "INSERT INTO metadata_v1 (space_id,data) VALUES (?1,?2)
                    ON CONFLICT(space_id) DO UPDATE SET data=excluded.data",
                    [&owner.space, &bytes],
                )
                .map_err(|_| StorageError)?;
                recheck()?;
                tx.commit().map_err(|_| StorageError)?;
                Ok(receipt)
            }
            Scope::Project => {
                catalog.apply(edit, &project, access, &other)?;
                self.bind_catalog_records(
                    session,
                    &snap.root,
                    &project,
                    &mut catalog,
                    snap.snapshots.as_ref(),
                )?;
                let private = owner.private_parent(&snap.root, true)?.for_write()?;
                let _lock = migration::lock(&private)?;
                let (parent, name) = match snap.view.storage {
                    StorageHint::Project => (&snap.root.dir, LOCAL),
                    StorageHint::Private => (&private, snap.root.key.as_str()),
                };
                let image = project::image::Image::at(parent, name)?.ok_or(StorageChanged)?;
                let data = project::database::decode(&image.db)?;
                let bytes = project::database::encode(
                    &image.project,
                    data.record.as_ref(),
                    Some(&catalog),
                    &data.canvases,
                    data.snapshots.as_ref(),
                    InvalidMetadata,
                )?;
                project::publish::replace_database(parent, name, &image, &bytes, || {
                    recheck()?;
                    if migration::identity(&owner.private_parent(&snap.root, false)?.for_write()?)?
                        != migration::identity(&private)?
                    {
                        return Err(StorageChanged);
                    }
                    Ok(())
                })?;
                self.metadata_current(session, browser, cursor, scope)
            }
        }
    }
}
