use super::*;
use crate::{organization::*, project::ProjectError::*};
use sha2::{Digest, Sha256};

type Tabs<'a> = &'a [(&'a Browser, &'a str, &'a str)];

pub(super) struct Snapshot<'a> {
    pub(super) temporary: bool,
    pub(super) canvases: Vec<crate::overview::Canvas>,
    pub(super) metadata: Option<crate::metadata::Catalog>,
    pub(super) snapshots: Option<crate::snapshots::SnapshotCatalog>,
    browser: &'a Browser,
    pub(super) root: AuthorizedRoot,
    pub(super) view: OrganizationView,
    bindings: Vec<Binding>,
    keys: Vec<String>,
}

impl ProjectScope {
    pub(super) fn organization_dir(
        &self,
        root: &AuthorizedRoot,
        storage: StorageHint,
    ) -> Result<Dir> {
        let private;
        let (parent, name) = match storage {
            StorageHint::Project => (&root.dir, LOCAL),
            StorageHint::Private => {
                private = self
                    .private_parent(root, false)?
                    .dir
                    .ok_or(StorageChanged)?;
                (&private, root.key.as_str())
            }
        };
        Ok(crate::safe_fs::open_dir(parent, name.as_ref())?)
    }

    pub(super) fn snapshot<'a>(&self, cursor: &str, tabs: Tabs<'a>) -> Result<Snapshot<'a>> {
        let &(browser, _, label) = tabs
            .iter()
            .find(|(_, candidate, _)| *candidate == cursor)
            .ok_or(Root(crate::browser::BrowseError::StalePage))?;
        let root = browser.project_root(cursor).map_err(Root)?;
        let (current, data) = self.project_data(&root)?;
        let mut hash = Sha256::new()
            .chain_update(&self.session)
            .chain_update(cursor)
            .chain_update(&root.key)
            .chain_update([current.storage as u8, root.storage as u8]);
        let mut details = Details::default();
        let mut bindings = Vec::new();
        let mut parent_id = None;
        let mut canvases = Vec::new();
        let mut metadata = None;
        let mut snapshots = None;
        let mut can_save = current.can_save;
        let mut temporary = false;
        if let Some(data) = data {
            let dir = self.organization_dir(&root, current.storage)?;
            hash.update(&data.db);
            canvases = data.canvases;
            metadata = data.metadata;
            snapshots = data.snapshots;
            if let Some(record) = data.record {
                details = record.details;
                bindings = record.roots;
                parent_id = record.parent_id;
            } else {
                details.name = data.project.topic;
            }
            temporary = self.binding(&root, &data.project.id)?.is_some();
            hash.update([temporary as u8]);
            can_save = !temporary
                && self.mode.can_organize()
                && root.writable
                && allows_project_write(&dir)
                && (current.storage == StorageHint::Private
                    || browser.allows_migration_in_root(&root));
            // 即使内容相同，外部替换管理库也必须使未保存的编辑失效。
            if can_save {
                match project::image::Image::read(&dir) {
                    Ok(image) if image.db == data.db && image.json == data.json => {
                        hash.update(image.fingerprint)
                    }
                    Ok(_) => return Err(StorageChanged),
                    Err(ReadOnly | InvalidProject) => can_save = false,
                    Err(error) => return Err(error),
                }
            }
        }
        let owner_revision = migration::hex(&hash.clone().finalize());
        let mut choices = Vec::new();
        let mut keys = Vec::new();
        for &(other, token, title) in tabs {
            if token == cursor || token != other.cursor() {
                continue;
            }
            let Ok(key) = other.root_key() else { continue };
            if key == root.key || keys.contains(&key) {
                continue;
            }
            let label = title
                .chars()
                .filter(|c| !c.is_control())
                .take(512)
                .collect::<String>();
            let label = label.trim();
            hash.update(key.as_bytes());
            hash.update(token.as_bytes());
            let mut choice = Choice {
                cursor: token.to_owned(),
                label: label.to_owned(),
                project_id: None,
                parent_id: None,
                details: None,
            };
            // 即使另一个标签正在浏览子目录，仍按最初授权的根核对项目身份。
            let candidate = other.project_root(token).or_else(|_| {
                let (at_root, page) = other.fork_root()?;
                at_root.project_root(&page.cursor)
            });
            if let Ok(other_root) = candidate {
                if other_root.key != key {
                    return Err(IdentityChanged);
                }
                let candidate = self.project_data(&other_root);
                if temporary && !matches!(candidate, Ok((_, None))) {
                    continue;
                }
                if let Ok((_, Some(data))) = candidate {
                    hash.update(&data.db);
                    if current
                        .project
                        .as_ref()
                        .is_some_and(|p| p.id == data.project.id)
                    {
                        can_save = false;
                    }
                    if self.binding(&other_root, &data.project.id)?.is_some() {
                        continue;
                    }
                    choice.project_id = Some(data.project.id);
                    choice.details = Some(if let Some(record) = data.record {
                        choice.parent_id = record.parent_id;
                        record.details
                    } else {
                        Details {
                            name: data.project.topic,
                            ..Default::default()
                        }
                    });
                }
            } else if temporary {
                continue;
            }
            // 空白名称不能用作关联标签，但其项目身份仍须参与副本保护。
            if !label.is_empty() {
                keys.push(key);
                choices.push(choice);
            }
        }
        let roots = bindings
            .iter()
            .map(|binding| Link {
                id: binding.id.clone(),
                label: binding.label.clone(),
                cursor: keys
                    .iter()
                    .position(|key| !temporary && key == &binding.key)
                    .map(|i| choices[i].cursor.clone()),
            })
            .collect();
        let view = OrganizationView {
            version: 1,
            owner_revision,
            revision: migration::hex(&hash.finalize()),
            primary: label.to_owned(),
            can_save,
            storage: current.storage,
            project_id: current.project.map(|p| p.id),
            details,
            parent_id,
            choices,
            roots,
        };
        Ok(Snapshot {
            temporary,
            canvases,
            metadata,
            snapshots,
            browser,
            root,
            view,
            bindings,
            keys,
        })
    }

    pub fn organization_current(&self, cursor: &str, tabs: Tabs<'_>) -> Result<OrganizationView> {
        Ok(self.snapshot(cursor, tabs)?.view)
    }

    pub fn organization_save(
        &self,
        cursor: &str,
        tabs: Tabs<'_>,
        edit: OrganizationEdit,
    ) -> Result<OrganizationView> {
        // 工作空间由单个宿主持有。同一进程内跨项目串行核验并发布，防止 A→B 与 B→A 同时通过。
        static GRAPH: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = GRAPH.lock().map_err(|_| StorageChanged)?;
        let snapshot = self.snapshot(cursor, tabs)?;
        if !snapshot.view.can_save {
            return Err(ReadOnly);
        }
        if edit.revision != snapshot.view.revision {
            return Err(StorageChanged);
        }
        if edit.parent_id != snapshot.view.parent_id {
            let mut seen = std::collections::HashSet::new();
            if let Some(id) = &snapshot.view.project_id {
                seen.insert(id);
            }
            let mut ancestor = edit.parent_id.as_ref();
            while let Some(id) = ancestor {
                if !seen.insert(id) {
                    return Err(ProjectCycle);
                }
                let mut matches = snapshot
                    .view
                    .choices
                    .iter()
                    .filter(|choice| choice.project_id.as_ref() == Some(id));
                let parent = matches.next().ok_or(MissingAncestor)?;
                if matches.next().is_some() {
                    return Err(IdentityChanged);
                }
                ancestor = parent.parent_id.as_ref();
            }
        }
        if edit.roots.len() > 63 {
            return Err(InvalidOrganization);
        }
        let mut roots = Vec::new();
        for link in edit.roots {
            let prior = link
                .id
                .as_ref()
                .map(|id| {
                    snapshot
                        .bindings
                        .iter()
                        .find(|binding| &binding.id == id)
                        .ok_or(StorageChanged)
                })
                .transpose()?;
            let binding = if let Some(token) = link.cursor {
                if token == cursor {
                    return Err(DuplicateRoot);
                }
                let index = snapshot
                    .view
                    .choices
                    .iter()
                    .position(|choice| choice.cursor == token)
                    .ok_or(IdentityChanged)?;
                Binding {
                    key: snapshot.keys[index].clone(),
                    label: snapshot.view.choices[index].label.clone(),
                    id: prior.map_or_else(|| Uuid::new_v4().to_string(), |old| old.id.clone()),
                }
            } else {
                prior.ok_or(InvalidOrganization)?.clone()
            };
            if binding.key == snapshot.root.key {
                return Err(DuplicateRoot);
            }
            roots.push(binding);
        }
        let record = Record {
            version: edit.version,
            revision: Uuid::new_v4().to_string(),
            details: edit.details,
            parent_id: edit.parent_id,
            roots,
        };
        record.validate()?;
        if snapshot.view.project_id.is_none() {
            self.save_initial(
                snapshot.browser,
                cursor,
                (&record.details.name, Some(&record)),
                snapshot.root.storage,
                edit.private_only,
                || {
                    let latest = self.snapshot(cursor, tabs)?;
                    if !latest.view.can_save || latest.view.revision != edit.revision {
                        return Err(StorageChanged);
                    }
                    Ok(())
                },
            )?;
        } else {
            if edit.private_only {
                return Err(StorageChanged);
            }
            let private = self.private_parent(&snapshot.root, true)?.for_write()?;
            let _lock = migration::lock(&private)?;
            let (parent, name) = match snapshot.view.storage {
                StorageHint::Project => (&snapshot.root.dir, LOCAL),
                StorageHint::Private => (&private, snapshot.root.key.as_str()),
            };
            let image = project::image::Image::at(parent, name)?.ok_or(StorageChanged)?;
            let bytes = project::database::encode(
                &image.project,
                Some(&record),
                snapshot.metadata.as_ref(),
                &snapshot.canvases,
                snapshot.snapshots.as_ref(),
                InvalidOrganization,
            )?;
            project::publish::replace_database(parent, name, &image, &bytes, || {
                let latest = self.snapshot(cursor, tabs)?;
                if !latest.view.can_save
                    || latest.view.revision != edit.revision
                    || migration::identity(&self.private_parent(&latest.root, false)?.for_write()?)?
                        != migration::identity(&private)?
                {
                    return Err(StorageChanged);
                }
                Ok(())
            })?;
        }
        self.organization_current(cursor, tabs)
    }
}
