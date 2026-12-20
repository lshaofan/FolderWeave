use super::*;
use weave_app::{
    organization::OrganizationView,
    overview::{Overview, OverviewEdit},
    sharing::SharingState,
};

impl Desktop {
    fn overview_read(
        &self,
        inner: &mut Inner,
        s: &str,
        roots: &[(&Browser, &str, &str)],
        index: usize,
        edit: Option<OverviewEdit>,
    ) -> Result<(Overview, OrganizationView)> {
        let (browser, cursor, _) = roots[index];
        let sharing = inner
            .tab(&self.label, cursor)?
            .sharing
            .status(browser, cursor)?;
        if inner.tab(&self.label, cursor)?.page.identity.is_some() {
            let (mut view, owner) = inner.store()?.overview(s, cursor, roots, None)?;
            inner
                .tab(&self.label, cursor)?
                .temporary_view
                .apply(&mut view, edit)?;
            return Ok((view, owner));
        }
        let (mut view, owner) = inner.store()?.overview(s, cursor, roots, edit)?;
        if view.can_create {
            let conflicts =
                organization::duplicate_projects(inner, s, &self.label, cursor, &owner)?;
            view.can_create = matches!(sharing.state, SharingState::Local | SharingState::Editing)
                && view
                    .project_id
                    .as_ref()
                    .is_some_and(|id| !conflicts.contains(id));
        }
        Ok((view, owner))
    }

    pub fn overview_current(&self, s: &str, cursor: &str) -> Result<Overview> {
        self.with_roots(s, cursor, |inner, roots, index| {
            Ok(self.overview_read(inner, s, roots, index, None)?.0)
        })
    }

    pub fn overview_update(&self, s: &str, cursor: &str, edit: OverviewEdit) -> Result<Overview> {
        self.with_roots(s, cursor, |inner, roots, index| {
            Ok(self.overview_read(inner, s, roots, index, Some(edit))?.0)
        })
    }
    pub fn overview_create(
        &self,
        s: &str,
        cursor: &str,
        revision: &str,
        name: &str,
        generation: Option<&str>,
    ) -> Result<Overview> {
        self.with_roots(s, cursor, |inner, roots, index| {
            let (view, owner) = self.overview_read(inner, s, roots, index, None)?;
            if !view.can_create || (generation.is_some() && owner.storage == StorageHint::Private) {
                return Err(ProjectError::ReadOnly.into());
            }
            if view.revision != revision {
                return Err(WorkspaceError::StaleRevision.into());
            }
            let scope = inner.store()?.project_scope(s)?;
            let tab = inner.tab(&self.label, cursor)?;
            tab.sharing
                .with_write(roots[index].0, cursor, generation, || {
                    scope.create_canvas(cursor, roots, &owner.owner_revision, name)
                })?;
            let change = tab.page.change("project", false);
            inner.invalidate(&change);
            Ok(self.overview_read(inner, s, roots, index, None)?.0)
        })
    }
}
