//! 只核对本次列出的标题及其祖先。目录名来自句柄枚举，不按界面文字拼接系统路径。
//! 不打开普通文件、读取正文、展开未请求的目录或建立新目录记录。
use super::*;
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub struct ShareLabel {
    pub folder: bool,
    pub proof: String,
    pub records: Vec<String>,
}

impl Directory {
    pub fn share_labels(
        &mut self,
        store: &mut WorkspaceStore,
        s: &str,
        requested: &BTreeSet<Vec<String>>,
        denied: &HashSet<&str>,
        mut visible: impl FnMut(&[String], bool, &[String]) -> bool,
    ) -> Result<BTreeMap<Vec<String>, ShareLabel>> {
        self.prepare(store, s)?;
        let (nested, volume) = graph::delivery_scope(&self.browser, &self.key, denied)?;
        if nested {
            return Err(BrowseError::AccessDenied.into());
        }
        let mut children: BTreeMap<&[String], HashSet<&str>> = BTreeMap::new();
        for path in requested {
            if path.len() > 128 {
                return Err(BrowseError::AccessDenied.into());
            }
            for (i, k) in path.iter().enumerate() {
                children.entry(&path[..i]).or_default().insert(k);
                if children.len() > 4096 {
                    return Err(BrowseError::AccessDenied.into());
                }
            }
        }
        let (base, data) = store.catalog_base(s, &self.key)?;
        let records: Vec<catalog::records::Record> = if base == 0 {
            vec![]
        } else {
            self.revision = Some(base.to_string());
            serde_json::from_slice(&data).map_err(|_| WorkspaceError::StorageError)?
        };
        let mut by_identity = HashMap::new();
        let mut by_path = HashSet::new();
        for row in &records {
            by_path.insert(&row.entry.path);
            by_identity
                .entry(&row.identity)
                .and_modify(|v| *v = None)
                .or_insert(Some(row));
        }
        let mut labels: BTreeMap<Vec<String>, ShareLabel> = BTreeMap::new();
        let mut trails = BTreeMap::from([(Vec::<String>::new(), Vec::<Folder>::new())]);
        let mut remaining = 240_000;
        for (path, names) in children {
            let Some(trail) = trails.remove(path) else {
                continue;
            };
            let dir = self.browser.open_trail(&trail)?;
            if administration_root(&dir) {
                continue;
            }
            let git = self.git(&trail)?;
            let stamp = changed(&dir)?;
            let dev = dir.dir_metadata().map_err(entry_error)?.dev();
            for item in dir.entries().map_err(BrowseError::from)? {
                if remaining == 0 {
                    return Err(BrowseError::AccessDenied.into());
                }
                remaining -= 1;
                let item = item.map_err(entry_error)?;
                let Ok(name) = item.file_name().into_string() else {
                    continue;
                };
                if !names.contains(name.as_str()) || is_private(name.as_ref()) {
                    continue;
                }
                let meta = item.full_metadata().map_err(entry_error)?;
                let folder = meta.is_dir();
                let id = Identity::from_metadata(&meta);
                if is_link(&meta)
                    || !id.reliable()
                    || meta.dev() != dev
                    || Some(identity(&meta)) == self.protected
                    || (!folder && (!meta.is_file() || meta.nlink() != 1))
                    || self.ignored(&git, name.as_ref(), folder)
                    || id
                        .folder_key(&volume)
                        .is_some_and(|key| denied.contains(key.as_str()))
                {
                    continue;
                }
                let mut next = path.to_vec();
                next.push(name.clone());
                let ids = match by_identity.get(&id) {
                    Some(Some(r))
                        if r.entry.state == "present"
                            && !r.hidden
                            && r.entry.path == next
                            && r.links == 1 =>
                    {
                        std::iter::once(&r.entry.id)
                            .chain(r.space_ids())
                            .cloned()
                            .collect::<Vec<_>>()
                    }
                    None if !by_path.contains(&next) => vec![],
                    _ => continue,
                };
                if !visible(&next, folder, &ids) {
                    continue;
                }
                if folder {
                    let mut t = trail.clone();
                    t.push(Folder {
                        name: name.into(),
                        identity: identity(&meta),
                    });
                    trails.insert(next.clone(), t);
                }
                let parent = labels
                    .get(path)
                    .map_or(self.key.as_str(), |v| v.proof.as_str());
                let proof = crate::sha256_hex(
                    &serde_json::to_vec(&(parent, &id, &ids))
                        .map_err(|_| WorkspaceError::StorageError)?,
                );
                labels.insert(
                    next,
                    ShareLabel {
                        folder,
                        proof,
                        records: ids,
                    },
                );
            }
            if self.watch.dirty() || changed(&dir)? != stamp {
                return Err(stale());
            }
        }
        self.verify(store, s)?;
        Ok(labels)
    }
}

// 旧资料库引用独立授权。只沿该引用的既有目录句柄取祖先身份，不按名称猜测项目归属。
#[derive(PartialEq, Eq)]
pub struct ReferenceOrigin {
    parents: Vec<String>,
    names: Vec<String>,
    identity: Identity,
    device: u64,
}
impl ReferenceOrigin {
    fn inspect(path: &Path) -> Result<(Self, Dir)> {
        let bad = || BrowseError::AccessDenied;
        let source = std::fs::symlink_metadata(path).map_err(BrowseError::from)?;
        if !source.is_file() {
            return Err(bad().into());
        }
        let resolved = path.canonicalize().map_err(BrowseError::from)?;
        let names = resolved
            .components()
            .filter_map(|c| match c {
                std::path::Component::Normal(name) => Some(name.to_str().map(String::from)),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
            .ok_or_else(bad)?;
        if names.len() > 256 {
            return Err(bad().into());
        }
        let parents = std::cell::RefCell::new(Vec::new());
        let parent =
            super::super::open_saved_dir_checked(resolved.parent().ok_or_else(bad)?, |dir| {
                let Ok(meta) = dir.dir_metadata() else {
                    return true;
                };
                parents
                    .borrow_mut()
                    .push(project_root::root_identity(dir, &meta).0);
                administration_root(dir)
            })?;
        let mut parents = parents.into_inner();
        let parent_meta = parent.dir_metadata().map_err(BrowseError::from)?;
        parents.push(project_root::root_identity(&parent, &parent_meta).0);
        let name = names.last().ok_or_else(bad)?;
        let m = parent.symlink_metadata(name).map_err(BrowseError::from)?;
        let identity = Identity::from_metadata(&m);
        if parents.len() != names.len()
            || administration_root(&parent)
            || is_link(&m)
            || !m.is_file()
            || !identity.reliable()
            || m.nlink() != 1
            || m.dev() != parent_meta.dev()
        {
            return Err(bad().into());
        }
        Ok((
            Self {
                parents,
                names,
                identity,
                device: m.dev(),
            },
            parent,
        ))
    }
    pub fn probe(path: &Path) -> Result<Self> {
        Ok(Self::inspect(path)?.0)
    }
    pub fn relative(&self, key: &str) -> Option<&[String]> {
        self.parents
            .iter()
            .position(|k| k == key)
            .map(|i| &self.names[i..])
    }
    pub fn open(&self, path: &Path) -> Result<std::fs::File> {
        let (current, parent) = Self::inspect(path)?;
        if *self != current {
            return Err(stale());
        }
        let name = self.names.last().ok_or_else(stale)?;
        let (file, m) =
            crate::safe_fs::open_file(&parent, name.as_ref()).map_err(BrowseError::from)?;
        if m.nlink() != 1 || m.dev() != self.device || Identity::from_metadata(&m) != self.identity
        {
            return Err(stale());
        }
        Ok(file.into_std())
    }
}
