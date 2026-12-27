//! 本机目录导入。选择器只下发一次预检所需的窗口令牌。来源凭据不进数据包和 IPC。
use super::*;
use weave_app::browser::{
    library::{scan_library, ScanError, Source},
    PackageProof, TransferDir,
};

pub(super) const RESERVED: &str = "\0lib-origin:";
mod apply;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub mod drop;
mod managed;
#[cfg(test)]
mod tests;
fn fault(code: &'static str) -> Error {
    Error::Query { code }
}
fn invalid() -> Error {
    fault("INVALID_INPUT")
}
fn stale() -> Error {
    WorkspaceError::StaleRevision.into()
}
fn check(st: &HubState, space: &str, revision: u64) -> Result<()> {
    if st.space_id != space {
        return Err(WorkspaceError::StaleSession.into());
    }
    if st.revision != revision {
        return Err(stale());
    }
    Ok(())
}
#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Purpose {
    Source,
    Managed,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PickQuery {
    space_id: String,
    expected_revision: u64,
    purpose: Purpose,
    #[serde(default)]
    pub drop: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pick {
    pick_id: String,
    name: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    space_id: String,
    expected_revision: u64,
    source_pick_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourcesQuery {
    space_id: String,
    expected_revision: u64,
    item_id: String,
}
#[derive(Clone)]
struct Grant {
    id: String,
    path: PathBuf,
    key: String,
    name: String,
    space: String,
    revision: u64,
}
impl Grant {
    fn validate(&self, id: &str, state: &HubState) -> Result<()> {
        if self.id != id {
            return Err(fault("UNBOUND"));
        }
        check(state, &self.space, self.revision)
    }
    fn entry(&self, item_id: &str) -> String {
        format!("{RESERVED}{}:{item_id}", self.id)
    }
}
#[derive(Default)]
pub struct Picks {
    reads: Arc<()>,
    epoch: Arc<()>,
    source: Option<Grant>,
    managed: Option<Grant>,
    issued: Option<Issued>,
}
#[derive(Clone)]
struct Issued {
    id: String,
    root: Grant,
    files: BTreeMap<String, Source>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    preview_id: String,
    source_name: String,
    types: Vec<HubLibraryType>,
    ignored: usize,
    items: Vec<Row>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    row_id: String,
    rel_path: Vec<String>,
    size: u64,
    title: String,
    code: String,
    type_id: String,
    duplicate_of: Option<String>,
    existing_item_id: Option<String>,
    same_name_conflict: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Input {
    preview_id: String,
    managed_pick_id: Option<String>,
    #[serde(default)]
    project_ids: Vec<String>,
    items: Vec<Choice>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Choice {
    row_id: String,
    title: String,
    code: String,
    type_id: String,
    #[serde(default = "default_storage_mode")]
    storage_mode: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct Receipt {
    row_id: String,
    item_id: String,
    status: String,
}
#[derive(Debug, Serialize)]
pub struct Reply {
    state: HubState,
    items: Vec<Receipt>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Origin {
    path_id: String,
    name: String,
    key: String,
    file: Source,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Managed {
    path_id: String,
    name: String,
    key: String,
    batch: String,
    entry: String,
    proof_id: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Record {
    created_at: u64,
    digest: String,
    sources: Vec<Origin>,
    managed: Option<Managed>,
}
#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Ledger {
    records: BTreeMap<String, Record>,
    proofs: BTreeMap<String, PackageProof>,
    receipts: BTreeMap<String, Vec<Receipt>>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Location {
    root_name: String,
    rel_path: Vec<String>,
    status: &'static str,
}
#[derive(Debug, Serialize, Default)]
pub struct Sources {
    sources: Vec<Location>,
    managed: Option<Location>,
}

pub(super) fn categories(st: &HubState) -> Vec<HubLibraryType> {
    let mut list = st.library_types.clone();
    for t in default_library_types().into_iter().chain(
        [
            ("law", "法规"),
            ("technical", "技术资料"),
            ("papers", "论文"),
            ("finance", "财务"),
            ("cases", "案例"),
        ]
        .into_iter()
        .map(|(id, name)| HubLibraryType {
            id: format!("type-{id}"),
            name: name.into(),
            icon: "book".into(),
            subcategories: vec![],
        }),
    ) {
        if !list.iter().any(|x| x.id == t.id) {
            list.push(t)
        }
    }
    list
}
fn infer(file: &Source) -> (String, String, String) {
    let name = file.parts.last().unwrap();
    let stem = Path::new(name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(name);
    let (code, title) = weave_app::browser::library::split_code(stem);
    let path = file.parts.join("/");
    let category = if !code.is_empty() {
        "standards"
    } else {
        [
            ("规范", "standards"),
            ("标准", "standards"),
            ("合同", "contracts"),
            ("财务", "finance"),
            ("法规", "law"),
            ("条例", "law"),
            ("技术", "technical"),
            ("产品", "products"),
            ("论文", "papers"),
            ("案例", "cases"),
            ("素材", "media"),
            ("模板", "templates"),
        ]
        .into_iter()
        .find(|(hint, _)| path.contains(hint))
        .map_or("other", |(_, id)| id)
    };
    (
        title.to_owned(),
        code.to_owned(),
        format!("type-{category}"),
    )
}
impl Desktop {
    pub fn hub_register_library_pick(&self, s: &str, q: PickQuery, path: PathBuf) -> Result<Pick> {
        let (mut inner, space) = self.active_space_for_write(s)?;
        let state = self.load_hub_state_raw(&space)?;
        check(&state, &q.space_id, q.expected_revision)?;
        if fs::symlink_metadata(&path).is_ok_and(|m| m.is_symlink()) {
            return Err(BrowseError::LinkBlocked.into());
        }
        let path = path.canonicalize().map_err(BrowseError::from)?;
        let private = self.root.canonicalize().map_err(BrowseError::from)?;
        if path.starts_with(&private) || private.starts_with(&path) {
            return Err(BrowseError::AccessDenied.into());
        }
        let name = path
            .file_name()
            .and_then(|v| v.to_str())
            .filter(|n| !n.starts_with('.') && !n.contains(char::is_control))
            .ok_or_else(invalid)?
            .to_owned();
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        Browser::require_local_root(&path)?;
        let key = Browser::probe_root(&path)?;
        if q.purpose == Purpose::Managed {
            TransferDir::open(&path, &key, &[])?;
        }
        let id = Uuid::new_v4().to_string();
        let grant = Grant {
            id: id.clone(),
            name: name.clone(),
            path,
            key,
            space,
            revision: state.revision,
        };
        let picks = &mut inner.window(&self.label)?.library_picks;
        picks.epoch = Arc::default();
        match q.purpose {
            Purpose::Source => {
                picks.source = Some(grant);
                picks.issued = None;
            }
            Purpose::Managed => picks.managed = Some(grant),
        }
        Ok(Pick { pick_id: id, name })
    }
    pub fn hub_library_import_preview(&self, s: &str, q: Query) -> Result<Preview> {
        let (mut inner, space) = self.active_space_for_write(s)?;
        let state = self.load_hub_state_raw(&space)?;
        check(&state, &q.space_id, q.expected_revision)?;
        let root = inner
            .window(&self.label)?
            .library_picks
            .source
            .clone()
            .ok_or_else(|| fault("UNBOUND"))?;
        root.validate(&q.source_pick_id, &state)?;
        drop(inner);
        let (files, ignored) = scan_library(
            &root.path,
            &root.key,
            |n, d| !should_hide_entry(n, d, &state.prefs.file_display),
            || {
                self.active(s).is_ok_and(|mut i| {
                    i.window(&self.label).is_ok_and(|w| {
                        w.library_picks
                            .source
                            .as_ref()
                            .is_some_and(|v| v.id == root.id)
                    })
                })
            },
        )
        .map_err(|error| match error {
            ScanError::Limit => fault("LIBRARY_LIMIT"),
            ScanError::Browse(e) => e.into(),
        })?;
        let mut names = BTreeMap::<String, BTreeSet<&str>>::new();
        let mut existing = BTreeMap::new();
        for (id, record) in &state.library_import.records {
            existing.insert(&record.digest, id);
            for src in &record.sources {
                names
                    .entry(TransferDir::name_key(src.file.parts.last().unwrap()))
                    .or_default()
                    .insert(&record.digest);
            }
        }
        for f in &files {
            names
                .entry(TransferDir::name_key(f.parts.last().unwrap()))
                .or_default()
                .insert(&f.digest);
        }
        let mut issued = Issued {
            id: Uuid::new_v4().to_string(),
            root: root.clone(),
            files: BTreeMap::new(),
        };
        let mut first = BTreeMap::new();
        let items = files
            .iter()
            .map(|f| {
                let row_id = Uuid::new_v4().to_string();
                let (title, code, type_id) = infer(f);
                let duplicate_of = first.get(&f.digest).cloned();
                first.entry(&f.digest).or_insert_with(|| row_id.clone());
                issued.files.insert(row_id.clone(), f.clone());
                Row {
                    row_id,
                    title,
                    code,
                    type_id,
                    size: f.size,
                    rel_path: f.parts.clone(),
                    duplicate_of,
                    existing_item_id: existing.get(&f.digest).copied().cloned(),
                    same_name_conflict: names[&TransferDir::name_key(f.parts.last().unwrap())]
                        .len()
                        > 1,
                }
            })
            .collect();
        let (mut inner, space) = self.active_space_for_write(s)?;
        check(
            &self.load_hub_state_raw(&space)?,
            &q.space_id,
            q.expected_revision,
        )?;
        let picks = &mut inner.window(&self.label)?.library_picks;
        if !picks.source.as_ref().is_some_and(|g| g.id == root.id)
            || Browser::probe_root(&root.path)? != root.key
        {
            return Err(stale());
        }
        let preview_id = issued.id.clone();
        picks.epoch = Arc::default();
        picks.issued = Some(issued);
        Ok(Preview {
            preview_id,
            source_name: root.name,
            types: categories(&state),
            ignored,
            items,
        })
    }
}

impl Record {
    // 试验版同次选择共用路径键。只拆分账本里已有的授权，绝不从兄弟资料反推路径。
    // 撤权后若工作台发布失败，旧账本也会精确查找本条目的新键。
    fn scope_grants(&mut self, item_id: &str, paths: &mut BTreeMap<String, PathBuf>) {
        for key in self
            .sources
            .iter_mut()
            .map(|v| &mut v.path_id)
            .chain(self.managed.iter_mut().map(|v| &mut v.path_id))
        {
            if key
                .strip_prefix(RESERVED)
                .is_some_and(|suffix| !suffix.contains(':'))
            {
                let scoped = format!("{key}:{item_id}");
                if let Some(path) = paths.get(key).cloned() {
                    paths.entry(scoped.clone()).or_insert(path);
                }
                *key = scoped;
            }
        }
    }
}

impl Ledger {
    pub(super) fn owns(&self, id: &str) -> bool {
        self.records.contains_key(id)
    }
    fn scope_grants(&mut self, paths: &mut BTreeMap<String, PathBuf>) {
        for (id, record) in &mut self.records {
            record.scope_grants(id, paths);
        }
    }
    pub(super) fn forget(&mut self, id: &str, paths: &mut BTreeMap<String, PathBuf>) {
        if self.records.remove(id).is_some() {
            self.scope_grants(paths);
            let active = self.path_ids();
            paths.retain(|key, _| !key.starts_with(RESERVED) || active.contains(key));
        }
    }
    fn path_ids(&self) -> BTreeSet<String> {
        self.records
            .values()
            .flat_map(|r| {
                r.sources
                    .iter()
                    .map(|src| &src.path_id)
                    .chain(r.managed.iter().map(|d| &d.path_id))
            })
            .cloned()
            .collect()
    }
    // 恢复只保留当前仍有权限且创建时间一致的资料。备份中伪造的授权对象全部丢弃。
    pub(super) fn restore(mut self, items: &mut [HubLibraryItem]) -> Result<Self> {
        let mut keep = BTreeSet::new();
        for item in items {
            if let Some(record) = self.records.get(&item.id) {
                if record.created_at != item.created_at || !keep.insert(item.id.clone()) {
                    return Err(invalid());
                }
                item.storage_mode = if record.managed.is_some() {
                    "managed_copy"
                } else {
                    "reference"
                }
                .into();
                item.attached_file_name = record
                    .sources
                    .first()
                    .and_then(|src| src.file.parts.last())
                    .cloned();
            }
        }
        self.records.retain(|id, _| keep.contains(id));
        Ok(self)
    }
}

impl Inner {
    pub(super) fn revoke_library_reads(&mut self) {
        for w in self.windows.values_mut() {
            w.library_picks = Picks::default();
        }
    }
}
impl Managed {
    fn verify(
        &self,
        paths: &BTreeMap<String, PathBuf>,
        proof: &PackageProof,
        active: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> std::result::Result<(), BrowseError> {
        let root = paths.get(&self.path_id).ok_or(BrowseError::VolumeOffline)?;
        let dir = open_destination(root, &self.key, active)?;
        dir.verify_delivery_member(&self.batch, &self.entry, proof)
    }
}
fn open_destination(
    root: &Path,
    key: &str,
    active: Arc<dyn Fn() -> bool + Send + Sync>,
) -> std::result::Result<TransferDir, BrowseError> {
    if !active() || root.canonicalize()?.as_path() != root || Browser::probe_root(root)? != key {
        return Err(BrowseError::AccessDenied);
    }
    TransferDir::open_while(root, key, &[], active)
}
