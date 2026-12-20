//! .fwspace 的根与窗口中的目录标签一一对应。只向 WebView 返回页，路径只在原生侧流转。
use super::*;
use weave_app::workspace::space_file::{SaveRoot, SpaceFile};

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RootSelection {
    pub cursor: String,
    pub linked_to: Option<usize>,
}

#[derive(Debug, Serialize)]
pub struct SpaceView {
    pub id: String,
    pub roots: Vec<RootView>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RootView {
    pub id: String,
    pub label: String,
    pub linked_to: Option<String>,
    pub layout: Option<Layout>,
    pub page: Option<Page>,
}

pub(super) struct Document {
    file: SpaceFile,
    tabs: HashMap<String, String>,
}

impl Window {
    fn space_view(&self) -> Result<SpaceView> {
        let doc = self
            .document
            .as_ref()
            .ok_or(WorkspaceError::StaleRevision)?;
        let roots = doc
            .file
            .roots
            .iter()
            .map(|r| RootView {
                id: r.id.clone(),
                label: r.label.clone(),
                linked_to: r.linked_to.clone(),
                layout: r.layout.clone(),
                page: doc
                    .tabs
                    .get(&r.id)
                    .and_then(|id| self.tabs.iter().find(|t| t.page.tab_id == *id))
                    .map(|t| t.page.clone()),
            })
            .collect();
        Ok(SpaceView {
            id: doc.file.id.clone(),
            roots,
        })
    }
    fn attach_space_root(
        &mut self,
        doc: &mut Document,
        id: &str,
        layout: Option<Layout>,
        key: String,
        browser: Browser,
        data: FolderPage,
    ) -> Result<()> {
        let page = self.insert(key, browser, data)?;
        self.overrides.insert(page.tab_id.clone(), layout);
        doc.tabs.insert(id.to_owned(), page.tab_id);
        Ok(())
    }
}

impl Desktop {
    pub fn save_space(
        &self,
        s: &str,
        ticket: Arc<()>,
        path: Option<&Path>,
        selected: Vec<RootSelection>,
    ) -> Result<Option<SpaceView>> {
        self.active(s)?.window(&self.label)?.take_ticket(&ticket)?;
        let Some(path) = path else { return Ok(None) };
        let first = selected.first().ok_or(WorkspaceError::InvalidLayout)?;
        self.with_roots(s, &first.cursor, |inner, roots, _| {
            if selected.len() > 64 || !inner.store()?.current()?.mode.can_organize() {
                return Err(BrowseError::AccessDenied.into());
            }
            let mut inputs = Vec::new();
            let mut tabs = Vec::new();
            for item in &selected {
                let &(browser, _, label) = roots
                    .iter()
                    .find(|(_, c, _)| *c == item.cursor)
                    .ok_or(BrowseError::StalePage)?;
                let page = inner.tab(&self.label, &item.cursor)?.page.clone();
                page.require_bound()?;
                let layout = inner.effective_layout(s, &self.label, &page)?.layout;
                tabs.push(page.tab_id);
                inputs.push(SaveRoot {
                    browser,
                    label,
                    layout,
                    linked_to: item.linked_to,
                });
            }
            let file = inner.store()?.save_space_file(s, path, &inputs)?;
            let tabs = file.roots.iter().map(|r| r.id.clone()).zip(tabs).collect();
            let w = inner.window(&self.label)?;
            w.document = Some(Document { file, tabs });
            w.space_view().map(Some)
        })
    }

    pub fn open_space(
        &self,
        s: &str,
        ticket: Arc<()>,
        path: Option<&Path>,
    ) -> Result<Option<SpaceView>> {
        let file = {
            let mut inner = self.active(s)?;
            let w = inner.window(&self.label)?;
            let Some(path) = path else {
                w.take_ticket(&ticket)?;
                return Ok(None);
            };
            if !w.picker.as_ref().is_some_and(|p| Arc::ptr_eq(p, &ticket)) {
                return Err(WorkspaceError::StaleSession.into());
            }
            match inner.store()?.open_space_file(s, path) {
                Ok(file) => file,
                Err(e) => {
                    inner.window(&self.label)?.take_ticket(&ticket)?;
                    return Err(e.into());
                }
            }
        };
        // 挂载点可能离线，等待各根期间不占宿主锁，返回后重新核验选择凭据。
        let opened = file
            .roots
            .iter()
            .map(|r| file.resolve(&r.id))
            .collect::<Vec<_>>();
        let mut inner = self.active(s)?;
        inner.window(&self.label)?.take_ticket(&ticket)?;
        let active = inner.store()?.current()?.active_id;
        let mut doc = Document {
            file,
            tabs: HashMap::new(),
        };
        for (index, entry) in opened.into_iter().enumerate() {
            let Some((mut browser, _)) = entry else {
                continue;
            };
            let Ok(key) = browser.root_key() else {
                continue;
            };
            let Ok(data) = browser.load_rules(inner.store()?, s) else {
                continue;
            };
            if !matches!(
                inner.store()?.project_scope(s)?.is_temporary(&browser),
                Ok(false)
            ) {
                continue;
            }
            let root = &doc.file.roots[index];
            let (id, layout) = (root.id.clone(), root.layout.clone());
            // 窗口已满时保留离线根，不能把部分加载报告成完整打开。
            inner
                .window(&self.label)?
                .attach_space_root(
                    &mut doc,
                    &id,
                    layout,
                    format!("{active}-{key}"),
                    browser,
                    data,
                )
                .ok();
        }
        let w = inner.window(&self.label)?;
        w.document = Some(doc);
        w.space_view().map(Some)
    }

    pub fn reconnect_space(
        &self,
        s: &str,
        ticket: Arc<()>,
        path: Option<&Path>,
        doc_id: &str,
        id: &str,
    ) -> Result<Option<SpaceView>> {
        let mut inner = self.active(s)?;
        let w = inner.window(&self.label)?;
        w.take_ticket(&ticket)?;
        let Some(path) = path else { return Ok(None) };
        let doc = w
            .document
            .as_ref()
            .filter(|d| d.file.id == doc_id)
            .ok_or(WorkspaceError::StaleRevision)?;
        let root = doc
            .file
            .roots
            .iter()
            .find(|r| r.id == id)
            .ok_or(WorkspaceError::StaleRevision)?;
        if w.tabs
            .iter()
            .any(|t| Some(&t.page.tab_id) == doc.tabs.get(id))
        {
            return Err(WorkspaceError::StaleRevision.into());
        }
        let layout = root.layout.clone();
        let file = doc.file.clone();
        let (mut browser, _) = Browser::open(path)?;
        let key = format!(
            "{}-{}",
            inner.store()?.current()?.active_id,
            browser.root_key()?
        );
        let data = browser.load_rules(inner.store()?, s)?;
        if inner.store()?.project_scope(s)?.is_temporary(&browser)? {
            return Err(ProjectError::DuplicateRoot.into());
        }
        let w = inner.window(&self.label)?;
        if w.tabs.len() >= 64 && !w.tabs.iter().any(|t| t.page.layout_key == key) {
            return Err(BrowseError::AccessDenied.into());
        }
        inner
            .store()?
            .reconnect_space_root(s, &file, id, &browser)?;
        let w = inner.window(&self.label)?;
        let mut doc = w.document.take().ok_or(WorkspaceError::StaleRevision)?;
        let result = w.attach_space_root(&mut doc, id, layout, key, browser, data);
        w.document = Some(doc);
        result?;
        w.space_view().map(Some)
    }
}

impl Inner {
    pub(super) fn effective_layout(
        &mut self,
        s: &str,
        label: &str,
        page: &Page,
    ) -> Result<LayoutView> {
        let mut view = self.store()?.layout_current(s, &page.layout_key)?;
        if let Some(snapshot) = self.window(label)?.overrides.get(&page.tab_id) {
            view.layout = snapshot.clone();
        }
        Ok(view)
    }
}
