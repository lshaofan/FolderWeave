//! 画布空白处和主题都只持有引用实例。删除或改接某个实例不修改原件、其他实例或目录记录。
use super::*;

impl HubCanvasFreeCard {
    // 没有目录修订的新引用仅可交给窗口历史核验。缺少改接证明时不能走普通保存。
    pub(super) fn needs_reference_history(&self, prior: Option<&HubCanvasFreeCard>) -> bool {
        self.reference.as_ref().is_some_and(|endpoint| {
            endpoint.catalog_revision.is_none()
                && self.reconnect_from.is_none()
                && prior.and_then(|c| c.reference.as_ref()).map(|e| &e.target)
                    != Some(&endpoint.target)
        })
    }
}

impl HubProjectCanvasMeta {
    pub(super) fn select_references(
        &self,
        state: &HubState,
        project: &HubProject,
        selected: &mut Vec<targets::Selection>,
    ) -> Result<()> {
        let topics: BTreeSet<_> = self
            .topics
            .iter()
            .map(|t| format!("topic:{}", t.id))
            .chain(
                self.free_cards
                    .iter()
                    .filter(|c| c.kind == "topic")
                    .map(|c| format!("card:{}", c.id)),
            )
            .collect();
        let old: BTreeMap<_, _> = project
            .canvas_meta
            .free_cards
            .iter()
            .map(|c| (&c.id, c))
            .collect();
        for card in &self.free_cards {
            let prior = old.get(&card.id).copied();
            if card.kind != "reference" {
                if card.reference.is_some()
                    || card.reconnect_from.is_some()
                    || card.topic_key.is_some()
                    || prior.is_some_and(|c| c.kind == "reference")
                {
                    return Err(invalid());
                }
                continue;
            }
            if !card.title.is_empty()
                || !card.content.is_empty()
                || card.ref_folder_id.is_some()
                || !card.ref_rel_path.is_empty()
                || card.ref_knowledge_id.is_some()
                || card
                    .topic_key
                    .as_ref()
                    .is_some_and(|key| !topics.contains(key))
                || prior.is_some_and(|c| c.kind != "reference")
            {
                return Err(invalid());
            }
            let endpoint = card.reference.as_ref().ok_or_else(invalid)?;
            let t = &endpoint.target;
            if t.space_id != state.space_id || t.project_id != project.id {
                return Err(invalid());
            }
            if card.needs_reference_history(prior) {
                continue;
            }
            let previous = prior.and_then(|c| c.reference.as_ref()).map(|e| &e.target);
            let switched = previous.is_some_and(|p| p != t);
            if (switched
                && (previous != card.reconnect_from.as_ref()
                    || previous.is_some_and(|p| p.kind != t.kind)))
                || (!switched && card.reconnect_from.is_some())
            {
                return Err(invalid());
            }
            if previous != Some(t) || endpoint.catalog_revision.is_some() {
                selected.push(targets::Selection {
                    version_preview: false,
                    confirmed_reference: switched || previous == Some(t),
                    target: t.clone(),
                    catalog_revision: endpoint.catalog_revision.clone().ok_or_else(invalid)?,
                });
            }
        }
        Ok(())
    }
}
