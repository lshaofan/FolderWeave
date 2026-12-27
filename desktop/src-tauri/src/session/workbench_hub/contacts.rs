//! 联系人是空间内的独立记录；项目、文件和评审只保存指派，绝不复制联系方式。
use super::*;
use weave_app::work::contacts::Contact;

#[cfg(test)]
mod tests;

fn invalid() -> Error {
    Error::Query {
        code: "INVALID_INPUT",
    }
}
fn missing() -> Error {
    Error::Query { code: "NOT_FOUND" }
}
fn in_use() -> Error {
    Error::Query {
        code: "CONTACT_IN_USE",
    }
}
fn duplicate() -> Error {
    Error::Query {
        code: "DUPLICATE_CONTACT",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub org: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub tags: Vec<String>,
}

impl From<&Contact> for Summary {
    fn from(c: &Contact) -> Self {
        Self {
            id: c.id.clone(),
            name: c.name.clone(),
            org: c.org.clone(),
            title: c.title.clone(),
            group: c.group.clone(),
            tags: c.tags.clone(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ContactInput {
    id: Option<String>,
    name: String,
    org: Option<String>,
    title: Option<String>,
    group: Option<String>,
    phone: Option<String>,
    email: Option<String>,
    wechat: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    custom_fields: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ContactQuery {
    space_id: String,
    expected_revision: u64,
    contact_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReviewsQuery {
    space_id: String,
    expected_revision: u64,
    project_id: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedReview {
    id: String,
    project_id: String,
    title: String,
    stage: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    id: String,
    id_unique: bool,
    project_id: String,
    title: String,
    stage: String,
    role: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactDetail {
    #[serde(flatten)]
    pub contact: Contact,
    pub reviews: Vec<Review>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AssignmentKind {
    Project,
    File,
    Review,
    Mention,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Assignment {
    pub id: String,
    pub contact_id: String,
    pub project_id: String,
    pub role: String,
    pub kind: AssignmentKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<targets::TodoTarget>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_id: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssignmentInput {
    id: Option<String>,
    contact_id: String,
    project_id: String,
    role: String,
    kind: AssignmentKind,
    target: Option<targets::Selection>,
    review_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    review_id: Option<String>,
}

fn text(raw: &str, max: usize) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > max || raw.chars().any(char::is_control) {
        return Err(invalid());
    }
    Ok(trimmed.to_owned())
}

fn clean(raw: Option<String>) -> Result<Option<String>> {
    raw.filter(|v| !v.trim().is_empty())
        .map(|v| text(&v, 256))
        .transpose()
}

fn normalize(c: &mut Contact) -> Result<()> {
    c.validate().map_err(|_| invalid())?;
    c.name = c.name.trim().to_owned();
    for field in [
        &mut c.org,
        &mut c.title,
        &mut c.group,
        &mut c.phone,
        &mut c.email,
        &mut c.wechat,
    ] {
        *field = clean(field.take())?;
    }
    if c.tags.len() > 64 || c.custom_fields.len() > 64 {
        return Err(invalid());
    }
    let mut tags = BTreeSet::new();
    for tag in &mut c.tags {
        *tag = text(tag, 80)?;
    }
    c.tags.retain(|t| tags.insert(t.clone()));
    for (key, value) in std::mem::take(&mut c.custom_fields) {
        if c.custom_fields
            .insert(text(&key, 80)?, text(&value, 1024)?)
            .is_some()
        {
            return Err(invalid());
        }
    }
    Ok(())
}

fn identity(c: &Contact) -> (String, String) {
    (
        c.name.to_lowercase(),
        c.org.as_deref().unwrap_or_default().to_lowercase(),
    )
}

fn change(id: String, project: Option<String>, reason: &'static str) -> activity::Change {
    activity::Change {
        object_kind: if project.is_some() {
            "contactAssignment"
        } else {
            "contact"
        },
        object_id: id,
        project_id: project,
        reason,
    }
}

impl HubState {
    pub(super) fn contact(&self, id: &str) -> Result<&Contact> {
        self.contact_book
            .get(id)
            .filter(|c| c.workspace_id.as_deref() == Some(&self.space_id))
            .ok_or_else(missing)
    }
    pub(super) fn validate_contacts(&self) -> Result<()> {
        self.contact_book
            .validate_workspace(&self.space_id)
            .map_err(|_| WorkspaceError::StorageError)?;
        if self
            .todos
            .iter()
            .filter_map(|t| t.assignee_contact_id.as_deref())
            .any(|id| self.contact(id).is_err())
        {
            return Err(WorkspaceError::StorageError.into());
        }
        let mut ids = BTreeSet::new();
        for owner in self.projects.iter().filter_map(|p| p.details.owner()) {
            self.contact(owner)?;
        }
        for a in &self.contact_assignments {
            if !ids.insert(&a.id)
                || self.contact(&a.contact_id).is_err()
                || !self.projects.iter().any(|p| p.id == a.project_id)
                || a.target.as_ref().is_some_and(|t| {
                    t.space_id != self.space_id
                        || t.project_id != a.project_id
                        || t.kind != targets::TargetKind::File
                })
                || (a.kind == AssignmentKind::File) != a.target.is_some()
                || (a.kind == AssignmentKind::Review)
                    != (a.review_title.is_some() || a.review_id.is_some())
                || (a.review_title.is_some() && a.review_id.is_some())
            {
                return Err(WorkspaceError::StorageError.into());
            }
        }
        Ok(())
    }
}

impl Desktop {
    fn contact_state(&self, inner: &mut Inner, space: &str, revision: u64) -> Result<HubState> {
        if inner.store()?.current()?.active_id != space {
            return Err(WorkspaceError::StaleSession.into());
        }
        let state = self.load_hub_state_raw(space)?;
        if state.revision != revision {
            return Err(WorkspaceError::StaleRevision.into());
        }
        Ok(state)
    }
    fn check_work_links(&self, space: &str, ids: BTreeSet<&str>) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let (assigned, reviews) = self.contact_work_links(space, &ids)?;
        if assigned || !reviews.is_empty() {
            return Err(in_use());
        }
        Ok(())
    }
    pub(super) fn check_contact_restore(&self, old: &HubState, next: &HubState) -> Result<()> {
        let kept: BTreeSet<_> = next
            .contact_book
            .list_for_workspace(&next.space_id)
            .into_iter()
            .map(|c| c.id.as_str())
            .collect();
        let removed: BTreeSet<_> = old
            .contact_book
            .list_for_workspace(&old.space_id)
            .into_iter()
            .map(|c| c.id.as_str())
            .filter(|id| !kept.contains(id))
            .collect();
        if removed.iter().any(|id| old.removed_uses_contact(id)) {
            return Err(in_use());
        }
        self.check_work_links(&old.space_id, removed)
    }
    pub fn hub_contact_reviews(&self, session: &str, q: ReviewsQuery) -> Result<Vec<SavedReview>> {
        let mut inner = self.active(session)?;
        let state = self.contact_state(&mut inner, &q.space_id, q.expected_revision)?;
        unique_target(state.projects.iter().filter(|p| p.id == q.project_id))?;
        let mut ids = BTreeSet::new();
        self.saved_contact_reviews(&q.space_id)?
            .into_iter()
            .filter(|r| r.project_id.as_ref() == Some(&q.project_id))
            .map(|r| {
                if r.id.trim().is_empty() || !ids.insert(r.id.clone()) {
                    return Err(invalid());
                }
                Ok(SavedReview {
                    id: r.id,
                    project_id: q.project_id.clone(),
                    title: r.title,
                    stage: r.stage,
                })
            })
            .collect()
    }
    pub fn hub_contact_read(&self, session: &str, q: ContactQuery) -> Result<ContactDetail> {
        let mut inner = self.active(session)?;
        let state = self.contact_state(&mut inner, &q.space_id, q.expected_revision)?;
        let contact = state.contact(&q.contact_id)?.clone();
        let saved = self.saved_contact_reviews(&state.space_id)?;
        let mut counts = BTreeMap::new();
        for r in &saved {
            if let Some(project) = &r.project_id {
                *counts.entry((project, &r.id)).or_insert(0_usize) += 1;
            }
        }
        let mut reviews = Vec::new();
        for r in &saved {
            let Some(project_id) = r
                .project_id
                .as_ref()
                .filter(|id| state.projects.iter().any(|p| &p.id == *id))
            else {
                continue;
            };
            let id_unique = counts.get(&(project_id, &r.id)) == Some(&1);
            let role = r
                .participants
                .iter()
                .find(|p| p.contact_id == contact.id)
                .map(|p| p.role.clone())
                .or_else(|| {
                    r.comments
                        .iter()
                        .any(|c| c.assignee_contact_id.as_ref() == Some(&contact.id))
                        .then(|| "意见负责人".to_owned())
                })
                .or_else(|| {
                    // 真实参与者和意见负责人直接属于本场。只有按 ID 反查指派时才要求项目内唯一。
                    if !id_unique {
                        return None;
                    }
                    state
                        .contact_assignments
                        .iter()
                        .find(|a| {
                            &a.project_id == project_id
                                && a.contact_id == contact.id
                                && a.review_id.as_ref() == Some(&r.id)
                        })
                        .map(|a| a.role.clone())
                });
            if let Some(role) = role {
                reviews.push(Review {
                    id: r.id.clone(),
                    id_unique,
                    project_id: project_id.clone(),
                    title: r.title.clone(),
                    stage: r.stage.clone(),
                    role,
                });
            }
        }
        Ok(ContactDetail { contact, reviews })
    }

    pub fn hub_contact_upsert(
        &self,
        session: &str,
        body: ContactInput,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        self.guarded_hub_write(
            session,
            guard,
            "contact.upsert",
            body,
            |_, _| Ok(vec![]),
            |state, input, _| {
                let mut c = Contact::new(input.name).map_err(|_| invalid())?;
                c.workspace_id = Some(state.space_id.clone());
                c.org = input.org;
                c.title = input.title;
                c.group = input.group;
                c.tags = input.tags;
                c.phone = input.phone;
                c.email = input.email;
                c.wechat = input.wechat;
                c.custom_fields = input.custom_fields;
                normalize(&mut c)?;
                if let Some(id) = &input.id {
                    state.contact(id)?;
                    c.id = id.clone();
                }
                let key = identity(&c);
                if state
                    .contact_book
                    .list_for_workspace(&state.space_id)
                    .into_iter()
                    .any(|item| item.id != c.id && identity(item) == key)
                {
                    return Err(duplicate());
                }
                let id = c.id.clone();
                if input.id.is_some() {
                    let prior = state.contact_book.get_mut(&id).ok_or_else(missing)?;
                    if c == *prior {
                        return Ok(None);
                    }
                    *prior = c;
                } else {
                    state.contact_book.add(c).map_err(|_| invalid())?;
                }
                Ok(Some(change(id, None, "contact.saved")))
            },
        )
    }

    pub fn hub_contact_delete(
        &self,
        session: &str,
        id: &str,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        self.guarded_hub_write(
            session,
            guard,
            "contact.delete",
            id,
            |_, _| Ok(vec![]),
            |state, id, _| {
                state.contact(id)?;
                if state.projects.iter().any(|p| p.details.owner() == Some(id))
                    || state.removed_uses_contact(id)
                    || state.contact_assignments.iter().any(|a| a.contact_id == id)
                    || state
                        .todos
                        .iter()
                        .any(|t| t.assignee_contact_id.as_deref() == Some(id))
                {
                    return Err(in_use());
                }
                self.check_work_links(&state.space_id, BTreeSet::from([id]))?;
                state
                    .contact_book
                    .remove_local(&state.space_id, id)
                    .map_err(|_| missing())?;
                Ok(Some(change(id.to_owned(), None, "contact.deleted")))
            },
        )
    }
}

impl AssignmentInput {
    fn selections(&self, state: &HubState) -> Result<Vec<targets::Selection>> {
        state.contact(&self.contact_id)?;
        unique_target(state.projects.iter().filter(|p| p.id == self.project_id))?;
        text(&self.role, 120)?;
        if let Some(id) = &self.id {
            let old = unique_target(state.contact_assignments.iter().filter(|a| a.id == *id))?;
            if old.contact_id != self.contact_id
                || old.project_id != self.project_id
                || old.kind != self.kind
            {
                return Err(invalid());
            }
        }
        if let Some(title) = &self.review_title {
            text(title, 256)?;
        }
        if (self.kind == AssignmentKind::File) != self.target.is_some()
            || (self.kind == AssignmentKind::Review)
                != (self.review_title.is_some() || self.review_id.is_some())
            || (self.review_title.is_some() && self.review_id.is_some())
        {
            return Err(invalid());
        }
        if let Some(selection) = &self.target {
            let t = &selection.target;
            if t.space_id != state.space_id
                || t.project_id != self.project_id
                || t.kind != targets::TargetKind::File
            {
                return Err(invalid());
            }
        }
        Ok(self.target.iter().cloned().collect())
    }
}
impl Desktop {
    pub fn hub_contact_assign(
        &self,
        session: &str,
        body: AssignmentInput,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        self.guarded_hub_write(
            session,
            guard,
            "contact.assign",
            body,
            |state, input| input.selections(state),
            |state, input, _| {
                if let Some(id) = &input.review_id {
                    text(id, 256)?;
                    let saved = self.saved_contact_reviews(&state.space_id)?;
                    unique_target(saved.iter().filter(|r| {
                        r.project_id.as_ref() == Some(&input.project_id) && r.id == *id
                    }))?;
                }
                let fresh = input.id.is_none();
                let assignment = Assignment {
                    id: input.id.unwrap_or_else(|| Uuid::new_v4().to_string()),
                    contact_id: input.contact_id,
                    project_id: input.project_id,
                    role: input.role.trim().to_owned(),
                    kind: input.kind,
                    target: input.target.map(|s| s.target),
                    review_title: clean(input.review_title)?,
                    review_id: input.review_id,
                };
                if state.contact_assignments.iter().any(|a| {
                    a.id != assignment.id
                        && a.contact_id == assignment.contact_id
                        && a.project_id == assignment.project_id
                        && a.kind == assignment.kind
                        && a.role == assignment.role
                        && a.target == assignment.target
                        && a.review_title == assignment.review_title
                        && a.review_id == assignment.review_id
                }) {
                    return Err(Error::Query {
                        code: "DUPLICATE_ASSIGNMENT",
                    });
                }
                let event = change(
                    assignment.id.clone(),
                    Some(assignment.project_id.clone()),
                    "contact.assigned",
                );
                if fresh {
                    state.contact_assignments.push(assignment);
                } else {
                    let prior = state
                        .contact_assignments
                        .iter_mut()
                        .find(|a| a.id == assignment.id)
                        .ok_or_else(missing)?;
                    if *prior == assignment {
                        return Ok(None);
                    }
                    *prior = assignment;
                }
                Ok(Some(event))
            },
        )
    }
    pub fn hub_contact_unassign(
        &self,
        session: &str,
        id: &str,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        self.guarded_hub_write(
            session,
            guard,
            "contact.unassign",
            id,
            |_, _| Ok(vec![]),
            |state, id, _| {
                let index = state
                    .contact_assignments
                    .iter()
                    .position(|a| a.id == id)
                    .ok_or_else(missing)?;
                let prior = state.contact_assignments.remove(index);
                Ok(Some(change(
                    prior.id,
                    Some(prior.project_id),
                    "contact.unassigned",
                )))
            },
        )
    }
}

#[cfg(test)]
mod tests_exchange;

mod exchange;
pub use exchange::{
    ExportPreview, ExportQuery, ExportReply, ImportInput, ImportPreview, PreviewQuery,
};
