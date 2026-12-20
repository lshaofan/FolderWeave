//! 项目组织只引用授权目录和独立项目，不根据名称推导磁盘位置。
use crate::{
    browser::StorageHint,
    project::{validate_topic, ProjectError, ProjectError::*},
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

#[cfg(all(test, any(target_os = "macos", windows)))]
mod tests;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    #[default]
    NotStarted,
    InProgress,
    Paused,
    Completed,
    Cancelled,
    Archived,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Stage {
    pub name: String,
    pub color: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Details {
    pub name: String,
    pub kind: String,
    pub number: String,
    pub status: Status,
    pub stage: Option<String>,
    pub stages: Vec<Stage>,
    pub fields: Vec<Field>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OrganizationEdit {
    pub version: u32,
    pub revision: String,
    pub details: Details,
    pub parent_id: Option<String>,
    pub roots: Vec<LinkEdit>,
    pub private_only: bool,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LinkEdit {
    pub id: Option<String>,
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub cursor: String,
    pub label: String,
    pub project_id: Option<String>,
    pub parent_id: Option<String>,
    pub details: Option<Details>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Link {
    pub id: String,
    pub label: String,
    pub cursor: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrganizationView {
    pub version: u32,
    pub revision: String,
    pub owner_revision: String,
    pub primary: String,
    pub can_save: bool,
    pub storage: StorageHint,
    pub project_id: Option<String>,
    pub details: Details,
    pub parent_id: Option<String>,
    pub roots: Vec<Link>,
    pub choices: Vec<Choice>,
}

// 游标与绝对路径都不随项目保存。绑定键只帮助匹配本次已经授权的根。
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Binding {
    pub id: String,
    pub label: String,
    pub key: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Record {
    pub version: u32,
    pub revision: String,
    pub details: Details,
    pub parent_id: Option<String>,
    pub roots: Vec<Binding>,
}

fn uuid(text: &str) -> bool {
    Uuid::try_parse(text).is_ok_and(|id| !id.is_nil() && id.to_string() == text)
}

fn valid(text: &str, max: usize) -> bool {
    text.trim() == text && text.chars().count() <= max && !text.chars().any(char::is_control)
}

impl Record {
    pub fn validate(&self) -> Result<(), ProjectError> {
        let d = &self.details;
        if self.version > 1 {
            return Err(NewerFormat);
        }
        if self.version != 1
            || !uuid(&self.revision)
            || self.parent_id.as_deref().is_some_and(|id| !uuid(id))
            || validate_topic(&d.name) != Ok(d.name.as_str())
            || !valid(&d.kind, 80)
            || !valid(&d.number, 80)
            || d.stages.len() > 32
            || d.fields.len() > 64
            || self.roots.len() > 63
        {
            return Err(InvalidOrganization);
        }
        let mut names = HashSet::new();
        for stage in &d.stages {
            if stage.name.is_empty()
                || !valid(&stage.name, 80)
                || !names.insert(&stage.name)
                || !stage
                    .color
                    .strip_prefix('#')
                    .is_some_and(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                return Err(InvalidOrganization);
            }
        }
        if d.stage.as_ref().is_some_and(|s| !names.contains(s)) {
            return Err(InvalidOrganization);
        }
        names.clear();
        for field in &d.fields {
            if field.name.is_empty()
                || !valid(&field.name, 80)
                || !names.insert(&field.name)
                || !valid(&field.value, 512)
            {
                return Err(InvalidOrganization);
            }
        }
        let mut ids = HashSet::new();
        let mut keys = HashSet::new();
        for root in &self.roots {
            if !uuid(&root.id) || !ids.insert(&root.id) || !keys.insert(&root.key) {
                return Err(DuplicateRoot);
            }
            if root.key.len() != 64
                || !root.key.bytes().all(|c| c.is_ascii_hexdigit())
                || root.label.is_empty()
                || !valid(&root.label, 512)
            {
                return Err(InvalidOrganization);
            }
        }
        Ok(())
    }
}
