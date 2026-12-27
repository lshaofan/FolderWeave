//! 工作台跨项目收集。正文和来源编号只随空间私有库保存，列表每次重新核实授权。
use super::*;
use weave_app::{
    graph::{private_image::ImageScope, CaptureFormat},
    inbox::State,
};
mod edit;
mod read;
mod watch;
pub use edit::Input;
pub use read::{Query, View};
pub(in crate::session::workbench_hub) use watch::Change;
pub use watch::Request;
pub(in crate::session) use watch::Watch;
#[cfg(test)]
pub(super) mod tests;

const LIMIT: usize = 2000;
const BATCH: usize = 100;
fn invalid() -> Error {
    Error::Query {
        code: "INVALID_INPUT",
    }
}
fn unavailable() -> Error {
    Error::Query { code: "UNBOUND" }
}
fn too_many() -> Error {
    Error::Query {
        code: "INBOX_LIMIT",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Placement {
    project_id: String,
    topic_key: String,
    card_id: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Body {
    Capture {
        format: CaptureFormat,
        content: String,
    },
    Image {
        format: CaptureFormat,
        attachment_id: String,
        bytes: usize,
    },
    Source {
        target: TodoTarget,
        root: String,
        record: String,
    },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Record {
    pub(super) id: String,
    state: State,
    added_at: u64,
    body: Body,
    placed: Option<Placement>,
    placement_identity: Option<String>,
    legacy_project: Option<String>,
}

fn target_for(
    space: &str,
    project: &str,
    folder: &str,
    kind: TargetKind,
    root: &str,
    record: &str,
) -> Result<TodoTarget> {
    let q = HubTargetQuery {
        space_id: space.into(),
        project_id: project.into(),
        folder_id: folder.into(),
        expected_revision: 0,
        kind,
        selector: Selector::Entry {
            rel_path: Vec::new(),
        },
    };
    Ok(TodoTarget {
        stable_id: record_identity(&q.scope(root)?, record),
        kind,
        space_id: q.space_id,
        project_id: q.project_id,
        folder_id: q.folder_id,
    })
}

impl Placement {
    // 只比较身份和归属，不因卡片编辑、移动或样式变化把它重新放回待整理。
    fn identity(&self, meta: &HubProjectCanvasMeta) -> Option<String> {
        if !meta
            .topics
            .iter()
            .any(|t| format!("topic:{}", t.id) == self.topic_key)
            && !meta
                .free_cards
                .iter()
                .any(|t| t.kind == "topic" && format!("card:{}", t.id) == self.topic_key)
        {
            return None;
        }
        let card = unique_target(meta.free_cards.iter().filter(|c| c.id == self.card_id)).ok()?;
        let link = if card.reference.is_some() {
            if card.topic_key.as_ref() != Some(&self.topic_key) {
                return None;
            }
            None
        } else {
            let key = format!("card:{}", card.id);
            Some(
                &meta
                    .links
                    .iter()
                    .find(|l| l.from_key == self.topic_key && l.to_key == key)?
                    .id,
            )
        };
        let identity = (
            self,
            card.created_at,
            &card.kind,
            &card.attachment_id,
            card.reference.as_ref().map(|r| &r.target),
            link,
        );
        Some(weave_app::sha256_hex(&serde_json::to_vec(&identity).ok()?))
    }
}

impl Body {
    fn destination(&self, state: &HubState, project: &HubProject) -> Result<Option<TodoTarget>> {
        let Self::Source {
            target,
            root,
            record,
        } = self
        else {
            return Ok(None);
        };
        if !state
            .root_bindings
            .get(&target.folder_id)
            .is_some_and(|b| b.project_id == target.project_id && b.root_key == *root)
        {
            return Err(unavailable());
        }
        let folder = unique_target(project.folders.iter().filter(|f| {
            state
                .root_bindings
                .get(&f.id)
                .is_some_and(|b| b.project_id == project.id && b.root_key == *root)
        }))
        .map_err(|_| unavailable())?;
        target_for(
            &state.space_id,
            &project.id,
            &folder.id,
            target.kind,
            root,
            record,
        )
        .map(Some)
    }
}

impl HubState {
    pub(in crate::session::workbench_hub) fn validate_collection(&self) -> Result<()> {
        // 已有旧项目行只是转入管理状态，不是新增。即使正式条目已满也必须能整理旧行。
        if self
            .collection
            .iter()
            .filter(|r| r.legacy_project.is_none())
            .count()
            > LIMIT
        {
            return Err(too_many());
        }
        let mut ids = BTreeSet::new();
        let mut sources = BTreeSet::new();
        let mut bytes = 0usize;
        for row in &self.collection {
            let valid = match &row.body {
                Body::Capture { format, content } => {
                    bytes = bytes.saturating_add(content.len());
                    if bytes > 32 * 1024 * 1024 {
                        return Err(too_many());
                    }
                    !matches!(
                        format,
                        CaptureFormat::File
                            | CaptureFormat::Folder
                            | CaptureFormat::Png
                            | CaptureFormat::Jpeg
                    ) && format.validated_content(content.clone()).is_some()
                }
                Body::Image {
                    format,
                    attachment_id,
                    bytes: size,
                } => {
                    bytes = bytes.saturating_add(*size);
                    if bytes > 32 * 1024 * 1024 {
                        return Err(too_many());
                    }
                    matches!(format, CaptureFormat::Png | CaptureFormat::Jpeg)
                        && (1..=6 * 1024 * 1024).contains(size)
                        && attachment_id.len() == 64
                        && attachment_id.bytes().all(|b| b.is_ascii_hexdigit())
                }
                Body::Source {
                    target,
                    root,
                    record,
                } => {
                    root.len() == 64
                        && root.bytes().all(|b| b.is_ascii_hexdigit())
                        && Uuid::parse_str(record).is_ok()
                        && sources.insert((root, record))
                        && target_for(
                            &self.space_id,
                            &target.project_id,
                            &target.folder_id,
                            target.kind,
                            root,
                            record,
                        )? == *target
                }
            };
            let legacy_ok = match &row.legacy_project {
                None => !row.id.starts_with("legacy-"),
                Some(id) => {
                    !id.is_empty()
                        && row.id.strip_prefix("legacy-").is_some_and(|hash| {
                            hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
                        })
                        && matches!(
                            row.body,
                            Body::Capture {
                                format: CaptureFormat::Text,
                                ..
                            }
                        )
                }
            };
            let transferred = row
                .placement_identity
                .as_deref()
                .and_then(|key| key.strip_prefix("transfer:"))
                .is_some_and(|id| {
                    self.transfers
                        .get(id)
                        .is_some_and(|b| b.contains_inbox(&row.id))
                });
            if !valid
                || !legacy_ok
                || !ids.insert(&row.id)
                || (row.state == State::Classified) != row.placement_identity.is_some()
                || (row.placed.is_some() || transferred) != row.placement_identity.is_some()
            {
                return Err(WorkspaceError::StorageError.into());
            }
        }
        Ok(())
    }

    // 读时只投影。未重新整理时，画布重做仍可恢复原落点。修改时只转入本次选中的旧条目。
    fn project_collection(&mut self, selected: Option<&BTreeSet<&String>>) {
        for row in &mut self.collection {
            if selected.is_some_and(|ids| !ids.contains(&row.id)) {
                continue;
            }
            let Some(placed) = &row.placed else {
                continue;
            };
            let current = self
                .projects
                .iter()
                .find(|p| p.id == placed.project_id)
                .and_then(|p| placed.identity(&p.canvas_meta));
            if current != row.placement_identity {
                row.placed = None;
                row.placement_identity = None;
                row.state = State::Pending;
            }
        }
        let mut old = Vec::new();
        self.visit_legacy(selected, |row| old.push(row));
        self.collection.extend(old);
    }

    // 旧项目条目转入后仍在旧列表，用同一个投影规则计数，避免重计或只计新库。
    fn projected_count(&self) -> usize {
        let mut total = self.collection.len();
        self.visit_legacy(None, |_| total += 1);
        total
    }

    fn visit_legacy(&self, selected: Option<&BTreeSet<&String>>, mut emit: impl FnMut(Record)) {
        let mut ids: BTreeSet<_> = self.collection.iter().map(|i| i.id.clone()).collect();
        for p in &self.projects {
            for old in &p.inbox_items {
                let id = format!(
                    "legacy-{}",
                    weave_app::sha256_hex(
                        format!("{}:{}:{}", p.id, old.id, old.added_at).as_bytes()
                    )
                );
                if selected.is_some_and(|ids| !ids.contains(&id)) || !ids.insert(id.clone()) {
                    continue;
                }
                let text = if old.note.is_empty() {
                    old.title.clone()
                } else {
                    format!("{}\n{}", old.title, old.note)
                };
                if CaptureFormat::Text
                    .validated_content(text.clone())
                    .is_none()
                {
                    continue;
                }
                emit(Record {
                    id,
                    state: State::Pending,
                    added_at: old.added_at,
                    body: Body::Capture {
                        format: CaptureFormat::Text,
                        content: text,
                    },
                    placed: None,
                    placement_identity: None,
                    legacy_project: Some(p.id.clone()),
                });
            }
        }
    }

    fn add_source(
        &mut self,
        target: TodoTarget,
        source: &todos::CollectionRecord<'_>,
        manual: bool,
    ) -> Result<bool> {
        let root = self
            .root_bindings
            .get(&target.folder_id)
            .filter(|b| b.project_id == target.project_id)
            .ok_or_else(unavailable)?
            .root_key
            .clone();
        let record = source.id.to_owned();
        let target = target_for(
            &self.space_id,
            &target.project_id,
            &target.folder_id,
            target.kind,
            &root,
            &record,
        )?;
        let mut matching=self.collection.iter_mut().filter(|row|matches!(&row.body,Body::Source{root:r,record:id,..} if r==&root&&(id==&record||source.aliases.contains(id))));
        if let Some(row) = matching.next() {
            if matching.next().is_some() {
                return Err(Error::Query { code: "AMBIGUOUS" });
            }
            if manual {
                transfer::check_inbox_claim(&self.transfers, &row.id, None)?;
            }
            let Body::Source {
                root: _,
                record: old_record,
                target: prior,
            } = &mut row.body
            else {
                return Err(unavailable());
            };
            // 只有主动重新选中同一根、同一原件，且旧授权确已失效，才能替换失效的绑定。
            if !manual
                || prior.kind != target.kind
                || self
                    .root_bindings
                    .get(&prior.folder_id)
                    .is_some_and(|b| b.project_id == prior.project_id && b.root_key == root)
            {
                return Ok(false);
            }
            *old_record = record;
            *prior = target;
            return Ok(true);
        }
        self.collection.push(Record {
            id: Uuid::new_v4().to_string(),
            added_at: now_ms(),
            state: State::Pending,
            placed: None,
            placement_identity: None,
            legacy_project: None,
            body: Body::Source {
                target,
                root,
                record,
            },
        });
        Ok(true)
    }
}

impl HubState {
    pub(super) fn transfer_source(&self, id: &str) -> Result<&TodoTarget> {
        transfer::check_inbox_claim(&self.transfers, id, None)?;
        let row = unique_target(self.collection.iter().filter(|r| r.id == id))?;
        match &row.body {
            Body::Source { target, .. }
                if row.state == State::Pending && target.kind == TargetKind::File =>
            {
                Ok(target)
            }
            _ => Err(unavailable()),
        }
    }
    pub(super) fn transfer_inbox_root(
        &self,
        id: &str,
        project: &str,
        folder: &str,
    ) -> Result<&str> {
        let row = unique_target(self.collection.iter().filter(|r| r.id == id))?;
        match &row.body {
            Body::Source { target, root, .. }
                if target.kind == TargetKind::File
                    && target.project_id == project
                    && target.folder_id == folder =>
            {
                Ok(root)
            }
            _ => Err(unavailable()),
        }
    }

    pub(super) fn rebind_transfer_source(
        &mut self,
        id: &str,
        project: &str,
        previous: &str,
        folder: &str,
    ) -> Result<()> {
        let binding = self.root_bindings.get(folder).ok_or_else(unavailable)?;
        let row = unique_target(self.collection.iter_mut().filter(|r| r.id == id))?;
        let Body::Source {
            target,
            root,
            record,
        } = &mut row.body
        else {
            return Err(unavailable());
        };
        if target.kind != TargetKind::File
            || target.project_id != project
            || target.folder_id != previous
            || binding.project_id != project
            || &binding.root_key != root
        {
            return Err(unavailable());
        }
        *target = target_for(&self.space_id, project, folder, target.kind, root, record)?;
        Ok(())
    }

    pub(super) fn change_file_placement(
        &mut self,
        id: &str,
        batch: &str,
        reverse: bool,
    ) -> Result<()> {
        transfer::check_inbox_claim(&self.transfers, id, Some(batch))?;
        let row = unique_target(self.collection.iter_mut().filter(|r| r.id == id))?;
        let key = format!("transfer:{batch}");
        if !matches!(row.body, Body::Source { .. }) || row.placed.is_some() {
            return Err(invalid());
        }
        if reverse {
            if row.state != State::Classified || row.placement_identity.as_ref() != Some(&key) {
                return Err(unavailable());
            }
            row.state = State::Pending;
            row.placement_identity = None;
        } else {
            if row.state != State::Pending {
                return Err(unavailable());
            }
            row.state = State::Classified;
            row.placement_identity = Some(key);
        }
        Ok(())
    }
}
