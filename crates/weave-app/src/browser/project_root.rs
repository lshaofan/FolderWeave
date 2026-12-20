use super::{identity, open_root, BrowseError, Browser, Dir, Metadata, StorageHint};
use sha2::{Digest, Sha256};
use std::{fmt::Write, fs, io, time::UNIX_EPOCH};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos::volume;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::volume;

#[cfg(not(any(target_os = "macos", windows)))]
fn volume(_: &Dir) -> Option<(Vec<u8>, bool)> {
    None
}

pub struct AuthorizedRoot {
    pub dir: Dir,
    pub(crate) path: std::path::PathBuf,
    pub storage: StorageHint,
    pub key: String,
    /// 同一卷、同一文件号的重建检查范围。不能单凭这个值认领旧项目。
    pub location: String,
    pub writable: bool,
}

// 仅在当前授权根的句柄上检查固定标记。异常标记和不能判断的标记也不允许就地建档。
fn repository_marker(directory: &Dir) -> bool {
    let possible = |name: &str| !matches!(directory.symlink_metadata(name), Err(e) if e.kind() == io::ErrorKind::NotFound);
    // 与浏览器隐藏名称的规则一致。固定八次以内的查询避免扫描整个目录。
    [
        ".git", ".giT", ".gIt", ".gIT", ".Git", ".GiT", ".GIt", ".GIT",
    ]
    .into_iter()
    .any(possible)
        || administration_root(directory)
}

// 裸仓和关联工作树的管理目录都不能被当作普通资料目录。
pub(crate) fn administration_root(directory: &Dir) -> bool {
    let possible = |name: &str| !matches!(directory.symlink_metadata(name), Err(e) if e.kind() == io::ErrorKind::NotFound);
    possible("HEAD")
        && ((possible("objects") && possible("refs"))
            || (possible("gitdir") && possible("commondir")))
}

fn ordinary_worktree(dir: &Dir) -> bool {
    use crate::safe_fs::{open_dir, read_file};
    let Ok(common) = open_dir(dir, ".git".as_ref()) else {
        return false;
    };
    if ["objects", "refs"]
        .iter()
        .any(|name| open_dir(&common, name.as_ref()).is_err())
    {
        return false;
    }
    // 不展开 include，不解析配置中指定的路径。拒绝明确的裸仓或外部工作树配置。
    let bytes = match read_file(&common, "config".as_ref(), 256 * 1024) {
        Ok(bytes) => bytes,
        Err(e) => return e.kind() == io::ErrorKind::NotFound,
    };
    let Ok(config) = std::str::from_utf8(&bytes) else {
        return false;
    };
    let mut core = false;
    for raw in config.lines() {
        let line = raw
            .trim_start_matches('\u{feff}')
            .split(['#', ';'])
            .next()
            .unwrap_or_default()
            .trim();
        if line.starts_with('[') {
            core = line.eq_ignore_ascii_case("[core]");
        } else if core {
            let (key, value) = line.split_once('=').unwrap_or((line, "true"));
            if key.trim().eq_ignore_ascii_case("worktree")
                || (key.trim().eq_ignore_ascii_case("bare")
                    && !matches!(
                        value.trim().trim_matches('"').to_ascii_lowercase().as_str(),
                        "false" | "no" | "off" | "0"
                    ))
            {
                return false;
            }
        }
    }
    true
}

pub(super) fn hex_digest(digest: Sha256) -> String {
    let mut key = String::with_capacity(64);
    for byte in digest.finalize() {
        write!(key, "{byte:02x}").expect("writing to String cannot fail");
    }
    key
}

// 用户所选根和私有存储父目录可能位于不同介质，须分别按当前句柄判断。
fn project_volume(dir: &Dir, metadata: &Metadata) -> (Vec<u8>, bool) {
    let (device, id) = identity(metadata);
    let Some((uuid, allowed)) = volume(dir) else {
        return (device.to_le_bytes().to_vec(), false);
    };
    let writable =
        allowed && id != 0 && metadata.created().is_ok() && !metadata.permissions().readonly();
    (uuid, writable)
}

pub(crate) fn allows_project_write(dir: &Dir) -> bool {
    dir.dir_metadata()
        .is_ok_and(|metadata| project_volume(dir, &metadata).1)
}

impl Browser {
    // 项目规则也能从子目录编辑，介质判断始终回到本次授权根。
    pub(crate) fn root_writable(&self) -> Result<bool, BrowseError> {
        Ok(self.rules_root()?.writable)
    }

    // 默认私有存储不能证明目录是工作树。迁移前重新检查现场和工作树授权。
    pub(crate) fn allows_migration_in_root(&self, root: &AuthorizedRoot) -> bool {
        if administration_root(&root.dir) {
            return false;
        }
        if root.storage == StorageHint::Project {
            return true;
        }
        let Ok(probe) = super::Probe::discover(&root.dir, &self.path, &[], self.grant.as_ref())
        else {
            return false;
        };
        match probe.view.map(|view| view.kind) {
            Some(super::RepositoryKind::Repository) => ordinary_worktree(&root.dir),
            Some(super::RepositoryKind::Worktree) => true,
            _ => false,
        }
    }

    pub fn project_root(&self, cursor: &str) -> Result<AuthorizedRoot, BrowseError> {
        if self.cursor != cursor || !self.trail.is_empty() {
            return Err(BrowseError::StalePage);
        }
        self.rules_root()
    }

    pub(super) fn rules_root(&self) -> Result<AuthorizedRoot, BrowseError> {
        let dir = self.open_trail(&[])?;
        let metadata = dir.dir_metadata()?;
        let resolved = fs::canonicalize(&self.path)?;
        if identity(&open_root(&resolved)?.dir_metadata()?) != identity(&metadata) {
            return Err(BrowseError::VolumeOffline);
        }
        let storage = if (self.trail.is_empty() && self.has_git) || repository_marker(&dir) {
            StorageHint::Private
        } else {
            StorageHint::Project
        };
        let (_, id) = identity(&metadata);
        let created = metadata.created().ok().map(|time| {
            time.into_std().duration_since(UNIX_EPOCH).map_or_else(
                |e| -(e.duration().as_nanos() as i128),
                |d| d.as_nanos() as i128,
            )
        });
        let mut digest = Sha256::new();
        digest.update(b"folderweave/root/v1");
        let (volume, writable) = project_volume(&dir, &metadata);
        digest.update(volume);
        digest.update(id.to_le_bytes());
        // APFS 恢复较早的修改时间时可能连带更改创建时间。
        // 位置用于发现旧绑定，完整键仍须区分文件号复用。
        let location = hex_digest(digest.clone());
        digest.update(created.unwrap_or_default().to_le_bytes());
        let key = hex_digest(digest);
        self.open_trail(&[])?;
        Ok(AuthorizedRoot {
            dir,
            path: resolved,
            storage,
            location,
            key,
            writable,
        })
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn private_storage_parent_requires_current_write_permission() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = tempfile::tempdir().unwrap();
    let parent = open_root(tmp.path()).unwrap();
    let before = fs::metadata(tmp.path()).unwrap().modified().unwrap();
    for (mode, allowed) in [(0o500, false), (0o700, true), (0o500, false), (0o700, true)] {
        fs::set_permissions(tmp.path(), fs::Permissions::from_mode(mode)).unwrap();
        assert_eq!(allows_project_write(&parent), allowed);
    }
    assert_eq!(
        fs::metadata(tmp.path()).unwrap().modified().unwrap(),
        before
    );
}

#[cfg(test)]
mod tests;
