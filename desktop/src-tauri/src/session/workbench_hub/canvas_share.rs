//! L35 的公开投影和本机选择分离，单文件只使用重新编号的公开节点。
use super::*;
use weave_app::templates::Visibility;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Scope {
    All,
    Branch,
    Selection,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    space_id: String,
    expected_revision: u64,
    project_id: String,
    scope: Scope,
    #[serde(default)]
    keys: Vec<String>,
    #[serde(default)]
    visible_keys: Vec<String>,
    #[serde(default)]
    exclude_keys: Vec<String>,
    #[serde(default)]
    mask_keys: Vec<String>,
}

#[derive(Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    preview_id: Uuid,
    suggested_name: &'static str,
    can_export: bool,
    #[serde(flatten)]
    data: Projection,
}
#[derive(Serialize, Default, PartialEq, Eq)]
struct Projection {
    #[serde(skip)]
    proofs: Vec<String>,
    nodes: Vec<Node>,
    links: Vec<Link>,
    exclusions: Vec<Exclusion>,
    warnings: Vec<&'static str>,
}
#[derive(Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct Node {
    source_key: String,
    id: String,
    parent_id: Option<String>,
    kind: &'static str,
    title: String,
    content: String,
    masked: bool,
}
#[derive(Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct Link {
    from_id: String,
    to_id: String,
    label: String,
}
#[derive(Serialize, PartialEq, Eq)]
struct Exclusion {
    reason: &'static str,
    count: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Export {
    preview_id: Uuid,
}

mod files;
mod html;
mod projection;
use std::collections::VecDeque;
const NAME: &str = "画布分享.html";
const MAX_NODES: usize = 2000;
const MAX_BYTES: usize = 2 * 1024 * 1024;

#[derive(Default)]
pub(in crate::session) struct Cache {
    issued: Option<Arc<Issued>>,
    receipts: VecDeque<Receipt>,
}
struct Issued {
    session: String,
    id: Uuid,
    query: Query,
    digest: String,
}
struct Receipt {
    id: Uuid,
    guard: HubWriteGuard,
    saved: reports::Saved,
}

fn fault(code: &'static str) -> Error {
    Error::Query { code }
}
fn stale() -> Error {
    WorkspaceError::StaleRevision.into()
}

impl Desktop {
    fn share_data(&self, s: &str, inner: &mut Inner, q: &Query) -> Result<(Projection, String)> {
        if inner.store()?.current()?.active_id != q.space_id {
            return Err(WorkspaceError::StaleSession.into());
        }
        let mut st = self.load_hub_state_raw(&q.space_id)?;
        if st.revision != q.expected_revision {
            return Err(stale());
        }
        unique_target(st.projects.iter_mut().filter(|p| p.id == q.project_id))?
            .canvas_meta
            .prepare_share_visibility();
        let p = unique_target(st.projects.iter().filter(|p| p.id == q.project_id))?;
        let data = projection::build(self, s, inner, &st, p, q)?;
        let bytes =
            serde_json::to_vec(&(&data, &data.proofs)).map_err(|_| fault("INVALID_INPUT"))?;
        if bytes.len() > MAX_BYTES {
            return Err(fault("REPORT_TOO_LARGE"));
        }
        Ok((data, weave_app::sha256_hex(&bytes)))
    }

    pub fn hub_canvas_share_preview(&self, s: &str, query: Query) -> Result<Preview> {
        let mut inner = self.active(s)?;
        inner.window(&self.label)?.canvas_share.issued = None;
        let (data, digest) = self.share_data(s, &mut inner, &query)?;
        let preview_id = Uuid::new_v4();
        let can_export = !data.nodes.is_empty();
        if can_export {
            inner.window(&self.label)?.canvas_share.issued = Some(Arc::new(Issued {
                session: s.into(),
                id: preview_id,
                query,
                digest,
            }));
        }
        Ok(Preview {
            preview_id,
            suggested_name: NAME,
            can_export,
            data,
        })
    }

    fn share_receipt(
        &self,
        inner: &mut Inner,
        s: &str,
        input: &Export,
        g: &HubWriteGuard,
    ) -> Result<std::result::Result<(Arc<Issued>, Projection), reports::Saved>> {
        if g.operation_id.is_empty()
            || g.operation_id.len() > 128
            || !g
                .operation_id
                .bytes()
                .all(|v| v.is_ascii_alphanumeric() || b"-_:.".contains(&v))
        {
            return Err(fault("INVALID_INPUT"));
        }
        let cache = &inner.window(&self.label)?.canvas_share;
        if let Some(r) = cache
            .receipts
            .iter()
            .find(|r| r.guard.operation_id == g.operation_id)
        {
            if r.id != input.preview_id
                || r.guard.space_id != g.space_id
                || r.guard.expected_revision != g.expected_revision
            {
                return Err(fault("OPERATION_CONFLICT"));
            }
            return Ok(Err(r.saved.clone()));
        }
        let issued = cache.issued.clone().ok_or_else(stale)?;
        if issued.id != input.preview_id
            || issued.session != s
            || issued.query.space_id != g.space_id
            || issued.query.expected_revision != g.expected_revision
        {
            return Err(stale());
        }
        let (data, digest) = self.share_data(s, inner, &issued.query)?;
        if digest != issued.digest {
            return Err(stale());
        }
        let st = self.load_hub_state_raw(&g.space_id)?;
        if st.operations.contains_key(&g.operation_id)
            || st.transfers.values().any(|b| b.reserves(&g.operation_id))
        {
            return Err(fault("OPERATION_CONFLICT"));
        }
        Ok(Ok((issued, data)))
    }

    pub fn hub_canvas_share_check(
        &self,
        s: &str,
        input: &Export,
        g: &HubWriteGuard,
    ) -> Result<std::result::Result<(String, &'static str), reports::Saved>> {
        let (mut inner, space) = self.active_space_for_write(s)?;
        if g.space_id != space {
            return Err(WorkspaceError::StaleSession.into());
        }
        Ok(self
            .share_receipt(&mut inner, s, input, g)?
            .map(|_| (NAME.into(), "html")))
    }

    pub fn hub_canvas_share_export_to(
        &self,
        s: &str,
        input: &Export,
        guard: &HubWriteGuard,
        dest: &Path,
    ) -> Result<reports::Saved> {
        let (mut inner, space) = self.active_space_for_write(s)?;
        if guard.space_id != space {
            return Err(WorkspaceError::StaleSession.into());
        }
        let (issued, data) = match self.share_receipt(&mut inner, s, input, guard)? {
            Ok(item) => item,
            Err(saved) => return Ok(saved),
        };
        let bytes = html::render(&data)?;
        let saved = reports::publish(&self.root, dest, "html", bytes.as_bytes(), || {
            let (_, digest) = self.share_data(s, &mut inner, &issued.query)?;
            if digest != issued.digest {
                return Err(stale());
            }
            Ok(())
        })?;
        let cache = &mut inner.window(&self.label)?.canvas_share;
        cache.issued = None;
        if cache.receipts.len() >= 64 {
            cache.receipts.pop_front();
        }
        cache.receipts.push_back(Receipt {
            id: input.preview_id,
            guard: guard.clone(),
            saved: saved.clone(),
        });
        Ok(saved)
    }
}
