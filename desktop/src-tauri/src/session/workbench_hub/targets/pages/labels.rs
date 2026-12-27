//! 标签、版本只按当前空间、根和真实目录记录聚合。同名替换或失联不继承旧标签。
use super::*;
use std::collections::HashMap;
use weave_app::{metadata::Scope, workspace::WorkspaceStore};

#[derive(Default)]
pub(super) struct Labels {
    pub(super) revision: String,
    pub(super) files: HashMap<String, Vec<(String, String)>>,
}

fn sources(
    store: &mut WorkspaceStore,
    s: &str,
    browser: &Browser,
    mode: Mode,
    collect: bool,
) -> Result<Labels> {
    let mut labels = Labels::default();
    if mode == Mode::Tag {
        for (scope, prefix) in [(Scope::Project, "project"), (Scope::Space, "space")] {
            if let Some(view) = store.existing_metadata(s, browser, scope)? {
                labels.revision.push_str(&view.revision);
                if !collect {
                    continue;
                }
                let tags: HashMap<_, _> = view.tags.into_iter().map(|t| (t.id, t.name)).collect();
                for a in view.assignments {
                    for id in a.tag_ids {
                        if let Some(name) = tags.get(&id) {
                            let key = weave_app::sha256_hex(format!("{prefix}/{id}").as_bytes());
                            labels
                                .files
                                .entry(a.record_id.clone())
                                .or_default()
                                .push((key, name.clone()));
                        }
                    }
                }
            }
        }
    } else if mode == Mode::Version {
        let groups = store.existing_version_groups(s, browser)?;
        labels.revision = weave_app::sha256_hex(
            &serde_json::to_vec(&groups).map_err(|_| WorkspaceError::StorageError)?,
        );
        if collect {
            for g in groups {
                let key = weave_app::sha256_hex(format!("native/{}", g.id).as_bytes());
                for id in g.members {
                    labels.files.insert(id, vec![(key.clone(), g.name.clone())]);
                }
            }
        }
    }
    Ok(labels)
}

impl Labels {
    pub(super) fn load(
        host: &Desktop,
        s: &str,
        q: &Query,
        state: &HubState,
        dir: &mut Directory,
        read: &FolderRead,
        permit: &Permit,
    ) -> Result<Self> {
        if !matches!(q.group_by, Mode::Tag | Mode::Version) {
            return Ok(Self::default());
        }
        let local = state
            .version_index
            .get(&q.project_id)
            .filter(|_| q.group_by == Mode::Version);
        let (mut labels, records) = {
            let mut inner = host.active(s)?;
            permit.check()?;
            let store = inner.store()?;
            let labels = sources(store, s, dir.browser(), q.group_by, true)?;
            if labels.files.is_empty() && local.is_none() {
                return Ok(labels);
            }
            (labels, dir.records(store, s)?)
        };
        let raw = std::mem::take(&mut labels.files);
        let Some(records) = records else {
            return Ok(labels);
        };
        let scope = HubTargetQuery {
            space_id: q.space_id.clone(),
            project_id: q.project_id.clone(),
            folder_id: q.folder_id.clone(),
            kind: TargetKind::File,
            expected_revision: q.expected_revision,
            selector: Selector::Entry { rel_path: vec![] },
        }
        .scope(&read.observed_key)?;
        let mut groups = HashMap::new();
        if let Some(index) = local {
            for g in &index.groups {
                for id in &g.members {
                    groups.insert(id, g);
                }
            }
        }
        let files = records.resolve(None)?;
        for row in files.direct_files_with(&q.rel_path, || {
            #[cfg(test)]
            tests::stage(tests::Stage::Label);
            permit.active()
        }) {
            let (name, id) = row?;
            if let Some(values) = raw.get(id) {
                labels.files.insert(name.to_owned(), values.clone());
            }
            if !groups.is_empty() {
                if let Some(g) = groups.get(&record_identity(&scope, id)) {
                    let key = weave_app::sha256_hex(format!("local/{}", g.id).as_bytes());
                    labels
                        .files
                        .entry(name.to_owned())
                        .or_default()
                        .push((key, g.name.clone()));
                }
            }
        }
        Ok(labels)
    }
}
impl Snapshot {
    pub(super) fn check_labels(&self, store: &mut WorkspaceStore, s: &str) -> Result<()> {
        if self.labels != sources(store, s, self.dir.browser(), self.mode, false)?.revision {
            return Err(stale());
        }
        Ok(())
    }
}
