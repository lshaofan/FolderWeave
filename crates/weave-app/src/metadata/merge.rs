//! 只保留最近一次合并的反向操作。撤销不回滚其他属性或后来添加的标签。
use super::*;

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Merge {
    into: String,
    source: Tag,
    position: usize,
    children: Vec<String>,
    changes: BTreeMap<String, BTreeMap<String, Membership>>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Membership {
    position: usize,
    had_target: bool,
}

impl Merge {
    pub(super) fn redirect_owner(&mut self, prior: &str, next: &str) -> Result<()> {
        if self.changes.keys().any(|id| id != prior) {
            return Err(InvalidMetadata);
        }
        if let Some(changes) = self.changes.remove(prior) {
            self.changes.insert(next.to_owned(), changes);
        }
        Ok(())
    }
    pub(super) fn preview(&self) -> MergePreview {
        MergePreview {
            source: self.source.name.clone(),
            into: self.into.clone(),
            affected_projects: self.changes.len(),
            affected_records: self.changes.values().map(BTreeMap::len).sum(),
        }
    }

    pub(super) fn touches(&self, project: &str, records: &[String], tags: &[String]) -> bool {
        tags.contains(&self.into)
            && self
                .changes
                .get(project)
                .is_some_and(|affected| records.iter().any(|id| affected.contains_key(id)))
    }
}

impl Catalog {
    pub(super) fn merge(&mut self, id: &str, into: String) -> Result<()> {
        if id == into || !self.tags.iter().any(|t| t.id == into) {
            return Err(InvalidMetadata);
        }
        let position = self
            .tags
            .iter()
            .position(|t| t.id == id)
            .ok_or(InvalidMetadata)?;
        let source = self.tags.remove(position);
        let mut children = vec![];
        for tag in &mut self.tags {
            if tag.parent_id.as_deref() == Some(id) {
                children.push(tag.id.clone());
                tag.parent_id = Some(into.clone());
            }
        }
        let mut changes = BTreeMap::new();
        for (owner, rows) in &mut self.assignments {
            let mut memberships = BTreeMap::new();
            for row in rows {
                if let Some(position) = row.tag_ids.iter().position(|key| key == id) {
                    let had_target = row.tag_ids.contains(&into);
                    memberships.insert(
                        row.record_id.clone(),
                        Membership {
                            position,
                            had_target,
                        },
                    );
                    if had_target {
                        row.tag_ids.remove(position);
                    } else {
                        row.tag_ids[position] = into.clone();
                    }
                }
            }
            if !memberships.is_empty() {
                changes.insert(owner.clone(), memberships);
            }
        }
        self.undo = Some(Merge {
            source,
            position,
            into,
            children,
            changes,
        });
        Ok(())
    }

    pub(super) fn undo_merge(&mut self) -> Result<()> {
        let Merge {
            source,
            position,
            into,
            children,
            mut changes,
        } = self.undo.take().ok_or(InvalidMetadata)?;
        if position > self.tags.len() || !self.tags.iter().any(|tag| tag.id == into) {
            return Err(InvalidMetadata);
        }
        for child in children {
            let tag = self
                .tags
                .iter_mut()
                .find(|t| t.id == child)
                .ok_or(InvalidMetadata)?;
            if tag.parent_id.as_ref() != Some(&into) {
                return Err(InvalidMetadata);
            }
            tag.parent_id = Some(source.id.clone());
        }
        for (owner, rows) in &mut self.assignments {
            let Some(mut memberships) = changes.remove(owner) else {
                continue;
            };
            for row in rows {
                let Some(history) = memberships.remove(&row.record_id) else {
                    continue;
                };
                let target = row
                    .tag_ids
                    .iter()
                    .position(|id| id == &into)
                    .ok_or(InvalidMetadata)?;
                if history.had_target {
                    row.tag_ids
                        .insert(history.position.min(row.tag_ids.len()), source.id.clone());
                } else {
                    row.tag_ids[target] = source.id.clone();
                }
            }
            if !memberships.is_empty() {
                return Err(InvalidMetadata);
            }
        }
        if !changes.is_empty() {
            return Err(InvalidMetadata);
        }
        self.tags.insert(position, source);
        Ok(())
    }

    // 在空间范围只展示数量，不向当前项目返回其他项目的 ID、字段值或记录列表。
    pub(super) fn summarize(&mut self, project: &str) {
        let mut totals = HashMap::new();
        for (owner, rows) in &self.assignments {
            let mut seen = HashSet::new();
            for id in rows.iter().flat_map(|r| &r.tag_ids) {
                let (local, projects, records) = totals.entry(id).or_insert((0, 0, 0));
                *local += usize::from(owner == project);
                *projects += usize::from(seen.insert(id));
                *records += 1;
            }
        }
        for tag in &mut self.tags {
            let (local, projects, records) = totals.get(&tag.id).copied().unwrap_or_default();
            tag.count = local;
            tag.affected_projects = Some(projects);
            tag.affected_records = Some(records);
        }
    }
}
