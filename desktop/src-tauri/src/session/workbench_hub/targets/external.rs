//! 主动向操作系统交付已核验目标。路径只在宿主内用于本次交付。
use super::*;

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Open,
    OpenWith,
    OpenPreferred,
    Reveal,
    CopyName,
    CopyPath,
    CopyRelativePath,
    CopyFile,
    DragOut,
    Recheck,
    #[serde(skip)]
    Preview,
}
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    space_id: String,
    project_id: String,
    folder_id: String,
    expected_revision: u64,
    kind: TargetKind,
    stable_id: String,
    catalog_revision: String,
    action: Action,
    operation_id: Option<String>,
}
fn error(code: &'static str) -> Error {
    Error::Query { code }
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}
fn preferred(
    store: &mut WorkspaceStore,
    s: &str,
    path: &Path,
    kind: TargetKind,
) -> Result<Option<String>> {
    use weave_app::preview_prefs::{
        prepare_external_open, ExternalOpenDecision, ExternalOpenPlan, OpenBehavior,
    };
    if kind == TargetKind::Folder {
        return Ok(None);
    }
    let ext = extension(path);
    let prefs = store.preview_prefs_read(s)?;
    let behavior = prefs
        .format_behaviors
        .get(&ext)
        .unwrap_or(&OpenBehavior::SystemDefault);
    match prepare_external_open(behavior, true, true)? {
        ExternalOpenDecision::UseBuiltin => Err(error("BUILTIN_PREVIEW")),
        ExternalOpenDecision::PromptUser => Err(error("ASK_EACH_TIME")),
        ExternalOpenDecision::Cancelled => Err(error("EXTERNAL_CANCELLED")),
        ExternalOpenDecision::Launch {
            plan: ExternalOpenPlan::SystemDefault,
        } => Ok(None),
        ExternalOpenDecision::Launch {
            plan: ExternalOpenPlan::CustomApp { .. },
        } => store
            .approved_handler(s, &ext)?
            .map(Some)
            .ok_or_else(|| error("APP_UNAVAILABLE")),
    }
}

pub(in crate::session::workbench_hub) fn allow_open(path: &Path, kind: TargetKind) -> Result<()> {
    let ext = extension(path);
    let meta = fs::symlink_metadata(path).map_err(|_| BrowseError::VolumeOffline)?;
    if kind == TargetKind::Folder {
        if !meta.is_dir()
            || matches!(
                ext.as_str(),
                "app"
                    | "workflow"
                    | "bundle"
                    | "plugin"
                    | "pkg"
                    | "action"
                    | "scptd"
                    | "prefpane"
                    | "qlgenerator"
                    | "framework"
                    | "service"
                    | "wdgt"
                    | "xpc"
                    | "appex"
                    | "kext"
                    | "saver"
            )
        {
            return Err(error("EXTERNAL_FORMAT_BLOCKED"));
        }
        return Ok(());
    }
    // 仅交付文档和数据文件。脚本、命令、网页快捷方式、安装包及未知可执行格式不得打开。
    if !meta.is_file()
        || (!matches!(
            classify_preview_category(&ext),
            "image"
                | "pdf"
                | "document"
                | "spreadsheet"
                | "presentation"
                | "cad"
                | "video"
                | "audio"
        ) && !matches!(
            ext.as_str(),
            "json" | "toml" | "yaml" | "yml" | "log" | "odt" | "ods" | "odp" | "epub" | "rtfd"
        ))
        || ext == "xlsm"
    {
        return Err(error("EXTERNAL_FORMAT_BLOCKED"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 != 0 {
            return Err(error("EXTERNAL_FORMAT_BLOCKED"));
        }
    }
    Ok(())
}

use read_grant::FolderRead;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewProof {
    space_id: String,
    expected_revision: u64,
    stable_id: String,
    catalog_revision: String,
}
impl PreviewProof {
    pub(in crate::session::workbench_hub) fn verify(
        self,
        h: &Desktop,
        s: &str,
        project: &str,
        folder: &str,
        parts: &[String],
    ) -> Result<BatchProof> {
        let mut request = h.prepare_external(
            s,
            Query {
                action: Action::Preview,
                operation_id: None,
                space_id: self.space_id,
                expected_revision: self.expected_revision,
                project_id: project.into(),
                folder_id: folder.into(),
                kind: TargetKind::File,
                stable_id: self.stable_id,
                catalog_revision: self.catalog_revision,
            },
        )?;
        if request.target.rel_path != parts {
            return Err(WorkspaceError::StaleRevision.into());
        }
        Ok(request
            .grants
            .pop()
            .ok_or_else(|| error("INVALID_INPUT"))?
            .1)
    }
}
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CopyItem {
    project_id: String,
    folder_id: String,
    kind: TargetKind,
    stable_id: String,
    catalog_revision: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CopyQuery {
    space_id: String,
    expected_revision: u64,
    operation_id: String,
    action: Action,
    items: Vec<CopyItem>,
}
struct Request {
    action: Action,
    path: PathBuf,
    target: HubTarget,
    grants: Vec<(FolderRead, BatchProof)>,
    preference: Option<String>,
    text: Option<String>,
    file_key: Option<String>,
}
impl CopyQuery {
    fn single(q: Query) -> Self {
        Self {
            space_id: q.space_id,
            expected_revision: q.expected_revision,
            operation_id: q.operation_id.unwrap_or_default(),
            action: q.action,
            items: vec![CopyItem {
                project_id: q.project_id,
                folder_id: q.folder_id,
                kind: q.kind,
                stable_id: q.stable_id,
                catalog_revision: q.catalog_revision,
            }],
        }
    }
}
impl Action {
    fn is_text(self) -> bool {
        matches!(
            self,
            Self::CopyPath | Self::CopyName | Self::CopyRelativePath
        )
    }
}
impl Desktop {
    pub(super) fn excerpt_target(
        &self,
        s: &str,
        t: &TodoTarget,
        revision: u64,
        expected: Option<&str>,
    ) -> Result<(HubTarget, FolderRead, BatchProof)> {
        let mut request = self.prepare_external(
            s,
            Query {
                action: if expected.is_some() {
                    Action::Preview
                } else {
                    Action::Recheck
                },
                operation_id: None,
                space_id: t.space_id.clone(),
                expected_revision: revision,
                project_id: t.project_id.clone(),
                folder_id: t.folder_id.clone(),
                kind: t.kind,
                stable_id: t.stable_id.clone(),
                catalog_revision: expected.unwrap_or_default().into(),
            },
        )?;
        let (read, proof) = request.grants.pop().ok_or_else(|| error("INVALID_INPUT"))?;
        Ok((request.target, read, proof))
    }
    fn prepare_external(&self, s: &str, q: Query) -> Result<Request> {
        // 目录监听可能在扫描结束到凭据核验之间才送达。仅允许无系统副作用的
        // 返窗复核重新读一次，沿用原空间、窗口、修订和稳定身份重新取得全部授权。
        if q.action == Action::Recheck {
            match self.prepare_delivery(s, CopyQuery::single(q.clone())) {
                Err(Error::Catalog(weave_app::browser::catalog::CatalogError::RescanRequired)) => {}
                result => return result,
            }
        }
        self.prepare_delivery(s, CopyQuery::single(q))
    }

    fn prepare_delivery(&self, s: &str, q: CopyQuery) -> Result<Request> {
        if q.items.len() > 100 {
            return Err(error("TOO_MANY_ITEMS"));
        }
        if q.items.is_empty() || (q.items.len() > 1 && !q.action.is_text()) {
            return Err(error("INVALID_INPUT"));
        }
        let mut groups = BTreeMap::new();
        for (i, item) in q.items.iter().enumerate() {
            if item.stable_id.len() != 64 || !item.stable_id.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(error("INVALID_INPUT"));
            }
            groups
                .entry((&item.project_id, &item.folder_id))
                .or_insert_with(Vec::new)
                .push((i, item));
        }
        let state = {
            let mut inner = self.active(s)?;
            if inner.store()?.current()?.active_id != q.space_id {
                return Err(WorkspaceError::StaleSession.into());
            }
            let state = self.load_hub_state_raw(&q.space_id)?;
            if state.revision != q.expected_revision {
                return Err(WorkspaceError::StaleRevision.into());
            }
            if !matches!(q.action, Action::Recheck | Action::Preview) {
                let id = Uuid::parse_str(&q.operation_id)
                    .ok()
                    .filter(|id| !id.is_nil())
                    .ok_or_else(|| error("INVALID_INPUT"))?;
                // 外部发送无法撤回，响应丢失、用户取消及系统失败都不得重发同一次意图。
                if !inner.external_ids.insert(id) {
                    return Err(error("OPERATION_CONFLICT"));
                }
            }
            state
        };
        let mut grants = Vec::new();
        let mut first = None;
        let mut lines = vec![String::new(); q.items.len()];
        let private = self.root.canonicalize().map_err(BrowseError::from)?;
        for ((project, folder), items) in groups {
            let meta =
                &unique_target(state.projects.iter().filter(|p| p.id == *project))?.canvas_meta;
            let read = self.begin_folder_read(s, project, folder)?;
            if read.space != q.space_id
                || state
                    .root_bindings
                    .get(folder)
                    .is_none_or(|b| b.project_id != *project || b.root_key != read.observed_key)
            {
                return Err(error("UNBOUND"));
            }
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            Browser::require_local_root(&read.root)?;
            let rev = &items[0].1.catalog_revision;
            if items.iter().any(|(_, i)| i.catalog_revision != *rev) {
                return Err(WorkspaceError::StaleRevision.into());
            }
            let wanted = items
                .iter()
                .map(|(_, i)| {
                    let confirmed = meta.has_saved_reference(
                        &q.space_id,
                        project,
                        folder,
                        i.kind,
                        &i.stable_id,
                    );
                    (i.kind, i.stable_id.clone(), confirmed)
                })
                .collect();
            let query = TodoTargetsQuery {
                space_id: q.space_id.clone(),
                project_id: project.clone(),
                folder_id: folder.clone(),
                expected_revision: q.expected_revision,
            };
            let (rows, proof) = self.external_targets(
                s,
                query,
                wanted,
                (q.action != Action::Recheck).then_some(rev),
            )?;
            for (index, item) in items {
                let row = unique_target(
                    rows.entries
                        .iter()
                        .filter(|r| r.stable_id == item.stable_id && r.kind == item.kind),
                )?;
                let parts = &row.rel_path;
                if meta
                    .node_styles
                    .get(&format!("{}::", read.folder))
                    .is_some_and(|n| n.hidden)
                    || meta
                        .node_styles
                        .get(&format!("target:{}", item.stable_id))
                        .is_some_and(|n| n.hidden)
                    || !parts.iter().enumerate().all(|(i, n)| {
                        pages::visible(
                            &read,
                            meta,
                            false,
                            &parts[..i],
                            n,
                            item.kind == TargetKind::Folder || i + 1 < parts.len(),
                        )
                    })
                {
                    return Err(BrowseError::AccessDenied.into());
                }
                let path = resolve_read_path(&read.root, parts)?;
                if path.starts_with(&private) || private.starts_with(&path) {
                    return Err(BrowseError::AccessDenied.into());
                }
                if q.action.is_text() {
                    lines[index] = copy_line(q.action, &read, parts, &path)?;
                }
                if index == 0 {
                    first = Some((
                        path,
                        HubTarget {
                            space_id: q.space_id.clone(),
                            project_id: project.clone(),
                            folder_id: folder.clone(),
                            kind: item.kind,
                            revision: q.expected_revision,
                            stable_id: item.stable_id.clone(),
                            current_stable_id: None,
                            rel_path: parts.clone(),
                            catalog_revision: rows.catalog_revision.clone(),
                        },
                    ));
                }
            }
            grants.push((read, proof));
        }
        let (path, target) = first.ok_or_else(|| error("INVALID_INPUT"))?;
        let preference = if q.action == Action::OpenPreferred {
            preferred(self.active(s)?.store()?, s, &path, target.kind)?
        } else {
            None
        };
        let text = q.action.is_text().then(|| lines.join("\n"));
        let file_key = if q.action == Action::Recheck && target.kind == TargetKind::File {
            grants[0].0.stamp(&target.rel_path)?.key
        } else {
            None
        };
        let request = Request {
            file_key,
            action: q.action,
            path,
            target,
            grants,
            preference,
            text,
        };
        #[cfg(test)]
        if let Some(edit) = tests::BEFORE_CHECK.take() {
            edit();
            request.grants[0].1.wait_for_change();
        }
        match request.check(self, s) {
            Err(Error::Workspace(WorkspaceError::StaleRevision))
                if request.action == Action::Recheck
                    && request
                        .grants
                        .iter()
                        .any(|(_, proof)| proof.catalog_dirty()) =>
            {
                return Err(weave_app::browser::catalog::CatalogError::RescanRequired.into())
            }
            checked => drop(checked?),
        }
        Ok(request)
    }
}

fn copy_line(action: Action, read: &FolderRead, parts: &[String], path: &Path) -> Result<String> {
    use weave_app::preview_prefs::{format_copy_text, CopyKind};
    let line = if parts.is_empty() {
        if action == Action::CopyPath {
            path.to_str().ok_or(BrowseError::AccessDenied)?.into()
        } else {
            read.name.clone()
        }
    } else {
        match action {
            Action::CopyPath => format_copy_text(&read.root, parts, CopyKind::FullPath)?,
            Action::CopyName => format_copy_text(&read.root, parts, CopyKind::FileName)?,
            Action::CopyRelativePath => format!(
                "{}/{}",
                read.name,
                format_copy_text(&read.root, parts, CopyKind::RelativePath)?
            ),
            _ => return Err(error("INVALID_INPUT")),
        }
    };
    if line.chars().any(char::is_control) {
        return Err(error("INVALID_INPUT"));
    }
    Ok(line)
}
impl Request {
    fn check<'a>(&self, h: &'a Desktop, s: &str) -> Result<MutexGuard<'a, Inner>> {
        let mut inner = h.active(s)?;
        for (read, proof) in &self.grants {
            read.check(h, &mut inner)?;
            proof.verify(h, s, &mut inner)?;
        }
        match self.action {
            Action::Open | Action::OpenWith | Action::OpenPreferred => {
                allow_open(&self.path, self.target.kind)?;
                if self.action == Action::OpenPreferred
                    && preferred(inner.store()?, s, &self.path, self.target.kind)?
                        != self.preference
                {
                    return Err(WorkspaceError::StaleRevision.into());
                }
            }
            Action::CopyFile | Action::DragOut if self.target.kind != TargetKind::File => {
                return Err(BrowseError::AccessDenied.into())
            }
            _ => {}
        }
        Ok(inner)
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod macos;

impl Desktop {
    pub fn hub_external_action(
        &self,
        window: &tauri::WebviewWindow,
        s: &str,
        q: Query,
    ) -> Result<HubTarget> {
        self.deliver_external(window, s, self.prepare_external(s, q)?)
    }
    pub fn hub_external_copy_text(
        &self,
        window: &tauri::WebviewWindow,
        s: &str,
        q: CopyQuery,
    ) -> Result<()> {
        if !q.action.is_text() {
            return Err(error("INVALID_INPUT"));
        }
        self.deliver_external(window, s, self.prepare_delivery(s, q)?)?;
        Ok(())
    }
    fn deliver_external(
        &self,
        window: &tauri::WebviewWindow,
        s: &str,
        r: Request,
    ) -> Result<HubTarget> {
        if r.action == Action::Recheck {
            if r.target.kind == TargetKind::File {
                use tauri::Manager;
                let key = r.file_key;
                let t = &r.target;
                let detail = serde_json::json!({"spaceId":t.space_id,"projectId":t.project_id,"folderId":t.folder_id,"stableId":t.stable_id,"fileKey":key});
                let script=format!("window.dispatchEvent(new CustomEvent('folderweave-hub-file-changed',{{detail:{detail}}}))");
                for (label, view) in window.webview_windows() {
                    if label != window.label()
                        && self
                            .window(&label)
                            .and_then(|peer| peer.current())
                            .is_ok_and(|v| v.session == s && v.active_id == t.space_id)
                    {
                        let _ = view.eval(&script);
                    }
                }
            }
            return Ok(r.target);
        }
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        {
            if r.action == Action::Reveal {
                let guard = r.check(self, s)?;
                run_mac_open(&r.path, "reveal", |cmd| {
                    let mut child = cmd.spawn()?;
                    drop(guard);
                    child.wait()
                })?;
                drop(r.check(self, s)?);
                return Ok(r.target);
            }
            macos::deliver(self, window, s, r)
        }
        #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
        {
            let _ = (window, r.text);
            Err(error("UNSUPPORTED_PLATFORM"))
        }
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
impl Desktop {
    // 兼容旧菜单的主动按位置选择。只在此处将授权相对位置解析为身份，后续走相同核验。
    pub fn hub_project_folder_reveal(
        &self,
        window: &tauri::WebviewWindow,
        s: &str,
        project: &str,
        folder: &str,
        rel_path: Vec<String>,
        action: &str,
    ) -> Result<()> {
        let action = match action {
            "open" => Action::Open,
            "reveal" => Action::Reveal,
            _ => return Err(error("INVALID_INPUT")),
        };
        let read = self.begin_folder_read(s, project, folder)?;
        let path = resolve_read_path(&read.root, &rel_path)?;
        let kind = if path.is_dir() {
            TargetKind::Folder
        } else {
            TargetKind::File
        };
        let state = self.load_hub_state_raw(&read.space)?;
        let t = self.hub_target_resolve(
            s,
            HubTargetQuery {
                space_id: read.space,
                project_id: project.into(),
                folder_id: folder.into(),
                expected_revision: state.revision,
                kind,
                selector: Selector::Entry { rel_path },
            },
        )?;
        self.hub_external_action(
            window,
            s,
            Query {
                space_id: t.space_id,
                project_id: t.project_id,
                folder_id: t.folder_id,
                expected_revision: t.revision,
                kind: t.kind,
                stable_id: t.stable_id,
                catalog_revision: t.catalog_revision,
                action,
                operation_id: Some(Uuid::new_v4().to_string()),
            },
        )?;
        Ok(())
    }
}

pub(in crate::session) fn copy_preview_path(text: &str) -> Result<()> {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        macos::copy_preview_path(text)
    }
    #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
    {
        let _ = text;
        Err(error("UNSUPPORTED_PLATFORM"))
    }
}

#[cfg(test)]
mod tests;
