//! 按项目的文件记录组版，只有明确确认的编辑才能写入。
use super::*;
use crate::browser::catalog::records::Record;
use crate::project::ProjectError::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashSet;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub version: u32,
    pub revision: String,
    pub can_edit: bool,
    pub files: Vec<File>,
    pub groups: Vec<Group>,
    pub suggestions: Vec<Suggestion>,
}

#[derive(Debug, Serialize)]
pub struct File {
    pub id: String,
    pub path: Vec<String>,
    pub available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub members: Vec<String>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub final_id: Option<String>,
    pub history: Vec<Change>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Change {
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub from: Option<String>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub to: Option<String>,
    pub at_ms: u64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Edit {
    pub operation_id: String,
    pub version: u32,
    pub revision: String,
    pub action: Action,
}

// 成功回执与版本组一起发布。命令返回空值，只需保存操作号和规范化参数摘要。
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Receipt {
    pub(crate) id: String,
    digest: String,
}

impl Receipt {
    pub(crate) fn valid(&self) -> bool {
        valid_operation(&self.id)
            && self.digest.len() == 64
            && self
                .digest
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    }
}

fn valid_operation(id: &str) -> bool {
    Uuid::try_parse(id).is_ok_and(|u| {
        u.get_version_num() == 4 && u.get_variant() == uuid::Variant::RFC4122 && u.to_string() == id
    })
}

impl Edit {
    fn receipt(&mut self) -> Result<Receipt> {
        // 成员顺序决定展示顺序，不能排序。保留控制字符供新操作校验拒绝。
        if let Action::Create { name, .. } = &mut self.action {
            if !name.contains(char::is_control) {
                *name = name.trim().to_owned();
            }
        }
        let canonical = serde_json::to_vec(&(self.version, &self.revision, &self.action))
            .map_err(|_| InvalidMetadata)?;
        Ok(Receipt {
            id: self.operation_id.clone(),
            digest: migration::hex(&Sha256::digest(canonical)),
        })
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(
    tag = "op",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Action {
    Create {
        name: String,
        members: Vec<String>,
    },
    Add {
        group_id: String,
        members: Vec<String>,
    },
    SetFinal {
        group_id: String,
        #[serde(deserialize_with = "Deserialize::deserialize")]
        record_id: Option<String>,
    },
    Remove {
        group_id: String,
        record_id: String,
    },
}

#[derive(Debug, Serialize)]
pub struct Suggestion {
    pub name: String,
    pub members: Vec<String>,
}

impl Group {
    pub fn records(&self) -> impl Iterator<Item = &String> {
        self.members
            .iter()
            .chain(self.history.iter().flat_map(|c| c.to.iter()))
    }

    pub fn valid(&self) -> bool {
        let mut seen = HashSet::new();
        let mut prior = None;
        for change in &self.history {
            if change.from.as_ref() != prior
                || change.to == change.from
                || !(1..=9_007_199_254_740_991).contains(&change.at_ms)
            {
                return false;
            }
            prior = change.to.as_ref();
        }
        (1..=256).contains(&self.members.len())
            && self.members.iter().all(|id| seen.insert(id))
            && prior == self.final_id.as_ref()
            && prior.is_none_or(|id| seen.contains(id))
    }
}

#[derive(Debug, Serialize)]
pub struct Proposal {
    pub name: String,
    pub members: Vec<String>,
    pub reasons: Vec<&'static str>,
}

// 只剥离末尾明确的版本标记。不能把编号或无效日期误当版本，文件名也不能指定定稿。
fn version_basis(filename: &str) -> Option<(&str, Vec<&'static str>)> {
    static SUFFIX: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
        r"(?i)(?:(?<version>v[0-9]+(?:\.[0-9]+)*)|(?<draft>初稿)|(?<revision>修改稿)|(?<final>最终稿|最终版|定稿)|(?<date>[0-9]{4}[-._]?[0-9]{2}[-._]?[0-9]{2}))$"
    ).expect("固定版本标记")
    });
    let mut name = filename
        .rsplit_once('.')
        .map_or(filename, |(s, _)| s)
        .trim();
    let mut reasons = vec!["name"];
    while let Some(hit) = SUFFIX.captures(name) {
        let key = ["version", "draft", "revision", "final", "date"]
            .into_iter()
            .find(|k| hit.name(k).is_some())?;
        let suffix = hit.get(0)?;
        let prefix = &name[..suffix.start()];
        if key == "date" {
            let compact = suffix.as_str().replace(['-', '.', '_'], "");
            if prefix.ends_with(|c: char| c.is_ascii_digit())
                || crate::work::date_util::parse_ymd_compact(&compact).is_err()
            {
                break;
            }
        }
        reasons.push(key);
        name = prefix.trim_end_matches([' ', '_', '-', '.']).trim();
    }
    project::validate_topic(name).ok().map(|n| (n, reasons))
}

pub fn proposals(files: &[File], groups: &[Group]) -> Vec<Proposal> {
    let grouped: HashSet<_> = groups.iter().flat_map(|g| &g.members).collect();
    let mut proposals = std::collections::BTreeMap::new();
    for file in files
        .iter()
        .filter(|f| f.available && !grouped.contains(&f.id))
    {
        let Some((name, reasons)) = file.path.last().and_then(|s| version_basis(s)) else {
            continue;
        };
        let proposal = proposals
            .entry(name.to_lowercase())
            .or_insert_with(|| Proposal {
                name: name.into(),
                members: vec![],
                reasons: vec![],
            });
        proposal.members.push(file.id.clone());
        for reason in reasons {
            if !proposal.reasons.contains(&reason) {
                proposal.reasons.push(reason);
            }
        }
    }
    proposals
        .into_values()
        .filter(|p| (2..=256).contains(&p.members.len()))
        .collect()
}

fn suggest(files: &[File], groups: &[Group]) -> Vec<Suggestion> {
    proposals(files, groups)
        .into_iter()
        .map(|p| Suggestion {
            name: p.name,
            members: p.members,
        })
        .collect()
}

fn group_mut<'a>(groups: &'a mut [Group], id: &str) -> Result<&'a mut Group> {
    groups
        .iter_mut()
        .find(|g| g.id == id)
        .ok_or(InvalidMetadata)
}

fn eligible(record: &Record) -> bool {
    !record.hidden
        && record.available
        && record.links == 1
        && record.identity.reliable()
        && record.entry.kind == "file"
        && record.entry.state == "present"
}

impl Action {
    // 只允许选择当前可用的项目文件，不能传入路径、目录或早先空间的别名。
    // 取消定稿和移出非定稿不依赖原件仍在位。
    fn selected(&self, records: &[Record]) -> Result<HashSet<String>> {
        let ids = match self {
            Self::Create { members, .. } | Self::Add { members, .. } => members.as_slice(),
            Self::SetFinal { record_id, .. } => record_id.as_slice(),
            Self::Remove { .. } => &[],
        };
        if ids.len() > 256 || ids.iter().any(|id| id.len() != 36) {
            return Err(InvalidMetadata);
        }
        let selected: HashSet<_> = ids.iter().cloned().collect();
        if selected.len() != ids.len()
            || (!selected.is_empty()
                && records
                    .iter()
                    .filter(|r| selected.contains(&r.entry.id) && eligible(r))
                    .count()
                    != ids.len())
        {
            return Err(InvalidMetadata);
        }
        Ok(selected)
    }

    /// 调用方须先核验所选文件的授权与身份，两类项目共用成员和定稿的约束。
    pub fn apply(self, groups: &mut Vec<Group>) -> Result<()> {
        match self {
            Action::Create { name, members } => {
                let title = project::validate_topic(&name)
                    .map_err(|_| InvalidName)?
                    .to_owned();
                if !(2..=256).contains(&members.len())
                    || members.iter().collect::<HashSet<_>>().len() != members.len()
                {
                    return Err(InvalidMetadata);
                }
                groups.push(Group {
                    id: Uuid::new_v4().to_string(),
                    name: title,
                    members,
                    final_id: None,
                    history: vec![],
                });
                Ok(())
            }
            Action::SetFinal {
                group_id,
                record_id,
            } => {
                let group = group_mut(groups, &group_id)?;
                if record_id == group.final_id
                    || record_id
                        .as_ref()
                        .is_some_and(|id| !group.members.contains(id))
                {
                    return Err(InvalidMetadata);
                }
                let at_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|_| StorageError)?
                    .as_millis()
                    .try_into()
                    .map_err(|_| StorageError)?;
                group.history.push(Change {
                    from: group.final_id.take(),
                    to: record_id.clone(),
                    at_ms,
                });
                group.final_id = record_id.clone();
                Ok(())
            }
            Action::Add { group_id, members } => {
                let group = group_mut(groups, &group_id)?;
                if members.is_empty()
                    || members.len() > 256usize.saturating_sub(group.members.len())
                    || members.iter().collect::<HashSet<_>>().len() != members.len()
                {
                    return Err(InvalidMetadata);
                }
                if group.members.iter().any(|id| members.contains(id)) {
                    return Err(InvalidMetadata);
                }
                group.members.extend(members);
                Ok(())
            }
            Action::Remove {
                group_id,
                record_id,
            } => {
                let group = group_mut(groups, &group_id)?;
                if group.members.len() <= 1 || group.final_id.as_ref() == Some(&record_id) {
                    return Err(InvalidMetadata);
                }
                let index = group
                    .members
                    .iter()
                    .position(|id| id == &record_id)
                    .ok_or(InvalidMetadata)?;
                group.members.remove(index);
                Ok(())
            }
        }
    }
}

fn revision(review: &file_review::Review) -> String {
    migration::hex(
        &Sha256::new()
            .chain_update(b"versions/v1")
            .chain_update(&review.view.revision)
            .finalize(),
    )
}

impl WorkspaceStore {
    /// 工作台只投影当前根已有的 C03 分组，不要求创建或迁移单目录项目。
    pub fn existing_version_groups(
        &mut self,
        session: &str,
        browser: &Browser,
    ) -> Result<Vec<Group>> {
        let mut owner = self.project_scope(session).map_err(|_| StorageChanged)?;
        owner.preview_only = true;
        let root = browser.project_root(browser.cursor()).map_err(Root)?;
        let (_, project) = owner.project_data(&root)?;
        if let Some(data) = &project {
            if owner.binding(&root, &data.project.id)?.is_some() {
                return Err(IdentityChanged);
            }
        }
        Ok(project
            .and_then(|p| p.metadata)
            .map(|m| m.version_groups)
            .unwrap_or_default())
    }

    pub fn versions(&mut self, session: &str, browser: &Browser, cursor: &str) -> Result<View> {
        let snapshot = self.review_snapshot(session, browser, cursor)?;
        let revision = revision(&snapshot);
        let groups = snapshot.groups;
        let review = snapshot.view;
        let available: HashSet<_> = snapshot
            .records
            .iter()
            .filter(|r| eligible(r))
            .map(|r| &r.entry.id)
            .collect();
        let files: Vec<_> = review
            .items
            .into_iter()
            .filter(|i| i.kind == "file")
            .map(|i| File {
                available: available.contains(&i.id),
                id: i.id,
                path: i.path,
            })
            .collect();
        let suggestions = suggest(&files, &groups);
        let view = View {
            version: 1,
            revision,
            can_edit: review.can_reconnect,
            files,
            groups,
            suggestions,
        };
        if !crate::browser::catalog::review_fits(&view) {
            return Err(CatalogLimit);
        }
        Ok(view)
    }

    /// 仅新提交返回 true，重放不得触发跨窗口变更事件。
    pub fn edit_versions(
        &mut self,
        session: &str,
        browser: &Browser,
        cursor: &str,
        mut edit: Edit,
    ) -> Result<bool> {
        if edit.version != 1 || !valid_operation(&edit.operation_id) {
            return Err(InvalidMetadata);
        }
        let owner = self.project_scope(session).map_err(|_| StorageChanged)?;
        let tabs = [(browser, cursor, "")];
        let access = owner.snapshot(cursor, &tabs)?;
        let project_id = access.view.project_id.as_deref().ok_or(InvalidProject)?;
        if !access.view.can_save {
            return Err(ReadOnly);
        }
        let root = access.root;
        let private = owner.private_parent(&root, true)?.for_write()?;
        let _lock = migration::lock(&private)?;
        let (parent, location) = match access.view.storage {
            StorageHint::Project => (&root.dir, LOCAL),
            StorageHint::Private => (&private, root.key.as_str()),
        };
        let image = project::image::Image::at(parent, location)?.ok_or(StorageChanged)?;
        if image.project.id != project_id {
            return Err(StorageChanged);
        }
        let mut data = project::database::decode(&image.db)?;
        let catalog = data.metadata.get_or_insert_with(Default::default);
        let receipt = edit.receipt()?;
        if let Some(saved) = catalog
            .version_operations
            .iter()
            .find(|r| r.id == receipt.id)
        {
            return if saved.digest == receipt.digest {
                Ok(false)
            } else {
                Err(OpConflict)
            };
        }
        let snapshot = self.review_snapshot(session, browser, cursor)?;
        if !snapshot.view.can_reconnect {
            return Err(ReadOnly);
        }
        if revision(&snapshot) != edit.revision {
            return Err(StorageChanged);
        }
        let wanted = edit.action.selected(&snapshot.records)?;
        drop(snapshot);
        edit.action.apply(&mut catalog.version_groups)?;
        catalog.version_operations.push(receipt);
        self.bind_catalog_records(
            session,
            &root,
            &data.project.id,
            catalog,
            data.snapshots.as_ref(),
        )?;
        let bytes = project::database::encode(
            &data.project,
            data.record.as_ref(),
            Some(catalog),
            &data.canvases,
            data.snapshots.as_ref(),
            CatalogLimit,
        )?;
        project::database::decode(&bytes)?;
        project::publish::replace_database(parent, location, &image, &bytes, || {
            let latest = self.review_snapshot(session, browser, cursor)?;
            if !latest.view.can_reconnect
                || revision(&latest) != edit.revision
                || migration::identity(&owner.private_parent(&root, false)?.for_write()?)?
                    != migration::identity(&private)?
            {
                return Err(StorageChanged);
            }
            if wanted.is_empty() {
                return Ok(());
            }
            let files = browser
                .graph_catalog(self, session, &latest.catalog_revision)
                .and_then(|c| c.resolve(Some(&wanted)))
                .map_err(|_| StorageChanged)?;
            if files.entries.len() != wanted.len()
                || files.entries.iter().any(|r| {
                    !wanted.contains(&r.entry.id) || !eligible(r) || !files.verified_exact(r)
                })
            {
                return Err(StorageChanged);
            }
            Ok(())
        })?;
        Ok(true)
    }
}
#[cfg(test)]
mod tests;
