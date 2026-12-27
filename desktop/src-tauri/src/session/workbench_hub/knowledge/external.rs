//! 外部笔记授权只属于本次会话及当前窗口。界面传目录票据和序号，不接受任意路径。
use super::*;
use weave_app::browser::{Browser, ContactOutput, TransferDir, TransferStamp};
use weave_app::knowledge::external_md::*;

pub struct Directory {
    session: String,
    root: PathBuf,
    key: String,
    files: Vec<String>,
    token: String,
    opened: Option<(usize, ExternalMarkdownDoc, TransferStamp)>,
}
#[derive(Serialize)]
pub struct Listing {
    token: String,
    files: Vec<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    token: String,
    index: usize,
    save: Option<String>,
    baseline: Option<String>,
    edit: bool,
}
fn denied() -> Error {
    Error::Query {
        code: "ACCESS_DENIED",
    }
}
fn conflict() -> Error {
    Error::Query {
        code: "MARKDOWN_CONFLICT",
    }
}
fn key(root: &Path) -> Result<String> {
    Ok(Browser::open(root)?.0.root_key()?)
}
fn protected(root: &Path) -> bool {
    is_protected_config_path(root, &ExternalMarkdownConfig::default())
        || root.components().any(|c| {
            c.as_os_str().eq_ignore_ascii_case(".flowderway")
                || c.as_os_str()
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .starts_with(".folderweave")
        })
}
impl Desktop {
    pub fn markdown_directory(&self, s: &str, root: PathBuf) -> Result<Listing> {
        self.hub_require_session(s)?;
        let root = root.canonicalize().map_err(|_| denied())?;
        if protected(&root) || root.starts_with(self.root.canonicalize().map_err(|_| denied())?) {
            return Err(denied());
        }
        let identity = key(&root)?;
        let mut files = Vec::new();
        let mut todo = vec![root.clone()];
        let mut count = 0;
        while let Some(dir) = todo.pop() {
            for item in fs::read_dir(&dir).map_err(|_| denied())? {
                count += 1;
                if count > 50000 {
                    return Err(limit());
                }
                let item = item.map_err(|_| denied())?;
                let path = item.path();
                let ty = item.file_type().map_err(|_| denied())?;
                if ty.is_symlink()
                    || item.file_name().to_string_lossy().starts_with('.')
                    || path.starts_with(&self.root)
                    || protected(&path)
                {
                    continue;
                }
                if ty.is_dir() {
                    todo.push(path)
                } else if ty.is_file()
                    && path
                        .extension()
                        .is_some_and(|s| s.eq_ignore_ascii_case("md"))
                {
                    if let Some(rel) = path.strip_prefix(&root).ok().and_then(Path::to_str) {
                        files.push(rel.to_owned())
                    }
                }
            }
        }
        if identity != key(&root)? {
            return Err(denied());
        }
        files.sort();
        let token = Uuid::new_v4().to_string();
        self.active(s)?.window(&self.label)?.markdown_directory = Some(Directory {
            session: s.into(),
            root,
            key: identity,
            files: files.clone(),
            token: token.clone(),
            opened: None,
        });
        Ok(Listing { token, files })
    }
    pub fn markdown_document(&self, s: &str, q: Request) -> Result<ExternalMarkdownDoc> {
        let mut inner = self.active(s)?;
        if q.save.is_some() && (!q.edit || inner.store()?.current()?.mode != AccessMode::Manage) {
            return Err(denied());
        }
        let dir = inner
            .window(&self.label)?
            .markdown_directory
            .as_mut()
            .filter(|d| d.token == q.token && d.session == s)
            .ok_or_else(denied)?;
        if key(&dir.root)? != dir.key {
            return Err(denied());
        }
        let rel = dir.files.get(q.index).ok_or_else(denied)?;
        let path = dir.root.join(rel);
        if path.canonicalize().map_err(|_| denied())? != path
            || fs::symlink_metadata(&path).map_err(|_| denied())?.len() > 1024 * 1024
        {
            return Err(denied());
        }
        let parts: Vec<String> = Path::new(rel)
            .iter()
            .map(|c| c.to_string_lossy().into_owned())
            .collect();
        let (name, parents) = parts.split_last().ok_or_else(denied)?;
        let parent = TransferDir::open(&dir.root, &dir.key, parents)?;
        let baseline = parent.inspect(name)?;
        if let Some(content) = q.save {
            let (_, _, original) = dir
                .opened
                .as_ref()
                .filter(|(i, d, _)| {
                    *i == q.index && Some(&d.baseline_sha256) == q.baseline.as_ref()
                })
                .ok_or_else(conflict)?;
            if content.len() > 1024 * 1024 || content.is_empty() {
                return Err(limit());
            }
            if !original.matches_recorded(&baseline) {
                return Err(conflict());
            }
            let held = parent.hold_file(name, original).map_err(|_| conflict())?;
            if held
                .metadata()
                .map_err(|_| denied())?
                .permissions()
                .readonly()
            {
                return Err(denied());
            }
            let id = Uuid::new_v4();
            let staged = format!("{name}.{id}.pending");
            let backup = format!("{name}.{id}.bak");
            if backup.len() > 255 || staged.len() > 255 {
                return Err(limit());
            }
            let bound = || {
                TransferDir::open(&dir.root, &dir.key, parents)
                    .is_ok_and(|now| now.key() == parent.key())
            };
            ContactOutput::select(&path.with_file_name(&staged), &self.root)
                .map_err(|_| denied())?
                .save_report(content.as_bytes(), || {
                    bound()
                        && parent
                            .inspect(name)
                            .is_ok_and(|now| now.matches_recorded(original))
                })
                .map_err(|_| conflict())?;
            let ready = parent.inspect(&staged)?;
            if !ready.matches_snapshot(
                &weave_app::sha256_hex(content.as_bytes()),
                content.len() as u64,
            ) || !bound()
            {
                return Err(conflict());
            }
            // 两次排他移动。其他程序抢先写入时绝不覆盖该路径，旧件和编辑稿分别保留。
            // move_to 在移动后的同步或复查中也可能失败。恢复同样只允许排他移动。
            if parent.move_to(name, &parent, &backup, original).is_err()
                || !bound()
                || parent.move_to(&staged, &parent, name, &ready).is_err()
            {
                let _ = parent.move_to(&backup, &parent, name, original);
                return Err(conflict());
            }
            if !parent.inspect(name)?.matches_recorded(&ready) {
                return Err(conflict());
            }
        }
        let stamp = parent.inspect(name)?;
        let file = parent.hold_file(name, &stamp)?;
        use std::io::Read as _;
        let mut content = String::new();
        file.take(1024 * 1024 + 1)
            .read_to_string(&mut content)
            .map_err(|_| denied())?;
        let baseline_sha256 = weave_app::sha256_hex(content.as_bytes());
        if content.len() > 1024 * 1024
            || !stamp.matches_snapshot(&baseline_sha256, content.len() as u64)
            || !parent.inspect(name)?.matches_recorded(&stamp)
        {
            return Err(conflict());
        }
        let doc = ExternalMarkdownDoc {
            relative_path: rel.clone(),
            content,
            baseline_sha256,
        };
        dir.opened = Some((q.index, doc.clone(), stamp));
        Ok(doc)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ux_external_default_read_only_and_conflict() {
        let home = tempfile::tempdir().unwrap();
        let folder = tempfile::tempdir().unwrap();
        let h = Desktop::new(home.path().into());
        let initial = h.current().unwrap();
        let s = &h
            .change(|store| store.set_mode(&initial.session, AccessMode::Manage))
            .unwrap()
            .session;
        let path = folder.path().join("note.md");
        fs::write(&path, "first").unwrap();
        fs::create_dir(folder.path().join(".obsidian")).unwrap();
        fs::write(folder.path().join(".obsidian/private.md"), "secret").unwrap();
        let result = h.markdown_directory(s, folder.path().into()).unwrap();
        assert_eq!(result.files, ["note.md"]);
        let q = |edit, save, baseline| Request {
            token: result.token.clone(),
            index: 0,
            save,
            baseline,
            edit,
        };
        let doc = h.markdown_document(s, q(false, None, None)).unwrap();
        let save = |edit| q(edit, Some("next".into()), Some(doc.baseline_sha256.clone()));
        assert!(h.markdown_document(s, save(false)).is_err());
        assert_eq!(h.markdown_document(s, save(true)).unwrap().content, "next");
        fs::rename(&path, folder.path().join("old")).unwrap();
        fs::write(&path, "next").unwrap();
        assert!(h
            .markdown_document(
                s,
                q(
                    true,
                    Some("mine".into()),
                    Some(weave_app::sha256_hex(b"next"))
                )
            )
            .is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "next");
        assert!(fs::read_dir(folder.path()).unwrap().flatten().any(|f| f
            .path()
            .extension()
            .is_some_and(|x| x == "bak")
            && fs::read(f.path()).unwrap() == b"first"));
        h.markdown_document(s, q(false, None, None)).unwrap();
        fs::write(&path, "other").unwrap();
        assert!(h
            .markdown_document(
                s,
                q(
                    true,
                    Some("mine".into()),
                    Some(weave_app::sha256_hex(b"next"))
                )
            )
            .is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "other");
    }
}
