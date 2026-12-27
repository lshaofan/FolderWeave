//! 目录只提供规范元数据。外来 ID 仅用于目录内互引，不授予本机资料或附件权限。
use super::*;
use weave_app::library::{LibraryScope, LibraryStore, StandardsCatalogDocument, ValidityStatus};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewQuery {
    space_id: String,
    expected_revision: u64,
    text: String,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Confirm {
    preview_id: String,
}
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    preview_id: String,
    source_name: String,
    items: Vec<HubLibraryItem>,
    created_count: usize,
    updated_count: usize,
    linked_supersessions: usize,
    #[serde(skip)]
    space_id: String,
    #[serde(skip)]
    revision: u64,
    #[serde(skip)]
    updates: Vec<HubLibraryItem>,
}

fn key(code: &str) -> String {
    code.split_whitespace()
        .collect::<String>()
        .to_ascii_uppercase()
}
fn decode(text: &str) -> Result<StandardsCatalogDocument> {
    if text.len() > 1024 * 1024 {
        return Err(fault("STANDARDS_LIMIT"));
    }
    let raw = text.trim_start_matches('\u{feff}');
    let doc: StandardsCatalogDocument = serde_json::from_str(raw).map_err(|_| invalid())?;
    if doc.entries.len() > 500 {
        return Err(fault("STANDARDS_LIMIT"));
    }
    if doc.version != 1
        || doc.entries.is_empty()
        || doc.source_name.as_deref().is_some_and(|s| {
            s.len() > 512 || s.contains(['/', '\\']) || s.contains(char::is_control)
        })
    {
        return Err(invalid());
    }
    let value: serde_json::Value = serde_json::from_str(raw).map_err(|_| invalid())?;
    let allowed = |obj: &serde_json::Value, names: &[&str]| {
        obj.as_object()
            .is_some_and(|m| m.keys().all(|k| names.contains(&k.as_str())))
    };
    if !allowed(&value, &["version", "sourceName", "entries"])
        || !value["entries"].as_array().is_some_and(|entries| {
            entries.iter().all(|v| {
                allowed(
                    v,
                    &[
                        "id",
                        "standardCode",
                        "title",
                        "category",
                        "issuer",
                        "publishedDate",
                        "effectiveDate",
                        "expiryDate",
                        "validity",
                        "supersededById",
                        "supersededByCode",
                        "notes",
                        "tags",
                    ],
                )
            })
        })
    {
        return Err(invalid());
    }
    Ok(doc)
}
fn merge(items: &mut Vec<HubLibraryItem>, updates: &[HubLibraryItem]) -> Result<()> {
    for next in updates {
        if let Some(old) = items.iter_mut().find(|item| item.id == next.id) {
            *old = next.clone();
        } else {
            items.push(next.clone());
        }
    }
    validate(items)
}
fn category_id(
    category: &weave_app::library::LibraryCategory,
    types: &[HubLibraryType],
) -> Result<String> {
    use weave_app::library::LibraryCategory::*;
    let kind = match category {
        Standard => "standards",
        Regulation => "law",
        ContractTemplate => "contracts",
        Product => "products",
        Technology => "technical",
        DesignAsset => "media",
        Paper => "papers",
        Finance => "finance",
        WorkTemplate => "templates",
        Case => "cases",
        Custom(name) => {
            return Ok(unique_target(types.iter().filter(|t| t.name == *name))?
                .id
                .clone())
        }
    };
    Ok(format!("type-{kind}"))
}

fn plan(st: &HubState, text: &str) -> Result<Preview> {
    let mut doc = decode(text)?;
    let types = library_import::categories(st);
    let mut by_code = BTreeMap::<String, Vec<String>>::new();
    let existing: BTreeMap<_, _> = st
        .library_items
        .iter()
        .map(|item| (&item.id, item))
        .collect();
    for item in &st.library_items {
        if !item.code.is_empty() {
            by_code
                .entry(key(&item.code))
                .or_default()
                .push(item.id.clone());
        }
    }
    let mut aliases = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for entry in &mut doc.entries {
        let code = key(&entry.standard_code);
        if code.is_empty() {
            return Err(invalid());
        }
        if !seen.insert(code.clone()) {
            return Err(fault("AMBIGUOUS"));
        }
        let ids = by_code
            .entry(code)
            .or_insert_with(|| vec![Uuid::new_v4().to_string()]);
        let id = unique_target(ids.iter())?;
        if let Some(alias) = entry.id.take() {
            if alias.is_empty()
                || alias.len() > 160
                || alias.contains(['/', '\\'])
                || alias.contains(char::is_control)
            {
                return Err(invalid());
            }
            if (existing.contains_key(&alias) && alias != *id)
                || aliases.insert(alias, id.clone()).is_some()
            {
                return Err(fault("AMBIGUOUS"));
            }
        }
        entry.id = Some(id.clone());
    }
    let mut links = Vec::new();
    for entry in &mut doc.entries {
        let target = match (
            entry.superseded_by_code.take(),
            entry.superseded_by_id.take(),
        ) {
            (Some(code), None) => {
                Some(unique_target(by_code.get(&key(&code)).into_iter().flatten())?.clone())
            }
            (None, Some(id)) => Some(
                aliases
                    .get(&id)
                    .cloned()
                    .or_else(|| existing.get(&id).map(|v| v.id.clone()))
                    .ok_or_else(|| fault("NOT_FOUND"))?,
            ),
            (None, None) => None,
            _ => return Err(invalid()),
        };
        links.push(target);
    }
    // G02 解析校验编号、日期、正文和标签。现库与目录的关系合并后统一验环，
    // 避免逐条写入时的过渡关系影响结果。
    let mut store = LibraryStore::new();
    store
        .import_standards_catalog_json(
            &serde_json::to_string(&doc).map_err(|_| invalid())?,
            LibraryScope::Space,
        )
        .map_err(|_| invalid())?;
    let now = now_ms();
    let mut updates = Vec::new();
    let mut created_count = 0;
    let mut linked_supersessions = 0;
    for ((row, input), link) in store.items.into_iter().zip(doc.entries).zip(links) {
        let mut item = match existing.get(&row.id) {
            Some(item) => (*item).clone(),
            None => {
                created_count += 1;
                HubLibraryItem {
                    id: row.id,
                    title: String::new(),
                    type_id: "type-standards".into(),
                    subcategory: String::new(),
                    date: String::new(),
                    source_org: String::new(),
                    effective_date: String::new(),
                    expiry_date: String::new(),
                    superseded_by_id: String::new(),
                    code: String::new(),
                    region: String::new(),
                    validity: "unverified".into(),
                    tags: vec![],
                    notes: String::new(),
                    storage_mode: "reference".into(),
                    attached_file_name: None,
                    project_ids: vec![],
                    created_at: now,
                    updated_at: now,
                }
            }
        };
        item.code = row.standard_code.ok_or_else(invalid)?;
        item.title = row.title;
        if let Some(v) = row.issuer {
            item.source_org = v;
        }
        if let Some(v) = row.published_date {
            item.date = v;
        }
        if let Some(v) = row.effective_date {
            item.effective_date = v;
        }
        if let Some(v) = row.expiry_date {
            item.expiry_date = v;
        }
        // 已有资料的备注、标签和自定义分类归本地用户，目录只补充规范元数据。
        if !existing.contains_key(&item.id) {
            item.notes = row.notes.unwrap_or_default();
            item.tags = row.tags;
            item.type_id = category_id(&row.category, &types)?;
        }
        if let Some(v) = input.validity {
            item.validity = match v {
                ValidityStatus::Upcoming => "upcoming",
                ValidityStatus::Active => "effective",
                ValidityStatus::Superseded => "superseded",
                ValidityStatus::Repealed => "obsolete",
                ValidityStatus::Unverified => "unverified",
            }
            .into();
            if v != ValidityStatus::Superseded {
                item.superseded_by_id.clear();
            }
        }
        if let Some(v) = link {
            linked_supersessions += 1;
            item.superseded_by_id = v;
            item.validity = "superseded".into();
        }
        item.updated_at = now.max(item.updated_at.saturating_add(1));
        updates.push(item);
    }
    merge(&mut st.library_items.clone(), &updates)?;
    let mut items = updates.clone();
    for item in &mut items {
        item.project_ids.clear();
        item.attached_file_name = None;
        if existing.contains_key(&item.id) {
            item.notes.clear();
            item.tags.clear();
        }
        item.region.clear();
        item.subcategory.clear();
    }
    Ok(Preview {
        preview_id: Uuid::new_v4().to_string(),
        source_name: doc.source_name.unwrap_or_default(),
        created_count,
        updated_count: items.len() - created_count,
        linked_supersessions,
        items,
        space_id: st.space_id.clone(),
        revision: st.revision,
        updates,
    })
}
impl Desktop {
    pub fn hub_standards_preview(&self, s: &str, q: PreviewQuery) -> Result<Preview> {
        let (mut inner, space) = self.active_space_for_write(s)?;
        let st = self.load_hub_state_raw(&space)?;
        check(&st, &q.space_id, q.expected_revision)?;
        let window = inner.window(&self.label)?;
        window.standards = None;
        let preview = plan(&st, &q.text)?;
        window.standards = Some(Arc::new(preview.clone()));
        Ok(preview)
    }
    pub fn hub_standards_apply(
        &self,
        s: &str,
        input: Confirm,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        self.guarded_hub_write(
            s,
            guard,
            "standards_apply",
            input,
            |_, _| Ok(vec![]),
            |st, input, pending| {
                let plan = pending
                    .standards
                    .as_ref()
                    .filter(|p| p.preview_id == input.preview_id)
                    .ok_or(WorkspaceError::StaleRevision)?;
                check(st, &plan.space_id, plan.revision)?;
                merge(&mut st.library_items, &plan.updates)?;
                st.library_types = library_import::categories(st);
                Ok(Some(activity::Change {
                    object_kind: "library",
                    object_id: input.preview_id,
                    project_id: None,
                    reason: "catalog",
                }))
            },
        )
    }
}
