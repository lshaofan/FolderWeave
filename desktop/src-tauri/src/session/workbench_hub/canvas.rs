//! 工作台画布的关系端点与卡片仅修改应用私有数据。
use super::*;
mod history;
pub(super) mod images;
mod pins;
mod references;
mod styles;
pub(in super::super) use history::CanvasHistory;

use weave_app::graph::CaptureFormat;

fn invalid() -> Error {
    Error::Query {
        code: "INVALID_INPUT",
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 160
        && !id
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '/' | '\\'))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Endpoint {
    #[serde(flatten)]
    pub target: targets::TodoTarget,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_revision: Option<String>,
}

impl HubProjectCanvasMeta {
    pub(super) fn clear_catalog_revisions(&mut self) {
        for o in &mut self.orders {
            o.root.catalog_revision = None;
            for m in &mut o.members {
                m.catalog_revision = None;
            }
        }
        for card in &mut self.free_cards {
            if let Some(source) = &mut card.reference {
                source.catalog_revision = None;
            }
            card.reconnect_from = None;
        }
        for link in &mut self.links {
            for endpoint in [&mut link.from_target, &mut link.to_target]
                .into_iter()
                .flatten()
            {
                endpoint.catalog_revision = None;
            }
        }
    }

    pub(super) fn selections(&self, state: &HubState, id: &str) -> Result<Vec<targets::Selection>> {
        let project = unique_target(state.projects.iter().filter(|p| p.id == id))?;
        let mut selected = Vec::new();
        let mut keys = BTreeSet::from([format!("project:{}", project.id)]);
        for t in &self.topics {
            if !valid_id(&t.id) || !keys.insert(format!("topic:{}", t.id)) {
                return Err(invalid());
            }
        }
        for card in &self.free_cards {
            if !valid_id(&card.id) || !keys.insert(format!("card:{}", card.id)) {
                return Err(invalid());
            }
            match card.kind.as_str() {
                "topic" if card.title.trim().is_empty() || card.title.len() > 4096 => {
                    return Err(invalid())
                }
                "text" | "url" => {
                    let format = if card.kind == "url" {
                        CaptureFormat::Link
                    } else {
                        CaptureFormat::Text
                    };
                    format
                        .validated_content(card.content.clone())
                        .ok_or_else(invalid)?;
                }
                _ => {}
            }
        }
        self.select_references(state, project, &mut selected)?;
        let mut ids = BTreeSet::new();
        for link in &self.links {
            let old = project.canvas_meta.links.iter().find(|x| x.id == link.id);
            if !valid_id(&link.id)
                || !ids.insert(&link.id)
                || link.from_key == link.to_key
                || link.width.is_some_and(|n| !(1..=8).contains(&n))
                || link.color.as_ref().is_some_and(|c| {
                    c.len() != 7
                        || !c.starts_with('#')
                        || !c[1..].bytes().all(|b| b.is_ascii_hexdigit())
                })
                || (old.is_none_or(|o| o.label != link.label)
                    && (link.label.chars().count() > 256
                        || link.label.chars().any(char::is_control)))
            {
                return Err(invalid());
            }
            for (key, endpoint, prior) in [
                (
                    &link.from_key,
                    link.from_target.as_ref(),
                    old.map(|o| (&o.from_key, o.from_target.as_ref())),
                ),
                (
                    &link.to_key,
                    link.to_target.as_ref(),
                    old.map(|o| (&o.to_key, o.to_target.as_ref())),
                ),
            ] {
                if let Some(endpoint) = endpoint {
                    let t = &endpoint.target;
                    if t.space_id != state.space_id
                        || t.project_id != project.id
                        || *key != format!("target:{}", t.stable_id)
                    {
                        return Err(invalid());
                    }
                    let same =
                        prior.is_some_and(|(k, p)| k == key && p.is_some_and(|e| e.target == *t));
                    if !same || endpoint.catalog_revision.is_some() {
                        selected.push(targets::Selection {
                            version_preview: false,
                            confirmed_reference: false,
                            target: t.clone(),
                            catalog_revision: endpoint
                                .catalog_revision
                                .clone()
                                .ok_or_else(invalid)?,
                        });
                    }
                } else if !keys.contains(key) {
                    // 旧路径先保留原状，提交前由窗口历史核验是否为完整快照回放。
                    if (prior != Some((key, None)) && !key.contains("::"))
                        || key.starts_with("card:")
                        || key.starts_with("topic:")
                        || key.starts_with("target:")
                    {
                        return Err(invalid());
                    }
                }
            }
        }
        if selected.iter().any(|s| s.catalog_revision.is_empty()) {
            return Err(invalid());
        }
        self.select_orders(state, project, &mut selected)?;
        for endpoint in self.style_edits(state, project)? {
            selected.push(targets::Selection {
                version_preview: false,
                confirmed_reference: false,
                target: endpoint.target,
                // 空串只在宿主内部代表仍需核验完整历史的无修订快照。
                catalog_revision: endpoint.catalog_revision.unwrap_or_default(),
            });
        }
        Ok(selected)
    }
}

impl HubCanvasNodeMeta {
    pub(super) fn share_restricted(&self) -> bool {
        use weave_app::templates::Visibility;
        matches!(
            self.visibility,
            Some(Visibility::Internal | Visibility::Private)
        )
    }
}
impl HubProjectCanvasMeta {
    // 旧版“拉出主题”生成与原主题同号的独立主题卡；两种键不能互相绕过。
    pub(super) fn extend_topic_aliases(&self, keys: &mut BTreeSet<String>) {
        let topics: BTreeSet<_> = self.topics.iter().map(|t| &t.id).collect();
        for card in self
            .free_cards
            .iter()
            .filter(|c| c.kind == "topic" && topics.contains(&c.id))
        {
            let topic = format!("topic:{}", card.id);
            let key = format!("card:{}", card.id);
            if keys.contains(&topic) || keys.contains(&key) {
                keys.insert(topic);
                keys.insert(key);
            }
        }
    }
    // 目录位置只是否决凭据，不可据此重新建立引用或授权。旧主题条目和新版
    // 引用都需要在目录、其它主题、交付和报告的外发副本里阻断同一来源。
    fn restricted_sources(&self) -> BTreeSet<String> {
        let mut restricted: BTreeSet<_> = self
            .node_styles
            .iter()
            .filter(|(_, style)| style.share_restricted())
            .map(|(k, _)| k.clone())
            .collect();
        if restricted.is_empty() {
            return restricted;
        }
        self.extend_topic_aliases(&mut restricted);
        let source_key = |key: &str| key.starts_with("target:") || key.contains("::");
        let mut sources: BTreeSet<_> = restricted
            .iter()
            .filter(|k| source_key(k))
            .cloned()
            .collect();
        for topic in &self.topics {
            if restricted.contains(&format!("topic:{}", topic.id)) {
                sources.extend(
                    topic
                        .item_keys
                        .iter()
                        .filter(|key| source_key(key))
                        .cloned(),
                );
            }
        }
        for card in &self.free_cards {
            if restricted.contains(&format!("card:{}", card.id))
                || card
                    .topic_key
                    .as_ref()
                    .is_some_and(|k| restricted.contains(k))
            {
                if let Some(reference) = &card.reference {
                    sources.insert(format!("target:{}", reference.target.stable_id));
                }
                if let Some(id) = &card.ref_folder_id {
                    sources.insert(format!("{id}::{}", card.ref_rel_path.join("/")));
                }
            }
        }
        sources
    }
    pub(super) fn restricts_sources(&self) -> bool {
        !self.restricted_sources().is_empty()
    }
    // 只在输出副本上应用；不修改本机浏览或文件本身的权限。
    pub(super) fn prepare_share_visibility(&mut self) {
        let mut blocked = self
            .node_styles
            .iter()
            .filter(|(_, v)| v.hidden || v.share_restricted())
            .map(|(k, _)| k.clone())
            .collect();
        self.extend_topic_aliases(&mut blocked);
        blocked.extend(self.restricted_sources());
        for key in blocked {
            self.node_styles.entry(key).or_default().hidden = true
        }
        for link in &mut self.links {
            if self
                .node_styles
                .get(&format!("link:{}", link.id))
                .is_some_and(|v| v.hidden)
            {
                link.hidden = Some(true)
            }
        }
    }

    pub(super) fn has_private_items(&self) -> bool {
        !self.orders.is_empty()
            || self.node_styles.iter().any(|(k, s)| {
                s.share_restricted() || s.target.is_some() || k.starts_with("legacy-root:")
            })
            || self.free_cards.iter().any(|c| {
                c.id.starts_with("inbox-")
                    || matches!(c.kind.as_str(), "excerpt" | "knowledge" | "pulled")
                    || c.ref_folder_id.is_some()
                    || !c.ref_rel_path.is_empty()
                    || c.attachment_id.is_some()
                    || c.image_data_url.is_some()
                    || c.reference.is_some()
            })
            || self
                .links
                .iter()
                .any(|l| l.from_target.is_some() || l.to_target.is_some())
    }

    // 私有附件及目录记录不能随包迁移。对应的边、卡片键和样式也不出包。
    pub(super) fn strip_private_items(&mut self) {
        // 交换不携带身份和授权，无法证明旧位置不在受限目录下时，舍弃该项目的位置索引。
        let restricted = self.restricts_sources();
        self.orders.clear();
        self.omitted_order_folders.clear();
        let mut removed = self
            .node_styles
            .iter()
            .filter(|(_, v)| v.share_restricted())
            .map(|(k, _)| k.clone())
            .collect();
        self.extend_topic_aliases(&mut removed);
        self.topics
            .retain(|t| !removed.contains(&format!("topic:{}", t.id)));
        self.free_cards.retain(|card| {
            if removed.contains(&format!("card:{}", card.id))
                || card
                    .topic_key
                    .as_ref()
                    .is_some_and(|key| removed.contains(key))
                || card.id.starts_with("inbox-")
                || card.attachment_id.is_some()
                || matches!(
                    card.kind.as_str(),
                    "reference" | "excerpt" | "knowledge" | "pulled"
                )
                || card.ref_folder_id.is_some()
                || !card.ref_rel_path.is_empty()
                || card.reference.is_some()
                || card.reconnect_from.is_some()
                || card.image_data_url.is_some()
                || (card.kind == "image" && card.ref_folder_id.is_none())
            {
                removed.insert(format!("card:{}", card.id));
                return false;
            }
            true
        });
        let keep = |key: &String| {
            !key.starts_with("target:")
                && !(restricted && key.contains("::"))
                && !removed.contains(key)
        };
        self.links.retain(|l| {
            !removed.contains(&format!("link:{}", l.id))
                && l.from_target.is_none()
                && l.to_target.is_none()
                && keep(&l.from_key)
                && keep(&l.to_key)
        });
        self.node_styles.retain(|key, style| {
            if key.contains("::") {
                style.note.clear();
                style.color = None;
            }
            keep(key) && style.target.is_none() && !key.starts_with("legacy-root:")
        });
        for topic in &mut self.topics {
            topic.item_keys.retain(keep);
        }
    }
}

#[cfg(test)]
mod tests;
