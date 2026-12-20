//! 仅读取已授权目录中的 Git 数据，不调用 Git 或加载仓库配置。
use crate::safe_fs::open_file;
use crate::safe_fs::{open_dir, read_file, read_with_metadata};
use cap_std::fs::Dir;
#[cfg(test)]
use std::io;
use std::{ffi::OsStr, path::Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Clean,
    Added,
    Modified,
    Untracked,
    Ignored,
    Unknown,
}

fn branch_name(head: &str) -> Option<&str> {
    let branch = head.strip_prefix("ref: refs/heads/")?;
    if branch.ends_with('.')
        || branch.contains("..")
        || branch.contains("@{")
        || branch
            .chars()
            .any(|c| c.is_control() || " ~^:?*[\\".contains(c))
        || branch
            .split('/')
            .any(|s| s.is_empty() || s.starts_with('.') || s.ends_with(".lock"))
    {
        return None;
    }
    Some(branch)
}

type ObjectId = [u8; 20];
#[derive(Clone, Copy, PartialEq, Eq)]
struct Entry {
    mode: u32,
    id: ObjectId,
}
type Entries = std::collections::BTreeMap<Vec<u8>, Entry>;
mod head;
mod index;
mod pack;
use sha1::{Digest, Sha1};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::BTreeSet;

fn key(path: &Path) -> Vec<u8> {
    #[cfg(windows)]
    return path
        .as_os_str()
        .as_encoded_bytes()
        .iter()
        .map(|&b| if b == b'\\' { b'/' } else { b })
        .collect();
    #[cfg(not(windows))]
    path.as_os_str().as_encoded_bytes().to_vec()
}

// 只用于判定歧义，不用于打开文件，也不能据此认定两个路径是同一文件。
fn alias_key(path: &[u8]) -> Vec<u8> {
    use unicode_normalization::UnicodeNormalization;
    if path.is_ascii() {
        return path.to_ascii_uppercase();
    }
    String::from_utf8_lossy(path)
        .nfd()
        .flat_map(char::to_lowercase)
        .flat_map(char::to_uppercase)
        .nfd()
        .collect::<String>()
        .into_bytes()
}

// 每次分页建立新视图。只保留当前目录的树，避免为每个文件重复解压。
pub(crate) struct Snapshot {
    pub branch: Option<String>,
    index: Option<Entries>,
    aliases: OnceCell<BTreeSet<Vec<u8>>>,
    common: Dir,
    head: head::Head,
    cache: RefCell<Option<(Vec<u8>, Option<Entries>)>>,
    remaining: Cell<usize>,
}

impl Snapshot {
    pub fn read(admin: &Dir, common: &Dir) -> Option<Self> {
        let (branch, head) = head::read(admin, common)?;
        let index = index::read(admin, matches!(head, head::Head::Unborn));
        Some(Self {
            branch,
            index,
            aliases: OnceCell::new(),
            common: common.try_clone().ok()?,
            head,
            cache: RefCell::new(None),
            remaining: Cell::new(32 << 20),
        })
    }

    pub fn is_untracked(&self, relative: &Path, is_dir: bool) -> bool {
        self.tracked(relative, is_dir) == Some(false)
    }

    fn tracked(&self, relative: &Path, is_dir: bool) -> Option<bool> {
        let entries = self.index.as_ref()?;
        let mut path = key(relative);
        if entries.contains_key(&path) {
            // 子模块和文件被目录替换的状态无法从目录前缀判断。
            return (!is_dir).then_some(true);
        }
        path.push(b'/');
        if entries
            .range(path.clone()..)
            .next()
            .is_some_and(|(k, _)| k.starts_with(&path))
        {
            return is_dir.then_some(true);
        }
        // 卷的大小写规则不明，别名命中时保留可见。每页仅首次精确匹配失败时建索引。
        let aliases = self
            .aliases
            .get_or_init(|| entries.keys().map(|name| alias_key(name)).collect());
        let mut alias = alias_key(&path[..path.len() - 1]);
        if aliases.contains(&alias) {
            return None;
        }
        alias.push(b'/');
        if aliases
            .range(alias.clone()..)
            .next()
            .is_some_and(|k| k.starts_with(&alias))
        {
            return None;
        }
        Some(false)
    }

    pub fn status(&self, dir: &Dir, name: &OsStr, relative: &Path, is_dir: bool) -> Status {
        match self.tracked(relative, is_dir) {
            None => Status::Unknown,
            Some(false) => Status::Untracked,
            Some(true) if is_dir => Status::Clean,
            Some(true) => self.compare(dir, name, relative).unwrap_or(Status::Unknown),
        }
    }

    fn compare(&self, dir: &Dir, name: &OsStr, relative: &Path) -> Option<Status> {
        if relative.file_name() != Some(name) {
            return None;
        }
        let staged = self.index.as_ref()?.get(&key(relative))?;
        if !matches!(staged.mode, 0o100644 | 0o100755) {
            return None;
        }
        let parent = key(relative.parent()?);
        let mut cache = self.cache.borrow_mut();
        if cache.as_ref().is_none_or(|(path, _)| path != &parent) {
            let tree = self.head.tree(&self.common, &parent);
            *cache = Some((parent, tree));
        }
        let tree = cache.as_ref()?.1.as_ref();
        if let Some(tree) = tree {
            match tree.get(name.as_encoded_bytes()) {
                None => return Some(Status::Added),
                Some(previous) if previous != staged => return Some(Status::Modified),
                _ => (),
            }
        }
        let remaining = self.remaining.get();
        let (bytes, _metadata) = read_with_metadata(dir, name, remaining.min(8 << 20)).ok()?;
        self.remaining.set(remaining - bytes.len());
        let mut digest = Sha1::new();
        digest.update(format!("blob {}\0", bytes.len()));
        digest.update(bytes);
        if digest.finalize()[..] != staged.id {
            return Some(Status::Modified);
        }
        #[cfg(unix)]
        {
            use cap_fs_ext::OsMetadataExt;
            // 不读取 core.filemode。只有内容相同且执行位有差异时无法确定状态。
            if (_metadata.mode() ^ staged.mode) & 0o100 != 0 {
                return None;
            }
        }
        tree.map(|_| Status::Clean)
    }
}

#[cfg(test)]
mod tests;
