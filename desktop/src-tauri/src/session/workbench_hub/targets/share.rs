//! 画布端只能请求检查哪些名称；本机逐一重验标题、父级、登记身份及版本状态。
use super::*;
use std::collections::HashSet;
use weave_app::browser::directory::Directory;
use weave_app::templates::Visibility;

pub(in super::super) struct Label {
    pub title: String,
    pub directory: bool,
    pub proof: String,
    pub stable: HashSet<String>,
}
pub(in super::super) struct Request<'a> {
    pub host: &'a Desktop,
    pub session: &'a str,
    pub state: &'a HubState,
    pub project: &'a HubProject,
    pub excluded: &'a HashSet<&'a str>,
    pub forbidden: &'a HashSet<String>,
    pub paths: BTreeMap<String, PathBuf>,
}

impl HubState {
    pub(in super::super) fn share_position_masked(
        &self,
        project: &str,
        folder: &str,
        path: &[String],
        masked: &BTreeSet<String>,
    ) -> bool {
        if masked.is_empty() {
            return false;
        }
        let Some(binding) = self.canvas_binding(project, folder) else {
            return true;
        };
        let path = path.join("/");
        self.project_grant_keys(project).any(|(id, key, _)| {
            *key == binding.root_key && masked.contains(&format!("{id}::{path}"))
        })
    }
}

impl Request<'_> {
    fn blocked(&self, key: &str) -> bool {
        self.excluded.contains(key)
            || self
                .project
                .canvas_meta
                .node_styles
                .get(key)
                .is_some_and(|v| {
                    v.hidden
                        || matches!(
                            v.visibility,
                            Some(Visibility::Internal | Visibility::Private)
                        )
                        || v.version_status
                            .as_deref()
                            .is_some_and(|v| !matches!(v, "" | "final"))
                })
    }
    pub(in super::super) fn labels(
        &self,
        inner: &mut Inner,
        folder: &str,
        requested: &BTreeSet<Vec<String>>,
    ) -> Result<BTreeMap<Vec<String>, Label>> {
        let denied = || Error::Query { code: "UNBOUND" };
        let p = self.project;
        let st = self.state;
        let root = st.canvas_binding(&p.id, folder).ok_or_else(denied)?;
        let mut other = HashSet::new();
        let mut alias = BTreeSet::new();
        for (id, key, _) in st.project_grant_keys(&p.id) {
            if *key == root.root_key {
                alias.insert(id);
            } else {
                other.insert(key.as_str());
            }
        }
        let mut scopes = vec![];
        for id in alias {
            let mut q = HubTargetQuery {
                space_id: st.space_id.clone(),
                project_id: p.id.clone(),
                expected_revision: st.revision,
                folder_id: id.clone(),
                kind: TargetKind::Folder,
                selector: Selector::Entry { rel_path: vec![] },
            };
            let dir = q.scope(&root.root_key)?;
            let stable = record_identity(&dir, "root");
            if self.blocked(&format!("{id}::"))
                || self.blocked(&format!("target:{stable}"))
                || self.forbidden.contains(&stable)
            {
                return Err(denied());
            }
            q.kind = TargetKind::File;
            scopes.push((id, dir, q.scope(&root.root_key)?));
        }
        let path = st.checked_folder_path(&self.paths, &p.id, folder, true)?;
        let name = path
            .file_name()
            .and_then(|v| v.to_str())
            .ok_or_else(denied)?;
        let mut dir = Directory::open(&path, &root.root_key, &self.host.root)?;
        let mut drafts = HashSet::new();
        if let Some(index) = st.version_index.get(&p.id) {
            for g in &index.groups {
                drafts.extend(
                    g.members
                        .iter()
                        .filter(|id| Some(*id) != g.final_id.as_ref())
                        .cloned(),
                );
            }
        }
        let store = inner.store()?;
        let native = store.existing_version_groups(self.session, dir.browser())?;
        let native_drafts: HashSet<_> = native
            .iter()
            .flat_map(|g| {
                g.members
                    .iter()
                    .filter(|id| Some(*id) != g.final_id.as_ref())
            })
            .collect();
        let ids = |is_dir: bool, records: &[String]| {
            let mut stable = HashSet::new();
            for (_, directory, file) in &scopes {
                let scope = if is_dir { directory } else { file };
                for record in records {
                    stable.insert(record_identity(scope, record));
                    stable.insert(reviewed_identity(scope, record));
                }
            }
            stable
        };
        let meta = &p.canvas_meta;
        let labels = dir.share_labels(
            store,
            self.session,
            requested,
            &other,
            |path, is_dir, records| {
                let Some((last, parents)) = path.split_last() else {
                    return false;
                };
                if last.starts_with('.')
                    || should_hide_entry(last, is_dir, &st.prefs.file_display)
                    || records.iter().any(|r| native_drafts.contains(r))
                {
                    return false;
                }
                if scopes.iter().any(|(id, _, _)| {
                    !pages::canvas_visible(id, meta, parents, last, is_dir)
                        || self.blocked(&format!("{id}::{}", path.join("/")))
                }) {
                    return false;
                }
                ids(is_dir, records).iter().all(|id| {
                    !drafts.contains(id)
                        && !self.forbidden.contains(id)
                        && !self.blocked(&format!("target:{id}"))
                })
            },
        )?;
        let mut out = BTreeMap::new();
        out.insert(
            vec![],
            Label {
                title: name.into(),
                directory: true,
                proof: root.root_key.clone(),
                stable: ids(true, &["root".into()]),
            },
        );
        for (path, entry) in labels {
            let title = path.last().ok_or_else(denied)?.clone();
            out.insert(
                path,
                Label {
                    title,
                    directory: entry.folder,
                    proof: entry.proof,
                    stable: ids(entry.folder, &entry.records),
                },
            );
        }
        Ok(out)
    }
}

// 工作台交换包的旧 lib: 引用不带项目编号。只用实际祖先目录确定交集，
// 重叠时按同一批次复核名称、隐藏祖先和稳定编号，已撤销编号只能否决。
pub(in super::super) fn approved_library_sources(
    host: &Desktop,
    session: &str,
    inner: &mut Inner,
    st: &HubState,
    paths: &BTreeMap<String, PathBuf>,
) -> BTreeMap<String, weave_app::browser::directory::ReferenceOrigin> {
    use weave_app::browser::directory::ReferenceOrigin;
    let mut approved: BTreeMap<_, _> = st
        .library_items
        .iter()
        .filter_map(|item| {
            let path = paths.get(&format!("lib:{}", item.id))?;
            Some((item.id.clone(), ReferenceOrigin::probe(path).ok()?))
        })
        .collect();
    for p in st
        .projects
        .iter()
        .filter(|p| p.canvas_meta.restricts_sources())
    {
        let mut project = p.clone();
        project.canvas_meta.prepare_share_visibility();
        // 旧主题只有 target:稳定号，反推目录会漏掉作用域。对确实位于本项目
        // 某个物理根下的旧引用逐根核验，未相交的同名文件不参与判断。
        let keys: HashSet<_> = st
            .project_grant_keys(&p.id)
            .map(|(_, key, _)| key)
            .collect();
        let request = Request {
            host,
            session,
            state: st,
            project: &project,
            excluded: &HashSet::new(),
            forbidden: &HashSet::new(),
            paths: paths.clone(),
        };
        for key in keys {
            let wanted = approved
                .values()
                .filter_map(|origin| origin.relative(key).map(<[_]>::to_vec))
                .collect::<BTreeSet<_>>();
            if wanted.is_empty() {
                continue;
            }
            let labels = st
                .project_grant_keys(&p.id)
                .filter(|(_, k, revoked)| !revoked && *k == key)
                .find_map(|(folder, _, _)| request.labels(inner, folder, &wanted).ok());
            approved.retain(|_, origin| {
                origin.relative(key).is_none_or(|path| {
                    labels
                        .as_ref()
                        .and_then(|v| v.get(path))
                        .is_some_and(|label| !label.directory)
                })
            });
        }
    }
    approved
}
