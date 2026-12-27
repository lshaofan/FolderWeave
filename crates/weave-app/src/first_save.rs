//! 一次授权下的首存。位置由现场目录与当前空间决定，客户端只能确认已展示的位置。
use crate::{
    browser::{allows_project_write, AuthorizedRoot, Browser, StorageHint},
    project::{self, Project, ProjectError},
    workspace::{AccessMode, WorkspaceError, WorkspaceStore},
};
use cap_fs_ext::MetadataExt;
use cap_std::fs::Dir;
use serde::Serialize;
use std::io;
use uuid::Uuid;

pub(crate) mod catalog;
pub mod file_review;
pub mod graph;
mod identity;
mod metadata;
mod migration;
mod organization;
mod overview;
pub mod rename;
pub mod snapshots;
pub(crate) mod space;
pub mod versions;
pub use catalog::DisconnectedFile;
pub use identity::{IdentityAction, IdentityPreview};
pub use migration::MigrationPreview;

const LOCAL: &str = ".folderweave";
type Result<T> = std::result::Result<T, ProjectError>;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectView {
    pub storage: StorageHint,
    pub can_save: bool,
    pub project: Option<Project>,
}

pub struct ProjectScope {
    pub(crate) preview_only: bool,
    session_active: std::sync::Arc<std::sync::RwLock<bool>>,
    home: Dir,
    session: String,
    space: String,
    mode: AccessMode,
}

impl WorkspaceStore {
    pub fn project_scope(
        &mut self,
        session: &str,
    ) -> std::result::Result<ProjectScope, WorkspaceError> {
        self.validate(session)?;
        let view = self.current()?;
        let id = Uuid::parse_str(&view.active_id).map_err(|_| WorkspaceError::StorageError)?;
        if id.to_string() != view.active_id || id.is_nil() {
            return Err(WorkspaceError::StorageError);
        }
        Ok(ProjectScope {
            preview_only: false,
            session_active: self.session_active.clone(),
            home: self.home.try_clone()?,
            session: session.to_owned(),
            space: view.active_id,
            mode: view.mode,
        })
    }
}

struct PrivateParent {
    dir: Option<Dir>,
    volume: Dir,
    chain: Vec<(u64, u64)>,
    writable: bool,
}

impl PrivateParent {
    fn for_write(self) -> Result<Dir> {
        if !self.writable {
            return Err(ProjectError::ReadOnly);
        }
        self.dir.ok_or(ProjectError::StorageChanged)
    }
}

impl ProjectScope {
    fn private_parent(&self, root: &AuthorizedRoot, create: bool) -> Result<PrivateParent> {
        if root.location.len() != 64 || !root.location.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(ProjectError::IdentityChanged);
        }
        let mut dir = self.home.try_clone()?;
        // 应用数据和所选资料可能分处不同卷。每次创建子目录前检查实际父目录，
        // 发布时再从固定的应用句柄逐层重验，已有记录仍可只读打开。
        let mut writable = allows_project_write(&dir);
        let mut chain = vec![migration::identity(&dir)?];
        for name in ["spaces", &self.space, "projects", &root.location] {
            dir = match crate::safe_fs::open_dir(&dir, name.as_ref()) {
                Ok(next) => next,
                Err(err) if err.kind() == io::ErrorKind::NotFound => {
                    if !create {
                        return Ok(PrivateParent {
                            dir: None,
                            volume: dir,
                            chain,
                            writable,
                        });
                    }
                    if !writable {
                        return Err(ProjectError::ReadOnly);
                    }
                    match dir.create_dir(name) {
                        Ok(()) => (),
                        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => (),
                        Err(err) => return Err(err.into()),
                    }
                    crate::safe_fs::open_dir(&dir, name.as_ref())?
                }
                Err(err) => return Err(err.into()),
            };
            writable = writable && allows_project_write(&dir);
            chain.push(migration::identity(&dir)?);
        }
        // 同卷文件号可能重用，APFS 还可能随时间回拨改动创建时间。
        // 另一身份既不能自动继承，也不能被当作空目录重新建档。
        for entry in dir.entries()? {
            let name = entry?.file_name();
            let bytes = name.as_encoded_bytes();
            if bytes.len() == 64
                && bytes.iter().all(u8::is_ascii_hexdigit)
                && name != root.key.as_str()
            {
                return Err(ProjectError::IdentityChanged);
            }
        }
        Ok(PrivateParent {
            volume: dir.try_clone()?,
            chain,
            dir: Some(dir),
            writable,
        })
    }

    pub fn current(&self, root: &AuthorizedRoot) -> Result<ProjectView> {
        Ok(self.project_data(root)?.0)
    }

    fn project_data(
        &self,
        root: &AuthorizedRoot,
    ) -> Result<(ProjectView, Option<project::Decoded>)> {
        let local = project::read_project(&root.dir, LOCAL)?;
        let parent = self.private_parent(root, false)?;
        let private = match parent.dir {
            Some(parent) => project::read_project(&parent, &root.key)?,
            None => None,
        };
        // 已有项目不会因为 .git 标记变化而搬家或被第二份项目遮蔽。
        let (storage, project) = match (local, private) {
            (Some(_), Some(_)) => return Err(ProjectError::StorageChanged),
            (Some(p), None) => (StorageHint::Project, Some(p)),
            (None, Some(p)) => (StorageHint::Private, Some(p)),
            (None, None) => (root.storage, None),
        };
        if let Some(p) = &project {
            self.register_image(root, p)?;
        } else {
            self.require_unbound(root)?;
        }
        Ok((
            ProjectView {
                storage,
                can_save: project.is_none()
                    && self.mode.can_organize()
                    && root.writable
                    && (storage != StorageHint::Private || parent.writable),
                project: project.as_ref().map(|p| p.project.clone()),
            },
            project,
        ))
    }

    pub fn save(
        &self,
        browser: &Browser,
        cursor: &str,
        topic: &str,
        expected: StorageHint,
        private_only: bool,
    ) -> Result<ProjectView> {
        self.save_initial(
            browser,
            cursor,
            (topic, None),
            expected,
            private_only,
            || Ok(()),
        )
    }

    fn save_initial(
        &self,
        browser: &Browser,
        cursor: &str,
        (topic, record): (&str, Option<&crate::organization::Record>),
        expected: StorageHint,
        private_only: bool,
        recheck: impl FnOnce() -> Result<()>,
    ) -> Result<ProjectView> {
        project::validate_topic(topic)?;
        let root = &browser.project_root(cursor).map_err(ProjectError::Root)?;
        if !self.mode.can_organize() || !root.writable {
            return Err(ProjectError::ReadOnly);
        }
        if self.current(root)?.project.is_some() {
            return Err(ProjectError::AlreadyExists);
        }
        if root.storage != expected {
            return Err(ProjectError::StorageChanged);
        }
        let destination = if private_only {
            StorageHint::Private
        } else {
            expected
        };
        let private;
        let (parent, name) = match destination {
            StorageHint::Project => (&root.dir, LOCAL),
            StorageHint::Private => {
                private = self.private_parent(root, true)?.for_write()?;
                (&private, root.key.as_str())
            }
        };
        let saved = project::create_with_record(parent, name, topic, record, || {
            let latest = browser.project_root(cursor).map_err(ProjectError::Root)?;
            if latest.key != root.key || latest.storage != expected {
                return Err(ProjectError::StorageChanged);
            }
            if !latest.writable {
                return Err(ProjectError::ReadOnly);
            }
            if self.current(&latest)?.project.is_some() {
                return Err(ProjectError::AlreadyExists);
            }
            if destination == StorageHint::Private {
                let live = self.private_parent(&latest, false)?.for_write()?;
                let a = live.dir_metadata()?;
                let b = parent.dir_metadata()?;
                if (a.dev(), a.ino()) != (b.dev(), b.ino()) {
                    return Err(ProjectError::StorageChanged);
                }
            }
            recheck()
        })?;
        let latest = browser.project_root(cursor).map_err(ProjectError::Root)?;
        let view = self.current(&latest)?;
        if latest.key != root.key
            || view.storage != destination
            || view.project.as_ref() != Some(&saved)
            || self.binding(&latest, &saved.id)?.is_some()
        {
            return Err(ProjectError::IdentityChanged);
        }
        Ok(view)
    }

    pub fn upgrade_plan(
        &self,
        browser: &Browser,
        cursor: &str,
    ) -> Result<crate::upgrade::UpgradePlan> {
        let root = browser.project_root(cursor).map_err(ProjectError::Root)?;
        let private = self.private_parent(&root, false)?;
        let local_exists = root.dir.symlink_metadata(LOCAL).is_ok();
        let private_exists = private
            .dir
            .as_ref()
            .is_some_and(|dir| dir.symlink_metadata(&root.key).is_ok());
        let (parent, name, writable) = match (local_exists, private_exists) {
            (true, true) => return Err(ProjectError::StorageChanged),
            (true, false) => (
                &root.dir,
                LOCAL,
                self.mode.can_organize()
                    && root.writable
                    && browser.allows_migration_in_root(&root),
            ),
            (false, true) => (
                private.dir.as_ref().ok_or(ProjectError::StorageChanged)?,
                root.key.as_str(),
                self.mode.can_organize() && private.writable,
            ),
            (false, false) => return Err(ProjectError::InvalidProject),
        };
        let mut plan = crate::upgrade::plan_upgrade(parent, name)?;
        if self.binding(&root, &plan.project_id)?.is_some() || !writable {
            plan.can_upgrade = false;
        }
        Ok(plan)
    }

    pub fn upgrade_apply(
        &self,
        browser: &Browser,
        cursor: &str,
        expected_current_version: u32,
    ) -> Result<crate::upgrade::UpgradeResult> {
        let root = browser.project_root(cursor).map_err(ProjectError::Root)?;
        if !self.mode.can_organize() {
            return Err(ProjectError::ReadOnly);
        }
        let private = self.private_parent(&root, true)?;
        let private_dir = private.for_write()?;
        let _lock = migration::lock(&private_dir)?;
        let local_exists = root.dir.symlink_metadata(LOCAL).is_ok();
        let private_exists = private_dir.symlink_metadata(&root.key).is_ok();
        let (parent, name) = match (local_exists, private_exists) {
            (true, true) => return Err(ProjectError::StorageChanged),
            (true, false) => {
                if !root.writable || !browser.allows_migration_in_root(&root) {
                    return Err(ProjectError::ReadOnly);
                }
                (&root.dir, LOCAL)
            }
            (false, true) => (&private_dir, root.key.as_str()),
            (false, false) => return Err(ProjectError::InvalidProject),
        };
        let plan = crate::upgrade::plan_upgrade(parent, name)?;
        if self.binding(&root, &plan.project_id)?.is_some() {
            return Err(ProjectError::ReadOnly);
        }
        crate::upgrade::execute_upgrade(parent, name, expected_current_version)
    }

    pub fn format_copy_for_root(
        &self,
        browser: &Browser,
        cursor: &str,
        relative_segments: &[String],
        kind: crate::preview_prefs::CopyKind,
    ) -> Result<String> {
        let root = browser.project_root(cursor).map_err(ProjectError::Root)?;
        crate::preview_prefs::format_copy_text(&root.path, relative_segments, kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    #[test]
    fn project_wire_format_matches_desktop_v1() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../tests/project-v1.json")).unwrap();
        let empty = ProjectView {
            storage: StorageHint::Project,
            can_save: true,
            project: None,
        };
        let saved = ProjectView {
            storage: StorageHint::Private,
            can_save: false,
            project: Some(Project {
                id: "p1".into(),
                format_version: 1,
                topic: "首个主题".into(),
            }),
        };
        assert_eq!(
            fixture,
            json!({"empty":empty, "saved":saved, "newer":ProjectError::NewerFormat})
        );
    }
}

#[cfg(all(test, any(target_os = "macos", windows)))]
mod migration_tests;

#[cfg(all(test, any(target_os = "macos", windows)))]
mod identity_tests;
