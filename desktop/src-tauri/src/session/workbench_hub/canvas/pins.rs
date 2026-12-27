use super::*;
impl HubState {
    // 旧知识卡曾把正文副本写入画布。清除副本，只由真实页面提供可见内容。
    pub(in super::super) fn normalize_pins(&mut self) {
        let ids: BTreeSet<_> = self.knowledge_pages.iter().map(|p| &p.id).collect();
        for p in self
            .projects
            .iter_mut()
            .chain(self.removals.values_mut().map(|r| &mut r.project))
        {
            for card in &mut p.canvas_meta.free_cards {
                if card.kind == "knowledge" {
                    card.title.clear();
                    card.content.clear();
                    if card
                        .ref_knowledge_id
                        .as_ref()
                        .is_some_and(|id| !ids.contains(id))
                    {
                        card.ref_knowledge_id = None;
                    }
                }
            }
        }
    }
}
impl HubProjectCanvasMeta {
    pub(in super::super) fn check_pins(&mut self, state: &HubState, project: &str) -> Result<()> {
        let old = &unique_target(state.projects.iter().filter(|p| p.id == project))?.canvas_meta;
        let by_id: BTreeMap<_, _> = old.free_cards.iter().map(|c| (&c.id, c)).collect();
        for c in &mut self.free_cards {
            let prior = by_id.get(&c.id).copied();
            if prior.is_some_and(|p| {
                matches!(p.kind.as_str(), "knowledge" | "excerpt") && c.kind != p.kind
            }) {
                return Err(invalid());
            }
            if !matches!(c.kind.as_str(), "knowledge" | "excerpt") {
                continue;
            }
            if c.ref_folder_id.is_some()
                || !c.ref_rel_path.is_empty()
                || c.attachment_id.is_some()
                || c.image_data_url.is_some()
                || prior.is_some_and(|p| p.kind != c.kind)
            {
                return Err(invalid());
            }
            if c.kind == "excerpt" {
                if !c.title.is_empty()
                    || !c.content.is_empty()
                    || c.ref_knowledge_id.is_some()
                    || !state.excerpts.contains_key(&c.id)
                    || prior.is_some_and(|p| p.created_at != c.created_at)
                {
                    return Err(invalid());
                }
            } else {
                if let Some(p) = prior {
                    if p.ref_knowledge_id != c.ref_knowledge_id {
                        return Err(invalid());
                    }
                } else {
                    unique_target(state.knowledge_pages.iter().filter(|p| {
                        Some(&p.id) == c.ref_knowledge_id.as_ref() && p.trashed_at.is_none()
                    }))?;
                }
                c.title.clear();
                c.content.clear();
            }
        }
        Ok(())
    }
}
