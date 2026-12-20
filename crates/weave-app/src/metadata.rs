//! 标签和属性的 v1 编辑协议。仅按文件记录标识关联，永不读取或写入原件。
use crate::project::{ProjectError, ProjectError::*};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

mod batch;
mod field;
mod merge;
#[cfg(all(test, any(target_os = "macos", windows)))]
mod tests;
pub use field::{Field, Kind, Template};

/// 宿主根据本窗口最新授权和已核验的目录快照生成，禁止由 IPC 反序列化。
#[derive(Default)]
pub struct MetadataAccess<'a> {
    pub records: &'a [String],
    pub files: &'a [String],
    pub projects: &'a [String],
}

type Result<T> = std::result::Result<T, ProjectError>;
pub(crate) const SPACE_LIMIT: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Scope {
    Project,
    Space,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MetadataEdit {
    pub version: u32,
    pub revision: String,
    pub scope: Scope,
    pub confirmed: bool,
    pub action: Action,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(
    tag = "op",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Action {
    CreateTag {
        name: String,
        parent_id: Option<String>,
        color: String,
        icon: String,
    },
    CreateField {
        name: String,
        kind: Kind,
        options: Vec<String>,
    },
    CreateTemplate {
        name: String,
        field_ids: Vec<String>,
    },
    Assign {
        record_ids: Vec<String>,
        values: Values,
    },
    RenameTag {
        id: String,
        name: String,
    },
    UndoMerge,
    UndoBatch,
    MergeTag {
        id: String,
        into: String,
    },
    Tag {
        record_ids: Vec<String>,
        tag_ids: Vec<String>,
        remove: bool,
    },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchPreview {
    pub record_ids: Vec<String>,
    tag_ids: Vec<String>,
    field_ids: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergePreview {
    source: String,
    into: String,
    affected_projects: usize,
    affected_records: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MetadataView {
    pub version: u32,
    pub revision: String,
    pub scope: Scope,
    pub can_save: bool,
    pub can_undo_merge: bool,
    pub can_undo_batch: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub undo_batch_preview: Option<BatchPreview>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub undo_merge_preview: Option<MergePreview>,
    pub project_id: String,
    pub tags: Vec<Tag>,
    pub assignments: Vec<Assignment>,
    pub fields: Vec<Field>,
    pub templates: Vec<Template>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Tag {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub color: String,
    pub icon: String,
    pub count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub affected_projects: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub affected_records: Option<usize>,
}

type Values = BTreeMap<String, Vec<String>>;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Assignment {
    pub record_id: String,
    pub tag_ids: Vec<String>,
    pub values: Values,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Catalog {
    version: u32,
    revision: String,
    tags: Vec<Tag>,
    assignments: BTreeMap<String, Vec<Assignment>>,
    pub(crate) fields: Vec<Field>,
    templates: Vec<Template>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    undo: Option<merge::Merge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_batch: Option<batch::Batch>,
    #[serde(
        default,
        skip_serializing_if = "crate::first_save::catalog::Bindings::is_empty"
    )]
    pub(crate) bindings: crate::first_save::catalog::Bindings,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) version_groups: Vec<crate::first_save::versions::Group>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) version_operations: Vec<crate::first_save::versions::Receipt>,
    // 保留旧根证据供人工重连。绝不参与目录扫描 seed 和当前文件的自动匹配。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) review_bindings: Vec<crate::first_save::catalog::Bindings>,
}

impl Default for Catalog {
    fn default() -> Self {
        Self {
            version: 1,
            revision: new_id(),
            tags: vec![],
            assignments: BTreeMap::new(),
            fields: vec![],
            templates: vec![],
            undo: None,
            last_batch: None,
            bindings: Default::default(),
            review_bindings: Vec::new(),
            version_groups: Vec::new(),
            version_operations: Vec::new(),
        }
    }
}

fn new_id() -> String {
    Uuid::new_v4().to_string()
}

fn uuid(value: &str) -> bool {
    Uuid::try_parse(value).is_ok_and(|id| !id.is_nil() && id.to_string() == value)
}

fn name_ok(value: &str) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.chars().count() <= 80
        && !value.contains(char::is_control)
}

impl Catalog {
    pub(crate) fn parse(data: &str, project: Option<&str>) -> Result<Self> {
        #[derive(Deserialize)]
        struct Header {
            version: u32,
        }
        let header: Header = serde_json::from_str(data).map_err(|_| InvalidMetadata)?;
        if header.version > 1 {
            return Err(NewerFormat);
        }
        let catalog: Self = serde_json::from_str(data).map_err(|_| InvalidMetadata)?;
        catalog.validate(project)?;
        Ok(catalog)
    }

    // 只重定向项目级引用。文本、标签和其他项目的引用不得按字符串替换。
    pub(crate) fn redirect_project(&mut self, prior: &str, next: &str) -> Result<()> {
        let project_fields = self
            .fields
            .iter()
            .filter(|f| f.kind == Kind::Project)
            .map(|f| &f.id)
            .collect::<HashSet<_>>();
        let redirect = |values: &mut Values| {
            for (field, items) in values {
                if project_fields.contains(field) {
                    for id in items.iter_mut().filter(|id| id.as_str() == prior) {
                        *id = next.to_owned();
                    }
                }
            }
        };
        if let Some(mut rows) = self.assignments.remove(prior) {
            for row in &mut rows {
                redirect(&mut row.values);
            }
            self.assignments.insert(next.to_owned(), rows);
        }
        if let Some(batch) = &mut self.last_batch {
            batch.project_id = next.to_owned();
            for change in &mut batch.changes {
                redirect(&mut change.values);
            }
        }
        if let Some(undo) = &mut self.undo {
            undo.redirect_owner(prior, next)?;
        }
        // 迁址沿用原项目的重放记录，独立副本使用新的操作号作用域。
        if prior != next {
            self.version_operations.clear();
        }
        // 新根不能继承旧根的文件系统身份证据。记录和撤销历史继续保留，等待重新核验。
        if !self.bindings.is_empty() {
            self.review_bindings
                .push(std::mem::take(&mut self.bindings));
        }
        self.revision = new_id();
        self.validate(Some(next))
    }

    pub(crate) fn encode(&self) -> Result<String> {
        serde_json::to_string(self).map_err(|_| InvalidMetadata)
    }

    pub(crate) fn referenced_records(&self, project: &str) -> HashSet<String> {
        let files = self
            .fields
            .iter()
            .filter(|f| f.kind == Kind::File)
            .map(|f| &f.id)
            .collect::<HashSet<_>>();
        let mut ids = HashSet::new();
        for row in self.assignments.get(project).into_iter().flatten() {
            ids.insert(row.record_id.clone());
            for (field, items) in &row.values {
                if files.contains(field) {
                    ids.extend(items.iter().cloned());
                }
            }
        }
        for group in &self.version_groups {
            ids.extend(group.records().cloned());
        }
        // 让批量清空前的旧归属和文件引用在重启后仍能匹配原身份。
        if let Some(batch) = &self.last_batch {
            for change in &batch.changes {
                ids.insert(change.record_id.clone());
                for (field, items) in &change.values {
                    if files.contains(field) {
                        ids.extend(items.iter().cloned());
                    }
                }
            }
        }
        ids
    }

    pub(crate) fn assignment_records(&self, project: &str) -> Vec<String> {
        self.assignments
            .get(project)
            .into_iter()
            .flatten()
            .map(|row| row.record_id.clone())
            .collect()
    }

    pub(crate) fn undo_records(&self, project: &str) -> impl Iterator<Item = &String> {
        self.last_batch
            .as_ref()
            .filter(|b| b.project_id == project)
            .into_iter()
            .flat_map(|b| b.changes.iter().map(|change| &change.record_id))
    }

    fn validate(&self, project: Option<&str>) -> Result<()> {
        self.bindings.validate(project)?;
        let mut operations = HashSet::new();
        for receipt in &self.version_operations {
            if project.is_none() || !receipt.valid() || !operations.insert(&receipt.id) {
                return Err(InvalidMetadata);
            }
        }
        let mut groups = HashSet::new();
        for group in &self.version_groups {
            if project.is_none()
                || !uuid(&group.id)
                || !groups.insert(&group.id)
                || !name_ok(&group.name)
                || !group.valid()
                || group.records().any(|id| {
                    self.review_bindings
                        .iter()
                        .chain([&self.bindings])
                        .filter(|bindings| bindings.tracks_version_file(id))
                        .count()
                        != 1
                })
            {
                return Err(InvalidMetadata);
            }
        }
        for prior in &self.review_bindings {
            if prior.is_empty() {
                return Err(InvalidMetadata);
            }
            prior.validate(project)?;
        }
        if let Some(batch) = &self.last_batch {
            let mut seen = HashSet::new();
            if !uuid(&batch.project_id)
                || project.is_some_and(|id| id != batch.project_id)
                || batch.changes.is_empty()
                || batch.changes.len() > 256
                || batch
                    .changes
                    .iter()
                    .any(|c| !uuid(&c.record_id) || !seen.insert(&c.record_id))
            {
                return Err(InvalidMetadata);
            }
        }
        if self.version != 1 || !uuid(&self.revision) || self.tags.len() > 1024 {
            return Err(InvalidMetadata);
        }
        let mut tags = HashMap::new();
        for t in &self.tags {
            if t.count != 0
                || t.affected_records.is_some()
                || t.affected_projects.is_some()
                || !uuid(&t.id)
                || !name_ok(&t.name)
                || tags.insert(t.id.as_str(), t.parent_id.as_deref()).is_some()
                || !t
                    .color
                    .strip_prefix('#')
                    .is_some_and(|c| c.len() == 6 && c.bytes().all(|b| b.is_ascii_hexdigit()))
                || !matches!(
                    t.icon.as_str(),
                    "tag" | "star" | "flag" | "bookmark" | "heart" | "folder"
                )
            {
                return Err(InvalidMetadata);
            }
        }
        for t in &self.tags {
            let mut ancestors = HashSet::new();
            let mut next = t.parent_id.as_deref();
            while let Some(parent) = next {
                if !ancestors.insert(parent) || ancestors.len() > 63 {
                    return Err(InvalidMetadata);
                }
                next = *tags.get(parent).ok_or(InvalidMetadata)?;
            }
        }
        let mut fields = HashMap::new();
        let mut templates = HashSet::new();
        if self.fields.len() > 256 || self.templates.len() > 128 {
            return Err(InvalidMetadata);
        }
        for field in &self.fields {
            if !field.valid() || fields.insert(&field.id, field).is_some() {
                return Err(InvalidMetadata);
            }
        }
        for template in &self.templates {
            if !uuid(&template.id)
                || !templates.insert(&template.id)
                || !name_ok(&template.name)
                || template.field_ids.is_empty()
                || !distinct(&template.field_ids)
                || template.field_ids.iter().any(|id| !fields.contains_key(id))
            {
                return Err(InvalidMetadata);
            }
        }
        for (owner, rows) in &self.assignments {
            if !uuid(owner) || project.is_some_and(|p| owner != p) {
                return Err(InvalidMetadata);
            }
            let mut seen = HashSet::new();
            for row in rows {
                if !uuid(&row.record_id)
                    || !seen.insert(&row.record_id)
                    || !distinct(&row.tag_ids)
                    || row.tag_ids.iter().any(|id| !tags.contains_key(id.as_str()))
                    || (row.tag_ids.is_empty() && row.values.is_empty())
                {
                    return Err(InvalidMetadata);
                }
                for (id, items) in &row.values {
                    fields.get(id).ok_or(InvalidMetadata)?.check(items)?;
                }
            }
        }
        Ok(())
    }

    fn check_references(
        &self,
        values: &Values,
        project: &str,
        access: &MetadataAccess<'_>,
    ) -> Result<bool> {
        let mut cross_domain = false;
        let MetadataAccess {
            records,
            files,
            projects,
        } = access;
        for (id, items) in values {
            let field = self
                .fields
                .iter()
                .find(|f| &f.id == id)
                .ok_or(InvalidMetadata)?;
            if items.is_empty() {
                continue;
            }
            field.check(items)?;
            match field.kind {
                Kind::Project if items[0] != project => {
                    if !projects.contains(&items[0]) {
                        return Err(InvalidMetadata);
                    }
                    cross_domain = true;
                }
                Kind::File if !records.contains(&items[0]) || !files.contains(&items[0]) => {
                    return Err(InvalidMetadata)
                }
                _ => (),
            }
        }
        Ok(cross_domain)
    }

    pub(crate) fn apply(
        &mut self,
        edit: MetadataEdit,
        project: &str,
        access: MetadataAccess<'_>,
        other: &Catalog,
    ) -> Result<()> {
        let records = access.records;
        if edit.version > 1 {
            return Err(NewerFormat);
        }
        if edit.version != 1 {
            return Err(InvalidMetadata);
        }
        if !matches!(&edit.action, Action::UndoBatch) {
            self.last_batch = None;
        }
        let limit = match edit.scope {
            Scope::Project => crate::project::DATABASE_LIMIT,
            Scope::Space => SPACE_LIMIT,
        };
        match edit.action {
            Action::CreateTag {
                name,
                parent_id,
                color,
                icon,
            } => {
                confirm_name(
                    &name,
                    self.tags.iter().chain(&other.tags).map(|tag| &tag.name),
                    edit.confirmed,
                )?;
                self.tags.push(Tag {
                    id: new_id(),
                    name,
                    parent_id,
                    color,
                    icon,
                    count: 0,
                    affected_projects: None,
                    affected_records: None,
                })
            }
            Action::CreateField {
                name,
                kind,
                options,
            } => {
                confirm_name(
                    &name,
                    self.fields.iter().chain(&other.fields).map(|f| &f.name),
                    edit.confirmed,
                )?;
                self.fields.push(Field {
                    id: new_id(),
                    name,
                    kind,
                    options,
                })
            }
            Action::CreateTemplate { name, field_ids } => {
                confirm_name(
                    &name,
                    self.templates
                        .iter()
                        .chain(&other.templates)
                        .map(|t| &t.name),
                    edit.confirmed,
                )?;
                self.templates.push(Template {
                    id: new_id(),
                    name,
                    field_ids,
                })
            }
            Action::Assign { record_ids, values } => {
                if values.is_empty() || values.len() > self.fields.len() {
                    return Err(InvalidMetadata);
                }
                // 先按所有目标最终都要保留的字节下界拒绝超量请求，避免整批复制后才发现超限。
                let payload: usize = values
                    .iter()
                    .filter(|(_, items)| !items.is_empty())
                    .map(|(id, items)| id.len() + items.iter().map(String::len).sum::<usize>())
                    .sum();
                if payload.saturating_mul(record_ids.len()) > limit {
                    return Err(InvalidMetadata);
                }
                let mut cross_domain = edit.scope == Scope::Space || record_ids.len() > 1;
                cross_domain |= self.check_references(&values, project, &access)?;
                if cross_domain && !edit.confirmed {
                    return Err(ConfirmMetadata);
                }
                self.batch(project, record_ids, records, |row| {
                    for (id, items) in &values {
                        if items.is_empty() {
                            row.values.remove(id);
                        } else {
                            row.values.insert(id.clone(), items.clone());
                        }
                    }
                })?;
            }
            Action::RenameTag { id, name } => {
                confirm_name(
                    &name,
                    self.tags
                        .iter()
                        .filter(|t| t.id != id)
                        .chain(&other.tags)
                        .map(|tag| &tag.name),
                    edit.confirmed,
                )?;
                self.tags
                    .iter_mut()
                    .find(|tag| tag.id == id)
                    .ok_or(InvalidMetadata)?
                    .name = name;
            }
            Action::MergeTag { id, into } => {
                if !edit.confirmed {
                    return Err(ConfirmMetadata);
                }
                self.merge(&id, into)?
            }
            Action::UndoBatch => {
                if !edit.confirmed {
                    return Err(ConfirmMetadata);
                }
                let prior = self
                    .last_batch
                    .as_ref()
                    .filter(|b| b.project_id == project)
                    .ok_or(InvalidMetadata)?;
                for change in &prior.changes {
                    if !records.contains(&change.record_id) {
                        return Err(InvalidMetadata);
                    }
                    self.check_references(&change.values, project, &access)?;
                }
                self.undo_batch(project)?;
            }
            Action::UndoMerge => {
                if !edit.confirmed {
                    return Err(ConfirmMetadata);
                }
                self.undo_merge()?;
            }
            Action::Tag {
                record_ids,
                tag_ids,
                remove,
            } => {
                if tag_ids.is_empty()
                    || tag_ids.len() > self.tags.len()
                    || (!remove
                        && tag_ids
                            .len()
                            .saturating_mul(36)
                            .saturating_mul(record_ids.len())
                            > limit)
                    || !distinct(&tag_ids)
                    || tag_ids
                        .iter()
                        .any(|id| !self.tags.iter().any(|t| &t.id == id))
                {
                    return Err(InvalidMetadata);
                }
                if (edit.scope == Scope::Space || record_ids.len() > 1) && !edit.confirmed {
                    return Err(ConfirmMetadata);
                }
                // 用户主动移除了合并涉及的目标归属时，不能用旧记录覆盖这次修改。
                if remove
                    && self
                        .undo
                        .as_ref()
                        .is_some_and(|merge| merge.touches(project, &record_ids, &tag_ids))
                {
                    self.undo = None;
                }
                self.batch(project, record_ids, records, |row| {
                    if remove {
                        row.tag_ids.retain(|tag| !tag_ids.contains(tag))
                    } else {
                        for id in &tag_ids {
                            if !row.tag_ids.contains(id) {
                                row.tag_ids.push(id.clone())
                            }
                        }
                    }
                })?;
            }
        }
        self.revision = new_id();
        self.validate((edit.scope == Scope::Project).then_some(project))
    }

    pub(crate) fn view(
        mut self,
        project_id: String,
        revision: String,
        can_save: bool,
        scope: Scope,
    ) -> MetadataView {
        self.summarize(&project_id);
        let assignments = self.assignments.remove(&project_id).unwrap_or_default();
        MetadataView {
            version: 1,
            revision,
            scope,
            can_save,
            can_undo_merge: self.undo.is_some(),
            undo_merge_preview: self.undo.as_ref().map(merge::Merge::preview),
            undo_batch_preview: self
                .last_batch
                .as_ref()
                .filter(|batch| batch.project_id == project_id)
                .map(|batch| batch.preview(&assignments)),
            can_undo_batch: self
                .last_batch
                .as_ref()
                .is_some_and(|batch| batch.project_id == project_id),
            project_id,
            tags: self.tags,
            assignments,
            fields: self.fields,
            templates: self.templates,
        }
    }
}

fn distinct(ids: &[String]) -> bool {
    ids.iter().collect::<HashSet<_>>().len() == ids.len()
}

fn confirm_name<'a>(
    name: &str,
    mut existing: impl Iterator<Item = &'a String>,
    confirmed: bool,
) -> Result<()> {
    if !name_ok(name) {
        return Err(InvalidMetadata);
    }
    let normalized = |s: &str| s.nfc().collect::<String>().to_lowercase();
    let key = normalized(name);
    if !confirmed && existing.any(|item| normalized(item) == key) {
        return Err(ConfirmMetadata);
    }
    Ok(())
}
