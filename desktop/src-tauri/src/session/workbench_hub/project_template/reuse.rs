//! 槽位只表达结构。下面的本机索引不授予访问权，也不随工作台包或模板交换。
use super::*;
use package::{clean, role, slot};

#[derive(Clone, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub(in crate::session::workbench_hub) struct Bindings {
    pub(super) assignments: BTreeMap<String, usize>,
    pub(super) tasks: BTreeMap<String, usize>,
    pub(super) references: BTreeMap<String, u64>,
    pub(super) rules: Vec<e06::TemplateRuleStructure>,
    pub(super) fields: Vec<e06::TemplateFieldDefinition>,
}

pub(super) fn fixed_role(label: &str) -> bool {
    matches!(label, "负责人" | "参与人" | "审核人" | "经办人")
}

pub(super) fn builtin_field(key: &str) -> bool {
    matches!(
        key,
        "code" | "department" | "projectType" | "startDate" | "dueDate" | "members" | "notes"
    )
}

fn role_text(label: &str, blocked: &[&str], fallback: &str) -> String {
    if fixed_role(label) {
        label.to_owned()
    } else {
        clean(label, blocked, fallback)
    }
}

#[derive(Default)]
pub(super) struct Roles {
    pub(super) roles: Vec<Slot>,
    pub(super) owner_role: Option<String>,
    people: BTreeMap<String, String>,
    confirmed: BTreeMap<usize, String>,
}

impl Roles {
    fn owner(&mut self) -> String {
        self.owner_role
            .get_or_insert_with(|| role(&mut self.roles, "负责人"))
            .clone()
    }
    pub(super) fn extract(st: &HubState, p: &HubProject, blocked: &[&str]) -> Self {
        let mut out = Self::default();
        let original = p.details.template_plan.as_ref();
        for label in original.into_iter().flat_map(|v| &v.roles) {
            if label == "负责人" {
                out.owner();
            } else {
                role(&mut out.roles, &role_text(label, blocked, "参与人"));
            }
        }
        if let Some(id) = p.details.owner() {
            let owner = out.owner();
            out.people.insert(id.to_owned(), owner);
        }
        for m in &p.members {
            if m.role == "owner" && p.details.owner_contact_id.is_none() && out.owner_role.is_none()
            {
                out.owner();
            } else {
                let label = match m.role.as_str() {
                    "owner" | "participant" | "负责人" | "" => "参与人".into(),
                    "reviewer" => "审核人".into(),
                    raw => clean(raw, blocked, "参与人"),
                };
                role(&mut out.roles, &label);
            }
        }
        let mut represented = BTreeSet::new();
        for a in st
            .contact_assignments
            .iter()
            .filter(|a| a.project_id == p.id)
        {
            let fallback = match a.kind {
                contacts::AssignmentKind::Review => "审核人",
                contacts::AssignmentKind::Project => "参与人",
                _ => continue,
            };
            let label = role_text(&a.role, blocked, fallback);
            let index = p
                .details
                .template_bindings
                .as_ref()
                .and_then(|b| b.assignments.get(&a.id))
                .copied();
            let prev = index.filter(|i| out.roles.get(*i).is_some_and(|v| v.label == label));
            if label == "负责人" {
                // 负责人只看项目上的明确决定，不能被旧指派或同名角色复活。
                if p.details.owner() == Some(&a.contact_id) {
                    if let Some(i) = prev {
                        out.confirmed.insert(i, a.contact_id.clone());
                    }
                }
                continue;
            }
            if !represented.insert((&a.contact_id, label.clone())) {
                continue;
            }
            let key = if let Some(i) = prev {
                out.confirmed.insert(i, a.contact_id.clone());
                out.roles[i].id.clone()
            } else {
                role(&mut out.roles, &label)
            };
            out.people.entry(a.contact_id.clone()).or_insert(key);
        }
        out
    }
    pub(super) fn for_task(&mut self, t: &HubTodo, p: &HubProject) -> Option<String> {
        if let Some(b) = &p.details.template_bindings {
            if let Some(&index) = b.tasks.get(&t.id) {
                let matched = match &t.assignee_contact_id {
                    Some(current) => self.confirmed.get(&index) == Some(current),
                    None => !b.assignments.values().any(|i| *i == index),
                };
                if matched {
                    return self.roles.get(index).map(|v| v.id.clone());
                }
            }
        }
        t.assignee_contact_id
            .as_ref()
            .map(|id| slot(&mut self.roles, &mut self.people, id, "经办人"))
    }
}

impl Package {
    pub(super) fn additional_texts(&self) -> Vec<String> {
        let mut values = BTreeSet::new();
        let mut add = |s: &str| {
            if !s.trim().is_empty() {
                values.insert(s.to_owned());
            }
        };
        let b = &self.base;
        for s in &b.stages {
            if let Some(color) = &s.color {
                add(color)
            }
        }
        for f in &b.field_definitions {
            if !builtin_field(&f.key) {
                add(&f.key)
            }
            if !matches!(f.field_type.as_str(), "text" | "date" | "members") {
                add(&f.field_type)
            }
            for option in &f.options {
                add(option)
            }
        }
        for t in &b.default_todos {
            if let Some(stage) = &t.stage {
                add(stage)
            }
        }
        for v in &b.preserved_placeholders {
            if !matches!(v.kind.as_str(), "review" | "library") {
                add(&v.kind)
            }
            if v.reason != "外部引用已在模板提取时转为占位，应用模板后可按需重新关联"
            {
                add(&v.reason)
            }
        }
        for r in &b.rule_structures {
            if !matches!(
                r.condition_expr.as_str(),
                "nameContains(project.name)"
                    | "nameContains(project.code)"
                    | "nameContains(project.department)"
            ) {
                add(&r.condition_expr)
            }
            if r.action_kind != "addToCanvas" {
                add(&r.action_kind)
            }
        }
        if let Some(c) = &b.canvas_skeleton {
            for n in &c.nodes {
                if !matches!(n.kind.as_str(), "topic" | "placeholder") {
                    add(&n.kind)
                }
                if let Some(h) = &n.placeholder_hint {
                    add(h)
                }
                if let Some(style) = &n.style {
                    add(style)
                }
            }
            for e in &c.edges {
                if e.kind != "related" {
                    add(&e.kind)
                }
                if let Some(label) = &e.label {
                    add(label)
                }
            }
        }
        values.into_iter().collect()
    }
}
