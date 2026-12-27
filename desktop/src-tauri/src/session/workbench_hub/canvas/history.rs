//! 只在原窗口留存连续 30 步的快照摘要。旧路径只用于核对已有关系，不能用于解析原件。
use super::*;
use std::collections::VecDeque;

#[derive(Clone, Default)]
pub(in super::super::super) struct CanvasHistory {
    scope: String,
    revision: u64,
    undo: VecDeque<Option<String>>,
    redo: Vec<Option<String>>,
}

fn digest(value: impl Serialize) -> Result<String> {
    let mut value = serde_json::to_value(value).map_err(|_| WorkspaceError::StorageError)?;
    value.sort_all_objects();
    Ok(weave_app::sha256_hex(
        &serde_json::to_vec(&value).map_err(|_| WorkspaceError::StorageError)?,
    ))
}

#[derive(Default)]
struct RootUse {
    changed: bool,
    stable: bool,
}

// 同一根上的任一对象有变化，就复核该根。旧路径关系仍沿用旧授权校验，不能冒充稳定目标。
fn root_uses<'a>(
    meta: &'a HubProjectCanvasMeta,
    other: &HubProjectCanvasMeta,
) -> BTreeMap<&'a str, RootUse> {
    let mut roots = BTreeMap::<_, RootUse>::new();
    let mut include = |folder: &'a str, changed: bool, stable: bool| {
        let usage = roots.entry(folder).or_default();
        usage.changed |= changed;
        usage.stable |= stable;
    };
    for order in &meta.orders {
        include(
            &order.root.target.folder_id,
            !other.orders.contains(order),
            true,
        );
    }
    for (key, style) in &meta.node_styles {
        if let Some(e) = &style.target {
            include(
                &e.target.folder_id,
                other.node_styles.get(key) != Some(style),
                true,
            );
        }
    }
    let cards: BTreeMap<_, _> = other.free_cards.iter().map(|c| (&c.id, c)).collect();
    for card in &meta.free_cards {
        if let Some(e) = &card.reference {
            include(
                &e.target.folder_id,
                cards.get(&card.id).copied() != Some(card),
                true,
            );
        }
    }
    let links: BTreeMap<_, _> = other.links.iter().map(|l| (&l.id, l)).collect();
    for link in &meta.links {
        let changed = links.get(&link.id).copied() != Some(link);
        for (key, endpoint) in [
            (&link.from_key, &link.from_target),
            (&link.to_key, &link.to_target),
        ] {
            if let Some(e) = endpoint {
                include(&e.target.folder_id, changed, true);
            } else if let Some((folder, _)) = key.split_once("::") {
                include(folder, changed, false);
            }
        }
    }
    roots
}

fn snapshot(
    host: &Desktop,
    state: &HubState,
    id: &str,
    meta: &HubProjectCanvasMeta,
    other: &HubProjectCanvasMeta,
) -> Result<Option<String>> {
    let mut roots = BTreeMap::new();
    let uses = root_uses(meta, other);
    let paths = if uses.values().any(|usage| usage.changed) {
        host.load_private_paths(&state.space_id)?
    } else {
        BTreeMap::new()
    };
    for (folder, usage) in uses {
        let saved = state.canvas_binding(id, folder);
        if !usage.changed {
            // 完整未变的对象只把已有私有绑定纳入摘要。缺失绑定不能匹配后续在线核验的身份。
            roots.insert(folder, saved.cloned());
            continue;
        }
        let checked = state
            .checked_folder_path(&paths, id, folder, usage.stable)
            .and_then(|path| targets::RootBinding::selected(id, &path));
        // 失权对象允许移除，但不为其颁发可重新引入的历史凭据。
        let Ok(binding) = checked else {
            return Ok(None);
        };
        if saved.is_some_and(|prior| prior != &binding) {
            return Ok(None);
        }
        roots.insert(folder, Some(binding));
    }
    Ok(Some(digest((meta, roots))?))
}

impl CanvasHistory {
    pub(in super::super) fn advance(
        &mut self,
        host: &Desktop,
        session: &str,
        state: &HubState,
        id: &str,
        next: &mut HubProjectCanvasMeta,
    ) -> Result<()> {
        let project = unique_target(state.projects.iter().filter(|p| p.id == id))?;
        let prior = &project.canvas_meta;
        let scope = digest((session, &state.space_id, id))?;
        if self.scope != scope || self.revision != state.revision {
            *self = Self {
                scope,
                ..Self::default()
            };
        }
        let edits = next.style_edits(state, project)?;
        let reintroduces = next.needs_order_history(prior)
            || edits.iter().any(|e| e.catalog_revision.is_none())
            || next.links.iter().any(|link| {
                let old = prior.links.iter().find(|prev| prev.id == link.id);
                (link.from_key.contains("::") && old.is_none_or(|o| o.from_key != link.from_key))
                    || (link.to_key.contains("::") && old.is_none_or(|o| o.to_key != link.to_key))
            })
            || next.free_cards.iter().any(|card| {
                if card.kind == "excerpt" && state.excerpts.contains_key(&card.id) {
                    return !prior
                        .free_cards
                        .iter()
                        .any(|old| old.id == card.id && old.kind == "excerpt");
                }
                card.reference.is_some()
                    && card
                        .needs_reference_history(prior.free_cards.iter().find(|c| c.id == card.id))
            });
        // 先区分正常提交与无证明回放，再对最终落盘的完整画布核对摘要。
        next.publish_styles(state, &edits)?;
        next.clear_catalog_revisions();
        let old = snapshot(host, state, id, prior, next)?;
        let new = snapshot(host, state, id, next, prior)?;
        if new.is_some() && self.undo.back() == Some(&new) {
            self.undo.pop_back();
            self.redo.push(old);
        } else if new.is_some() && self.redo.last() == Some(&new) {
            self.redo.pop();
            self.undo.push_back(old);
        } else {
            if reintroduces {
                return Err(invalid());
            }
            self.redo.clear();
            self.undo.push_back(old);
            if self.undo.len() > 30 {
                self.undo.pop_front();
            }
        }
        self.revision = state
            .revision
            .checked_add(1)
            .ok_or(WorkspaceError::StorageError)?;
        Ok(())
    }
}
