//! 目录授权属于标签。扫描在锁外执行，发布时再次核对会话、原标签和规则。
use super::*;
use weave_app::{
    browser::catalog::{CatalogError, CatalogView},
    metadata::{MetadataAccess, MetadataEdit, MetadataView, Scope},
};

impl From<CatalogError> for Error {
    fn from(value: CatalogError) -> Self {
        Self::Catalog(value)
    }
}

impl Inner {
    pub(super) fn catalog_parts(
        &mut self,
        label: &str,
        cursor: &str,
    ) -> Result<(&mut Tab, &mut WorkspaceStore)> {
        let store = self.store.as_mut().ok_or(WorkspaceError::StaleSession)?;
        let tab = self
            .windows
            .get_mut(label)
            .and_then(|w| w.tabs.iter_mut().find(|t| t.page.cursor == cursor))
            .ok_or(BrowseError::StalePage)?;
        Ok((tab, store))
    }
}

#[derive(Serialize, Debug)]
pub struct Reference {
    id: String,
    label: String,
}
#[derive(Serialize, Debug)]
pub struct Panel {
    pub data: Option<MetadataView>,
    projects: Vec<Reference>,
}

impl Desktop {
    pub fn catalog(
        &self,
        s: &str,
        cursor: &str,
        known: Option<&str>,
    ) -> Result<Option<CatalogView>> {
        self.observe_catalog_inner(s, cursor, known, None)
    }

    pub fn observe_catalog(
        &self,
        s: &str,
        cursor: &str,
        known: Option<&str>,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Result<Option<CatalogView>> {
        self.observe_catalog_inner(s, cursor, known, Some(Arc::new(on_change)))
    }

    fn observe_catalog_inner(
        &self,
        s: &str,
        cursor: &str,
        known: Option<&str>,
        on_change: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Option<CatalogView>> {
        let observer = on_change.is_some();
        self.scheduled_catalog(s, cursor, known, observer, on_change)
    }
    pub fn cancel_catalog(&self, s: &str, cursor: &str) -> Result<()> {
        let mut inner = self.active(s)?;
        let tab = inner.tab(&self.label, cursor)?;
        if tab.scan_tasks.detach_observer() {
            return Ok(());
        }
        tab.catalog.cancel();
        tab.catalog_revision = None;
        Ok(())
    }

    pub fn metadata(&self, s: &str, cursor: &str, scope: Scope) -> Result<Panel> {
        self.panel(s, cursor, scope, None)
    }
    pub fn apply_metadata(
        &self,
        s: &str,
        cursor: &str,
        revision: &str,
        edit: MetadataEdit,
    ) -> Result<Panel> {
        self.with_tab(s, cursor, true, |_, _, page| page.require_bound())?;
        let catalog = self
            .catalog(s, cursor, None)?
            .ok_or(WorkspaceError::StaleRevision)?;
        if catalog.revision != revision {
            return Err(WorkspaceError::StaleRevision.into());
        }
        self.panel(s, cursor, edit.scope, Some((edit, catalog)))
    }

    fn panel(
        &self,
        s: &str,
        cursor: &str,
        scope: Scope,
        write: Option<(MetadataEdit, CatalogView)>,
    ) -> Result<Panel> {
        self.with_roots(s, cursor, |inner, roots, index| {
            if write.is_some() {
                inner.tab(&self.label, cursor)?.page.require_bound()?;
            }
            let browser = roots[index].0;
            let owner = inner
                .store()?
                .project_scope(s)?
                .organization_current(cursor, roots)?;
            if owner.project_id.is_none() {
                if write.is_some() {
                    return Err(ProjectError::InvalidProject.into());
                }
                return Ok(Panel {
                    data: None,
                    projects: vec![],
                });
            }
            let conflicts =
                super::organization::duplicate_projects(inner, s, &self.label, cursor, &owner)?;
            let mut can_write = owner.can_save
                && !owner
                    .project_id
                    .as_ref()
                    .is_some_and(|id| conflicts.contains(id));
            let tab = inner.tab(&self.label, cursor)?;
            can_write &= tab.sharing.ensure_local(browser).is_ok();
            let mut projects = Vec::new();
            for choice in &owner.choices {
                if let Some(id) = &choice.project_id {
                    if !conflicts.contains(id)
                        && owner
                            .choices
                            .iter()
                            .filter(|c| c.project_id.as_ref() == Some(id))
                            .count()
                            == 1
                    {
                        projects.push(Reference {
                            id: id.clone(),
                            label: choice.label.clone(),
                        });
                    }
                }
            }
            let mut data = if let Some((edit, catalog)) = write {
                if !can_write {
                    return Err(ProjectError::ReadOnly.into());
                }
                if tab.catalog.dirty() || tab.catalog_revision.as_ref() != Some(&catalog.revision) {
                    return Err(WorkspaceError::StaleRevision.into());
                }
                inner.store()?.validate_catalog_revision(
                    s,
                    &browser.root_key()?,
                    &catalog.revision,
                )?;
                let files = catalog
                    .records
                    .iter()
                    .filter(|e| e.state == "present" && e.kind == "file")
                    .map(|e| e.id.clone())
                    .collect::<Vec<_>>();
                let records = catalog
                    .records
                    .into_iter()
                    .filter(|e| e.state == "present")
                    .map(|e| e.id)
                    .collect::<Vec<_>>();
                let targets = projects.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
                let saved = inner.store()?.metadata_apply(
                    s,
                    browser,
                    cursor,
                    edit,
                    MetadataAccess {
                        records: &records,
                        files: &files,
                        projects: &targets,
                    },
                )?;
                if scope == Scope::Project {
                    let change = inner
                        .tab(&self.label, cursor)?
                        .page
                        .change("metadata", false);
                    inner.invalidate(&change);
                } else {
                    inner.invalidate_search();
                }
                saved
            } else {
                inner.store()?.metadata_current(s, browser, cursor, scope)?
            };
            data.can_save &= can_write;
            Ok(Panel {
                data: Some(data),
                projects,
            })
        })
    }
}

// 只给当前可见的目录记录提供有限大小的栅格预览，不允许输入系统路径。
impl Desktop {
    pub fn thumbnail(
        &self,
        s: &str,
        cursor: &str,
        id: &str,
        revision: &str,
    ) -> Result<Option<String>> {
        let (reader, epoch) = self.with_tab(s, cursor, true, |inner, browser, _| {
            let (tab, store) = inner.catalog_parts(&self.label, cursor)?;
            if tab.catalog_revision.as_deref() != Some(revision) || tab.catalog.dirty() {
                return Err(WorkspaceError::StaleRevision.into());
            }
            Ok((browser.search_reader(store, s, revision)?, tab.rule_epoch))
        })?;
        let Some(preview) = raster_preview(&reader, id)? else {
            return Ok(None);
        };
        self.with_tab(s, cursor, true, |inner, browser, _| {
            let (tab, store) = inner.catalog_parts(&self.label, cursor)?;
            if tab.rule_epoch != epoch
                || tab.catalog_revision.as_deref() != Some(revision)
                || tab.catalog.dirty()
            {
                return Err(WorkspaceError::StaleRevision.into());
            }
            store.validate_catalog_revision(s, &browser.root_key()?, revision)?;
            Ok(Some(preview))
        })
    }
}

pub(super) fn raster_preview(
    reader: &weave_app::browser::search::SearchReader,
    id: &str,
) -> Result<Option<String>> {
    use base64::prelude::*;
    let Some(bytes) = reader.read_image(id, 512 * 1024)? else {
        return Ok(None);
    };
    Ok(raster_type(&bytes)
        .map(|mime| format!("data:image/{mime};base64,{}", BASE64_STANDARD.encode(bytes))))
}

fn raster_type(bytes: &[u8]) -> Option<&'static str> {
    fn fits(w: u32, h: u32) -> bool {
        w > 0 && h > 0 && w <= 4096 && h <= 4096 && w * h <= 4_194_304
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
        let w = u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?);
        let h = u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?);
        return fits(w, h).then_some("png");
    }
    // JPEG 只在第一个扫描段之前接受常规或渐进式帧。
    let mut rest = bytes.strip_prefix(&[0xff, 0xd8])?;
    while let [0xff, marker, a, b, tail @ ..] = rest {
        let len = usize::from(u16::from_be_bytes([*a, *b])).checked_sub(2)?;
        let segment = tail.get(..len)?;
        match marker {
            0xc0..=0xc2 => {
                let &[_, a, b, c, d, ..] = segment else {
                    return None;
                };
                let h = u16::from_be_bytes([a, b]);
                let w = u16::from_be_bytes([c, d]);
                return fits(w.into(), h.into()).then_some("jpeg");
            }
            0xda | 0xd9 => return None,
            _ => rest = tail.get(len..)?,
        }
    }
    None
}
