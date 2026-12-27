//! 数据包和本机备份仅携带快照明确引用的字节。包内标识不能寻址任何工作台私有附件。
use super::*;
use weave_app::graph::private_image::{ImageScope, PendingImage};
type Payloads = BTreeMap<String, String>;
const MAX_BUNDLE: usize = 128 * 1024 * 1024;

fn portable_key(page: &str, block: &str, data: &str) -> Result<String> {
    let hash = weave_app::sha256_hex(data.as_bytes());
    Ok(weave_app::sha256_hex(
        &serde_json::to_vec(&(page, block, hash)).map_err(|_| invalid())?,
    ))
}

fn visit(
    p: &mut HubKnowledgePage,
    mut each: impl FnMut(&str, &mut Vec<Block>, &mut Vec<Reference>, &mut String) -> Result<()>,
) -> Result<()> {
    each(&p.title, &mut p.blocks, &mut p.references, &mut p.content)?;
    let mut seen = BTreeSet::new();
    if p.versions.len() > MAX_KNOWLEDGE_VERSIONS {
        return Err(limit());
    }
    for v in &mut p.versions {
        if !valid_id(&v.id) || !seen.insert(&v.id) {
            return Err(invalid());
        }
        each(
            v.title.as_deref().unwrap_or(&p.title),
            &mut v.blocks,
            &mut v.references,
            &mut v.content,
        )?;
    }
    Ok(())
}

impl HubState {
    // 画布钉选、私有草稿和本机已移除的项目都会保留页号。不能把它们接到另一页。
    pub(in super::super) fn check_knowledge_identity(
        &self,
        pages: &[HubKnowledgePage],
    ) -> Result<()> {
        let current: BTreeMap<_, _> = self
            .knowledge_pages
            .iter()
            .map(|p| (&p.id, p.created_at))
            .collect();
        if pages.iter().any(|p| {
            current
                .get(&p.id)
                .is_some_and(|created| *created != p.created_at)
        }) {
            return Err(invalid());
        }
        Ok(())
    }
    // 两棵各自合法的树按最后修改时间择新，仍可能把旧子页和新父页拼成环。
    pub(in super::super) fn check_knowledge_merge(&self, pages: &[HubKnowledgePage]) -> Result<()> {
        if pages.is_empty() {
            return Ok(());
        }
        self.check_knowledge_identity(pages)?;
        let mut merged: BTreeMap<_, _> = self
            .knowledge_pages
            .iter()
            .map(|p| (p.id.as_str(), p))
            .collect();
        for page in pages {
            if merged
                .get(page.id.as_str())
                .is_none_or(|p| p.trashed_at.is_none() && page.updated_at > p.updated_at)
            {
                merged.insert(&page.id, page);
            }
        }
        hierarchy(merged.into_values())
    }
}

// 旧版可能有孤立或成环的父级。只在快照副本上解除坏边，不丢正文，不改工作台。
fn snapshot_tree(pages: &mut [HubKnowledgePage]) -> Result<()> {
    let index: BTreeMap<_, _> = pages
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id.clone(), i))
        .collect();
    let mut done = BTreeSet::new();
    for i in 0..pages.len() {
        let mut path = BTreeSet::new();
        let mut cursor = i;
        while !done.contains(&cursor) {
            path.insert(cursor);
            let Some(parent) = &pages[cursor].parent_id else {
                break;
            };
            match index.get(parent) {
                Some(&next) if !path.contains(&next) => cursor = next,
                _ => {
                    pages[cursor].parent_id = None;
                    break;
                }
            }
        }
        done.extend(path);
    }
    hierarchy(pages.iter())
}

fn snapshot_body(title: &str, blocks: &[Block], refs: &[Reference], content: &str) -> Result<()> {
    // 旧纯文本页没有标题字数上限，正常编辑仍由 validate_body 限制为 512 字。
    if blocks.is_empty() && refs.is_empty() && title.chars().count() > 512 {
        if title.len() > 2 * 1024 * 1024
            || title.trim().is_empty()
            || title.chars().any(char::is_control)
        {
            return Err(invalid());
        }
    } else {
        let body = validate_body(title, blocks, refs)?;
        if !blocks.is_empty() && body != content {
            return Err(invalid());
        }
    }
    if content.len() > 2 * 1024 * 1024 {
        return Err(limit());
    }
    Ok(())
}

// 去重只复用同一页面、块、类型和内容键的验证。相同字节改变 MIME 或类型仍要重新检查。
#[derive(Hash, Eq, PartialEq)]
struct Proven {
    block: String,
    key: String,
    kind: BlockType,
    mime: Option<String>,
}
impl Proven {
    fn for_block(b: &Block) -> Result<Self> {
        Ok(Self {
            block: b.id.clone(),
            key: b.attachment_path.clone().ok_or_else(invalid)?,
            kind: b.block_type,
            mime: b.attachment_mime.clone(),
        })
    }
}
type Verified = std::collections::HashMap<Proven, (String, usize)>;

const PRIVATE_PREFIX: &str = "backup:";
impl Desktop {
    pub(in super::super) fn pack_knowledge(
        &self,
        state: &mut HubState,
        public: bool,
        include: bool,
    ) -> Result<(Payloads, Vec<PendingImage>)> {
        if public {
            state.knowledge_pages.retain(|p| p.trashed_at.is_none());
        }
        snapshot_tree(&mut state.knowledge_pages)?;
        let mut bytes = 0;
        let mut data = Payloads::new();
        let mut pending = Vec::new();
        let space_folder = sanitize_space_id(&state.space_id);
        for p in &mut state.knowledge_pages {
            p.cover = p.cover.take().filter(|c| safe_cover(c));
            let id = p.id.clone();
            let mut verified = Verified::new();
            visit(p, |title, blocks, refs, content| {
                if public {
                    refs.retain(|r| r.kind != Kind::Contact);
                }
                snapshot_body(title, blocks, refs, content)?;
                let mut budget = assets::Budget::default();
                assets::walk(blocks, &mut |b| {
                    if !assets::media(b)? {
                        return Ok(());
                    }
                    if !include {
                        b.block_type = BlockType::Paragraph;
                        b.attachment_name = None;
                        b.attachment_mime = None;
                        b.attachment_path = None;
                        b.text = "（附件未附带）".into();
                        return Ok(());
                    }
                    let source = Proven::for_block(b)?;
                    if let Some((key, len)) = verified.get(&source) {
                        b.attachment_path = Some(key.clone());
                        return budget.charge(*len);
                    }
                    let payload = self.read_knowledge_asset(&state.space_id, &id, b)?;
                    budget.charge(payload.len())?;
                    let raw = assets::decode(b, payload.clone())?;
                    let key = portable_key(&id, &b.id, &payload)?;
                    verified.insert(source, (key.clone(), payload.len()));
                    b.attachment_path = Some(key.clone());
                    if let std::collections::btree_map::Entry::Vacant(entry) = data.entry(key) {
                        if public {
                            bytes += payload.len();
                            if bytes > MAX_BUNDLE {
                                return Err(limit());
                            }
                            entry.insert(payload);
                        } else {
                            let scope = ImageScope {
                                root: &self.root,
                                space: &state.space_id,
                                project: &format!("knowledge/{id}"),
                                card: &b.id,
                            };
                            let file = scope
                                .stage_backup(&space_folder, &raw)
                                .map_err(|_| WorkspaceError::StorageError)?;
                            entry.insert(format!("{PRIVATE_PREFIX}{}", file.id()));
                            pending.push(file);
                        }
                    }
                    Ok(())
                })?;
                if !include && !blocks.is_empty() {
                    *content = validate_body(title, blocks, refs)?;
                }
                snapshot_body(title, blocks, refs, content)
            })?;
        }
        Ok((data, pending))
    }

    pub(in super::super) fn unpack_knowledge(
        &self,
        space: &str,
        pages: &mut [HubKnowledgePage],
        data: &Payloads,
        public: bool,
    ) -> Result<Vec<PendingImage>> {
        if data
            .values()
            .filter(|v| public || !v.starts_with(PRIVATE_PREFIX))
            .map(String::len)
            .sum::<usize>()
            > MAX_BUNDLE
        {
            return Err(limit());
        }
        hierarchy(pages.iter())?;
        let mut staged = Vec::new();
        let mut keys = BTreeSet::new();
        let space_folder = sanitize_space_id(space);
        for page in pages {
            if page.cover.as_deref().is_some_and(|v| !safe_cover(v)) {
                return Err(invalid());
            }
            let id = page.id.clone();
            let mut verified = Verified::new();
            visit(page, |title, blocks, refs, content| {
                if public {
                    refs.retain(|r| r.kind != Kind::Contact);
                }
                snapshot_body(title, blocks, refs, content)?;
                let mut budget = assets::Budget::default();
                assets::walk(blocks, &mut |b| {
                    if !assets::media(b)? {
                        return Ok(());
                    }
                    let source = Proven::for_block(b)?;
                    if let Some((local, len)) = verified.get(&source) {
                        b.attachment_path = Some(local.clone());
                        return budget.charge(*len);
                    }
                    let key = b.attachment_path.take().ok_or_else(invalid)?;
                    let stored = data.get(&key).ok_or_else(invalid)?;
                    let payload = if let Some(local) = stored.strip_prefix(PRIVATE_PREFIX) {
                        if public {
                            return Err(invalid());
                        }
                        let scope = ImageScope {
                            root: &self.root,
                            space,
                            project: &format!("knowledge/{id}"),
                            card: &b.id,
                        };
                        BASE64_STANDARD.encode(
                            scope
                                .read_backup(&space_folder, local)
                                .map_err(|_| missing())?,
                        )
                    } else {
                        // 旧版自含备份和交换包都必须提供完整字节。
                        stored.clone()
                    };
                    if portable_key(&id, &b.id, &payload)? != key {
                        return Err(invalid());
                    }
                    let len = payload.len();
                    budget.charge(len)?;
                    self.stage_knowledge_asset(space, &id, b, payload, &mut staged)?;
                    keys.insert(key);
                    verified.insert(
                        source,
                        (b.attachment_path.clone().ok_or_else(invalid)?, len),
                    );
                    Ok(())
                })
            })?;
        }
        if keys.len() != data.len() {
            return Err(invalid());
        }
        Ok(staged)
    }
}
