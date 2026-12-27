//! 只在当前空间编辑知识页。块使用 G03 的开放结构，引用和反链只认稳定编号。
use super::*;
pub use weave_app::knowledge::blocks::Block;
use weave_app::knowledge::blocks::{
    validate_page, validate_page_hierarchy, BlockType, KnowledgePage, KnowledgeScope,
};
pub mod assets;
pub mod copies;
pub mod drafts;
mod exchange;
pub mod external;
pub use assets::Upload;

fn invalid() -> Error {
    Error::Query {
        code: "INVALID_INPUT",
    }
}
fn missing() -> Error {
    Error::Query { code: "NOT_FOUND" }
}
fn limit() -> Error {
    Error::Query {
        code: "KNOWLEDGE_LIMIT",
    }
}
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 160
        && id.trim() == id
        && !id
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\'))
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Page,
    Library,
    Contact,
    Project,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reference {
    pub block_id: String,
    pub kind: Kind,
    pub target_id: String,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub available: Option<bool>,
}
impl Reference {
    fn live(&self, state: &HubState) -> bool {
        let id = &self.target_id;
        match self.kind {
            Kind::Page => state
                .knowledge_pages
                .iter()
                .any(|p| &p.id == id && p.trashed_at.is_none()),
            Kind::Library => state.library_items.iter().any(|i| &i.id == id),
            Kind::Contact => state.contact(id).is_ok(),
            Kind::Project => state.projects.iter().any(|p| &p.id == id),
        }
    }
}
impl HubState {
    pub(super) fn knowledge_target_ids(&self, kind: Kind) -> BTreeSet<&str> {
        self.knowledge_pages
            .iter()
            .flat_map(|page| {
                page.references
                    .iter()
                    .chain(page.versions.iter().flat_map(|v| &v.references))
            })
            .filter(|r| r.kind == kind)
            .map(|r| r.target_id.as_str())
            .collect()
    }

    pub(super) fn project_backlinks(&mut self) {
        let mut available = BTreeSet::new();
        for p in &self.knowledge_pages {
            if p.trashed_at.is_none() {
                available.insert((Kind::Page, p.id.clone()));
            }
        }
        available.extend(
            self.library_items
                .iter()
                .map(|i| (Kind::Library, i.id.clone())),
        );
        available.extend(self.projects.iter().map(|i| (Kind::Project, i.id.clone())));
        available.extend(
            self.contact_book
                .list_for_workspace(&self.space_id)
                .into_iter()
                .map(|c| (Kind::Contact, c.id.clone())),
        );
        let mut backlinks = BTreeMap::<String, BTreeSet<String>>::new();
        for p in &mut self.knowledge_pages {
            p.cover = p.cover.take().filter(|c| safe_cover(c));
            for r in &mut p.references {
                let live = available.contains(&(r.kind, r.target_id.clone()));
                r.available = Some(live);
                if live && r.kind == Kind::Page && p.trashed_at.is_none() {
                    backlinks
                        .entry(r.target_id.clone())
                        .or_default()
                        .insert(p.id.clone());
                }
            }
        }
        for p in &mut self.knowledge_pages {
            p.backlink_ids = backlinks
                .remove(&p.id)
                .unwrap_or_default()
                .into_iter()
                .collect();
        }
    }
    fn knowledge_index(&self, id: &str) -> Result<usize> {
        let mut matches = self
            .knowledge_pages
            .iter()
            .enumerate()
            .filter(|(_, p)| p.id == id);
        let pos = matches.next().ok_or_else(missing)?.0;
        if matches.next().is_some() {
            return Err(invalid());
        }
        Ok(pos)
    }
}

fn safe_cover(cover: &str) -> bool {
    cover.len() <= 64
        && cover
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"#_-".contains(&c))
}
fn branch(state: &HubState, id: &str) -> Result<()> {
    let mut cursor = Some(id);
    let mut ancestors = BTreeMap::new();
    while let Some(current) = cursor {
        let p = &state.knowledge_pages[state.knowledge_index(current)?];
        if ancestors.insert(&p.id, p).is_some() {
            return Err(invalid());
        }
        cursor = p.parent_id.as_deref();
    }
    hierarchy(ancestors.into_values())
}
fn hierarchy<'a>(pages: impl IntoIterator<Item = &'a HubKnowledgePage>) -> Result<()> {
    let mut list = Vec::new();
    for p in pages {
        if !valid_id(&p.id) {
            return Err(invalid());
        }
        let mut node = KnowledgePage::new(&p.id, KnowledgeScope::Space, &p.title, Vec::new());
        node.parent_id.clone_from(&p.parent_id);
        list.push(node);
    }
    validate_page_hierarchy(&list).map_err(|_| invalid())
}

fn inspect<'a>(
    blocks: &'a [Block],
    depth: usize,
    by_id: &mut BTreeMap<&'a str, &'a Block>,
) -> Result<()> {
    for b in blocks {
        if depth > 12 || by_id.len() >= 2000 {
            return Err(limit());
        }
        if !valid_id(&b.id) || by_id.insert(&b.id, b).is_some() {
            return Err(invalid());
        }
        match b.block_type {
            BlockType::Table => {
                let cols = b.rows.first().map_or(0, Vec::len);
                if !(1..=100).contains(&cols)
                    || b.rows.len() > 500
                    || b.rows.iter().any(|r| r.len() != cols)
                {
                    return Err(invalid());
                }
            }
            _ if !b.rows.is_empty() => return Err(invalid()),
            _ => {}
        }
        inspect(&b.children, depth + 1, by_id)?;
    }
    Ok(())
}
fn check_body_size(blocks: &[Block]) -> Result<()> {
    if serde_json::to_vec(blocks).map_err(|_| invalid())?.len() > 2 * 1024 * 1024 {
        return Err(limit());
    }
    Ok(())
}
fn validate_body(title: &str, blocks: &[Block], refs: &[Reference]) -> Result<String> {
    check_body_size(blocks)?;
    if title.chars().count() > 512 || refs.len() > 2000 {
        return Err(limit());
    }
    let mut ids = BTreeMap::new();
    inspect(blocks, 1, &mut ids)?;
    let mut keys = BTreeSet::new();
    for r in refs {
        if !ids.contains_key(r.block_id.as_str())
            || !valid_id(&r.target_id)
            || !keys.insert((&r.block_id, r.kind, &r.target_id))
        {
            return Err(invalid());
        }
    }
    let model = KnowledgePage::new("page", KnowledgeScope::Space, title, blocks.to_vec());
    validate_page(&model).map_err(|_| invalid())?;
    Ok(model.plain_text())
}
impl HubKnowledgePage {
    pub(super) fn remember(&mut self, label: &str) {
        self.versions.push(HubKnowledgeVersion {
            id: Uuid::new_v4().to_string(),
            label: label.to_owned(),
            saved_at: now_ms(),
            title: Some(self.title.clone()),
            content: self.content.clone(),
            blocks: self.blocks.clone(),
            references: self.references.clone(),
        });
        if self.versions.len() > MAX_KNOWLEDGE_VERSIONS {
            self.versions
                .drain(..self.versions.len() - MAX_KNOWLEDGE_VERSIONS);
        }
    }
}
impl Desktop {
    fn knowledge_write<T: Serialize>(
        &self,
        s: &str,
        guard: HubWriteGuard,
        action: &'static str,
        input: T,
        apply: impl FnOnce(&mut HubState, T, &mut HubPending) -> Result<String>,
    ) -> Result<HubState> {
        let operation = guard.operation_id.clone();
        let mut state = self.guarded_hub_write(
            s,
            guard,
            action,
            input,
            |_, _| Ok(vec![]),
            |state, input, pending| {
                let id = apply(state, input, pending)?;
                Ok(Some(activity::Change {
                    object_kind: "knowledge",
                    object_id: id,
                    project_id: None,
                    reason: action,
                }))
            },
        )?;
        state.knowledge_page_id = state
            .activities
            .get(&operation)
            .and_then(|a| a.knowledge_page())
            .map(str::to_owned);
        Ok(state)
    }
    pub fn knowledge_upsert(
        &self,
        s: &str,
        input: HubKnowledgeUpsertInput,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        self.knowledge_write(
            s,
            guard,
            "knowledge.upsert",
            input,
            |state, input, pending| {
                let pos = input
                    .id
                    .as_deref()
                    .map(|id| state.knowledge_index(id))
                    .transpose()?;
                let now = now_ms();
                let mut p = if let Some(i) = pos {
                    let old = &state.knowledge_pages[i];
                    if old.trashed_at.is_some() {
                        return Err(missing());
                    }
                    old.clone()
                } else {
                    HubKnowledgePage {
                        id: Uuid::new_v4().to_string(),
                        title: "未命名页面".into(),
                        icon: "file-text".into(),
                        created_at: now,
                        ..Default::default()
                    }
                };
                if let Some(parent) = input.parent_id {
                    if let Some(id) = &parent {
                        if state.knowledge_pages[state.knowledge_index(id)?]
                            .trashed_at
                            .is_some()
                            && parent != p.parent_id
                        {
                            return Err(missing());
                        }
                    }
                    p.parent_id = parent;
                }
                if let Some(icon) = input.icon {
                    p.icon = icon.trim().to_owned();
                }
                if let Some(cover) = input.cover {
                    if cover.as_deref().is_some_and(|v| !safe_cover(v)) {
                        return Err(invalid());
                    }
                    p.cover = cover;
                }
                if let Some(favorite) = input.favorite {
                    p.favorite = favorite;
                }
                if let Some(title) = input.title {
                    p.title = title.trim().to_owned();
                }
                let structured = input.blocks.is_some();
                if let Some(blocks) = input.blocks {
                    p.blocks = blocks;
                } else if let Some(content) = input.content {
                    if !p.blocks.is_empty() && p.content != content {
                        return Err(invalid());
                    }
                    p.content = content;
                }
                if let Some(refs) = input.references {
                    if refs
                        .iter()
                        .any(|r| !p.references.contains(r) && !r.live(state))
                    {
                        return Err(missing());
                    }
                    p.references = refs;
                }
                let plain = validate_body(&p.title, &p.blocks, &p.references)?;
                if structured || !p.blocks.is_empty() {
                    p.content = plain;
                }
                if p.content.len() > 2 * 1024 * 1024 {
                    return Err(limit());
                }
                let id = p.id.clone();
                let uploading = !input.uploads.is_empty();
                self.knowledge_assets(state, &mut p, input.uploads, &mut pending.images)?;
                if uploading {
                    // 内容键也占据持久化块空间，不能保存一个无法再次编辑或恢复的快照。
                    check_body_size(&p.blocks)?;
                }
                if let Some(i) = pos {
                    let old = &mut state.knowledge_pages[i];
                    if (
                        old.title.as_str(),
                        &old.content,
                        &old.blocks,
                        &old.references,
                    ) != (p.title.as_str(), &p.content, &p.blocks, &p.references)
                    {
                        old.remember("自动保存");
                        p.versions = std::mem::take(&mut old.versions);
                    }
                }
                if input.save_version.unwrap_or(false) {
                    let label = input
                        .version_label
                        .as_deref()
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .unwrap_or("命名版本");
                    if label.chars().count() > 160 || label.chars().any(char::is_control) {
                        return Err(invalid());
                    }
                    p.remember(label);
                }
                p.updated_at = now;
                if let Some(i) = pos {
                    state.knowledge_pages[i] = p;
                } else {
                    state.knowledge_pages.push(p);
                }
                branch(state, &id)?;
                Ok(id)
            },
        )
    }

    pub fn knowledge_trash(
        &self,
        s: &str,
        id: &str,
        restore: bool,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        self.knowledge_write(
            s,
            guard,
            "knowledge.trash",
            (id, restore),
            |state, (id, restore), _| {
                let i = state.knowledge_index(id)?;
                let p = &mut state.knowledge_pages[i];
                p.trashed_at = (!restore).then(now_ms);
                p.updated_at = now_ms();
                Ok(id.into())
            },
        )
    }
    pub fn knowledge_delete(&self, s: &str, id: &str, guard: HubWriteGuard) -> Result<HubState> {
        self.knowledge_write(s, guard, "knowledge.delete", id, |state, id, _| {
            let i = state.knowledge_index(id)?;
            if state.knowledge_pages[i].trashed_at.is_none() {
                return Err(invalid());
            }
            state.knowledge_pages.remove(i);
            for p in &mut state.knowledge_pages {
                if p.parent_id.as_deref() == Some(id) {
                    p.parent_id = None;
                }
            }
            Ok(id.into())
        })
    }
    pub fn knowledge_restore_version(
        &self,
        s: &str,
        id: &str,
        version: &str,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        self.knowledge_write(
            s,
            guard,
            "knowledge.restore",
            (id, version),
            |state, (id, version), _| {
                let i = state.knowledge_index(id)?;
                let p = &mut state.knowledge_pages[i];
                if p.trashed_at.is_some() {
                    return Err(missing());
                }
                let v = p
                    .versions
                    .iter()
                    .find(|v| v.id == version)
                    .ok_or_else(missing)?
                    .clone();
                // 目标版本和将写入“恢复前留底”的现版均须可恢复。
                for blocks in [&p.blocks, &v.blocks] {
                    self.verify_version_media(&state.space_id, id, blocks)?;
                }
                p.remember("恢复前留底");
                if let Some(title) = v.title {
                    p.title = title;
                }
                p.content = v.content;
                p.blocks = v.blocks;
                p.references = v.references;
                p.updated_at = now_ms();
                Ok(id.into())
            },
        )
    }
}

impl Desktop {
    fn verify_version_media(&self, space: &str, page: &str, blocks: &[Block]) -> Result<()> {
        let mut index = BTreeMap::new();
        inspect(blocks, 1, &mut index)?;
        let mut budget = assets::Budget::default();
        for b in index.values() {
            if assets::media(b)? {
                let data = self.read_knowledge_asset(space, page, b)?;
                budget.charge(data.len())?;
                assets::decode(b, data)?;
            }
        }
        Ok(())
    }

    pub(super) fn replace_standard_references(
        &self,
        state: &mut HubState,
        page: &str,
        blocks: &BTreeSet<&str>,
        old: &str,
        new: &str,
    ) -> Result<()> {
        let index = state.knowledge_index(page)?;
        let p = &mut state.knowledge_pages[index];
        if p.trashed_at.is_some() {
            return Err(missing());
        }
        // 只合并同一块内的同一规范，不影响其他块或同号的其他类型引用。
        let already: BTreeSet<_> = p
            .references
            .iter()
            .filter(|r| r.kind == Kind::Library && r.target_id == new)
            .map(|r| r.block_id.as_str())
            .collect();
        let mut next = p.references.clone();
        let mut changed = 0;
        next.retain_mut(|r| {
            if r.kind == Kind::Library && r.target_id == old && blocks.contains(r.block_id.as_str())
            {
                changed += 1;
                if already.contains(r.block_id.as_str()) {
                    return false;
                }
                r.target_id = new.to_owned();
            }
            true
        });
        if changed != blocks.len() {
            return Err(invalid());
        }
        validate_body(&p.title, &p.blocks, &next)?;
        self.verify_version_media(&state.space_id, page, &p.blocks)?;
        p.remember("替换规范前留底");
        p.references = next;
        p.updated_at = now_ms().max(p.updated_at.saturating_add(1));
        Ok(())
    }
}
