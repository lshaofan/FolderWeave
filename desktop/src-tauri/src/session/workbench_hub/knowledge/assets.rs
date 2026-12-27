//! 附件沿用原有内容寻址与回滚机制。键中包含空间、页面和块；读取只能从相应快照出发。
use super::*;
use weave_app::graph::{
    private_image::{ImageScope, PendingImage},
    CaptureFormat,
};
pub(super) const MAX_ASSETS: usize = 100;
#[derive(Default)]
pub(super) struct Budget {
    count: usize,
    bytes: usize,
}
impl Budget {
    pub(super) fn charge(&mut self, size: usize) -> Result<()> {
        self.count += 1;
        self.bytes += size;
        if self.count > MAX_ASSETS || self.bytes > 32 * 1024 * 1024 {
            return Err(limit());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Upload {
    pub(super) block_id: String,
    pub(super) data_base64: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    space_id: String,
    expected_revision: u64,
    page_id: String,
    version_id: Option<String>,
    block_id: String,
    expected_attachment_path: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    name: String,
    mime: String,
    data_base64: String,
}

pub(super) fn walk(
    blocks: &mut [Block],
    f: &mut impl FnMut(&mut Block) -> Result<()>,
) -> Result<()> {
    for b in blocks {
        f(b)?;
        walk(&mut b.children, f)?;
    }
    Ok(())
}

pub(super) fn media(b: &Block) -> Result<bool> {
    let is_media = matches!(
        b.block_type,
        BlockType::Attachment | BlockType::Image | BlockType::Audio | BlockType::Video
    );
    if !is_media {
        if b.attachment_path.is_some() || b.attachment_name.is_some() || b.attachment_mime.is_some()
        {
            return Err(invalid());
        }
        return Ok(false);
    }
    let name = b.attachment_name.as_deref().ok_or_else(invalid)?;
    let mime = b
        .attachment_mime
        .as_deref()
        .unwrap_or("application/octet-stream");
    if !valid_id(name)
        || name.contains(':')
        || matches!(name, "." | "..")
        || !mime.split_once('/').is_some_and(|(a, b)| {
            [a, b].iter().all(|s| {
                !s.is_empty()
                    && s.len() <= 96
                    && s.bytes()
                        .all(|x| x.is_ascii_alphanumeric() || b"+.-_".contains(&x))
            })
        })
        || matches!(b.block_type, BlockType::Image) && !matches!(mime, "image/jpeg" | "image/png")
    {
        return Err(invalid());
    }
    Ok(true)
}

pub(super) fn decode(b: &Block, data: String) -> Result<Arc<[u8]>> {
    if data.len() > 8 * 1024 * 1024 {
        return Err(limit());
    }
    if b.block_type == BlockType::Image {
        let format = if b.attachment_mime.as_deref() == Some("image/png") {
            CaptureFormat::Png
        } else {
            CaptureFormat::Jpeg
        };
        format.validated_content(data).ok_or_else(invalid)
    } else {
        let bytes = BASE64_STANDARD.decode(data).map_err(|_| invalid())?;
        if bytes.is_empty() {
            return Err(invalid());
        }
        Ok(bytes.into())
    }
}

impl Desktop {
    pub(super) fn read_knowledge_asset(
        &self,
        space: &str,
        page: &str,
        b: &Block,
    ) -> Result<String> {
        let path = b.attachment_path.as_deref().ok_or_else(missing)?;
        let scope = ImageScope {
            root: &self.root,
            space,
            project: &format!("knowledge/{page}"),
            card: &b.id,
        };
        let recovered = format!("knowledge-recovered/{page}");
        let bytes = scope
            .read(path)
            .or_else(|_| {
                ImageScope {
                    project: &recovered,
                    ..scope
                }
                .read(path)
            })
            .map_err(|_| missing())?;
        Ok(BASE64_STANDARD.encode(bytes))
    }
    pub(super) fn stage_knowledge_asset(
        &self,
        space: &str,
        page: &str,
        b: &mut Block,
        data: String,
        pending: &mut Vec<PendingImage>,
    ) -> Result<()> {
        let bytes = decode(b, data)?;
        let scope = ImageScope {
            root: &self.root,
            space,
            project: &format!("knowledge/{page}"),
            card: &b.id,
        };
        // 原内容键被外部改坏时保留现场，使用同页同块的受限恢复键。
        let recovered = format!("knowledge-recovered/{page}");
        let image = match scope.stage(&bytes) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => ImageScope {
                project: &recovered,
                ..scope
            }
            .stage(&bytes),
            result => result,
        }
        .map_err(|_| WorkspaceError::StorageError)?;
        b.attachment_path = Some(image.id().into());
        pending.push(image);
        Ok(())
    }
    pub(super) fn knowledge_assets(
        &self,
        state: &HubState,
        p: &mut HubKnowledgePage,
        uploads: Vec<Upload>,
        pending: &mut Vec<PendingImage>,
    ) -> Result<()> {
        let mut current = BTreeMap::new();
        if let Some(old) = state.knowledge_pages.iter().find(|old| old.id == p.id) {
            inspect(&old.blocks, 1, &mut current)?;
        }
        let mut data = BTreeMap::new();
        let mut budget = Budget::default();
        for u in uploads {
            budget.charge(u.data_base64.len())?;
            if data.insert(u.block_id, u.data_base64).is_some() {
                return Err(invalid());
            }
        }
        walk(&mut p.blocks, &mut |b| {
            if !media(b)? {
                return Ok(());
            }
            if let Some(payload) = data.remove(&b.id) {
                if b.attachment_path.is_some() {
                    return Err(invalid());
                }
                self.stage_knowledge_asset(&state.space_id, &p.id, b, payload, pending)?;
            } else {
                let prior = current.get(b.id.as_str()).ok_or_else(invalid)?;
                if b.block_type != prior.block_type
                    || b.attachment_path != prior.attachment_path
                    || b.attachment_path.is_none()
                    || b.attachment_mime != prior.attachment_mime
                {
                    return Err(invalid());
                }
                budget.charge(self.read_knowledge_asset(&state.space_id, &p.id, b)?.len())?;
            }
            Ok(())
        })?;
        if !data.is_empty() {
            return Err(invalid());
        }
        Ok(())
    }
    pub fn knowledge_attachment(&self, s: &str, query: Query) -> Result<Attachment> {
        let mut inner = self.active(s)?;
        if inner.store()?.current()?.active_id != query.space_id {
            return Err(WorkspaceError::StaleSession.into());
        }
        let state = self.load_hub_state_raw(&query.space_id)?;
        if state.revision != query.expected_revision {
            return Err(WorkspaceError::StaleRevision.into());
        }
        let p = &state.knowledge_pages[state.knowledge_index(&query.page_id)?];
        if p.trashed_at.is_some() {
            return Err(missing());
        }
        let blocks = match query.version_id {
            Some(id) => {
                &p.versions
                    .iter()
                    .find(|v| v.id == id)
                    .ok_or_else(missing)?
                    .blocks
            }
            None => &p.blocks,
        };
        let mut entries = BTreeMap::new();
        inspect(blocks, 1, &mut entries)?;
        let b = entries.get(query.block_id.as_str()).ok_or_else(missing)?;
        if !media(b)? {
            return Err(missing());
        }
        if b.attachment_path.as_deref() != Some(query.expected_attachment_path.as_str()) {
            return Err(WorkspaceError::StaleRevision.into());
        }
        Ok(Attachment {
            name: b.attachment_name.clone().ok_or_else(missing)?,
            mime: b
                .attachment_mime
                .clone()
                .unwrap_or_else(|| "application/octet-stream".into()),
            data_base64: self.read_knowledge_asset(&state.space_id, &p.id, b)?,
        })
    }
}
