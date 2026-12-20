//! 只有已登记的原生窗口可访问本窗口的目录。恢复标签时，名称只与
//! 已授权的目录列表做比较，不将前端传入的字符串作为路径打开。
use super::*;
use serde::Deserialize;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileTab {
    pub kind: String,
    pub name: String,
    pub location: Vec<String>,
    pub size: Option<u64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct InitialPage {
    pub page: Page,
    pub tab: Option<FileTab>,
}

impl Desktop {
    // 退出意图由原生宿主签发，只能由收到提示的窗口确认一次。
    pub fn prompt_quit(&self, label: &str) -> Result<Uuid> {
        let mut inner = self.lock()?;
        for window in inner.windows.values_mut() {
            window.quit_token = None;
        }
        let token = Uuid::new_v4();
        inner.window(label)?.quit_token = Some(token);
        Ok(token)
    }

    pub fn confirm_quit(&self, session: &str, token: Uuid) -> Result<()> {
        let mut inner = self.active(session)?;
        if inner.window(&self.label)?.quit_token != Some(token) {
            return Err(WorkspaceError::StaleRevision.into());
        }
        if inner.windows.values().any(|w| w.dirty) {
            return Err(WorkspaceError::DraftPending.into());
        }
        inner.window(&self.label)?.quit_token = None;
        for tab in inner.windows.values_mut().flat_map(|w| &mut w.tabs) {
            tab.scan_tasks.invalidate();
            tab.catalog.cancel();
            tab.catalog_revision = None;
        }
        Ok(())
    }

    pub fn window(&self, label: &str) -> Result<Self> {
        self.lock()?.window(label)?;
        Ok(Self {
            label: label.to_owned(),
            ..self.clone()
        })
    }
    pub fn destroy_window(&self, label: &str) {
        if let Ok(mut inner) = self.lock() {
            inner.windows.remove(label);
        }
    }
    pub fn initial(&self, session: &str) -> Result<Option<InitialPage>> {
        let (cursor, file) = {
            let mut inner = self.active(session)?;
            let window = inner.window(&self.label)?;
            let Some(initial) = &window.initial else {
                return Ok(None);
            };
            let Some(tab) = window
                .tabs
                .iter()
                .find(|t| t.page.tab_id == initial.page.tab_id)
            else {
                return Ok(None);
            };
            (tab.page.cursor.clone(), initial.tab.clone())
        };
        // 从窗口登记到 WebView 启动期间可能已有其他窗口写入。
        // 在同一临界区刷新规则、目录和文件信息，不能交付旧页或跳过修订检查。
        self.with_tab(session, &cursor, false, |inner, browser, _| {
            if inner.tab(&self.label, &cursor)?.stale {
                let data = browser.load_rules(inner.store()?, session)?;
                let tab = inner.tab(&self.label, &cursor)?;
                tab.set_page(data);
                tab.stale = false;
            }
            let page = inner.tab(&self.label, browser.cursor())?.page.clone();
            let tab = if let Some(file) = file {
                match locate(browser, &file.location) {
                    Ok((copy, first)) => find_file(&copy, &first, &file.location, &file.name)?,
                    Err(Error::Folder(BrowseError::StalePage)) => None,
                    Err(error) => return Err(error),
                }
            } else {
                None
            };
            Ok(Some(InitialPage { page, tab }))
        })
    }
    pub fn detach(&self, session: &str, cursor: &str, file: Option<FileTab>) -> Result<String> {
        self.with_tab(session, cursor, true, |inner, browser, origin| {
            origin.require_bound()?;
            if inner.windows.len() >= 24 {
                return Err(BrowseError::AccessDenied.into());
            }
            let (copy, data, tab) = match file {
                Some(file) => {
                    if file.kind != "file" {
                        return Err(BrowseError::StalePage.into());
                    }
                    let (new, data) = locate(browser, &file.location)?;
                    let resolved = find_file(&new, &data, &file.location, &file.name)?
                        .ok_or(BrowseError::StalePage)?;
                    (new, data, Some(resolved))
                }
                None => {
                    let (new, data) = browser.fork()?;
                    (new, data, None)
                }
            };
            let mut window = Window::default();
            let page = window.insert(origin.layout_key.clone(), copy, data)?;
            window.initial = Some(InitialPage { page, tab });
            let label = format!("view-{}", Uuid::new_v4());
            inner.windows.insert(label.clone(), window);
            Ok(label)
        })
    }
    pub fn restore(
        &self,
        session: &str,
        cursor: &str,
        location: &[String],
        name: Option<&str>,
    ) -> Result<Page> {
        self.with_tab(session, cursor, true, |inner, browser, _| {
            let (mut copy, mut data) = locate(browser, location)?;
            if let Some(name) = name {
                if !seek_file(&mut copy, &mut data, name)? {
                    return Err(BrowseError::StalePage.into());
                }
            }
            let tab = inner.tab(&self.label, cursor)?;
            *browser = copy;
            tab.set_page(data);
            Ok(tab.page.clone())
        })
    }
    pub fn resolve(
        &self,
        session: &str,
        cursor: &str,
        location: &[String],
        name: &str,
    ) -> Result<Option<FileTab>> {
        let handle = self.handle(session, cursor)?;
        let browser = handle.lock().map_err(|_| WorkspaceError::StorageError)?;
        self.active(session)?
            .tab(&self.label, cursor)?
            .verify(&browser)?;
        let (copy, page) = locate(&browser, location)?;
        let file = find_file(&copy, &page, location, name)?;
        if self.active(session)?.tab(&self.label, cursor)?.stale {
            return Err(WorkspaceError::StaleRevision.into());
        }
        Ok(file)
    }
    pub fn layout_current(&self, session: &str, cursor: &str) -> Result<LayoutView> {
        self.with_tab(session, cursor, false, |inner, _, page| {
            if page.identity.is_some() {
                return Ok(LayoutView {
                    revision: 0,
                    layout: None,
                });
            }
            inner.effective_layout(session, &self.label, page)
        })
    }
    pub fn layout_save(
        &self,
        session: &str,
        cursor: &str,
        expected: u64,
        layout: &Layout,
    ) -> Result<Revision> {
        self.with_tab(session, cursor, true, |inner, _, page| {
            page.require_bound()?;
            let result = inner
                .store()?
                .layout_save(session, &page.layout_key, expected, layout)?;
            inner.window(&self.label)?.overrides.remove(&page.tab_id);
            Ok(result)
        })
    }
}

fn check_component(value: &str) -> Result<()> {
    if value.is_empty()
        || value.len() > 1024
        || matches!(value, "." | "..")
        || value.contains(['/', '\0', '\u{fffd}'])
        || (cfg!(windows) && value.contains(['\\', ':']))
    {
        return Err(BrowseError::AccessDenied.into());
    }
    Ok(())
}

pub(super) fn locate(browser: &Browser, location: &[String]) -> Result<(Browser, FolderPage)> {
    if location.len() > 64 {
        return Err(BrowseError::AccessDenied.into());
    }
    let (mut copy, mut page) = browser.fork_root()?;
    let mut remaining = 100;
    for component in location {
        check_component(component)?;
        loop {
            if let Some(entry) = page
                .entries
                .iter()
                .find(|e| e.kind == "folder" && e.name == *component)
            {
                page = copy.navigate(&page.cursor, "enter", Some(&entry.id))?;
                break;
            }
            if !page.has_next || remaining == 0 {
                return Err(BrowseError::StalePage.into());
            }
            remaining -= 1;
            page = copy.navigate(&page.cursor, "next", None)?;
        }
    }
    Ok((copy, page))
}

fn find_file(
    browser: &Browser,
    first: &FolderPage,
    location: &[String],
    name: &str,
) -> Result<Option<FileTab>> {
    check_component(name)?;
    let found = file_tab(first, location, name);
    if found.is_some() || !first.has_next {
        return Ok(found);
    }
    let (mut scan, mut page) = browser.fork()?;
    if seek_file(&mut scan, &mut page, name)? {
        return Ok(file_tab(&page, location, name));
    }
    Ok(None)
}

fn file_tab(page: &FolderPage, location: &[String], name: &str) -> Option<FileTab> {
    page.entries
        .iter()
        .find(|entry| entry.kind == "file" && entry.name == name)
        .map(|entry| FileTab {
            kind: "file".into(),
            name: entry.name.clone(),
            size: entry.size,
            location: location.to_vec(),
        })
}

pub(super) fn seek_file(browser: &mut Browser, page: &mut FolderPage, name: &str) -> Result<bool> {
    check_component(name)?;
    for remaining in (0..=100).rev() {
        if page
            .entries
            .iter()
            .any(|entry| entry.kind == "file" && entry.name == name)
        {
            return Ok(true);
        }
        if !page.has_next || remaining == 0 {
            break;
        }
        *page = browser.navigate(&page.cursor, "next", None)?;
    }
    Ok(false)
}
