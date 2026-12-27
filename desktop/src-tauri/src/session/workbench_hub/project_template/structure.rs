use super::*;
use package::clean;
use weave_app::{browser::TransferDir, output_guard::Visibility};

// 同一原始父节点的所有后代共用一个替代名。预留公开名称，不将重名项合并。
pub(super) fn mask_directories(dirs: &mut [e06::ProjectDirectoryInput], blocked: &[&str]) {
    let mut reserved: BTreeSet<_> = dirs
        .iter()
        .flat_map(|d| d.relative_path.split('/'))
        .map(TransferDir::name_key)
        .collect();
    let mut aliases = BTreeMap::new();
    let mut next = 1;
    for dir in dirs {
        let mut prefix = String::new();
        let mut path = Vec::new();
        for raw in dir.relative_path.split('/') {
            prefix.push('/');
            prefix.push_str(raw);
            let mut name = clean(raw, blocked, "");
            if name.is_empty()
                || raw.trim() != raw
                || name.ends_with('.')
                || name.contains([':', '*', '?', '|', '"', '<', '>'])
                || originals::check_name(raw).is_err()
            {
                name = aliases
                    .entry(TransferDir::name_key(&prefix))
                    .or_insert_with(|| loop {
                        let candidate = format!("子目录 {next}");
                        next += 1;
                        if reserved.insert(TransferDir::name_key(&candidate)) {
                            break candidate;
                        }
                    })
                    .clone();
            }
            path.push(name);
        }
        dir.relative_path = path.join("/");
    }
}

pub(super) fn retain_structure(
    source: &mut e06::ProjectTemplateSource,
    plan: &Plan,
    local: Option<&Bindings>,
    prefs: &HubPrefs,
    blocked: &[&str],
) {
    for path in &plan.directories {
        source.directories.push(e06::ProjectDirectoryInput {
            relative_path: path.clone(),
            visibility: Visibility::Public,
        });
    }
    source.stages = plan
        .stages
        .iter()
        .enumerate()
        .map(|(i, s)| e06::TemplateStage {
            name: clean(s, blocked, "阶段"),
            order: i as u32,
            color: None,
        })
        .collect();
    let hidden: Vec<_> = prefs
        .field_labels
        .iter()
        .filter(|(_, v)| v.visibility == "hidden")
        .collect();
    source.rules.clear();
    for (i, r) in plan.rules.iter().enumerate() {
        let old = local.and_then(|b| b.rules.get(i)).filter(|v| v.name == *r);
        if hidden.iter().any(|(k, f)| {
            old.is_some_and(|v| v.condition_expr.contains(&format!("project.{k}")))
                || (!f.label.is_empty() && r.contains(&f.label))
        }) {
            continue;
        }
        source.rules.push(e06::ProjectRuleInput {
            id: format!("rule{}", i + 1),
            name: clean(r, blocked, "待核对规则"),
            condition_expr: old.map_or_else(String::new, |v| clean(&v.condition_expr, blocked, "")),
            action_kind: old.map_or_else(String::new, |v| clean(&v.action_kind, blocked, "")),
            auto_execute: false,
        });
    }
    source.fields.clear();
    for (i, f) in plan.fields.iter().enumerate() {
        let old = local
            .and_then(|b| b.fields.get(i))
            .filter(|v| v.label == *f);
        // 无字段键的旧计划无法判断哪个标签已被隐藏，存在隐藏设置时不对外带出。
        if !hidden.is_empty() && old.is_none_or(|v| hidden.iter().any(|(key, _)| **key == v.key)) {
            continue;
        }
        source.fields.push(e06::ProjectFieldInput {
            key: old.map_or_else(|| format!("field{}", i + 1), |v| v.key.clone()),
            label: clean(f, blocked, "项目字段"),
            field_type: old
                .map_or_else(|| "text".into(), |v| clean(&v.field_type, blocked, "text")),
            required: old.is_some_and(|v| v.required),
            sensitive: false,
            value: None,
            options: old
                .into_iter()
                .flat_map(|v| &v.options)
                .map(|v| clean(v, blocked, ""))
                .filter(|v| !v.is_empty())
                .collect(),
        });
    }
}

impl Plan {
    fn strip_hidden(&mut self, local: Option<&Bindings>, prefs: &HubPrefs) {
        if !prefs
            .field_labels
            .values()
            .any(|f| f.visibility == "hidden")
        {
            return;
        }
        let mut filtered = e06::ProjectTemplateSource::default();
        retain_structure(&mut filtered, self, local, prefs, &[]);
        self.fields = filtered.fields.into_iter().map(|v| v.label).collect();
        self.rules = filtered.rules.into_iter().map(|v| v.name).collect();
    }

    pub(in crate::session::workbench_hub) fn has_complete_schema(
        &self,
        local: Option<&Bindings>,
    ) -> bool {
        local.is_some_and(|b| {
            self.fields.iter().eq(b.fields.iter().map(|f| &f.label))
                && self.rules.iter().eq(b.rules.iter().map(|r| &r.name))
        })
    }

    // 只在同一代项目间继承。缺键表示旧端未知，显式 null 删除整个计划。
    pub(in crate::session::workbench_hub) fn from_exchange(
        incoming: Option<Option<Self>>,
        local: Option<&HubProject>,
        schema_complete: bool,
    ) -> Option<Self> {
        let original = local.and_then(|old| old.details.template_plan.as_ref());
        let Some(sent) = incoming else {
            return original.cloned();
        };
        let mut sent = sent?;
        // 当前偏好并不能证明导出时的可见范围。旧端或裁剪过的包只携带有序子集，
        // 包括空投影。缺少完整声明时，不能由缺项推断删除或丢弃对应的本机结构。
        if let Some(old) = original.filter(|_| !schema_complete) {
            preserve_projection(&mut sent.fields, &old.fields);
            preserve_projection(&mut sent.rules, &old.rules);
        }
        Some(sent)
    }
}

fn preserve_projection(sent: &mut Vec<String>, local: &[String]) {
    let mut remaining = local.iter();
    if sent.len() < local.len() && sent.iter().all(|v| remaining.any(|item| item == v)) {
        local.clone_into(sent);
    }
}

impl HubState {
    pub(in crate::session::workbench_hub) fn strip_hidden_template_fields(&mut self) {
        for p in &mut self.projects {
            if let Some(plan) = &mut p.details.template_plan {
                plan.strip_hidden(p.details.template_bindings.as_ref(), &self.prefs);
            }
        }
    }

    // 来包的私有映射已丢弃。只对相同项目、同一计划槽、合并后仍在册的本机记录恢复对应关系。
    pub(in crate::session::workbench_hub) fn retain_local_template_bindings(
        &mut self,
        before: &HubState,
    ) {
        for project in &mut self.projects {
            let Some(old) = before.projects.iter().find(|v| {
                v.id == project.id
                    && v.created_at == project.created_at
                    && v.updated_at < project.updated_at
            }) else {
                continue;
            };
            let (Some(mut b), Some(src), Some(dst)) = (
                old.details.template_bindings.clone(),
                &old.details.template_plan,
                &project.details.template_plan,
            ) else {
                continue;
            };
            if src.fields != dst.fields {
                b.fields.clear();
            }
            if src.rules != dst.rules {
                b.rules.clear();
            }
            if src.roles != dst.roles {
                b.assignments.clear();
                b.tasks.clear();
            } else {
                b.assignments.retain(|id, i| {
                    self.contact_assignments.iter().any(|a| {
                        a.id == *id
                            && a.project_id == project.id
                            && a.kind == contacts::AssignmentKind::Project
                            && dst.roles.get(*i) == Some(&a.role)
                            && (a.role != "负责人"
                                || project.details.owner() == Some(a.contact_id.as_str()))
                    })
                });
                b.tasks.retain(|id, i| {
                    dst.roles.get(*i).is_some()
                        && self.todos.iter().any(|t| {
                            t.id == *id
                                && t.project_id.as_ref() == Some(&project.id)
                                && before.todos.iter().any(|prev| {
                                    prev.id == t.id
                                        && prev.created_at == t.created_at
                                        && prev.project_id == t.project_id
                                        && prev.assignee_contact_id == t.assignee_contact_id
                                })
                        })
                });
            }
            b.references.retain(|id, created| {
                src.references == dst.references
                    && self.library_items.iter().any(|r| {
                        r.id == *id
                            && r.created_at == *created
                            && r.project_ids.contains(&project.id)
                    })
                    && before.library_items.iter().any(|r| {
                        r.id == *id
                            && r.created_at == *created
                            && r.project_ids.contains(&project.id)
                    })
            });
            project.details.template_bindings = Some(b);
        }
    }
}
