//! 草稿独立于正式修订和业务备份。旧窗口只能追加自己的更高序号，不以时间戳覆盖别的窗口。
use super::*;
const MAX_DRAFT_BYTES: usize = 48 * 1024 * 1024;
// 每个编辑窗口独立计量，同时封顶整页读取所用的内存。
const MAX_BYTES: usize = 4 * MAX_DRAFT_BYTES + 1024 * 1024;
const MAX_SEQ: u64 = (1 << 53) - 1;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    space_id: String,
    page_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Save {
    space_id: String,
    page_id: String,
    draft_id: Uuid,
    base_revision: u64,
    seq: u64,
    input: HubKnowledgeUpsertInput,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Clear {
    space_id: String,
    page_id: String,
    draft_id: Uuid,
    seq: u64,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    draft_id: Uuid,
    seq: u64,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct List {
    drafts: Vec<Draft>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Draft {
    draft_id: Uuid,
    base_revision: u64,
    seq: u64,
    updated_at: u64,
    input: HubKnowledgeUpsertInput,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    owner: String,
    seq: u64,
    digest: String,
    draft: Option<Draft>,
}
#[derive(Serialize, Deserialize)]
struct Store {
    space: String,
    page: String,
    created: u64,
    deleted: u64,
    items: BTreeMap<Uuid, Entry>,
}
impl Store {
    fn save(&self, path: &Path) -> Result<()> {
        let raw = serde_json::to_vec(self).map_err(|_| invalid())?;
        if raw.len() > MAX_BYTES {
            return Err(limit());
        }
        atomic_write_bytes(path, &raw)
    }
}

impl Desktop {
    fn with_drafts<T>(
        &self,
        s: &str,
        space: &str,
        id: &str,
        apply: impl FnOnce(&HubKnowledgePage, &Path, &mut Store, u64) -> Result<T>,
    ) -> Result<T> {
        let (_inner, active) = self.active_space_for_write(s)?;
        if active != space {
            return Err(WorkspaceError::StaleSession.into());
        }
        let state = self.load_hub_state_raw(space)?;
        let p = &state.knowledge_pages[state.knowledge_index(id)?];
        if p.trashed_at.is_some() {
            return Err(missing());
        }
        let deleted = state
            .activities
            .values()
            .filter_map(|a| a.knowledge_deleted(id))
            .max()
            .unwrap_or_default();
        let scope =
            serde_json::to_vec(&(space, id, p.created_at, deleted)).map_err(|_| invalid())?;
        let path = self.root.join("hub-state").join(format!(
            "knowledge-draft-{}.json",
            weave_app::sha256_hex(&scope)
        ));
        let mut store: Store = match fs::symlink_metadata(&path) {
            Ok(m) if m.is_file() && m.len() <= MAX_BYTES as u64 => {
                let bytes = fs::read(&path).map_err(|_| WorkspaceError::StorageError)?;
                serde_json::from_slice(&bytes).map_err(|_| WorkspaceError::StorageError)?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Store {
                space: space.into(),
                page: id.into(),
                created: p.created_at,
                deleted,
                items: BTreeMap::new(),
            },
            _ => return Err(WorkspaceError::StorageError.into()),
        };
        if store.space != space
            || store.page != id
            || store.created != p.created_at
            || store.deleted != deleted
        {
            return Err(invalid());
        }
        apply(p, &path, &mut store, state.revision)
    }

    fn materialize_draft(
        &self,
        space: &str,
        page: &HubKnowledgePage,
        input: &mut HubKnowledgeUpsertInput,
        allow_history: bool,
    ) -> Result<()> {
        if input.id.as_ref().is_some_and(|id| *id != page.id)
            || input
                .cover
                .as_ref()
                .and_then(|x| x.as_deref())
                .is_some_and(|v| !safe_cover(v))
        {
            return Err(invalid());
        }
        input.id = Some(page.id.clone());
        if input
            .content
            .as_ref()
            .is_some_and(|c| c.len() > 2 * 1024 * 1024)
            || input.uploads.len() > assets::MAX_ASSETS
        {
            return Err(limit());
        }
        let mut uploaded = BTreeSet::new();
        // 缺省块是旧版纯文本草稿，显式空数组才表示清空结构化正文。
        let Some(blocks) = input.blocks.as_mut() else {
            if !input.uploads.is_empty() {
                return Err(invalid());
            }
            return Ok(());
        };
        // 输入中允许暂时清空标题。仅为 G03 的块校验提供占位，原值照存，发布仍走正式校验。
        let title = input.title.as_deref().unwrap_or(&page.title);
        let validation_title = if title.trim().is_empty() && title.chars().count() <= 512 {
            "草稿"
        } else {
            title
        };
        validate_body(
            validation_title,
            blocks,
            input.references.as_deref().unwrap_or_default(),
        )?;
        // 仅从本页当前块或本页有记录的历史块取字节，不能把任意私有键当读权限。
        let mut snapshots = Vec::new();
        for blocks in std::iter::once(&page.blocks).chain(
            page.versions
                .iter()
                .filter(|_| allow_history)
                .map(|v| &v.blocks),
        ) {
            let mut ids = BTreeMap::new();
            inspect(blocks, 1, &mut ids)?;
            snapshots.push(ids);
        }
        walk_draft(blocks, &mut input.uploads, &mut uploaded, |b| {
            let key = b.attachment_path.as_deref().ok_or_else(invalid)?;
            if key.len() != 64 || !key.bytes().all(|x| x.is_ascii_hexdigit()) {
                return Err(invalid());
            }
            if snapshots
                .iter()
                .filter_map(|ids| ids.get(b.id.as_str()))
                .any(|prior| {
                    prior.attachment_path == b.attachment_path
                        && prior.block_type == b.block_type
                        && prior.attachment_mime == b.attachment_mime
                })
            {
                return Ok(self.read_knowledge_asset(space, &page.id, b).ok());
            }
            if !allow_history {
                return Err(invalid());
            }
            Ok(None)
        })
    }
    pub fn knowledge_draft_save(&self, s: &str, q: Save) -> Result<Saved> {
        let Save {
            space_id,
            page_id,
            draft_id,
            seq,
            base_revision,
            mut input,
        } = q;
        if seq == 0 || seq > MAX_SEQ || draft_id.is_nil() {
            return Err(invalid());
        }
        let owner =
            weave_app::sha256_hex(&serde_json::to_vec(&(s, &self.label)).map_err(|_| invalid())?);
        let digest = weave_app::sha256_hex(
            &serde_json::to_vec(&(base_revision, &input)).map_err(|_| invalid())?,
        );
        self.with_drafts(s, &space_id, &page_id, |page, path, store, revision| {
            if base_revision > revision || (store.deleted != 0 && base_revision <= store.deleted) {
                return Err(WorkspaceError::StaleRevision.into());
            }
            let result = Saved { draft_id, seq };
            if let Some(prior) = store.items.get(&draft_id) {
                if prior.owner != owner
                    || seq < prior.seq
                    || (seq == prior.seq && prior.draft.is_none())
                {
                    return Err(WorkspaceError::StaleRevision.into());
                }
                if seq == prior.seq {
                    if prior.digest != digest {
                        return Err(Error::Query {
                            code: "OPERATION_CONFLICT",
                        });
                    }
                    return Ok(result);
                }
            }
            self.materialize_draft(&space_id, page, &mut input, base_revision < revision)?;
            let draft = Some(Draft {
                draft_id,
                base_revision,
                seq,
                updated_at: now_ms(),
                input,
            });
            if serde_json::to_vec(&draft).map_err(|_| invalid())?.len() > MAX_DRAFT_BYTES {
                return Err(limit());
            }
            store.items.insert(
                draft_id,
                Entry {
                    owner,
                    seq,
                    digest,
                    draft,
                },
            );
            store.save(path)?;
            Ok(result)
        })
    }
    pub fn knowledge_draft_read(&self, s: &str, q: Query) -> Result<List> {
        self.with_drafts(s, &q.space_id, &q.page_id, |page, _, store, _| {
            let mut drafts = Vec::new();
            for (id, entry) in &mut store.items {
                if let Some(mut draft) = entry.draft.take() {
                    if draft.draft_id != *id || entry.seq != draft.seq {
                        return Err(invalid());
                    }
                    self.materialize_draft(&q.space_id, page, &mut draft.input, false)?;
                    drafts.push(draft);
                }
            }
            drafts.sort_by_key(|d| std::cmp::Reverse(d.updated_at));
            Ok(List { drafts })
        })
    }
    pub fn knowledge_draft_clear(&self, s: &str, q: Clear) -> Result<bool> {
        self.with_drafts(s, &q.space_id, &q.page_id, |_, path, store, _| {
            let entry = store.items.get_mut(&q.draft_id).ok_or_else(missing)?;
            if entry.seq != q.seq {
                return Err(WorkspaceError::StaleRevision.into());
            }
            entry.draft = None;
            store.save(path)?;
            Ok(true)
        })
    }
}

fn walk_draft(
    blocks: &mut [Block],
    uploads: &mut Vec<Upload>,
    uploaded: &mut BTreeSet<String>,
    read: impl Fn(&Block) -> Result<Option<String>>,
) -> Result<()> {
    let mut budget = assets::Budget::default();
    assets::walk(blocks, &mut |b| {
        if !assets::media(b)? {
            return Ok(());
        }
        if b.attachment_path.is_some() {
            let data = read(b)?;
            b.attachment_path = None;
            let Some(data_base64) = data else {
                b.block_type = BlockType::Paragraph;
                b.attachment_name = None;
                b.attachment_mime = None;
                b.text = format!("（附件失联）{}", b.text);
                return Ok(());
            };
            uploads.push(Upload {
                block_id: b.id.clone(),
                data_base64,
            });
        }
        let upload = uploads
            .iter()
            .find(|u| u.block_id == b.id)
            .ok_or_else(invalid)?;
        budget.charge(upload.data_base64.len())?;
        assets::decode(b, upload.data_base64.clone())?;
        uploaded.insert(b.id.clone());
        Ok(())
    })?;
    if uploaded.len() != uploads.len() {
        return Err(invalid());
    }
    Ok(())
}
