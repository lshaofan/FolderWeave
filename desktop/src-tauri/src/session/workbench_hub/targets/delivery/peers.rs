//! 其他根里的 C03 变更不递增工作台版本。只打开组员授权根的版本元数据，
//! 不为此次交付枚举或读取其他目录中的原件。
use super::*;

struct Peer {
    query: HubTargetQuery,
    scope: String,
    browser: Browser,
    groups: Vec<Group>,
}
#[derive(Default)]
pub(super) struct Peers(BTreeMap<String, Peer>);
impl Peers {
    pub(super) fn conflict(
        &mut self,
        host: &Desktop,
        s: &str,
        state: &HubState,
        t: &TodoTarget,
        group: &Group,
    ) -> Result<bool> {
        if group.id.starts_with("project:") {
            return Ok(false);
        }
        let index = state.version_index.get(&t.project_id).ok_or_else(stale)?;
        let related: BTreeSet<_> = group
            .members
            .iter()
            .filter_map(|id| index.targets.get(id))
            .map(|target| &target.folder_id)
            .filter(|id| **id != t.folder_id && state.canvas_binding(&t.project_id, id).is_some())
            .collect();
        for folder in related {
            if !self.0.contains_key(folder) {
                if self.0.len() >= 32 {
                    return Err(fault("DELIVERY_LIMIT"));
                }
                let query = HubTargetQuery {
                    space_id: t.space_id.clone(),
                    project_id: t.project_id.clone(),
                    folder_id: folder.clone(),
                    kind: TargetKind::File,
                    expected_revision: state.revision,
                    selector: Selector::Record {
                        stable_id: t.stable_id.clone(),
                    },
                };
                let mut inner = host.active(s)?;
                let (path, key) = host.target_root(&mut inner, &query)?;
                let browser = Browser::scan_verified(&path, &key)?;
                let scope = query.scope(&key)?;
                let groups =
                    super::super::versions::native_groups(&mut inner, s, &browser, &scope)?;
                self.0.insert(
                    folder.clone(),
                    Peer {
                        query,
                        scope,
                        browser,
                        groups,
                    },
                );
            }
            if self.0[folder]
                .groups
                .iter()
                .flat_map(|g| &g.members)
                .any(|m| group.members.contains(m))
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
    pub(super) fn validate(&self, host: &Desktop, s: &str, inner: &mut Inner) -> Result<()> {
        for peer in self.0.values() {
            let (_, key) = host.target_root(inner, &peer.query)?;
            if peer.browser.root_key()? != key
                || super::super::versions::native_groups(inner, s, &peer.browser, &peer.scope)?
                    != peer.groups
            {
                return Err(stale());
            }
        }
        Ok(())
    }
    pub(super) fn proof(&self) -> Result<String> {
        digest(
            self.0
                .iter()
                .map(|(f, g)| (f, &g.groups))
                .collect::<Vec<_>>(),
        )
    }
}
