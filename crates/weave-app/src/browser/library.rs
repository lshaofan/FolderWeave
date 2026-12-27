//! 资料目录的授权仅用于本次递归预检。后续读取须同时核对根、父目录、文件和内容。
use super::*;
use crate::{file_ops::transfer::copy_digest, safe_fs};
use serde::Deserialize;
use BrowseError::{AccessDenied, StalePage};

const FILE_LIMIT: u64 = 64 * 1024 * 1024;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub parts: Vec<String>,
    parent: String,
    identity: String,
    modified: u128,
    pub size: u64,
    pub digest: String,
}
type Result<T> = std::result::Result<T, BrowseError>;

fn stamp(meta: &Metadata) -> Result<(String, u128)> {
    if meta.ino() == 0
        || meta.created().is_err()
        || (!meta.is_dir() && (!meta.is_file() || meta.nlink() != 1))
    {
        return Err(AccessDenied);
    }
    let modified = meta
        .modified()?
        .into_std()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let key = project_root::object_keys(
        &meta.dev().to_le_bytes(),
        meta.ino(),
        Some(
            meta.created()?
                .into_std()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos() as i128,
        ),
    )
    .0;
    Ok((key, modified))
}
fn root(path: &Path, key: &str) -> Result<Dir> {
    let dir = open_saved_dir(path)?;
    if administration_root(&dir) || project_root::root_identity(&dir, &dir.dir_metadata()?).0 != key
    {
        return Err(AccessDenied);
    }
    Ok(dir)
}
fn segment(name: &str) -> bool {
    !name.starts_with('.')
        && !name.is_empty()
        && !name.contains(['/', '\\', ':'])
        && !name.contains(char::is_control)
        && !is_private(name.as_ref())
}
impl Source {
    fn verified_parent(
        &self,
        path: &Path,
        key: &str,
        active: impl Fn() -> bool,
    ) -> Result<(Dir, &str, u64)> {
        if !active() {
            return Err(AccessDenied);
        }
        let mut dir = root(path, key)?;
        let dev = dir.dir_metadata()?.dev();
        let (name, parents) = self.parts.split_last().ok_or(AccessDenied)?;
        for part in parents {
            if !active() || !segment(part) {
                return Err(AccessDenied);
            }
            dir = safe_fs::open_dir(&dir, part.as_ref())?;
            if dir.dir_metadata()?.dev() != dev || administration_root(&dir) {
                return Err(AccessDenied);
            }
        }
        if !active() || !segment(name) || stamp(&dir.dir_metadata()?)?.0 != self.parent {
            return Err(StalePage);
        }
        self.compare(&safe_fs::file_metadata(&dir, name.as_ref())?, dev)?;
        Ok((dir, name, dev))
    }
    fn compare(&self, meta: &Metadata, dev: u64) -> Result<()> {
        let (id, modified) = stamp(meta)?;
        if meta.dev() != dev
            || id != self.identity
            || modified != self.modified
            || meta.len() != self.size
            || self.size > FILE_LIMIT
        {
            return Err(StalePage);
        }
        Ok(())
    }
    /// 在首次完整核验后，提交前再次核实路径所指对象，避免锁内重复读取所有正文。
    pub fn recheck(&self, path: &Path, key: &str) -> Result<()> {
        self.verified_parent(path, key, || true).map(drop)
    }
    fn hash(
        &self,
        path: &Path,
        key: &str,
        writer: impl io::Write,
        active: impl Fn() -> bool,
    ) -> Result<String> {
        let (dir, name, dev) = self.verified_parent(path, key, &active)?;
        let (file, opened) = safe_fs::open_file(&dir, name.as_ref())?;
        self.compare(&opened, dev)?;
        let (digest, len) = copy_digest(file, writer, self.size, &active)?;
        if len != self.size || !active() || (!self.digest.is_empty() && self.digest != digest) {
            return Err(StalePage);
        }
        self.compare(&safe_fs::file_metadata(&dir, name.as_ref())?, dev)?;
        Ok(digest)
    }
    pub fn verify(&self, path: &Path, key: &str, active: impl Fn() -> bool) -> Result<()> {
        self.hash(path, key, io::sink(), active).map(drop)
    }
    pub fn read(&self, path: &Path, key: &str, active: impl Fn() -> bool) -> Result<Vec<u8>> {
        let mut data = Vec::new();
        self.hash(path, key, &mut data, active)?;
        Ok(data)
    }
}

#[derive(Debug)]
pub enum ScanError {
    Limit,
    Browse(BrowseError),
}
impl From<BrowseError> for ScanError {
    fn from(error: BrowseError) -> Self {
        Self::Browse(error)
    }
}
impl From<io::Error> for ScanError {
    fn from(error: io::Error) -> Self {
        Self::Browse(error.into())
    }
}

pub fn scan_library(
    path: &Path,
    key: &str,
    allow: impl Fn(&str, bool) -> bool,
    active: impl Fn() -> bool,
) -> std::result::Result<(Vec<Source>, usize), ScanError> {
    if !active() {
        return Err(AccessDenied.into());
    }
    let base = root(path, key)?;
    let dev = base.dir_metadata()?.dev();
    let mut queue = vec![(Vec::<String>::new(), base)];
    let (mut visited, mut ignored, mut bytes) = (0, 0, 0);
    let mut files = Vec::new();
    while let Some((parts, dir)) = queue.pop() {
        let parent = stamp(&dir.dir_metadata()?)?.0;
        for entry in dir.entries()? {
            visited += 1;
            if !active() {
                return Err(AccessDenied.into());
            }
            if visited > 20000 || parts.len() > 32 {
                return Err(ScanError::Limit);
            }
            let raw = entry?.file_name();
            ignored += 1;
            let Some(name) = raw.to_str().filter(|n| segment(n)) else {
                continue;
            };
            let meta = dir.symlink_metadata(&raw)?;
            if is_link(&meta) || meta.dev() != dev || !allow(name, meta.is_dir()) {
                continue;
            }
            let mut parts = parts.clone();
            parts.push(name.to_owned());
            if meta.is_dir() {
                let child = safe_fs::open_dir(&dir, &raw)?;
                if administration_root(&child)
                    || stamp(&child.dir_metadata()?)?.0 != stamp(&meta)?.0
                {
                    continue;
                }
                if queue.len() >= 256 || parts.len() > 32 {
                    return Err(ScanError::Limit);
                }
                queue.push((parts, child));
            } else if meta.is_file() && meta.nlink() == 1 {
                if meta.len() > FILE_LIMIT {
                    return Err(ScanError::Limit);
                }
                bytes += meta.len();
                if bytes > 1024 * 1024 * 1024 || files.len() >= 2000 {
                    return Err(ScanError::Limit);
                }
                let (identity, modified) = stamp(&meta)?;
                let mut file = Source {
                    parts,
                    parent: parent.clone(),
                    identity,
                    modified,
                    size: meta.len(),
                    digest: String::new(),
                };
                file.digest = file.hash(path, key, io::sink(), &active)?;
                files.push(file);
            } else {
                continue;
            }
            ignored -= 1;
        }
    }
    files.sort_by(|a, b| a.parts.cmp(&b.parts));
    Ok((files, ignored))
}

/// 仅提取明确的行业编号，永远不从标题推断有效性。
pub fn split_code(stem: &str) -> (&str, &str) {
    static CODE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re=CODE.get_or_init(||regex::Regex::new(r"(?i)^\s*[【\[(（]?(?P<code>(?:GB|GBZ|JGJ|DB\d{0,3}|DL|HG|JC|JT|SL|CJJ|ISO|IEC|EN|ASTM|CECS|NY|YY|NB|CJ|QC|GBJ|JTG)(?:[／∕_-]?T)?\s*[A-Z]?\d+(?:[.．]\d+)*(?:\s*[-—–:]\s*\d{2,4})?)[】\])）]?\s*[_ -]*").unwrap());
    if let Some(c) = re.captures(stem) {
        let title = stem[c.get(0).unwrap().end()..].trim();
        return (
            c.name("code").unwrap().as_str(),
            if title.is_empty() { stem } else { title },
        );
    }
    ("", stem)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn source_directory_is_read_only_and_does_not_follow_same_content_replacements() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        fs::create_dir(root.join("历史")).unwrap();
        fs::create_dir(root.join(".git")).unwrap();
        fs::write(root.join(".git/config"), "不可导入").unwrap();
        fs::write(root.join("历史/甲.txt"), "原件").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("历史"), root.join("副本")).unwrap();
        let key = Browser::probe_root(&root).unwrap();
        let (rows, ignored) = scan_library(&root, &key, |_, _| true, || true).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(ignored >= 1);
        let file = &rows[0];
        assert_eq!(file.parts, ["历史", "甲.txt"]);
        assert_eq!(file.read(&root, &key, || true).unwrap(), "原件".as_bytes());
        fs::rename(root.join("历史/甲.txt"), root.join("乙.txt")).unwrap();
        fs::write(root.join("历史/甲.txt"), "原件").unwrap();
        assert!(file.read(&root, &key, || true).is_err());
        assert!(scan_library(&root, &key, |_, _| true, || false).is_err());
    }
}
