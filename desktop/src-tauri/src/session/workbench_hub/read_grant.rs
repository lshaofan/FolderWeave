//! 目录枚举和预览在锁外执行；发布结果或继续读取流时，必须仍持有原窗口的同一授权。
use super::*;

// 同一项目和目录号在撤销移除后仍然相同。旧窗口的票据和在途读取不能随之复活。
#[derive(Clone)]
struct Permission(std::sync::Weak<()>);
impl PartialEq for Permission {
    fn eq(&self, other: &Self) -> bool {
        self.0.ptr_eq(&other.0)
    }
}
impl Eq for Permission {}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct FolderRead {
    permission: Permission,
    window: String,
    session: String,
    pub(super) space: String,
    pub(super) project: String,
    pub(super) folder: String,
    pub(super) name: String,
    pub(super) root: PathBuf,
    binding: Option<targets::RootBinding>,
    pub(super) observed_key: String,
    pub(super) display: HubFileDisplayPrefs,
}

impl Desktop {
    pub(super) fn begin_folder_read(
        &self,
        session: &str,
        project: &str,
        folder: &str,
    ) -> Result<FolderRead> {
        let mut inner = self.lock()?;
        FolderRead::capture(self, &mut inner, &self.label, session, project, folder)
    }

    pub fn resolve_preview_token(&self, token: &str) -> Option<(fs::File, String)> {
        let mut inner = self.lock().ok()?;
        let ticket = inner.preview_tokens.iter().find(|t| t.id == token)?.clone();
        let file = ticket
            .grant
            .open_preview(self, &mut inner, &ticket.rel_path, &ticket.stamp)
            .ok()?;
        Some((file, ticket.mime))
    }
}

impl FolderRead {
    pub(super) fn capture(
        host: &Desktop,
        inner: &mut Inner,
        window: &str,
        session: &str,
        project: &str,
        folder: &str,
    ) -> Result<Self> {
        inner.window(window)?;
        inner.store()?.validate(session)?;
        let space = inner.store()?.current()?.active_id;
        let state = host.load_hub_state_raw(&space)?;
        let paths = host.load_private_paths(&space)?;
        let root = state.checked_folder_path(&paths, project, folder, false)?;
        let p = unique_target(state.projects.iter().filter(|p| p.id == project))?;
        let f = unique_target(p.folders.iter().filter(|f| f.id == folder))?;
        let binding = state.root_bindings.get(folder).cloned();
        // 新档 checked_folder_path 已核实实际身份。旧档只为本次读取取证，不写入绑定。
        let observed_key = match &binding {
            Some(grant) => grant.root_key.clone(),
            None => Browser::probe_root(&root)?,
        };
        Ok(Self {
            permission: Permission(Arc::downgrade(
                inner
                    .window(window)?
                    .folder_reads
                    .entry(folder.to_owned())
                    .or_default(),
            )),
            window: window.to_owned(),
            session: session.to_owned(),
            space,
            project: project.to_owned(),
            folder: folder.to_owned(),
            name: f.name.clone(),
            root,
            binding,
            observed_key,
            display: state.prefs.file_display,
        })
    }

    pub(super) fn authorized(&self) -> bool {
        self.permission.0.strong_count() > 0
    }
    pub(super) fn check(&self, host: &Desktop, inner: &mut Inner) -> Result<()> {
        if self.permission.0.strong_count() == 0 {
            inner.store()?.validate(&self.session)?;
            return Err(WorkspaceError::StaleRevision.into());
        }
        if *self
            != Self::capture(
                host,
                inner,
                &self.window,
                &self.session,
                &self.project,
                &self.folder,
            )?
        {
            return Err(WorkspaceError::StaleRevision.into());
        }
        Ok(())
    }

    pub(super) fn finish<'a>(&self, host: &'a Desktop) -> Result<MutexGuard<'a, Inner>> {
        self.finish_checked(host, || Ok(()))
    }

    pub(super) fn finish_checked<'a>(
        &self,
        host: &'a Desktop,
        check: impl FnOnce() -> Result<()>,
    ) -> Result<MutexGuard<'a, Inner>> {
        #[cfg(test)]
        super::tests::reads::after_io();
        let mut inner = host.lock()?;
        check()?;
        self.check(host, &mut inner)?;
        Ok(inner)
    }

    // 缓存键只供同一授权下的窗口匹配预览。每次发布与协议读取仍核对真实原件。
    pub(super) fn stamp(&self, parts: &[String]) -> Result<PreviewStamp> {
        let path = resolve_read_path(&self.root, parts)?;
        self.stamp_meta(&fs::symlink_metadata(path).map_err(|_| BrowseError::VolumeOffline)?)
    }
    pub(super) fn open_preview(
        &self,
        host: &Desktop,
        inner: &mut Inner,
        parts: &[String],
        stamp: &PreviewStamp,
    ) -> Result<fs::File> {
        // 与撤权互斥直到取得原件句柄，解码和读取内容不占用工作台锁。
        self.check(host, inner)?;
        #[cfg(test)]
        checks::OPENED.set(checks::OPENED.get() + 1);
        let file = Browser::open_preview_file(&self.root, &self.observed_key, parts)?;
        if *stamp != self.stamp_meta(&file.metadata().map_err(|_| BrowseError::ReadFailed)?)? {
            return Err(WorkspaceError::StaleRevision.into());
        }
        Ok(file)
    }
    pub(super) fn stamp_meta(&self, m: &fs::Metadata) -> Result<PreviewStamp> {
        if !m.is_file() {
            return Err(BrowseError::AccessDenied.into());
        }
        #[cfg(unix)]
        let identity = {
            use std::os::unix::fs::MetadataExt;
            (m.dev(), m.ino())
        };
        #[cfg(not(unix))]
        let identity = (0u64, 0u64);
        let birth = m.created().ok();
        let key = if identity.1 == 0 || birth.is_none() {
            None
        } else {
            Some(weave_app::sha256_hex(
                &serde_json::to_vec(&(
                    &self.space,
                    &self.project,
                    &self.folder,
                    &self.observed_key,
                    identity,
                    birth,
                ))
                .map_err(|_| BrowseError::ReadFailed)?,
            ))
        };
        #[cfg(unix)]
        let change = {
            use std::os::unix::fs::MetadataExt;
            (m.ctime(), m.ctime_nsec())
        };
        Ok(PreviewStamp {
            #[cfg(unix)]
            change,
            key,
            identity,
            birth,
            modified: m.modified().map_err(|_| BrowseError::ReadFailed)?,
            size: m.len(),
        })
    }

    pub(super) fn issue(
        &self,
        inner: &mut Inner,
        rel_path: &[String],
        mime: &str,
        stamp: PreviewStamp,
    ) -> String {
        if let Some(existing) = inner.preview_tokens.iter().find(|t| {
            t.grant == *self && t.rel_path == rel_path && t.mime == mime && t.stamp == stamp
        }) {
            return format_preview_protocol_url(&existing.id);
        }
        let id = Uuid::new_v4().to_string();
        inner.preview_tokens.push(PreviewToken {
            id: id.clone(),
            grant: self.clone(),
            rel_path: rel_path.to_vec(),
            mime: mime.to_owned(),
            stamp,
        });
        if inner.preview_tokens.len() > 256 {
            inner.preview_tokens.remove(0);
        }
        format_preview_protocol_url(&id)
    }
}

#[derive(Clone)]
pub(in super::super) struct PreviewToken {
    id: String,
    grant: FolderRead,
    rel_path: Vec<String>,
    mime: String,
    stamp: PreviewStamp,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct PreviewStamp {
    pub(super) key: Option<String>,
    #[cfg(unix)]
    change: (i64, i64),
    identity: (u64, u64),
    birth: Option<std::time::SystemTime>,
    modified: std::time::SystemTime,
    size: u64,
}

// 票据必须与原始预览持有的同一文件版本一致，包括外部写回旧 mtime 的情况。
// 大媒体的完整内容摘要只在用户主动摘录和回跳时计算。
impl PreviewStamp {
    pub(super) fn same_preview(&self, other: &Self) -> bool {
        self.key == other.key
            && self.identity == other.identity
            && self.birth == other.birth
            && self.modified == other.modified
            && self.size == other.size
    }
    pub(super) fn version(&self) -> Option<String> {
        #[cfg(unix)]
        {
            Some(weave_app::sha256_hex(
                &serde_json::to_vec(&(self.key.as_ref()?, self.size, self.modified, self.change))
                    .ok()?,
            ))
        }
        #[cfg(not(unix))]
        {
            None
        }
    }
}

#[cfg(test)]
pub(super) mod checks {
    thread_local! {
        pub static BEFORE_OPEN:std::cell::RefCell<Option<Box<dyn FnOnce()>>>=const {std::cell::RefCell::new(None)};
        pub static OPENED:std::cell::Cell<u32>=const {std::cell::Cell::new(0)};
    }
}
