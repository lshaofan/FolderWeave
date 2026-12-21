//! 项目只携带已被标签、属性或版本组引用的定位证据。普通浏览和建档均不写这份索引。
use super::*;
use crate::{
    browser::catalog::records::{Identity, Record},
    metadata::Catalog,
    project::ProjectError::{InvalidMetadata, StorageChanged},
};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Bindings {
    root: String,
    entries: BTreeMap<String, Binding>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Binding {
    path: Vec<String>,
    identity: Identity,
    links: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    reconnects: Vec<Reconnect>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Reconnect {
    before: String,
    after: String,
    target: String,
    // 来自其他根的断联证据只供用户确认，不能用来认领当前空间的同号文件。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    same_root: bool,
    from: Vec<String>,
    to: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    renamed: Vec<Vec<String>>,
}

#[derive(Default)]
struct PendingSources<'a> {
    // 已共享的项目 ID 只需匹配自身确认链中的前身。原件归还后可能已另有绑定。
    shared: HashMap<&'a String, &'a String>,
    // 本地 ID 只能凭没有歧义且未被当前绑定占用的证据归并。
    local: HashMap<String, Option<&'a String>>,
}

pub(crate) fn valid_path(path: &[String]) -> bool {
    !path.is_empty()
        && path.len() <= 128
        && path.iter().all(|name| {
            !name.is_empty()
                && std::path::Path::new(name).file_name() == Some(name.as_ref())
                && !(cfg!(windows) && name.contains(':'))
                && !name.contains(['/', '\0'])
                && !matches!(name.as_str(), "." | "..")
                && !crate::browser::is_private(name.as_ref())
        })
}

impl Bindings {
    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(crate) fn tracks_version_file(&self, id: &str) -> bool {
        self.entries
            .get(id)
            .is_some_and(|binding| binding.identity.is_file())
    }

    pub(crate) fn tracks(&self, id: &str) -> bool {
        self.entries.contains_key(id)
    }

    pub(crate) fn validate(&self, project: Option<&str>) -> Result<()> {
        if self.is_empty() && self.root.is_empty() {
            return Ok(());
        }
        if project.is_none()
            || self.root.len() != 64
            || !self.root.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(InvalidMetadata);
        }
        let mut seen = std::collections::HashSet::new();
        for (id, item) in &self.entries {
            if !Uuid::try_parse(id).is_ok_and(|uuid| !uuid.is_nil() && uuid.to_string() == *id)
                || !item.identity.reliable()
                || item.links == 0
                || !valid_path(&item.path)
                || item.reconnects.iter().any(|change| {
                    [&change.before, &change.after].into_iter().any(|value| {
                        value.len() != 64 || !value.bytes().all(|c| c.is_ascii_hexdigit())
                    }) || !Uuid::try_parse(&change.target)
                        .is_ok_and(|u| !u.is_nil() && u.to_string() == change.target)
                        || change.target == *id
                        || !valid_path(&change.to)
                        || (!change.from.is_empty() && !valid_path(&change.from))
                        || change.renamed.iter().any(|path| !valid_path(path))
                })
                || !seen.insert((&item.identity, &item.path))
            {
                return Err(InvalidMetadata);
            }
        }
        Ok(())
    }

    // 只追溯本空间尚未采用的同根确认链。原件后来重新出现，不能因曾经被重连而再次被认领。
    fn pending_sources(&self, prior: &[Record]) -> Result<PendingSources<'_>> {
        use crate::browser::graph::GraphFiles;
        let mut pending = PendingSources::default();
        if !self.entries.values().any(|b| !b.reconnects.is_empty()) {
            return Ok(pending);
        }
        let known: HashMap<_, _> = prior
            .iter()
            .filter(|r| self.entries.contains_key(&r.entry.id))
            .map(|r| (&r.entry.id, r))
            .collect();
        let proof = |b: &Binding| {
            GraphFiles::evidence(&Record::seed(
                String::new(),
                vec![],
                b.identity.clone(),
                b.links,
            ))
        };
        for (id, binding) in &self.entries {
            let current = known.get(id);
            if binding.links != 1
                || binding.reconnects.is_empty()
                || current.is_some_and(|r| r.identity == binding.identity)
            {
                continue;
            }
            let adopted = current.map(|r| GraphFiles::evidence(r));
            let terminal = proof(binding);
            let mut expected = &terminal;
            for change in binding.reconnects.iter().rev().take_while(|c| c.same_root) {
                if &change.after != expected {
                    return Err(InvalidMetadata);
                }
                pending
                    .local
                    .entry(change.before.clone())
                    .and_modify(|entry| *entry = None)
                    .or_insert(Some(id));
                if adopted.as_ref() == Some(&change.before) {
                    pending.shared.insert(id, &change.before);
                    break;
                }
                expected = &change.before;
            }
        }
        // 另一条当前绑定仍在使用的证据、同时落入多条历史的证据均不参与自动归并。
        if !pending.local.is_empty() {
            for current in self.entries.values() {
                pending.local.remove(&proof(current));
            }
        }
        Ok(pending)
    }

    // 已在本机跟踪的改名优先。首次在另一空间打开时，才以项目证据作旧快照参与同一匹配算法。
    pub(crate) fn seed(&self, root: &str, prior: &mut Vec<Record>) -> Result<()> {
        if self.root != root || self.entries.is_empty() {
            return Ok(());
        }
        // 工作空间目录可重建。仅消耗本次明确确认过的原身份与目标记录，绝不按名称接管。
        let mut adopted = HashMap::new();
        for (id, binding) in &self.entries {
            if let Some(change) = binding.reconnects.last() {
                if adopted.insert(&change.target, (id, binding)).is_some() {
                    return Err(InvalidMetadata);
                }
            }
        }
        let pending = self.pending_sources(prior)?;
        let mut occurrences = HashMap::<Identity, usize>::new();
        if !pending.local.is_empty() {
            for record in prior.iter() {
                *occurrences.entry(record.identity.clone()).or_default() += 1;
            }
        }
        let mut aliases = HashMap::<String, Vec<String>>::new();
        prior.retain(|record| {
            use crate::browser::graph::GraphFiles;
            if !record.identity.reliable() {
                return true;
            }
            let id = if self.entries.contains_key(&record.entry.id) {
                let Some(&before) = pending.shared.get(&record.entry.id) else {
                    return true;
                };
                if before != &GraphFiles::evidence(record) {
                    return true;
                }
                &record.entry.id
            } else {
                if pending.local.is_empty()
                    || record.hidden
                    || record.links != 1
                    || occurrences.get(&record.identity) != Some(&1)
                {
                    return true;
                }
                let Some(Some(id)) = pending.local.get(&GraphFiles::evidence(record)).copied()
                else {
                    return true;
                };
                id
            };
            // 另一个空间可能数次重连后才重开，旧目录的在位状态不能覆盖项目已确认的身份。
            let local = aliases.entry(id.clone()).or_default();
            if id != &record.entry.id {
                local.push(record.entry.id.clone());
            }
            local.extend(record.space_ids().cloned());
            false
        });
        for record in prior.iter_mut() {
            if let Some((id, binding)) = adopted.get(&record.entry.id) {
                if binding.identity != record.identity || record.space_record_id.is_some() {
                    return Err(InvalidMetadata);
                }
                record.entry.id.clone_from(id);
                record.set_space_ids(aliases.remove(*id).unwrap_or_default());
                record.entry.state = "present".into();
            }
        }
        let mut local: HashMap<_, Vec<_>> = HashMap::new();
        let mut ids = HashMap::new();
        for (index, record) in prior.iter().enumerate() {
            local
                .entry(record.identity.clone())
                .or_default()
                .push(index);
            ids.insert(record.entry.id.clone(), index);
        }
        for (id, binding) in &self.entries {
            if let Some(&index) = ids.get(id) {
                if prior[index].identity != binding.identity {
                    return Err(InvalidMetadata);
                }
                continue;
            }
            if let Some(group) = local.get(&binding.identity) {
                if let Some(&index) = group.iter().find(|&&index| {
                    prior[index].entry.path == binding.path
                        || (group.len() == 1 && prior[index].links == 1 && binding.links == 1)
                }) {
                    if self.entries.contains_key(&prior[index].entry.id) {
                        return Err(InvalidMetadata);
                    }
                    let record = &mut prior[index];
                    let mut local_ids = aliases.remove(id).unwrap_or_default();
                    local_ids.extend(record.space_ids().cloned());
                    if record.space_record_id.is_none() {
                        local_ids.push(record.entry.id.clone());
                    }
                    record.entry.id.clone_from(id);
                    record.set_space_ids(local_ids);
                    continue;
                }
            }
            let mut record = Record::seed(
                id.clone(),
                binding.path.clone(),
                binding.identity.clone(),
                binding.links,
            );
            record.set_space_ids(aliases.remove(id).unwrap_or_default());
            prior.push(record);
        }
        Ok(())
    }
}

pub(crate) struct CatalogContext {
    pub current: ProjectView,
    pub index: Bindings,
    pub temporary: bool,
    pub portable_rules_owner: Option<String>,
}

impl ProjectScope {
    pub(crate) fn catalog_data(&self, root: &AuthorizedRoot) -> Result<CatalogContext> {
        let (view, data) = self.project_data(root)?;
        let temporary = match &view.project {
            Some(p) => self.binding(root, &p.id)?.is_some(),
            None => false,
        };
        let portable_rules_owner = data.as_ref().and_then(|d| d.portable_rules_owner.clone());
        let bindings = data
            .filter(|_| !temporary)
            .and_then(|project| project.metadata)
            .map(|metadata| metadata.bindings)
            .unwrap_or_default();
        Ok(CatalogContext {
            current: view,
            index: bindings,
            temporary,
            portable_rules_owner,
        })
    }
}

impl WorkspaceStore {
    pub(crate) fn bind_catalog_records(
        &mut self,
        session: &str,
        root: &AuthorizedRoot,
        project: &str,
        catalog: &mut Catalog,
        snapshots: Option<&crate::snapshots::SnapshotCatalog>,
    ) -> Result<()> {
        let mut ids = catalog.referenced_records(project);
        if let Some(snapshots) = snapshots {
            ids.extend(snapshots.referenced_records().cloned());
        }
        let bindings = &mut catalog.bindings;
        if !bindings.entries.is_empty() && bindings.root != root.key {
            return Err(StorageChanged);
        }
        bindings
            .entries
            .retain(|id, item| ids.contains(id) || !item.reconnects.is_empty());
        if ids.is_empty() && bindings.entries.is_empty() {
            *bindings = Bindings::default();
            return Ok(());
        }
        let (revision, payload) = self
            .catalog_base(session, &root.key)
            .map_err(|_| StorageChanged)?;
        if revision == 0 {
            return Ok(());
        }
        let mut records: Vec<Record> =
            serde_json::from_slice(&payload).map_err(|_| StorageChanged)?;
        bindings.seed(&root.key, &mut records)?;
        for record in records {
            if !record.hidden && record.entry.state == "present" && ids.contains(&record.entry.id) {
                let reconnects = bindings
                    .entries
                    .remove(&record.entry.id)
                    .map(|b| b.reconnects)
                    .unwrap_or_default();
                bindings.entries.insert(
                    record.entry.id,
                    Binding {
                        path: record.entry.path,
                        identity: record.identity,
                        links: record.links,
                        reconnects,
                    },
                );
            }
        }
        if !bindings.entries.is_empty() {
            bindings.root.clone_from(&root.key);
        }
        bindings.validate(Some(project))
    }
}

// 空间赋值、文件引用和撤销历史始终以原空间 ID 存储。只在进入与离开业务接口时转换。
// 多个旧 ID 可投影到一条已确认记录，修改时必须能唯一确定原始赋值的归属。
#[derive(Default)]
pub(super) struct SpaceAliases {
    to_project: HashMap<String, String>,
    to_space: HashMap<String, String>,
}

impl WorkspaceStore {
    pub(super) fn space_aliases(
        &mut self,
        session: &str,
        root: &str,
        project: Option<&Catalog>,
    ) -> Result<SpaceAliases> {
        let (revision, bytes) = self
            .catalog_base(session, root)
            .map_err(|_| StorageChanged)?;
        let mut aliases = SpaceAliases::default();
        if revision == 0 {
            return Ok(aliases);
        }
        let mut records: Vec<Record> =
            serde_json::from_slice(&bytes).map_err(|_| StorageChanged)?;
        // 页面可能先读取属性、后收到扫描结果。按同一份项目证据预演绑定，不写目录。
        if let Some(project) = project {
            project.bindings.seed(root, &mut records)?;
        }
        let ids = records
            .iter()
            .map(|record| record.entry.id.as_str())
            .collect::<std::collections::HashSet<_>>();
        for record in &records {
            for space in record.space_ids() {
                if ids.contains(space.as_str()) {
                    return Err(InvalidMetadata);
                }
                let public = record.entry.id.clone();
                aliases
                    .to_space
                    .entry(public.clone())
                    .or_insert_with(|| space.clone());
                if aliases.to_project.insert(space.clone(), public).is_some() {
                    return Err(InvalidMetadata);
                }
            }
        }
        Ok(aliases)
    }
}

impl SpaceAliases {
    pub(super) fn project_view(&self, view: &mut crate::metadata::MetadataView) -> Result<()> {
        if self.to_project.is_empty() {
            return Ok(());
        }
        let project = |id: &mut String| {
            if let Some(current) = self.to_project.get(id) {
                id.clone_from(current);
            }
        };
        let mut positions = HashMap::<String, usize>::new();
        let mut merged = false;
        for mut assignment in std::mem::take(&mut view.assignments) {
            project(&mut assignment.record_id);
            for (key, items) in &mut assignment.values {
                if view
                    .fields
                    .iter()
                    .any(|field| field.id == *key && field.kind == crate::metadata::Kind::File)
                {
                    items.iter_mut().for_each(project);
                }
            }
            if let Some(&index) = positions.get(&assignment.record_id) {
                let earlier = &mut view.assignments[index];
                for tag in assignment.tag_ids {
                    if !earlier.tag_ids.contains(&tag) {
                        earlier.tag_ids.push(tag);
                    }
                }
                for (key, values) in assignment.values {
                    if earlier.values.get(&key).is_some_and(|v| v != &values) {
                        return Err(ProjectError::ReconnectConflict);
                    }
                    earlier.values.insert(key, values);
                }
                merged = true;
            } else {
                positions.insert(assignment.record_id.clone(), view.assignments.len());
                view.assignments.push(assignment);
            }
        }
        if merged {
            for tag in &mut view.tags {
                tag.count = view
                    .assignments
                    .iter()
                    .filter(|row| row.tag_ids.contains(&tag.id))
                    .count();
            }
        }
        if let Some(preview) = &mut view.undo_batch_preview {
            preview.record_ids.iter_mut().for_each(project);
            let mut seen = std::collections::HashSet::new();
            preview.record_ids.retain(|id| seen.insert(id.clone()));
        }
        Ok(())
    }

    pub(super) fn apply(
        &self,
        catalog: &mut Catalog,
        mut edit: crate::metadata::MetadataEdit,
        project: &str,
        access: crate::metadata::MetadataAccess<'_>,
        other: &Catalog,
    ) -> Result<()> {
        use crate::metadata::{Action, Kind, MetadataAccess};
        if self.to_space.is_empty() {
            return catalog.apply(edit, project, access, other);
        }
        let mut owners = HashMap::new();
        let mut ambiguous = std::collections::HashSet::new();
        for id in catalog.assignment_records(project) {
            let public = self.to_project.get(&id).unwrap_or(&id).clone();
            if owners.insert(public.clone(), id).is_some() {
                ambiguous.insert(public);
            }
        }
        if let Action::Tag { record_ids, .. } | Action::Assign { record_ids, .. } = &edit.action {
            if record_ids.iter().any(|id| ambiguous.contains(id)) {
                return Err(ProjectError::ReconnectConflict);
            }
        }
        if matches!(edit.action, Action::UndoBatch) {
            for id in catalog.undo_records(project) {
                let public = self.to_project.get(id).unwrap_or(id);
                if ambiguous.contains(public) || owners.get(public).is_some_and(|owner| owner != id)
                {
                    return Err(ProjectError::ReconnectConflict);
                }
            }
        }
        // 先拒绝已经失效的空间 ID，避免将旧请求误认作映射之后的有效选择。
        let local = |id: &mut String| -> Result<()> {
            if self.to_project.contains_key(id) {
                return Err(InvalidMetadata);
            }
            if let Some(old) = owners.get(id).or_else(|| self.to_space.get(id)) {
                id.clone_from(old);
            }
            Ok(())
        };
        match &mut edit.action {
            Action::Assign { record_ids, values } => {
                record_ids.iter_mut().try_for_each(local)?;
                for (key, items) in values {
                    if catalog
                        .fields
                        .iter()
                        .any(|field| field.id == *key && field.kind == Kind::File)
                    {
                        items.iter_mut().try_for_each(local)?;
                    }
                }
            }
            Action::Tag { record_ids, .. } => record_ids.iter_mut().try_for_each(local)?,
            _ => (),
        }
        let mut records = access.records.to_vec();
        let mut files = access.files.to_vec();
        records.iter_mut().chain(&mut files).try_for_each(local)?;
        catalog.apply(
            edit,
            project,
            MetadataAccess {
                records: &records,
                files: &files,
                projects: access.projects,
            },
            other,
        )
    }
}

// 仅供本项目内的显式复核。这里的相对位置和旧身份都不能作为打开文件的授权。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisconnectedFile {
    pub id: String,
    pub path: Vec<String>,
    pub evidence: String,
    pub links: u64,
    pub kind: crate::graph::TargetKind,
}

impl Bindings {
    fn disconnected(&self, files: &mut BTreeMap<(String, String), DisconnectedFile>) {
        for (id, binding) in &self.entries {
            let record = Record::seed(
                id.clone(),
                binding.path.clone(),
                binding.identity.clone(),
                binding.links,
            );
            let evidence = crate::browser::graph::GraphFiles::evidence(&record);
            let kind = if record.entry.kind == "folder" {
                crate::graph::TargetKind::Folder
            } else {
                crate::graph::TargetKind::File
            };
            files.insert(
                (id.clone(), evidence.clone()),
                DisconnectedFile {
                    id: id.clone(),
                    path: binding.path.clone(),
                    evidence,
                    links: binding.links,
                    kind,
                },
            );
        }
    }
}

impl ProjectScope {
    pub fn disconnected_files(
        &self,
        browser: &Browser,
        cursor: &str,
    ) -> Result<Vec<DisconnectedFile>> {
        let root = browser.project_root(cursor).map_err(ProjectError::Root)?;
        let (_, data) = self.project_data(&root)?;
        let data = data.ok_or(ProjectError::InvalidProject)?;
        if self.binding(&root, &data.project.id)?.is_some() {
            return Err(ProjectError::ReadOnly);
        }
        let mut files = BTreeMap::new();
        if let Some(catalog) = data.metadata {
            for prior in &catalog.review_bindings {
                prior.disconnected(&mut files);
            }
            if catalog.bindings.root != root.key {
                catalog.bindings.disconnected(&mut files);
            }
        }
        for subject in data
            .canvases
            .into_iter()
            .flat_map(|canvas| canvas.drawing.nodes)
            .filter_map(|node| node.subject)
        {
            let Some(evidence) = subject.evidence else {
                continue;
            };
            if subject.source == identity::detached(&data.project.id, &subject.id) {
                // 旧画布只保存已核验的单链接主体和身份摘要，不猜测先前的相对位置。
                files
                    .entry((subject.id.clone(), evidence.clone()))
                    .or_insert(DisconnectedFile {
                        id: subject.id,
                        path: Vec::new(),
                        evidence,
                        links: 1,
                        kind: subject.kind,
                    });
            }
        }
        Ok(files.into_values().collect())
    }
}

impl Bindings {
    pub(super) fn reconnected(&self, id: &str) -> bool {
        self.entries
            .get(id)
            .is_some_and(|binding| !binding.reconnects.is_empty())
    }

    pub(crate) fn confirm_reconnected(&self, root: &str, records: &mut [Record]) {
        if self.root != root || !self.entries.values().any(|b| !b.reconnects.is_empty()) {
            return;
        }
        // 同一路径可能另外还有失联记录。只恢复已确认且本次实际观测为单链接的当前身份。
        for record in records
            .iter_mut()
            .filter(|r| r.available && !r.hidden && r.links == 1 && r.entry.state == "review")
        {
            if self.entries.get(&record.entry.id).is_some_and(|b| {
                !b.reconnects.is_empty() && b.identity == record.identity && b.links == 1
            }) {
                record.entry.state = "present".into();
            }
        }
    }

    pub(super) fn source_changes(&self, root: &str) -> HashMap<(String, String), (String, String)> {
        let mut changes = HashMap::new();
        if self.root != root {
            return changes;
        }
        for (id, b) in self
            .entries
            .iter()
            .filter(|(_, b)| !b.reconnects.is_empty() && b.links == 1)
        {
            let active = Record::seed(id.clone(), b.path.clone(), b.identity.clone(), b.links);
            let after = crate::browser::graph::GraphFiles::evidence(&active);
            for change in &b.reconnects {
                changes.insert(
                    (id.clone(), change.before.clone()),
                    (id.clone(), after.clone()),
                );
                changes.insert(
                    (change.target.clone(), change.after.clone()),
                    (id.clone(), after.clone()),
                );
            }
        }
        changes
    }

    pub(super) fn history(
        &self,
        visible: &std::collections::HashSet<String>,
        out: &mut Vec<file_review::History>,
    ) {
        for (id, binding) in &self.entries {
            if !visible.contains(id) {
                continue;
            }
            for change in &binding.reconnects {
                file_review::renames(&change.renamed, &change.from, out);
                out.push(file_review::History {
                    from: change.from.clone(),
                    to: change.to.clone(),
                    kind: "reconnected".into(),
                });
            }
        }
    }
}

impl Catalog {
    pub(super) fn reconnect(
        &mut self,
        root: &str,
        source: &DisconnectedFile,
        same_root: bool,
        renamed: &[Vec<String>],
        target: &Record,
    ) -> Result<()> {
        if self.bindings.root != root && !self.bindings.is_empty() {
            self.review_bindings
                .push(std::mem::take(&mut self.bindings));
        }
        let mut old = self.bindings.entries.remove(&source.id);
        for prior in &mut self.review_bindings {
            if let Some(binding) = prior.entries.remove(&source.id) {
                if old.replace(binding).is_some() {
                    return Err(StorageChanged);
                }
            }
        }
        self.review_bindings.retain(|prior| !prior.is_empty());
        let mut reconnects = old.map(|b| b.reconnects).unwrap_or_default();
        reconnects.push(Reconnect {
            before: source.evidence.clone(),
            after: crate::browser::graph::GraphFiles::evidence(target),
            target: target.entry.id.clone(),
            same_root,
            from: source.path.clone(),
            to: target.entry.path.clone(),
            renamed: renamed.to_owned(),
        });
        self.bindings.root = root.to_owned();
        self.bindings.entries.insert(
            source.id.clone(),
            Binding {
                path: target.entry.path.clone(),
                identity: target.identity.clone(),
                links: target.links,
                reconnects,
            },
        );
        Ok(())
    }
}
