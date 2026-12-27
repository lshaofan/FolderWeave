use super::*;
use crate::session::search::Ready;
use std::{collections::HashSet, sync::Weak};
use weave_app::{
    first_save::versions::Group,
    metadata::{MetadataView, Scope},
    search::{Attributes, Index, SearchView},
};

pub(super) struct Root {
    #[cfg(test)]
    pub(super) cache_key: Uuid,
    index: Index,
    sources: canvas::Sources,
    witnesses: HashMap<String, String>,
    entries: usize,
    git_partial: bool,
    q: HubTargetQuery,
    root: (PathBuf, String),
    browser: Browser,
    catalog: Catalog,
    files: GraphFiles,
    ids: HashSet<String>,
    metadata: Vec<String>,
    native: Vec<Group>,
    body: Option<Weak<Ready>>,
    revision: String,
}

fn metadata(inner: &mut Inner, s: &str, b: &Browser) -> Result<Vec<MetadataView>> {
    let mut out = Vec::new();
    for scope in [Scope::Project, Scope::Space] {
        if let Some(v) = inner.store()?.existing_metadata(s, b, scope)? {
            out.push(v);
        }
    }
    Ok(out)
}
impl Root {
    pub(super) fn name_for(&self, t: &TodoTarget, reference: bool) -> Option<&str> {
        if t.space_id != self.q.space_id
            || t.project_id != self.q.project_id
            || t.folder_id != self.q.folder_id
        {
            return None;
        }
        self.sources.verified_name(t, &self.ids, reference)
    }

    pub(super) fn validate(&self, host: &Desktop, s: &str, inner: &mut Inner) -> Result<()> {
        if host.target_root(inner, &self.q)? != self.root
            || self.catalog.dirty()
            || Browser::probe_root(&self.root.0)? != self.root.1
            || !self.files.current(&self.browser, inner.store()?, s)
            || self.files.verified_record_ids(&self.ids) != self.ids
            || metadata(inner, s, &self.browser)?
                .iter()
                .map(|v| &v.revision)
                .ne(self.metadata.iter())
            || versions::native_groups(inner, s, &self.browser, &self.q.scope(&self.root.1)?)?
                != self.native
        {
            return Err(stale());
        }
        match (
            &self.body,
            inner
                .window(&host.label)?
                .unified_index(&self.browser, &self.revision),
        ) {
            (None, None) => {}
            (Some(source), Some(ready)) if Weak::ptr_eq(&Arc::downgrade(&ready), source) => {
                ready.index.check_returned_text(&self.browser, &self.ids)?;
            }
            _ => return Err(stale()),
        }
        Ok(())
    }
}
impl Search<'_> {
    pub(super) fn files(
        &mut self,
        task: &tasks::PreviewTask,
        signal: tasks::Signal,
        mut warm: Vec<Root>,
    ) -> Result<Vec<Root>> {
        let mut roots = Vec::new();
        let list = [Kind::File, Kind::Folder, Kind::Version]
            .into_iter()
            .any(|kind| self.wants(kind));
        let canvas = [Kind::Card, Kind::Topic, Kind::Link]
            .into_iter()
            .any(|kind| self.wants(kind));
        if !list && !canvas {
            return Ok(roots);
        }
        let mut groups = HashSet::new();
        let mut remaining = 100_000usize;
        let private = self.host.root.canonicalize().map_err(BrowseError::from)?;
        for p in std::mem::take(&mut self.state.projects) {
            check(&self.token)?;
            let start = roots.len();
            let mut requested = self.requested(&p);
            for f in &p.folders {
                let interest = requested.remove(&f.id);
                if !list && interest.is_none() {
                    continue;
                }
                if roots.len() >= 32 || remaining == 0 {
                    self.view.partial = true;
                    break;
                }
                check(&self.token)?;
                if p.canvas_meta
                    .node_styles
                    .get(&format!("{}::", f.id))
                    .is_some_and(|m| m.hidden)
                {
                    continue;
                }
                let captured = {
                    let mut inner = self.host.active(self.session)?;
                    check(&self.token)?;
                    read_grant::FolderRead::capture(
                        self.host,
                        &mut inner,
                        &self.host.label,
                        self.session,
                        &p.id,
                        &f.id,
                    )
                };
                let Ok(read) = captured else {
                    self.view.partial = true;
                    continue;
                };
                check(&self.token)?;
                if !self.state.root_bindings.contains_key(&f.id)
                    || !read
                        .root
                        .canonicalize()
                        .is_ok_and(|r| !r.starts_with(&private) && !private.starts_with(r))
                {
                    self.view.partial = true;
                    continue;
                }
                let cached = warm
                    .iter()
                    .position(|r| r.q.folder_id == f.id && r.q.project_id == p.id)
                    .map(|i| warm.swap_remove(i));
                let current = cached.filter(|r| {
                    self.host.active(self.session).is_ok_and(|mut inner| {
                        !self.token.load(Ordering::Acquire)
                            && r.validate(self.host, self.session, &mut inner).is_ok()
                    })
                });
                let mut root = if let Some(r) = current {
                    r
                } else {
                    match self.root(
                        &p,
                        &read,
                        task,
                        signal.clone(),
                        interest.unwrap_or_default(),
                    ) {
                        Ok(r) => r,
                        Err(Error::Catalog(CatalogError::Cancelled)) => {
                            return Err(CatalogError::Cancelled.into())
                        }
                        Err(_) => {
                            check(&self.token)?;
                            self.view.partial = true;
                            continue;
                        }
                    }
                };
                if root.entries > remaining {
                    self.view.partial = true;
                    continue;
                }
                if let Err(err) = self.query_root(&p, &mut root, &mut groups) {
                    // 本根的版本可能已部分命中，无法保留对应的复核依据时整次拒绝。
                    if matches!(
                        err,
                        Error::Catalog(CatalogError::Cancelled | CatalogError::CatalogLimit)
                    ) {
                        return Err(err);
                    }
                    self.view.partial = true;
                    continue;
                }
                remaining -= root.entries;
                roots.push(root);
            }
            if canvas {
                self.canvas(&p, &roots[start..])?;
            }
        }
        Ok(roots)
    }

    fn root(
        &self,
        p: &HubProject,
        read: &read_grant::FolderRead,
        task: &tasks::PreviewTask,
        signal: tasks::Signal,
        interest: canvas::Requested,
    ) -> Result<Root> {
        let host = self.host;
        let s = self.session;
        let mut q = HubTargetQuery {
            space_id: self.view.space_id.clone(),
            expected_revision: self.view.revision,
            project_id: p.id.clone(),
            folder_id: read.folder.clone(),
            kind: TargetKind::Folder,
            selector: Selector::Entry { rel_path: vec![] },
        };
        let root = (read.root.clone(), read.observed_key.clone());

        let folder_scope = q.scope(&root.1)?;
        q.kind = TargetKind::File;
        let file_scope = q.scope(&root.1)?;
        check(&self.token)?;
        let browser = Browser::scan_verified(&root.0, &root.1)?;
        let mut catalog = Catalog::default();
        let mut scan = {
            let mut inner = host.active(s)?;
            check(&self.token)?;
            if host.target_root(&mut inner, &q)? != root {
                return Err(stale());
            }
            catalog.begin(&browser, inner.store()?, s)?
        };
        scan.on_change(move || signal());
        #[cfg(test)]
        super::super::super::tests::reads::after_io();
        let (mut scanned, blocked_git) = scan.run_for_search(|progress| {
            !self.token.load(Ordering::Acquire) && task.checkpoint(progress.scanned).is_ok()
        })?;
        check(&self.token)?;
        if blocked_git.contains(&Vec::new()) {
            return Err(BrowseError::AccessDenied.into());
        }
        let git_partial = !blocked_git.is_empty();
        let aliases = scanned.take_source_aliases();
        let (mut view, graph, browser, attrs, native, body, budget) = {
            let mut inner = host.active(s)?;
            check(&self.token)?;
            if host.target_root(&mut inner, &q)? != root {
                return Err(stale());
            }
            let view = catalog.commit(scanned, &browser, inner.store()?, s)?;
            let graph = browser.graph_catalog(inner.store()?, s, &view.revision)?;
            let browser = browser.search_context(inner.store()?, s)?.0;
            let attrs = metadata(&mut inner, s, &browser)?;
            let native = versions::native_groups(&mut inner, s, &browser, &file_scope)?;
            let body = inner
                .window(&host.label)?
                .unified_index(&browser, &view.revision);
            let budget = inner.window(&host.label)?.search.budget.clone();
            (view, graph, browser, attrs, native, body, budget)
        };
        let entries = view.records.len();
        let revision = view.revision.clone();
        let metadata = attrs.iter().map(|v| v.revision.clone()).collect();
        let groups: Vec<_> = native
            .iter()
            .chain(
                self.state
                    .version_index
                    .get(&p.id)
                    .into_iter()
                    .flat_map(|i| &i.groups),
            )
            .filter(|_| self.wants(Kind::Version))
            .collect();
        let by_member: HashMap<_, _> = groups
            .iter()
            .flat_map(|g| g.members.iter().map(move |id| (id.as_str(), g.id.as_str())))
            .collect();
        let mut witnesses = HashMap::new();
        let mut sources = canvas::Sources::default();
        let mut notes = HashMap::new();
        let mut file_notes = HashMap::new();
        let mut folder_notes = HashMap::new();
        for (key, style) in &p.canvas_meta.node_styles {
            let Some(endpoint) = &style.target else {
                continue;
            };
            let t = &endpoint.target;
            if t.space_id != q.space_id
                || t.project_id != p.id
                || t.folder_id != read.folder
                || key.strip_prefix("target:") != Some(t.stable_id.as_str())
            {
                continue;
            }
            let map = match t.kind {
                TargetKind::File => &mut file_notes,
                TargetKind::Folder => &mut folder_notes,
            };
            map.insert(t.stable_id.as_str(), &style.note);
        }
        view.records.retain(|e| {
            if self.token.load(Ordering::Acquire)
                || !matches!(e.state.as_str(), "present" | "review")
                || (git_partial && (1..=e.path.len()).any(|n| blocked_git.contains(&e.path[..n])))
                || !e.path.iter().enumerate().all(|(i, n)| {
                    pages::visible(
                        read,
                        &p.canvas_meta,
                        false,
                        &e.path[..i],
                        n,
                        i + 1 < e.path.len() || e.kind == "folder",
                    )
                })
            {
                return false;
            }
            sources.observe(
                &interest,
                e,
                if e.kind == "file" {
                    &file_scope
                } else {
                    &folder_scope
                },
                &aliases,
            );
            if e.state != "present" {
                return false;
            }
            // 路径只决定当前可见性。备注仅按同一根的当前身份及已核实别名归属。
            let (styles, scope) = if e.kind == "file" {
                (&file_notes, &file_scope)
            } else {
                (&folder_notes, &folder_scope)
            };
            if !styles.is_empty() {
                if let Some(&note) = std::iter::once(&e.id)
                    .chain(aliases.get(&e.id).into_iter().flatten())
                    .find_map(|id| styles.get(record_identity(scope, id).as_str()))
                    .filter(|n| !n.is_empty())
                {
                    notes.insert(e.id.clone(), note.clone());
                }
            }
            if e.kind == "file" && !by_member.is_empty() {
                if let Some(group) = by_member.get(record_identity(&file_scope, &e.id).as_str()) {
                    witnesses
                        .entry((*group).to_owned())
                        .or_insert_with(|| e.id.clone());
                }
            }
            self.wants(if e.kind == "file" {
                Kind::File
            } else {
                Kind::Folder
            })
        });
        check(&self.token)?;
        let root_entry = Entry {
            id: "root".into(),
            path: vec![read.name.clone()],
            size: None,
            modified_ms: None,
            state: "present".into(),
            kind: "folder".into(),
        };
        sources.observe(&interest, &root_entry, &folder_scope, &aliases);
        if self.wants(Kind::Folder) {
            let note = folder_notes
                .get(record_identity(&folder_scope, "root").as_str())
                .copied()
                .or_else(|| {
                    p.canvas_meta
                        .node_styles
                        .get(&format!("{}::", read.folder))
                        .filter(|s| s.target.is_none())
                        .map(|s| &s.note)
                });
            if let Some(note) = note.filter(|s| !s.is_empty()) {
                notes.insert("root".into(), note.clone());
            }
            view.records.push(root_entry);
        }
        let files = if sources.uses_review() {
            let ids = view
                .records
                .iter()
                .map(|e| &e.id)
                .chain(sources.ids())
                .cloned()
                .chain(witnesses.values().cloned())
                .collect();
            graph.resolve_reference_candidates(&ids)?
        } else {
            graph.resolve(None)?
        };
        let mut index = budget.build(
            read.folder.clone(),
            read.name.clone(),
            view,
            Attributes {
                metadata: attrs,
                project: vec![
                    ("project", p.name.clone()),
                    ("project", p.code.clone()),
                    ("status", p.stage_id.clone()),
                ],
            },
            None,
            &self.token,
        )?;
        index.add_record_notes(notes, &self.token)?;
        if let Some(ready) = &body {
            index.reuse_indexed_body(&ready.index, &self.token)?;
        }
        Ok(Root {
            q,
            root,
            browser,
            catalog,
            files,
            sources,
            ids: HashSet::new(),
            metadata,
            native,
            body: body.as_ref().map(Arc::downgrade),
            revision,
            index,
            witnesses,
            entries,
            git_partial,
            #[cfg(test)]
            cache_key: Uuid::new_v4(),
        })
    }
    fn query_root(
        &mut self,
        p: &HubProject,
        root: &mut Root,
        shown: &mut HashSet<String>,
    ) -> Result<()> {
        check(&self.token)?;
        self.view.partial |= root.git_partial;
        if let Some(body) = root.body.as_ref() {
            let ready = body.upgrade().ok_or_else(stale)?;
            if ready.index.proof(&root.browser, &self.token)? != ready.proof {
                return Err(stale());
            }
        }
        let mut found = SearchView {
            bytes: self.charged,
            ..Default::default()
        };
        self.view.partial |=
            root.index
                .append_verified(&mut found, &self.expression, &self.token, &root.files)?;
        self.charged = found.bytes;
        let wanted: HashSet<_> = root
            .witnesses
            .values()
            .chain(root.sources.ids())
            .cloned()
            .collect();
        let mut ids = if wanted.is_empty() {
            HashSet::new()
        } else {
            root.files.verified_record_ids_with(&wanted, || {
                #[cfg(test)]
                scan_checks::before_record();
                !self.token.load(Ordering::Acquire)
            })?
        };
        // 目录观察覆盖统计，发布和回跳额外复核实际返回项与版本、画布证据。
        ids.extend(
            found
                .hits
                .iter()
                .filter(|h| h.record_id != "root")
                .map(|h| h.record_id.clone()),
        );
        let file_scope = root.q.scope(&root.root.1)?;
        let mut q = root.q.clone();
        q.kind = TargetKind::Folder;
        let folder_scope = q.scope(&root.root.1)?;
        let selected = root
            .native
            .iter()
            .chain(
                self.state
                    .version_index
                    .get(&p.id)
                    .into_iter()
                    .flat_map(|i| &i.groups),
            )
            .filter(|g| {
                !shown.contains(&g.id)
                    && root.witnesses.get(&g.id).is_some_and(|id| ids.contains(id))
            })
            .cloned()
            .collect::<Vec<_>>();
        for group in selected {
            shown.insert(group.id.clone());
            self.matcher()
                .add(Kind::Version, &group.id, &group.name, Some(p), 0, vec![])?;
        }
        self.view.total += found.total - found.hits.len();
        for hit in found.hits {
            let (kind, scope) = if hit.kind == "file" {
                (Kind::File, &file_scope)
            } else {
                (Kind::Folder, &folder_scope)
            };
            self.view.push(Hit {
                hit_id: Uuid::new_v4().to_string(),
                kind,
                id: record_identity(scope, &hit.record_id),
                title: hit.path.last().cloned().unwrap_or_default(),
                project_id: Some(p.id.clone()),
                folder_id: Some(root.q.folder_id.clone()),
                rel_path: Some(if hit.record_id == "root" {
                    vec![]
                } else {
                    hit.path
                }),
                catalog_revision: Some(root.revision.clone()),
                source: hit.source,
                excerpt: hit.excerpt,
                ranges: hit.ranges,
                rank: hit.rank,
            });
        }
        self.view.truncated = self.view.total > self.view.hits.len();
        root.ids = ids;
        Ok(())
    }
}
