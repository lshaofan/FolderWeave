//! 对系统选择器授权的目录做只读探测。仓库声明的路径只参与比较，绝不直接打开。
use super::{identity, is_link, open_root, BrowseError, Folder};
use crate::git::{Snapshot, Status};
use crate::safe_fs::{open_dir, read_file};
use cap_std::fs::Dir;
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use serde::Serialize;
use std::{
    cell::OnceCell,
    ffi::OsStr,
    io,
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StorageHint {
    Private,
    Project,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RepositoryKind {
    Repository,
    Worktree,
    Unavailable,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryView {
    pub kind: RepositoryKind,
    pub branch: Option<String>,
    pub show_ignored: bool,
    pub can_authorize: bool,
}

// 只保存用户明确选择过的主仓库，按句柄核对替换。关闭浏览即撤销。
struct Binding {
    source: Dir,
    path: PathBuf,
    admin: Dir,
}

pub(super) struct Grant {
    binding: OnceCell<Binding>,
    path: PathBuf,
    root: Dir,
    common: Dir,
}

impl Grant {
    pub fn new(path: &Path) -> Option<Self> {
        let root = open_root(path).ok()?;
        let common = open_dir(&root, OsStr::new(".git")).ok()?;
        Some(Self {
            binding: OnceCell::new(),
            path: path.to_owned(),
            root,
            common,
        })
    }

    pub fn duplicate(&self) -> Result<Self, BrowseError> {
        self.revalidate()?;
        let original = self.binding.get().ok_or(BrowseError::StalePage)?;
        Ok(Self {
            binding: OnceCell::from(Binding {
                source: original.source.try_clone()?,
                path: original.path.clone(),
                admin: original.admin.try_clone()?,
            }),
            path: self.path.clone(),
            root: self.root.try_clone()?,
            common: self.common.try_clone()?,
        })
    }

    pub fn revalidate(&self) -> Result<(), BrowseError> {
        let binding = self.binding.get().ok_or(BrowseError::StalePage)?;
        linked(&binding.source, &binding.path, self).ok_or(BrowseError::StalePage)?;
        Ok(())
    }

    fn verify(&self) -> Option<()> {
        let mounted = open_root(&self.path).ok()?;
        if identity(&mounted.dir_metadata().ok()?) != identity(&self.root.dir_metadata().ok()?) {
            return None;
        }
        let common = open_dir(&mounted, OsStr::new(".git")).ok()?;
        if identity(&common.dir_metadata().ok()?) != identity(&self.common.dir_metadata().ok()?) {
            return None;
        }
        Some(())
    }
}

fn line(directory: &Dir, name: &str) -> Option<String> {
    let bytes = read_file(directory, OsStr::new(name), 8192).ok()?;
    let text = std::str::from_utf8(&bytes)
        .ok()?
        .trim_end_matches(['\n', '\r']);
    (!text.is_empty() && !text.contains(char::is_control)).then(|| text.to_owned())
}

// 只做词法归一化。不对工作树提供的路径做 canonicalize 或 stat。
fn resolve(base: &Path, text: &str) -> Option<PathBuf> {
    let mut normalized = PathBuf::new();
    for part in base.join(text).components() {
        match part {
            Component::CurDir => (),
            Component::ParentDir => {
                if !normalized.pop() {
                    return None;
                }
            }
            _ => normalized.push(part.as_os_str()),
        }
    }
    Some(normalized)
}

fn linked(root: &Dir, path: &Path, grant: &Grant) -> Option<Dir> {
    grant.verify()?;
    let pointer = line(root, ".git")?;
    let target = resolve(path, pointer.strip_prefix("gitdir: ")?)?;
    let id = target.file_name()?;
    let location = grant.path.join(".git").join("worktrees").join(id);
    if target != location {
        return None;
    }
    let worktrees = open_dir(&grant.common, OsStr::new("worktrees")).ok()?;
    let admin = open_dir(&worktrees, id).ok()?;
    if resolve(&location, &line(&admin, "commondir")?)? != grant.path.join(".git")
        || resolve(&location, &line(&admin, "gitdir")?)? != path.join(".git")
    {
        return None;
    }
    // 一次选择只授权当前工作树。相同路径上的替换目录不能继承该授权。
    if let Some(binding) = grant.binding.get() {
        if path != binding.path
            || identity(&root.dir_metadata().ok()?)
                != identity(&binding.source.dir_metadata().ok()?)
            || identity(&admin.dir_metadata().ok()?)
                != identity(&binding.admin.dir_metadata().ok()?)
        {
            return None;
        }
    } else {
        grant
            .binding
            .set(Binding {
                source: root.try_clone().ok()?,
                path: path.to_owned(),
                admin: admin.try_clone().ok()?,
            })
            .ok()?;
    }
    Some(admin)
}

// globset 默认支持花括号展开，Git 只把未转义的花括号当作普通字符。
fn git_pattern(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                out.push(c);
                if let Some(escaped) = chars.next() {
                    out.push(escaped);
                }
            }
            '{' | '}' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

// 仅提取已授权普通文件中的 core.ignoreCase，绝不展开 include 或解析命令。
fn local_ignore_case(common: &Dir) -> bool {
    let Ok(bytes) = read_file(common, OsStr::new("config"), 256 * 1024) else {
        return false;
    };
    let mut in_core = false;
    let mut enabled = false;
    let mut continuation = false;
    for raw in bytes.split(|&b| b == b'\n') {
        let skip = continuation;
        continuation = raw.trim_ascii_end().ends_with(b"\\");
        if skip || continuation {
            continue;
        }
        let Ok(line) = std::str::from_utf8(raw) else {
            continue;
        };
        let line = line
            .trim_start_matches('\u{feff}')
            .split(['#', ';'])
            .next()
            .unwrap_or_default()
            .trim();
        if line.starts_with('[') {
            in_core = line.eq_ignore_ascii_case("[core]");
        } else if in_core {
            let (key, value) = line.split_once('=').unwrap_or((line, "true"));
            if key.trim().eq_ignore_ascii_case("ignorecase") {
                enabled = matches!(
                    value.trim().trim_matches('"').to_ascii_lowercase().as_str(),
                    "true" | "yes" | "on" | "1"
                );
            }
        }
    }
    enabled
}

#[derive(Default)]
struct Rules {
    ignore_case: bool,
    layers: Vec<Gitignore>,
    inherited: bool,
    bytes: usize,
}
impl Rules {
    fn add(&mut self, dir: &Dir, file: &str, base: &Path) -> Option<()> {
        // 禁止库自行发现全局配置和父目录。只给匹配器传入限量读取的规则文本。
        let bytes = match read_file(dir, OsStr::new(file), 256 * 1024) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Some(()),
            Err(_) => return None,
            Ok(bytes) => bytes,
        };
        self.bytes += bytes.len();
        if self.bytes > 512 * 1024 {
            return None;
        }
        let mut builder = GitignoreBuilder::new(base);
        builder.case_insensitive(self.ignore_case).ok()?;
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
        for pattern in std::str::from_utf8(bytes).ok()?.lines() {
            builder.add_line(None, &git_pattern(pattern)).ok()?;
        }
        self.layers.push(builder.build().ok()?);
        Some(())
    }
    fn matches(&self, path: &Path, is_dir: bool) -> bool {
        self.inherited
            || self
                .layers
                .iter()
                .rev()
                .map(|layer| layer.matched(path, is_dir))
                .find(|m| !m.is_none())
                .is_some_and(|m| m.is_ignore())
    }
}

pub(super) struct Probe {
    pub view: Option<RepositoryView>,
    snapshot: Option<Snapshot>,
    rules: Rules,
    relative: PathBuf,
}

impl Probe {
    pub fn discover(
        root: &Dir,
        path: &Path,
        trail: &[Folder],
        grant: Option<&Grant>,
    ) -> Result<Self, BrowseError> {
        let mut result = Self {
            view: None,
            snapshot: None,
            rules: Rules::default(),
            relative: PathBuf::new(),
        };
        let mut dir = root.try_clone()?;
        let mut location = path.to_owned();
        for level in 0..=trail.len() {
            if level > 0 {
                let folder = &trail[level - 1];
                dir = open_dir(&dir, &folder.name)?;
                if identity(&dir.dir_metadata()?) != folder.identity {
                    return Err(BrowseError::StalePage);
                }
                location.push(&folder.name);
                result.relative.push(&folder.name);
                result.rules.inherited = result.rules.matches(&result.relative, true);
            }
            let marker = dir.symlink_metadata(".git");
            if !matches!(&marker,Err(e) if e.kind()==io::ErrorKind::NotFound) {
                let file = marker.as_ref().is_ok_and(|m| m.is_file() && !is_link(m));
                result = Self::unavailable(file);
                if let Some(grant) = grant.filter(|_| file) {
                    if let Some(admin) = linked(&dir, &location, grant) {
                        result.load(&admin, &grant.common, RepositoryKind::Worktree);
                    }
                } else if marker.is_ok_and(|m| m.is_dir() && !is_link(&m)) {
                    if let Ok(common) = open_dir(&dir, OsStr::new(".git")) {
                        result.load(&common, &common, RepositoryKind::Repository);
                    }
                }
            }
            if (result.snapshot.is_some() || result.view.is_none())
                && result
                    .rules
                    .add(&dir, ".gitignore", &result.relative)
                    .is_none()
            {
                if result.view.is_some() {
                    result = Self::unavailable(false);
                } else {
                    // 普通目录里的损坏规则不能把目录变成私有仓库。
                    result.rules = Rules::default();
                }
            }
        }
        Ok(result)
    }

    fn unavailable(can_authorize: bool) -> Self {
        Self {
            view: Some(RepositoryView {
                kind: RepositoryKind::Unavailable,
                branch: None,
                show_ignored: false,
                can_authorize,
            }),
            snapshot: None,
            rules: Rules::default(),
            relative: PathBuf::new(),
        }
    }

    fn load(&mut self, admin: &Dir, common: &Dir, kind: RepositoryKind) {
        let Some(snapshot) = Snapshot::read(admin, common) else {
            return;
        };
        self.rules.ignore_case = local_ignore_case(common);
        match open_dir(common, OsStr::new("info")) {
            Ok(info) => {
                if self.rules.add(&info, "exclude", Path::new("")).is_none() {
                    return;
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => (),
            Err(_) => return,
        }
        self.view = Some(RepositoryView {
            kind,
            branch: snapshot.branch.clone(),
            show_ignored: false,
            can_authorize: false,
        });
        self.snapshot = Some(snapshot);
    }

    pub fn available(&self) -> bool {
        self.snapshot.is_some()
    }

    pub fn ignored(&self, name: &OsStr, folder: bool) -> bool {
        let path = self.relative.join(name);
        self.rules.matches(&path, folder)
            && match &self.snapshot {
                Some(git) => git.is_untracked(&path, folder),
                None => self.view.is_none(),
            }
    }

    pub fn status(&self, dir: &Dir, name: &OsStr, folder: bool) -> Option<Status> {
        let git = self.snapshot.as_ref()?;
        Some(if self.ignored(name, folder) {
            Status::Ignored
        } else {
            git.status(dir, name, &self.relative.join(name), folder)
        })
    }
}
