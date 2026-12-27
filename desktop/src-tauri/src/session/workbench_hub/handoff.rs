//! 离线交接只交换用户选择的公开投影。包号和摘要校验数据一致性，不代表对端身份。
use super::*;
use targets::delivery::handoff as files;
use weave_app::{graph::private_image::ImageScope, sha256_hex};
mod incoming;
mod recovery;
mod relationships;
pub use recovery::Abandon;
mod outgoing;
mod pending;
pub(super) use pending::recover;
mod save;
#[cfg(test)]
mod tests;
mod wire;
pub use incoming::{Applied, Apply, ImportQuery};
pub use outgoing::{Query, ReceiptQuery};
pub use save::{AttachmentExport, Export, Saved};
use wire::*;
pub use wire::{Mode, Preview};
pub(super) const FILE_LIMIT: usize = 4 * 1024 * 1024;
pub(super) const TOTAL_LIMIT: usize = 12 * 1024 * 1024;
const PACKAGE_LIMIT: usize = 24 * 1024 * 1024;
const ITEM_LIMIT: usize = 500;
fn fault(code: &'static str) -> Error {
    Error::Query { code }
}
fn invalid() -> Error {
    fault("INVALID_INPUT")
}
pub(super) fn restricted() -> Error {
    fault("HANDOFF_RESTRICTED")
}
pub(super) fn limit() -> Error {
    fault("HANDOFF_LIMIT")
}
fn stale() -> Error {
    WorkspaceError::StaleRevision.into()
}
fn base_err() -> Error {
    fault("HANDOFF_BASE_MISMATCH")
}
fn conflict() -> Error {
    fault("OPERATION_CONFLICT")
}
fn digest(value: impl Serialize) -> Result<String> {
    Ok(sha256_hex(
        &serde_json::to_vec(&value).map_err(|_| invalid())?,
    ))
}
fn uuid() -> String {
    Uuid::new_v4().to_string()
}

#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Ledger {
    records: BTreeMap<String, Record>,
    // 每份已接受任务按原始摘要只留一次投影，附件仅留元数据，不复制内容。
    #[serde(default)]
    tasks: BTreeMap<String, Row>,
    results: BTreeMap<String, Outcome>,
    #[serde(default)]
    head: Option<String>,
    #[serde(default)]
    checkpoints: BTreeMap<String, recovery::Checkpoint>,
    #[serde(default)]
    pending: BTreeMap<String, recovery::Dispatch>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Outcome {
    package_id: String,
    file_name: Option<String>,
    already_imported: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Record {
    sent: bool,
    kind: Mode,
    base_package_id: Option<String>,
    receipt_for: Option<String>,
    checksum: String,
    created_at: u64,
    links: BTreeMap<String, Link>,
    changed: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Link {
    kind: Kind,
    id: String,
    created_at: u64,
    source_hash: String,
    local_hash: String,
    files: Vec<Asset>,
    #[serde(default)]
    mapping: Option<LocalMapping>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct LocalMapping {
    #[serde(default)]
    explicit_project: Option<bool>,
    role: Option<String>,
    contact: Option<String>,
    source_project: Option<String>,
    project: Option<(String, u64)>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Asset {
    info: Attachment,
    package_id: String,
    object_id: String,
}
impl Asset {
    fn verify(&self, host: &Desktop, space: &str) -> Result<()> {
        let data = self
            .scope(host, space)
            .read_handoff(&self.object_id)
            .map_err(|_| fault("HANDOFF_CHECKSUM"))?;
        if data.len() != self.info.size || sha256_hex(&data) != self.info.sha256 {
            return Err(fault("HANDOFF_CHECKSUM"));
        }
        Ok(())
    }
    fn scope<'a>(&'a self, h: &'a Desktop, space: &'a str) -> ImageScope<'a> {
        ImageScope {
            root: &h.root,
            space,
            project: &self.package_id,
            card: &self.info.id,
        }
    }
}
impl Link {
    fn current(&self, st: &HubState) -> Option<(String, String)> {
        macro_rules! find {
            ($field:ident,$title:ident) => {{
                let item = st
                    .$field
                    .iter()
                    .find(|i| i.id == self.id && i.created_at == self.created_at)?;
                Some((item.$title.clone(), digest(item).ok()?))
            }};
        }
        match self.kind {
            Kind::Task => find!(todos, title),
            Kind::Project => {
                let p = st
                    .projects
                    .iter()
                    .find(|p| p.id == self.id && p.created_at == self.created_at)?;
                // 仅核对交接会写入的字段，打开时间、进度及本地活动不构成冲突。
                // 老版本保存的是项目全量摘要；仍能匹配时继续接受。
                let hash = if self.local_hash.len() == 64 && digest(p).ok()? == self.local_hash {
                    self.local_hash.clone()
                } else {
                    format!(
                        "project:{}",
                        digest((
                            &p.name,
                            &p.code,
                            &p.project_type,
                            &p.start_date,
                            &p.due_date
                        ))
                        .ok()?
                    )
                };
                Some((p.name.clone(), hash))
            }
            Kind::Library => find!(library_items, title),
            Kind::Knowledge => {
                if st
                    .knowledge_pages
                    .iter()
                    .any(|i| i.id == self.id && i.trashed_at.is_some())
                {
                    return None;
                }
                find!(knowledge_pages, title)
            }
        }
    }
}
impl Ledger {
    fn baseline(&self, id: &str, sent: bool) -> Result<&Record> {
        self.records
            .get(id)
            .filter(|r| {
                r.sent == sent
                    && r.kind != Mode::Receipt
                    && !self
                        .pending
                        .values()
                        .any(|p| p.record.base_package_id.as_deref() == Some(id))
                    && !self
                        .records
                        .values()
                        .any(|v| v.sent == sent && v.base_package_id.as_deref() == Some(id))
            })
            .ok_or_else(base_err)
    }
}
enum Intent {
    Send(outgoing::Selection),
    Receive {
        package: Envelope,
        mapping: incoming::Mapping,
    },
}
pub(in crate::session) struct Ticket {
    session: String,
    space: String,
    revision: u64,
    preview: Preview,
    checksum: String,
    intent: Intent,
}
impl Ticket {
    fn check(&self, s: &str, st: &HubState, id: &str) -> Result<()> {
        if self.session != s
            || self.space != st.space_id
            || self.revision != st.revision
            || self.preview.preview_id != id
        {
            return Err(stale());
        }
        Ok(())
    }
}
fn state(h: &Desktop, s: &str, space: &str, rev: u64) -> Result<HubState> {
    let mut inner = h.active(s)?;
    if inner.store()?.current()?.active_id != space {
        return Err(WorkspaceError::StaleSession.into());
    }
    let st = h.load_hub_state_raw(space)?;
    if st.revision != rev {
        return Err(stale());
    }
    Ok(st)
}
fn operation(
    st: &HubState,
    g: &HubWriteGuard,
    action: &str,
    params: &impl Serialize,
) -> Result<(String, Option<Outcome>)> {
    if g.space_id != st.space_id {
        return Err(WorkspaceError::StaleSession.into());
    }
    if g.operation_id.is_empty()
        || g.operation_id.len() > 128
        || !g
            .operation_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_:.".contains(&b))
    {
        return Err(invalid());
    }
    let hash = digest((&g.space_id, g.expected_revision, action, params))?;
    if st
        .handoff
        .checkpoints
        .values()
        .any(|c| c.suspended.is_some() && c.operation == g.operation_id)
        || st.transfers.values().any(|b| b.reserves(&g.operation_id))
    {
        return Err(conflict());
    }
    if let Some(prior) = st.operations.get(&g.operation_id) {
        if prior.request_sha256 != hash {
            return Err(conflict());
        }
        return Ok((
            hash,
            Some(
                st.handoff
                    .results
                    .get(&g.operation_id)
                    .ok_or_else(conflict)?
                    .clone(),
            ),
        ));
    }
    if st.revision != g.expected_revision {
        return Err(stale());
    }
    Ok((hash, None))
}
fn record(st: &mut HubState, g: &HubWriteGuard, hash: String, outcome: Outcome) {
    st.operations.insert(
        g.operation_id.clone(),
        HubWriteReceipt {
            request_sha256: hash,
            revision: st.revision + 1,
        },
    );
    st.handoff.results.insert(g.operation_id.clone(), outcome);
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryQuery {
    space_id: String,
    expected_revision: u64,
}
#[derive(Serialize)]
pub struct History {
    entries: Vec<Entry>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    pending: bool,
    rolled_back: bool,
    package_id: String,
    kind: Mode,
    base_package_id: Option<String>,
    receipt_for: Option<String>,
    direction: &'static str,
    created_at: u64,
    items: Vec<HistoryItem>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HistoryItem {
    key: String,
    kind: Kind,
    title: String,
    local_id: Option<String>,
    attachments: Vec<Attachment>,
}
impl Desktop {
    pub fn hub_handoff_history(&self, s: &str, q: HistoryQuery) -> Result<History> {
        let st = state(self, s, &q.space_id, q.expected_revision)?;
        let mut entries = Vec::new();
        let mut all: BTreeMap<_, _> = st
            .handoff
            .records
            .iter()
            .map(|(id, r)| (id, (r, false, false)))
            .collect();
        for (id, p) in &st.handoff.pending {
            all.insert(id, (&p.record, true, false));
        }
        for c in st.handoff.checkpoints.values() {
            if let Some(r) = &c.suspended {
                all.entry(&c.package).or_insert((r, false, true));
            }
        }
        for (id, (r, pending, rolled_back)) in all {
            let items = r
                .changed
                .iter()
                .filter_map(|k| {
                    let v = r.links.get(k)?;
                    let current = (!rolled_back && !pending).then(|| v.current(&st)).flatten();
                    Some(HistoryItem {
                        key: k.clone(),
                        kind: v.kind,
                        local_id: current.as_ref().map(|_| v.id.clone()),
                        attachments: if current.is_some() && !r.sent {
                            v.files.iter().map(|a| a.info.clone()).collect()
                        } else {
                            vec![]
                        },
                        title: current.map(|p| p.0).unwrap_or_default(),
                    })
                })
                .collect();
            entries.push(Entry {
                pending,
                rolled_back,
                package_id: id.clone(),
                kind: r.kind,
                base_package_id: r.base_package_id.clone(),
                receipt_for: r.receipt_for.clone(),
                direction: if r.sent { "sent" } else { "received" },
                created_at: r.created_at,
                items,
            });
        }
        entries.sort_by_key(|r| std::cmp::Reverse(r.created_at));
        Ok(History { entries })
    }
}
