use super::*;
#[cfg(test)]
mod tests;

fn fault(code: &'static str) -> Error {
    Error::Query { code }
}
fn invalid() -> Error {
    fault("INVALID_INPUT")
}
fn day(s: &str) -> Result<i64> {
    standard_day(s).ok_or_else(invalid)
}
fn nonempty(s: &str) -> Option<&str> {
    (!s.is_empty()).then_some(s)
}

fn active_projects(st: &HubState) -> BTreeSet<&String> {
    st.projects
        .iter()
        .map(|p| &p.id)
        .filter(|id| !st.removals.contains_key(*id))
        .collect()
}

// 活跃项目之外的旧关系只归原资料保管，不由当前编辑表单增删，也不随交换包转交。
fn retain_unavailable(ids: &mut Vec<String>, old: &HubLibraryItem, visible: &BTreeSet<&String>) {
    let mut included: BTreeSet<_> = ids.iter().cloned().collect();
    for id in &old.project_ids {
        if !visible.contains(id) && included.insert(id.clone()) {
            ids.push(id.clone());
        }
    }
}
pub(super) fn strip_private_projects(st: &mut HubState) {
    let visible: BTreeSet<String> = active_projects(st).into_iter().cloned().collect();
    for item in &mut st.library_items {
        item.project_ids.retain(|id| visible.contains(id));
    }
}

pub(super) fn check_edit(st: &HubState, q: &mut HubLibraryItemUpsertInput) -> Result<()> {
    let old =
        q.id.as_ref()
            .and_then(|id| st.library_items.iter().find(|item| &item.id == id));
    if let Some(date) = q.date.as_deref().and_then(nonempty) {
        if old.is_none_or(|v| v.date != date) {
            day(date)?;
        }
    }
    if let Some(value) = &q.validity {
        if normalize_validity(value) != *value {
            return Err(invalid());
        }
    }
    if q.superseded_by_id.as_deref() == Some("")
        && old.is_some_and(|v| !v.superseded_by_id.is_empty())
        && q.validity.as_deref().is_none_or(|v| v == "superseded")
    {
        return Err(invalid());
    }
    if let Some(ids) = &mut q.project_ids {
        let visible = active_projects(st);
        let existing: BTreeSet<_> = old.into_iter().flat_map(|v| v.project_ids.iter()).collect();
        if ids
            .iter()
            .any(|id| !visible.contains(id) && !existing.contains(id))
        {
            return Err(fault("NOT_FOUND"));
        }
        let mut seen = BTreeSet::new();
        ids.retain(|id| seen.insert(id.clone()));
        if let Some(item) = old {
            retain_unavailable(ids, item, &visible);
        }
    }
    Ok(())
}

pub(super) fn validate(items: &[HubLibraryItem]) -> Result<()> {
    let mut links = BTreeMap::new();
    for item in items {
        if item.id.trim().is_empty()
            || item.id.contains(['/', '\\'])
            || item.id.contains(char::is_control)
            || normalize_validity(&item.validity) != item.validity
        {
            return Err(invalid());
        }
        if links.insert(&item.id, &item.superseded_by_id).is_some() {
            return Err(fault("AMBIGUOUS"));
        }
        let start = nonempty(&item.effective_date).map(day).transpose()?;
        let end = nonempty(&item.expiry_date).map(day).transpose()?;
        // 旧资料的发布日期可能只填到月份；不为它推算日号。
        if start.zip(end).is_some_and(|(a, b)| a > b)
            || standard_day(&item.date)
                .zip(start.or(end))
                .is_some_and(|(a, b)| a > b)
        {
            return Err(invalid());
        }
        if !item.superseded_by_id.is_empty() && item.validity != "superseded" {
            return Err(invalid());
        }
    }
    let mut done = BTreeSet::new();
    for item in items {
        let mut seen = BTreeSet::new();
        let mut id = &item.id;
        while !id.is_empty() && !done.contains(id) {
            if !seen.insert(id) {
                return Err(fault("REPLACEMENT_CYCLE"));
            }
            id = links.get(id).ok_or_else(|| fault("NOT_FOUND"))?;
        }
        done.extend(seen);
    }
    Ok(())
}

// 本地历史和知识引用由资料 ID 关联。同号不同创建时刻不能借还原重新绑定。
pub(super) fn validate_documents(st: &HubState, incoming: &[HubLibraryItem]) -> Result<()> {
    validate(incoming)?;
    let ids: BTreeMap<_, _> = st
        .library_items
        .iter()
        .map(|item| (&item.id, item.created_at))
        .collect();
    let knowledge = st.knowledge_target_ids(knowledge::Kind::Library);
    let mut retired = BTreeMap::new();
    for (id, revision, created) in st
        .activities
        .values()
        .filter_map(activity::Activity::library_deleted)
    {
        if retired.get(id).is_none_or(|(v, _)| *v < revision) {
            retired.insert(id, (revision, created));
        }
    }
    for item in incoming {
        if let Some(created) = ids.get(&item.id) {
            if *created != item.created_at {
                return Err(invalid());
            }
        } else if let Some((_, Some(created))) = retired.get(item.id.as_str()) {
            if *created == 0 || *created != item.created_at {
                return Err(invalid());
            }
        } else if knowledge.contains(item.id.as_str()) {
            // 旧档中只剩引用，无法确认新来的条目是否原本的资料。
            return Err(invalid());
        }
    }
    Ok(())
}

// 交换时旧客户端不知道这三个字段，不能把省略当作用户确认的解除或清空。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Incoming {
    #[serde(default, deserialize_with = "provided")]
    effective_date: Option<String>,
    #[serde(default, deserialize_with = "provided")]
    expiry_date: Option<String>,
    #[serde(default, deserialize_with = "provided")]
    superseded_by_id: Option<String>,
    #[serde(flatten)]
    item: HubLibraryItem,
}

fn provided<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}
pub(super) fn unpack(
    rows: Vec<Incoming>,
    st: &HubState,
    projects: &[HubProject],
) -> Result<Vec<HubLibraryItem>> {
    let current = &st.library_items;
    let supplied: BTreeSet<_> = projects.iter().map(|p| &p.id).collect();
    let mut items = Vec::with_capacity(rows.len());
    let mut missing = Vec::with_capacity(rows.len());
    for mut row in rows {
        missing.push((
            row.effective_date.is_none(),
            row.expiry_date.is_none(),
            row.superseded_by_id.is_none(),
        ));
        row.item.effective_date = row.effective_date.unwrap_or_default();
        row.item.expiry_date = row.expiry_date.unwrap_or_default();
        row.item.superseded_by_id = row.superseded_by_id.unwrap_or_default();
        row.item.project_ids.retain(|id| supplied.contains(id));
        items.push(row.item);
    }
    validate_documents(st, &items)?;
    let index: BTreeMap<_, _> = current.iter().map(|i| (&i.id, i)).collect();
    for (item, (start, end, link)) in items.iter_mut().zip(missing) {
        let Some(old) = index.get(&item.id) else {
            continue;
        };
        // 只有包中已核实的项目可覆盖关联。包外本地项目（包括当前可见者）不参与此次更新。
        retain_unavailable(&mut item.project_ids, old, &supplied);
        if start {
            item.effective_date.clone_from(&old.effective_date);
        }
        if end {
            item.expiry_date.clone_from(&old.expiry_date);
        }
        if link && !old.superseded_by_id.is_empty() {
            item.superseded_by_id.clone_from(&old.superseded_by_id);
            item.validity.clone_from(&old.validity);
        }
    }
    Ok(items)
}

mod catalog;
pub use catalog::{Confirm, Preview, PreviewQuery};
use weave_app::library::{standard_day, standards_today};

fn check(st: &HubState, space: &str, revision: u64) -> Result<()> {
    if st.space_id != space {
        return Err(WorkspaceError::StaleSession.into());
    }
    if st.revision != revision {
        return Err(WorkspaceError::StaleRevision.into());
    }
    Ok(())
}
fn today() -> Result<String> {
    standards_today().ok_or_else(|| fault("DATE_UNAVAILABLE"))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    space_id: String,
    expected_revision: u64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImpactQuery {
    space_id: String,
    expected_revision: u64,
    item_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Target {
    Project { project_id: String },
    Knowledge { page_id: String, block_id: String },
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Replace {
    item_id: String,
    replacement_id: String,
    targets: Vec<Target>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Impact {
    item_id: String,
    chain: Vec<String>,
    latest_id: Option<String>,
    targets: BTreeSet<Target>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Reminder {
    item_id: String,
    reason: &'static str,
    days_until_expiry: Option<i64>,
    impact_count: usize,
}
#[derive(Serialize)]
pub struct Reminders {
    today: String,
    items: Vec<Reminder>,
}

fn visible_page<'a>(
    p: &'a HubKnowledgePage,
    pages: &BTreeMap<&'a str, &'a HubKnowledgePage>,
) -> bool {
    let mut cursor = Some(p);
    let mut seen = BTreeSet::new();
    while let Some(page) = cursor {
        if page.trashed_at.is_some() || !seen.insert(&page.id) {
            return false;
        }
        let Some(parent) = page.parent_id.as_deref() else {
            return true;
        };
        cursor = pages.get(parent).copied();
    }
    false
}

fn references(st: &HubState) -> BTreeMap<&str, BTreeSet<Target>> {
    let mut out = BTreeMap::<&str, BTreeSet<Target>>::new();
    let projects = active_projects(st);
    for item in &st.library_items {
        for id in &item.project_ids {
            if projects.contains(id) {
                out.entry(&item.id).or_default().insert(Target::Project {
                    project_id: id.clone(),
                });
            }
        }
    }
    let pages: BTreeMap<_, _> = st
        .knowledge_pages
        .iter()
        .map(|p| (p.id.as_str(), p))
        .collect();
    for page in &st.knowledge_pages {
        if !visible_page(page, &pages) {
            continue;
        }
        for r in &page.references {
            if r.kind == knowledge::Kind::Library {
                out.entry(&r.target_id)
                    .or_default()
                    .insert(Target::Knowledge {
                        page_id: page.id.clone(),
                        block_id: r.block_id.clone(),
                    });
            }
        }
    }
    out
}
fn impact(st: &HubState, id: &str, date: &str) -> Result<Impact> {
    validate(&st.library_items)?;
    let index: BTreeMap<_, _> = st
        .library_items
        .iter()
        .map(|item| (item.id.as_str(), item))
        .collect();
    let mut chain = Vec::new();
    let mut item = *index.get(id).ok_or_else(|| fault("NOT_FOUND"))?;
    loop {
        chain.push(item.id.clone());
        if item.superseded_by_id.is_empty() {
            break;
        }
        item = *index
            .get(item.superseded_by_id.as_str())
            .ok_or_else(invalid)?;
    }
    let eligible = chain.len() > 1
        && item.validity == "effective"
        && (item.effective_date.is_empty() || item.effective_date.as_str() <= date)
        && (item.expiry_date.is_empty() || item.expiry_date.as_str() >= date);
    Ok(Impact {
        item_id: id.into(),
        chain,
        latest_id: eligible.then(|| item.id.clone()),
        targets: references(st).remove(id).unwrap_or_default(),
    })
}
fn reminders(st: &HubState, today: String) -> Result<Reminders> {
    let now = standard_day(&today).ok_or_else(invalid)?;
    let refs = references(st);
    let mut items = Vec::new();
    for item in &st.library_items {
        let impact_count = refs.get(item.id.as_str()).map_or(0, BTreeSet::len);
        let days = standard_day(&item.expiry_date).map(|d| d - now);
        let reason = match item.validity.as_str() {
            "superseded" | "obsolete" if impact_count == 0 => continue,
            "superseded" => "superseded",
            "obsolete" => "obsolete",
            _ if days.is_some_and(|d| d < 0) => "expired",
            _ if days.is_some_and(|d| d <= 30) => "expiring",
            _ => continue,
        };
        items.push(Reminder {
            item_id: item.id.clone(),
            reason,
            days_until_expiry: days,
            impact_count,
        });
    }
    items.sort_by_key(|r| r.days_until_expiry.unwrap_or(i64::MAX));
    Ok(Reminders { today, items })
}

impl Desktop {
    pub fn hub_standard_impact(&self, s: &str, q: ImpactQuery) -> Result<Impact> {
        let mut inner = self.active(s)?;
        let st = self.load_hub_state_raw(&inner.store()?.current()?.active_id)?;
        check(&st, &q.space_id, q.expected_revision)?;
        impact(&st, &q.item_id, &today()?)
    }
    pub fn hub_standard_reminders(&self, s: &str, q: Query) -> Result<Reminders> {
        let mut inner = self.active(s)?;
        let st = self.load_hub_state_raw(&inner.store()?.current()?.active_id)?;
        check(&st, &q.space_id, q.expected_revision)?;
        reminders(&st, today()?)
    }
    pub fn hub_standard_replace(
        &self,
        s: &str,
        input: Replace,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        self.guarded_hub_write(
            s,
            guard,
            "standard_replace",
            input,
            |_, _| Ok(vec![]),
            |st, q, pending| {
                if q.targets.is_empty() || q.targets.len() > 1000 {
                    return Err(invalid());
                }
                let report = impact(st, &q.item_id, &today()?)?;
                if report.latest_id.as_ref() != Some(&q.replacement_id) {
                    return Err(invalid());
                }
                let mut pages = BTreeMap::<&str, BTreeSet<&str>>::new();
                let mut selected = BTreeSet::new();
                for target in &q.targets {
                    if !selected.insert(target) || !report.targets.contains(target) {
                        return Err(invalid());
                    }
                    match target {
                        Target::Project { project_id } => {
                            for i in &mut st.library_items {
                                if i.id == q.item_id {
                                    i.project_ids.retain(|p| p != project_id);
                                } else if i.id == q.replacement_id {
                                    if !i.project_ids.contains(project_id) {
                                        i.project_ids.push(project_id.clone());
                                    }
                                } else {
                                    continue;
                                }
                                i.updated_at = now_ms().max(i.updated_at.saturating_add(1));
                            }
                        }
                        Target::Knowledge { page_id, block_id } => {
                            pages.entry(page_id).or_default().insert(block_id);
                        }
                    }
                }
                for (page, blocks) in pages {
                    self.replace_standard_references(
                        st,
                        page,
                        &blocks,
                        &q.item_id,
                        &q.replacement_id,
                    )?;
                }
                let object_id = q.item_id.clone();
                pending.replacement = Some(q);
                Ok(Some(activity::Change {
                    object_kind: "library",
                    object_id,
                    project_id: None,
                    reason: "replace",
                }))
            },
        )
    }
}
