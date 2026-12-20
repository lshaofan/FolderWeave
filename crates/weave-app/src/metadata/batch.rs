//! 只保存实际发生改变的归属或字段原值。后续编辑会使这份逆操作失效。
use super::*;

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Batch {
    pub(super) project_id: String,
    pub(super) changes: Vec<Change>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Change {
    pub(super) record_id: String,
    position: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tag_ids: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) values: Values,
}

impl Batch {
    pub(super) fn preview(&self, assignments: &[Assignment]) -> BatchPreview {
        use std::collections::BTreeSet;
        let mut tags = BTreeSet::new();
        let mut fields = BTreeSet::new();
        for change in &self.changes {
            fields.extend(change.values.keys().cloned());
            if let Some(prior) = &change.tag_ids {
                let current = assignments
                    .iter()
                    .find(|row| row.record_id == change.record_id)
                    .map_or(&[][..], |row| row.tag_ids.as_slice());
                tags.extend(prior.iter().filter(|id| !current.contains(id)).cloned());
                tags.extend(current.iter().filter(|id| !prior.contains(id)).cloned());
            }
        }
        BatchPreview {
            record_ids: self
                .changes
                .iter()
                .map(|change| change.record_id.clone())
                .collect(),
            tag_ids: tags.into_iter().collect(),
            field_ids: fields.into_iter().collect(),
        }
    }
}

impl Change {
    fn between(position: usize, previous: Assignment, current: &Assignment) -> Option<Self> {
        let tag_ids = (previous.tag_ids != current.tag_ids).then_some(previous.tag_ids);
        // 空数组表示此前未赋值。按变更前后的键并集记录，兼顾新增、覆盖和清空。
        let mut values = Values::new();
        for id in current.values.keys() {
            if !previous.values.contains_key(id) {
                values.insert(id.clone(), vec![]);
            }
        }
        for (key, items) in previous.values {
            if current.values.get(&key) != Some(&items) {
                values.insert(key, items);
            }
        }
        if tag_ids.is_none() && values.is_empty() {
            return None;
        }
        Some(Self {
            position,
            record_id: previous.record_id,
            tag_ids,
            values,
        })
    }
}

impl Catalog {
    pub(super) fn batch(
        &mut self,
        project: &str,
        ids: Vec<String>,
        allowed: &[String],
        apply: impl Fn(&mut Assignment),
    ) -> Result<()> {
        if ids.is_empty()
            || ids.len() > 256
            || !distinct(&ids)
            || ids.iter().any(|id| !allowed.contains(id))
        {
            return Err(InvalidMetadata);
        }
        let mut changes = vec![];
        let multiple = ids.len() > 1;
        let rows = self.assignments.entry(project.to_owned()).or_default();
        for id in ids {
            let index = rows
                .iter()
                .position(|row| row.record_id == id)
                .unwrap_or_else(|| {
                    rows.push(Assignment {
                        record_id: id,
                        tag_ids: vec![],
                        values: BTreeMap::new(),
                    });
                    rows.len() - 1
                });
            let row = &mut rows[index];
            let previous = multiple.then(|| row.clone());
            apply(row);
            if let Some(change) = previous.and_then(|before| Change::between(index, before, row)) {
                changes.push(change);
            }
        }
        if !changes.is_empty() {
            changes.sort_by_key(|c| c.position);
            self.last_batch = Some(Batch {
                project_id: project.to_owned(),
                changes,
            });
        }
        self.prune(project);
        Ok(())
    }

    fn prune(&mut self, project: &str) {
        if let Some(rows) = self.assignments.get_mut(project) {
            rows.retain(|r| !r.tag_ids.is_empty() || !r.values.is_empty());
            if rows.is_empty() {
                self.assignments.remove(project);
            }
        }
    }

    pub(super) fn undo_batch(&mut self, project: &str) -> Result<()> {
        let batch = self.last_batch.take().ok_or(InvalidMetadata)?;
        if batch.project_id != project {
            return Err(InvalidMetadata);
        }
        let rows = self.assignments.entry(project.to_owned()).or_default();
        for change in batch.changes {
            let index = if let Some(index) = rows
                .iter()
                .position(|row| row.record_id == change.record_id)
            {
                index
            } else {
                if change.position > rows.len() {
                    return Err(InvalidMetadata);
                }
                rows.insert(
                    change.position,
                    Assignment {
                        record_id: change.record_id,
                        tag_ids: vec![],
                        values: Values::new(),
                    },
                );
                change.position
            };
            let row = &mut rows[index];
            if let Some(tags) = change.tag_ids {
                row.tag_ids = tags;
            }
            for (id, items) in change.values {
                if items.is_empty() {
                    row.values.remove(&id);
                } else {
                    row.values.insert(id, items);
                }
            }
        }
        self.prune(project);
        Ok(())
    }
}
