//! 交付只从已授权且已核验的工作台身份生成副本。
use super::*;
#[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
mod tests;
use canvas::Endpoint;
use std::collections::HashSet;
use weave_app::{
    browser::{PackageProof, TransferDir},
    delivery::OutputMode,
    first_save::versions::Group,
    sha256_hex,
};
mod apply;
mod check;
pub(in crate::session::workbench_hub) mod handoff;
mod peers;
mod privacy;
pub mod process;
mod source;
pub use check::{Check, Difference, List, Pair, Report};
const LIMIT: usize = 100;
const MIB: u64 = 1024 * 1024;
fn fault(code: &'static str) -> Error {
    Error::Query { code }
}
fn invalid() -> Error {
    fault("INVALID_INPUT")
}
fn stale() -> Error {
    WorkspaceError::StaleRevision.into()
}
fn digest(value: impl Serialize) -> Result<String> {
    Ok(sha256_hex(
        &serde_json::to_vec(&value).map_err(|_| WorkspaceError::StorageError)?,
    ))
}
fn valid_name(n: &str) -> bool {
    !n.starts_with('.') && n.trim() == n && weave_app::file_ops::validate_entry_name(n).is_ok()
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    space_id: String,
    project_id: String,
    folder_id: Option<String>,
    expected_revision: u64,
    selection: Vec<Endpoint>,
    destination: Endpoint,
    recipient: String,
    purpose: String,
    #[serde(default)]
    notes: String,
    output_name: String,
    mode: OutputMode,
    #[serde(default)]
    exclude: Vec<String>,
    #[serde(default)]
    baseline: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub(super) delivery_id: String,
    pub(super) project_id: String,
    pub(super) recipient: String,
    pub(super) purpose: String,
    notes: String,
    mode: OutputMode,
    pub(super) output_name: String,
    pub(super) created_at: u64,
    count: usize,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::session::workbench_hub) struct Record {
    pub(super) summary: Summary,
    destination: TodoTarget,
    destination_key: String,
    package: PackageProof,
    items: Vec<Sent>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Sent {
    target: TodoTarget,
    output_name: String,
    size: u64,
    sha256: String,
    group_id: Option<String>,
    final_id: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    stable_id: String,
    folder_id: String,
    rel_path: Option<Vec<String>>,
    output_name: Option<String>,
    size: Option<u64>,
    sha256: Option<String>,
    group_id: Option<String>,
    final_id: Option<String>,
    blocked_reason: Option<&'static str>,
    #[serde(skip)]
    proof: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    preview_id: String,
    can_apply: bool,
    mode: OutputMode,
    output_name: String,
    items: Vec<Item>,
    risks: Vec<&'static str>,
    #[serde(skip)]
    destination_key: String,
    #[serde(skip)]
    group_proof: String,
}
#[derive(Clone)]
pub(in crate::session) struct Issued {
    query: Query,
    preview: Preview,
}
struct Prepared {
    baseline: Option<u64>,
    peers: peers::Peers,
    roots: BTreeMap<String, source::Root>,
    dest: TransferDir,
    dest_path: Vec<String>,
    preview: Preview,
    entries: BTreeMap<String, Vec<u8>>,
}
impl Query {
    fn output(&self) -> String {
        if self.mode == OutputMode::Zip && !self.output_name.to_ascii_lowercase().ends_with(".zip")
        {
            format!("{}.zip", self.output_name)
        } else {
            self.output_name.clone()
        }
    }
    fn validate(&self) -> Result<()> {
        let valid_text = |t: &str| {
            !t.trim().is_empty() && t.chars().count() <= 128 && !t.chars().any(char::is_control)
        };
        if self.selection.is_empty()
            || self.selection.len() > LIMIT
            || self.exclude.len() > LIMIT
            || self.destination.target.kind != TargetKind::Folder
            || !valid_text(&self.recipient)
            || !valid_text(&self.purpose)
            || self.notes.chars().count() > 2048
            || !valid_name(&self.output())
            || !valid_name(&self.output_name)
            || self
                .folder_id
                .as_ref()
                .is_some_and(|f| !self.selection.iter().any(|e| &e.target.folder_id == f))
        {
            return Err(invalid());
        }
        let mut ids = HashSet::new();
        for e in self.selection.iter().chain([&self.destination]) {
            if e.target.project_id != self.project_id
                || e.target.space_id != self.space_id
                || e.catalog_revision.as_ref().is_none_or(String::is_empty)
                || !ids.insert(&e.target.stable_id)
            {
                return Err(invalid());
            }
        }
        Ok(())
    }
}
impl Desktop {
    fn delivery_state(
        &self,
        s: &str,
        space: &str,
        project: &str,
        revision: u64,
    ) -> Result<HubState> {
        let mut inner = self.active(s)?;
        if inner.store()?.current()?.active_id != space {
            return Err(WorkspaceError::StaleSession.into());
        }
        let mut state = self.load_hub_state_raw(space)?;
        if state.revision != revision {
            return Err(stale());
        }
        unique_target(state.projects.iter_mut().filter(|p| p.id == project))?
            .canvas_meta
            .prepare_share_visibility();
        Ok(state)
    }
    pub fn hub_delivery_preview(&self, s: &str, q: Query) -> Result<Preview> {
        q.validate()?;
        let plan = self.prepare_delivery_package(s, &q, Uuid::new_v4().to_string())?;
        let mut inner = self.active(s)?;
        plan.validate(self, s, &mut inner)?;
        inner.window(&self.label)?.delivery_preview = Some(Issued {
            query: q,
            preview: plan.preview.clone(),
        });
        Ok(plan.preview)
    }
}

impl Record {
    pub(in super::super) fn request_activity(&self, access: &mut activity_access::Access<'_>) {
        access.request(&self.destination);
        for item in &self.items {
            access.request(&item.target);
        }
    }
    pub(in super::super) fn visible_in_activity(
        &self,
        access: &mut activity_access::Access<'_>,
    ) -> bool {
        let Some(parent) = access.target(&self.destination) else {
            return false;
        };
        self.items
            .iter()
            .all(|item| access.target(&item.target).is_some())
            && check::package_paths(
                &parent,
                &self.summary.output_name,
                self.summary.mode,
                self.items.iter().map(|x| x.output_name.as_str()),
            )
            .iter()
            .all(|path| access.route(&self.destination.folder_id, path, false))
    }
}
