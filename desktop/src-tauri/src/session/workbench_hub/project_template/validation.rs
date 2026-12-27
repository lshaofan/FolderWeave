//! 导入包只能声明结构。即使伪造剥离标记也不能引入路径、外来身份或不可编辑的依赖。
use super::*;
use package::unsafe_text;
use weave_app::{
    browser::TransferDir,
    work::schedule::{validate_schedule_entries, ScheduleEntry},
};

fn required(value: &str) -> bool {
    !value.trim().is_empty() && !unsafe_text(value)
}
fn token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_:.".contains(&c))
}
fn check_dirs(paths: &[String]) -> Result<()> {
    let mut seen = BTreeSet::new();
    for path in paths {
        if path.len() > 4096
            || path.split('/').count() > 129
            || path.split('/').any(|s| {
                s.starts_with('.')
                    || s.ends_with([' ', '.'])
                    || s.contains([':', '*', '?', '|', '"', '<', '>'])
                    || !required(s)
                    || originals::check_name(s).is_err()
            })
            || !seen.insert(TransferDir::name_key(path))
        {
            return Err(invalid());
        }
    }
    Ok(())
}

pub(in crate::session::workbench_hub) fn deserialize_plan<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Plan>, D::Error> {
    let plan = Option::<Plan>::deserialize(d)?;
    if let Some(p) = &plan {
        p.validate()
            .map_err(|_| serde::de::Error::custom("invalid template plan"))?;
    }
    Ok(plan)
}

impl Plan {
    pub(super) fn validate(&self) -> Result<()> {
        if self.directories.len() > 2000
            || [
                &self.stages,
                &self.rules,
                &self.fields,
                &self.reviews,
                &self.references,
                &self.roles,
            ]
            .iter()
            .any(|items| items.len() > 2000 || items.iter().any(|s| !required(s)))
        {
            return Err(invalid());
        }
        check_dirs(&self.directories)
    }
}

fn safe_values(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::String(v) => !unsafe_text(v),
        serde_json::Value::Array(a) => a.iter().all(safe_values),
        serde_json::Value::Object(o) => o.values().all(safe_values),
        _ => true,
    }
}

fn slots(values: &[Slot]) -> Result<BTreeSet<&str>> {
    let mut seen = BTreeSet::new();
    for item in values {
        if !token(&item.id) || !required(&item.label) || !seen.insert(item.id.as_str()) {
            return Err(invalid());
        }
    }
    Ok(seen)
}
impl Package {
    pub(super) fn validate(&self) -> Result<()> {
        let b = &self.base;
        let w = &self.workbench;
        if b.kind != e06::TemplateKind::Project
            || !b.stripped_real_files
            || !b.stripped_sensitive_fields
            || w.tasks.len() != b.default_todos.len()
            || !required(&w.project_type)
            || w.duration.is_some_and(|v| !(0..=2_932_896).contains(&v))
        {
            return Err(invalid());
        }
        if [
            b.directories.len(),
            b.stages.len(),
            b.rule_structures.len(),
            b.preserved_placeholders.len(),
            b.field_definitions.len(),
            w.tasks.len(),
            w.roles.len(),
            w.references.len(),
        ]
        .iter()
        .any(|n| *n > 2000)
        {
            return Err(fault("TEMPLATE_TOO_LARGE"));
        }
        self.bytes()?;
        let mut doc = serde_json::to_value(self).map_err(|_| invalid())?;
        doc["directories"] = serde_json::Value::Null;
        if !safe_values(&doc) {
            return Err(invalid());
        }
        check_dirs(&b.directories)?;
        let mut keys = BTreeSet::new();
        if b.stages.iter().any(|x| !required(&x.name))
            || b.rule_structures
                .iter()
                .any(|x| x.auto_execute || !required(&x.name))
            || b.field_definitions.iter().any(|x| {
                !required(&x.label)
                    || !required(&x.key)
                    || x.key.trim() != x.key
                    || x.key.contains('/')
                    || !keys.insert(&x.key)
            })
            || b.preserved_placeholders.iter().any(|x| !required(&x.label))
        {
            return Err(invalid());
        }
        if let Some(c) = &b.canvas_skeleton {
            let mut nodes = BTreeSet::new();
            let mut edges = BTreeSet::new();
            if c.nodes.len() > 2000 || c.edges.len() > 4000 {
                return Err(fault("TEMPLATE_TOO_LARGE"));
            }
            for n in &c.nodes {
                if !token(&n.id) || !nodes.insert(&n.id) || !required(&n.title) {
                    return Err(invalid());
                }
            }
            if c.nodes.iter().any(|n| {
                n.parent_id
                    .as_ref()
                    .is_some_and(|p| p == &n.id || !nodes.contains(p))
            }) || c.edges.iter().any(|e| {
                !token(&e.id)
                    || !edges.insert(&e.id)
                    || !nodes.contains(&e.from_id)
                    || !nodes.contains(&e.to_id)
                    || e.from_id == e.to_id
            }) {
                return Err(invalid());
            }
        }
        slots(&w.references)?;
        let roles = slots(&w.roles)?;
        if w.owner_role.as_deref().is_some_and(|r| !roles.contains(r))
            || w.roles.iter().any(|r| {
                r.label.trim() != r.label
                    || r.label.chars().count() > 120
                    || (r.label == "负责人") != (w.owner_role.as_ref() == Some(&r.id))
            })
            || !b
                .preserved_placeholders
                .iter()
                .filter(|v| v.kind != "review")
                .map(|v| &v.label)
                .eq(w.references.iter().map(|r| &r.label))
        {
            return Err(invalid());
        }
        let all: BTreeMap<_, _> = w.tasks.iter().map(|t| (&t.id, t)).collect();
        if all.len() != w.tasks.len() {
            return Err(invalid());
        }
        let mut graph = vec![];
        for (task, brief) in w.tasks.iter().zip(&b.default_todos) {
            let mut seen = BTreeSet::new();
            if !token(&task.id)
                || !required(&task.title)
                || task.title != brief.title
                || (!brief.priority.is_empty() && task.priority != brief.priority)
                || !matches!(task.kind.as_str(), "todo" | "task")
                || !matches!(task.priority.as_str(), "low" | "medium" | "high" | "urgent")
                || task.weight > 10000
                || task.subtasks.len() > 2000
                || task.subtasks.iter().any(|x| !required(x))
                || (task.kind != "task"
                    && (task.weight == 0 || task.milestone || !task.dependencies.is_empty()))
                || (task.milestone && task.due_offset.is_none())
                || task.role_id.as_deref().is_some_and(|r| !roles.contains(r))
                || task
                    .start_offset
                    .zip(task.due_offset)
                    .is_some_and(|(a, b)| b < a)
                || task
                    .start_offset
                    .into_iter()
                    .chain(task.due_offset)
                    .any(|x| x.unsigned_abs() > 2_932_896)
                || task.dependencies.len() > 256
                || task
                    .dependencies
                    .iter()
                    .any(|d| !seen.insert(d) || all.get(d).is_none_or(|t| t.kind != "task"))
            {
                return Err(invalid());
            }
            graph.push(ScheduleEntry {
                id: &task.id,
                start_date: None,
                due_date: None,
                dependencies: &task.dependencies,
            });
        }
        validate_schedule_entries(&graph).map_err(|_| invalid())?;
        Ok(())
    }
}
