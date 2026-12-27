use super::*;
use cap_fs_ext::{FollowSymlinks, OpenOptionsFollowExt};
use serde::Deserialize;
use std::{collections::BTreeMap, io::Write, path::PathBuf};

const LIMIT: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(in crate::first_save) struct Binding {
    pub(super) digest: String,
    pub(in crate::first_save) key: String,
    pub(super) location: String,
    pub(super) path: Option<PathBuf>,
    pub(super) parent: Option<(u64, u64)>,
}

impl Binding {
    pub(super) fn capture(root: &AuthorizedRoot, digest: String) -> Self {
        let path = root.path.to_str().map(PathBuf::from);
        // 只保留本机旧名的检查依据。不能通过登记簿打开原件或恢复授权。
        let parent = path
            .as_ref()
            .and_then(|p| p.parent())
            .and_then(|p| crate::browser::open_saved_dir(p).ok())
            .filter(allows_project_write)
            .and_then(|dir| migration::identity(&dir).ok());
        Self {
            digest,
            key: root.key.clone(),
            location: root.location.clone(),
            path,
            parent,
        }
    }

    pub(super) fn old_name_absent(&self) -> bool {
        let (Some(path), Some(expected)) = (&self.path, self.parent) else {
            return false;
        };
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return false;
        };
        let Ok(dir) = crate::browser::open_saved_dir(parent) else {
            return false;
        };
        allows_project_write(&dir)
            && migration::identity(&dir) == Ok(expected)
            && matches!(dir.symlink_metadata(name), Err(e) if e.kind()==io::ErrorKind::NotFound)
    }

    pub(super) fn matches(&self, root: &AuthorizedRoot) -> bool {
        self.key == root.key
            && self.location == root.location
            && self.path.as_ref().is_none_or(|path| path == &root.path)
    }

    pub(super) fn same_source(&self, other: &Self) -> bool {
        self.key == other.key
            && self.location == other.location
            && self.path == other.path
            && self.parent == other.parent
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Registry {
    version: u32,
    space: String,
    pub(super) projects: BTreeMap<String, Binding>,
    #[serde(default)]
    pub(super) pending: BTreeMap<String, Pending>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    former_sources: BTreeMap<String, BTreeSet<String>>,
}

impl Registry {
    fn self_source(&self, id: &str, key: &str) -> String {
        graph::source_scope(&self.space, key, id, key, id)
    }

    pub(super) fn self_sources(&self, id: &str, old: &Binding) -> BTreeSet<String> {
        let mut sources = self.former_sources.get(id).cloned().unwrap_or_default();
        sources.insert(self.self_source(id, &old.key));
        sources
    }

    pub(super) fn reserved_elsewhere(&self, root: &AuthorizedRoot) -> bool {
        self.pending
            .iter()
            .any(|(key, p)| key != &root.key && p.reserves(root))
    }

    pub(super) fn can_move_source(&self, id: &str, old: &Binding, root: &AuthorizedRoot) -> bool {
        self.projects.get(id) == Some(old)
            && self.pending.iter().all(|(key, p)| {
                key == &root.key
                    || p.original != id
                    || (p.action == IdentityAction::Fork && p.old.same_source(old))
            })
    }

    pub(super) fn relocate(
        &mut self,
        id: &str,
        old: &Binding,
        root: &AuthorizedRoot,
        next: Binding,
    ) -> Result<()> {
        if !self.can_move_source(id, old, root)
            || self.pending.contains_key(&root.key)
            || self.reserved_elsewhere(root)
        {
            return Err(IdentityChanged);
        }
        // 迁址和未完成副本的来源登记必须一并提交。副本的目标及两份影像证据保持不动。
        for pending in self.pending.values_mut().filter(|p| p.original == id) {
            pending.old.clone_from(&next);
        }
        if next.key != old.key {
            // 迁址前产生的副本可能稍后才打开。仅记录本项目的旧自引用摘要，不保留访问能力。
            let source = self.self_source(id, &old.key);
            self.former_sources
                .entry(id.to_owned())
                .or_default()
                .insert(source);
        }
        self.projects.insert(id.to_owned(), next);
        Ok(())
    }

    // 工作空间数据库排他持有，进程内再串行读改写。始终从同一私有目录句柄读回。
    pub(super) fn access<T>(
        scope: &ProjectScope,
        action: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        static GUARD: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let active = scope.session_active.read().map_err(|_| StorageChanged)?;
        if !*active {
            return Err(ReadOnly);
        }
        let _guard = GUARD.lock().map_err(|_| StorageChanged)?;
        let name = format!("bindings-{}.json", scope.space);
        let load = || match crate::safe_fs::read_with_metadata(&scope.home, name.as_ref(), LIMIT) {
            Ok((bytes, meta)) if meta.nlink() == 1 => Ok(Some((bytes, meta.dev(), meta.ino()))),
            Ok(_) => Err(StorageChanged),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        };
        let prior = load()?;
        let mut registry = match &prior {
            Some((bytes, _, _)) => {
                serde_json::from_slice::<Self>(bytes).map_err(|_| StorageChanged)?
            }
            None => Self {
                version: 1,
                space: scope.space.clone(),
                projects: BTreeMap::new(),
                pending: BTreeMap::new(),
                former_sources: BTreeMap::new(),
            },
        };
        if registry.version != 1 || registry.space != scope.space {
            return Err(StorageChanged);
        }
        let old = registry.clone();
        let result = action(&mut registry)?;
        if !scope.preview_only && registry != old {
            if !allows_project_write(&scope.home) {
                return Err(ReadOnly);
            }
            let bytes = serde_json::to_vec(&registry).map_err(|_| StorageError)?;
            if bytes.len() > LIMIT {
                return Err(InsufficientSpace);
            }
            let stage = format!(".bindings-{}", Uuid::new_v4());
            let mut options = cap_std::fs::OpenOptions::new();
            options
                .write(true)
                .create_new(true)
                .follow(FollowSymlinks::No);
            #[cfg(unix)]
            {
                use cap_std::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = scope.home.open_with(&stage, &options)?;
            let meta = file.metadata()?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            let expected = Some((bytes, meta.dev(), meta.ino()));
            let (bytes, staged) =
                crate::safe_fs::read_with_metadata(&scope.home, stage.as_ref(), LIMIT)?;
            if staged.nlink() != 1
                || Some((bytes, staged.dev(), staged.ino())) != expected
                || load()? != prior
            {
                return Err(StorageChanged);
            }
            scope.home.rename(stage, &scope.home, &name)?;
            project::publish::sync(&scope.home)?;
            if load()? != expected {
                return Err(StorageChanged);
            }
        }
        Ok(result)
    }
}
