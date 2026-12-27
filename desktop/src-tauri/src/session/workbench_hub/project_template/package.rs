use super::*;
use weave_app::output_guard::Visibility;

const MAX: usize = 2 * 1024 * 1024;
pub(super) fn unsafe_text(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    text.chars().count() > 512
        || text.chars().any(char::is_control)
        || text.contains(['\\', '¥', '￥', '$', '@'])
        || text.starts_with('/')
        || text.contains("://")
        || [
            "私人",
            "报价",
            "金额",
            "预算",
            "底价",
            "合同价",
            "薪酬",
            "微信",
            "电话",
            "密钥",
            "password",
            "salary",
            "budget",
            "price",
        ]
        .iter()
        .any(|w| lower.contains(w))
        || weave_app::diagnostics::restricted_export_text(text)
}
pub(super) fn role(roles: &mut Vec<Slot>, label: &str) -> String {
    let id = format!("role{}", roles.len() + 1);
    roles.push(Slot {
        id: id.clone(),
        label: label.into(),
    });
    id
}
pub(super) fn slot(
    roles: &mut Vec<Slot>,
    people: &mut BTreeMap<String, String>,
    key: &str,
    label: &str,
) -> String {
    people
        .entry(key.into())
        .or_insert_with(|| role(roles, label))
        .clone()
}
pub(super) fn clean(value: &str, forbidden: &[&str], fallback: &str) -> String {
    if value.trim().is_empty()
        || unsafe_text(value)
        || forbidden
            .iter()
            .any(|v| !v.trim().is_empty() && value.contains(v))
    {
        fallback.into()
    } else {
        value.trim().into()
    }
}
fn contact_values(st: &HubState) -> Vec<&str> {
    st.contact_book
        .list_for_workspace(&st.space_id)
        .into_iter()
        .flat_map(|v| {
            [
                Some(v.name.as_str()),
                v.phone.as_deref(),
                v.email.as_deref(),
                v.wechat.as_deref(),
            ]
            .into_iter()
            .flatten()
        })
        .collect()
}

impl Package {
    // 不将关系主键当作用户文案展示。外来编号也必须经过联系人筛查；
    // 只豁免本格式按位置生成的、没有携带额外数据的固定编号。
    pub(super) fn check_keys(&self, st: &HubState) -> Result<()> {
        let private = contact_values(st);
        let sensitive = |s: &str| {
            private
                .iter()
                .any(|v| !v.trim().is_empty() && s.contains(v))
        };
        let custom =
            |s: &str, prefix: &str, i: usize| s != format!("{prefix}{}", i + 1) && sensitive(s);
        let b = &self.base;
        let w = &self.workbench;
        if b.field_definitions
            .iter()
            .any(|f| !reuse::builtin_field(&f.key) && sensitive(&f.key))
            || b.rule_structures
                .iter()
                .enumerate()
                .any(|(i, r)| custom(&r.id, "rule", i))
            || b.canvas_skeleton.as_ref().is_some_and(|c| {
                c.nodes
                    .iter()
                    .enumerate()
                    .any(|(i, n)| custom(&n.id, "node", i))
                    || c.edges
                        .iter()
                        .enumerate()
                        .any(|(i, e)| custom(&e.id, "edge", i))
            })
            || w.roles
                .iter()
                .enumerate()
                .any(|(i, r)| custom(&r.id, "role", i))
            || w.references
                .iter()
                .enumerate()
                .any(|(i, r)| custom(&r.id, "ref", i))
            || w.tasks
                .iter()
                .enumerate()
                .any(|(i, t)| custom(&t.id, "task", i))
        {
            return Err(invalid());
        }
        Ok(())
    }
}
impl Summary {
    // 外部模板同样不能借未映射的可编辑文字输出本工作空间的已知联系方式。
    pub(super) fn check_contacts(&self, st: &HubState) -> Result<()> {
        let values = contact_values(st);
        let mut labels = [&self.name, &self.project_type]
            .into_iter()
            .chain(&self.additional_texts)
            .chain(&self.canvas_titles)
            .chain(&self.directories)
            .chain(&self.stages)
            .chain(&self.fields)
            .chain(&self.rules)
            .chain(&self.reviews)
            .chain(self.references.iter().map(|v| &v.label))
            .chain(
                self.roles
                    .iter()
                    .filter(|v| !reuse::fixed_role(&v.label))
                    .map(|v| &v.label),
            )
            .chain(
                self.tasks
                    .iter()
                    .flat_map(|t| std::iter::once(&t.title).chain(&t.subtasks)),
            );
        if labels.any(|text| {
            values
                .iter()
                .any(|v| !v.trim().is_empty() && text.contains(v))
        }) {
            return Err(invalid());
        }
        Ok(())
    }
}

impl Desktop {
    pub(super) fn extract_template(
        &self,
        session: &str,
        st: &HubState,
        p: &HubProject,
        name: String,
        grants: &mut Vec<read_grant::FolderRead>,
    ) -> Result<Package> {
        if unsafe_text(&name) || name.trim().is_empty() {
            return Err(invalid());
        }
        let mut blocked = contact_values(st);
        blocked.extend(p.members.iter().map(|m| m.name.as_str()));
        blocked.extend([
            p.name.as_str(),
            p.code.as_str(),
            p.department.as_str(),
            p.details.location.as_str(),
            p.notes.as_str(),
        ]);
        let hide_type = st
            .prefs
            .field_labels
            .get("projectType")
            .is_some_and(|f| f.visibility == "hidden");
        if hide_type {
            blocked.push(p.project_type.as_str());
        }
        blocked.extend(p.folders.iter().map(|f| f.name.as_str()));
        let safe = |v: &str, default: &str| clean(v, &blocked, default);
        let mut source = e06::ProjectTemplateSource {
            name,
            ..Default::default()
        };
        if safe(&source.name, "").is_empty() {
            return Err(invalid());
        }
        if p.folders.len() > 32 {
            return Err(fault("TEMPLATE_TOO_LARGE"));
        }
        for (index, folder) in p.folders.iter().enumerate() {
            let target = st.canvas_root_target(&p.id, &folder.id)?;
            grants.push(self.begin_folder_read(session, &p.id, &folder.id)?);
            for path in self.template_directories(session, st, &target)? {
                let root = format!("目录 {}", index + 1);
                let relative_path = if path.is_empty() {
                    root
                } else {
                    format!("{root}/{}", path.join("/"))
                };
                if relative_path.len() > 4096 || source.directories.len() >= 2000 {
                    return Err(fault("TEMPLATE_TOO_LARGE"));
                }

                source.directories.push(e06::ProjectDirectoryInput {
                    relative_path,
                    visibility: Visibility::Public,
                });
            }
        }
        // 工作台收件建议按项目字段派生。仅保留字段语义，不带旧匹配值。
        for (field, label, value) in [
            ("code", "项目编号", &p.code),
            ("name", "项目名称", &p.name),
            ("department", "对接部门", &p.department),
        ] {
            if !value.trim().is_empty()
                && !st
                    .prefs
                    .field_labels
                    .get(field)
                    .is_some_and(|f| f.visibility == "hidden")
            {
                source.rules.push(e06::ProjectRuleInput {
                    id: format!("rule{}", source.rules.len() + 1),
                    name: format!("按{label}归类"),
                    condition_expr: format!("nameContains(project.{field})"),
                    action_kind: "addToCanvas".into(),
                    auto_execute: false,
                });
            }
        }
        // 已隐藏的项目指派不能从角色槽或审查标题再次带出。固定角色仍只代表模板结构。
        let hidden_members = reports::hidden_member_values(st, &BTreeSet::from([p.id.as_str()]))?;
        let mut role_blocked = blocked.clone();
        role_blocked.extend(hidden_members.iter().copied());
        let mut slots = reuse::Roles::extract(st, p, &role_blocked);
        let (_, public_review) = reports::scope_privacy(st, &[p], hidden_members, "评审");
        let review_label = |title: &str| public_review(&safe(title, "评审"));
        let mut review_labels: Vec<_> = p
            .details
            .template_plan
            .iter()
            .flat_map(|plan| &plan.reviews)
            .map(|title| review_label(title))
            .collect();
        for a in st
            .contact_assignments
            .iter()
            .filter(|a| a.project_id == p.id && a.kind == contacts::AssignmentKind::Review)
        {
            if let Some(title) = &a.review_title {
                review_labels.push(review_label(title));
            }
        }
        let items: Vec<_> = st
            .todos
            .iter()
            .filter(|t| t.project_id.as_ref() == Some(&p.id))
            .collect();
        if items.len() > 2000 {
            return Err(fault("TEMPLATE_TOO_LARGE"));
        }
        let anchor = p
            .start_date
            .as_deref()
            .or_else(|| {
                items
                    .iter()
                    .flat_map(|t| [t.start_date.as_deref(), t.due_date.as_deref()])
                    .flatten()
                    .min()
            })
            .or(p.due_date.as_deref());
        let offset = |d: &Option<String>| {
            d.as_deref()
                .map(|v| e06::template_offset(anchor.unwrap_or(v), v).map_err(|_| invalid()))
                .transpose()
        };
        let ids: BTreeMap<_, _> = items
            .iter()
            .enumerate()
            .map(|(i, t)| (&t.id, format!("task{}", i + 1)))
            .collect();
        if ids.len() != items.len() {
            return Err(invalid());
        }
        let mut tasks = Vec::new();
        for (i, t) in items.into_iter().enumerate() {
            let title = safe(&t.title, &format!("任务 {}", i + 1));
            source.todos.push(e06::ProjectTodoInput {
                title: title.clone(),
                stage: None,
                priority: t.priority.clone(),
                visibility: Visibility::Public,
                linked_file_path: None,
                assignee_contact: None,
            });
            tasks.push(Task {
                id: ids[&t.id].clone(),
                title,
                kind: t.kind.clone(),
                priority: t.priority.clone(),
                weight: t.weight,
                start_offset: offset(&t.start_date)?,
                due_offset: offset(&t.due_date)?,
                dependencies: t
                    .dependencies
                    .iter()
                    .map(|d| ids.get(d).cloned().ok_or_else(invalid))
                    .collect::<Result<_>>()?,
                milestone: t.milestone,
                role_id: slots.for_task(t, p),
                subtasks: t.subtasks.iter().map(|s| safe(&s.title, "子项")).collect(),
            });
        }
        for (i, stage) in st.prefs.stages.iter().enumerate() {
            source.stages.push(e06::TemplateStage {
                name: safe(&stage.name, &format!("阶段 {}", i + 1)),
                order: i as u32,
                color: None,
            });
        }
        let mut nodes = BTreeMap::new();
        let m = &p.canvas_meta;
        for (key, title, x, y) in m
            .free_cards
            .iter()
            .filter(|c| c.kind == "topic" || c.kind == "text")
            .map(|c| (format!("card:{}", c.id), c.title.as_str(), c.x, c.y))
            .chain(
                m.topics
                    .iter()
                    .map(|v| (format!("topic:{}", v.id), v.name.as_str(), 0, 0)),
            )
        {
            if m.node_styles.get(&key).is_some_and(|v| v.hidden) {
                continue;
            }
            let id = format!("node{}", nodes.len() + 1);
            if nodes.insert(key, id.clone()).is_some() {
                return Err(invalid());
            }
            let mut node = CanvasNode::new(id, safe(title, "主题"));
            node.x = x;
            node.y = y;
            source.canvas_nodes.push(node);
        }
        for edge in m.links.iter().filter(|v| v.hidden != Some(true)) {
            if let (Some(a), Some(b)) = (nodes.get(&edge.from_key), nodes.get(&edge.to_key)) {
                source.canvas_edges.push(CanvasEdge {
                    id: format!("edge{}", source.canvas_edges.len() + 1),
                    from_id: a.clone(),
                    to_id: b.clone(),
                    kind: "related".into(),
                    label: None,
                });
            }
        }
        let mut references = vec![];
        let preserved = p
            .details
            .template_plan
            .iter()
            .flat_map(|v| v.references.iter().map(String::as_str));
        let live = st
            .library_items
            .iter()
            .filter(|row| {
                row.project_ids.contains(&p.id)
                    && p.details
                        .template_bindings
                        .as_ref()
                        .and_then(|v| v.references.get(&row.id))
                        != Some(&row.created_at)
            })
            .map(|row| row.title.as_str());
        for (index, title) in preserved.chain(live).enumerate() {
            let i = index + 1;
            source.external_references.push(e06::ProjectReferenceInput {
                kind: "library".into(),
                label: safe(title, &format!("资料 {i}")),
                visibility: Visibility::Public,
                source_path: None,
            });
        }
        for r in self
            .saved_contact_reviews(&st.space_id)?
            .into_iter()
            .filter(|r| r.project_id.as_ref() == Some(&p.id))
        {
            review_labels.push(review_label(&r.title));
        }
        for label in review_labels {
            source.external_references.push(e06::ProjectReferenceInput {
                kind: "review".into(),
                label,
                visibility: Visibility::Public,
                source_path: None,
            });
        }
        for (key, label, field_type) in [
            ("code", "项目编号", "text"),
            ("department", "对接部门", "text"),
            ("projectType", "项目类型", "text"),
            ("startDate", "开始日期", "date"),
            ("dueDate", "截止日期", "date"),
            ("members", "项目成员", "members"),
            ("notes", "备注", "text"),
        ] {
            let field = st.prefs.field_labels.get(key);
            if field.is_some_and(|f| f.visibility == "hidden") {
                continue;
            }
            source.fields.push(e06::ProjectFieldInput {
                key: key.into(),
                label: safe(field.map_or(label, |v| &v.label), label),
                field_type: field_type.into(),
                required: false,
                sensitive: true,
                value: None,
                options: vec![],
            });
        }
        if let Some(plan) = &p.details.template_plan {
            structure::retain_structure(
                &mut source,
                plan,
                p.details.template_bindings.as_ref(),
                &st.prefs,
                &blocked,
            );
        }
        structure::mask_directories(&mut source.directories, &blocked);
        let base = e06::extract_project_template(&source).map_err(|_| invalid())?;
        for v in base
            .preserved_placeholders
            .iter()
            .filter(|v| v.kind != "review")
        {
            references.push(Slot {
                id: format!("ref{}", references.len() + 1),
                label: v.label.clone(),
            });
        }
        let mut workbench = Extension {
            version: 1,
            project_type: if hide_type {
                default_project_type()
            } else {
                safe(&p.project_type, "日常工作")
            },
            duration: offset(&p.due_date)?,
            tasks,
            roles: slots.roles,
            owner_role: slots.owner_role,
            references,
        };
        for (task, row) in workbench.tasks.iter_mut().zip(&base.default_todos) {
            task.title.clone_from(&row.title);
        }
        Ok(Package { base, workbench })
    }
}
impl Package {
    pub(super) fn parse(text: &str) -> Result<Self> {
        if text.len() > MAX {
            return Err(fault("TEMPLATE_TOO_LARGE"));
        }
        let raw: serde_json::Value = serde_json::from_str(text).map_err(|_| invalid())?;
        if raw["version"] != 1 || raw.get("workbench").is_some_and(|v| v["version"] != 1) {
            return Err(fault("UNSUPPORTED_VERSION"));
        }
        let base = e06::import_template_json(text.as_bytes())
            .map_err(|_| invalid())?
            .package;
        let workbench = if let Some(v) = raw.get("workbench") {
            serde_json::from_value(v.clone()).map_err(|_| invalid())?
        } else {
            Extension {
                version: 1,
                project_type: default_project_type(),
                duration: None,
                roles: vec![],
                owner_role: None,
                references: base
                    .preserved_placeholders
                    .iter()
                    .filter(|v| v.kind != "review")
                    .enumerate()
                    .map(|(i, v)| Slot {
                        id: format!("ref{}", i + 1),
                        label: v.label.clone(),
                    })
                    .collect(),
                tasks: base
                    .default_todos
                    .iter()
                    .enumerate()
                    .map(|(i, t)| Task {
                        id: format!("task{}", i + 1),
                        title: t.title.clone(),
                        priority: if t.priority.is_empty() {
                            default_priority()
                        } else {
                            t.priority.clone()
                        },
                        kind: "todo".into(),
                        weight: 1,
                        start_offset: None,
                        due_offset: None,
                        milestone: false,
                        dependencies: vec![],
                        role_id: None,
                        subtasks: vec![],
                    })
                    .collect(),
            }
        };
        Ok(Self { base, workbench })
    }
    pub(super) fn bytes(&self) -> Result<Vec<u8>> {
        let b = serde_json::to_vec_pretty(self).map_err(|_| invalid())?;
        if b.len() > MAX {
            return Err(fault("TEMPLATE_TOO_LARGE"));
        }
        Ok(b)
    }
    pub(super) fn summary(&self, template_id: Uuid) -> Summary {
        let p = &self.base;
        let e = &self.workbench;
        Summary {
            template_id,
            name: p.name.clone(),
            project_type: e.project_type.clone(),
            owner_role: e.owner_role.clone(),
            additional_texts: self.additional_texts(),
            version: 1,
            roles: e.roles.clone(),
            references: e.references.clone(),
            directories: p.directories.clone(),
            stages: p.stages.iter().map(|v| v.name.clone()).collect(),
            reviews: p
                .preserved_placeholders
                .iter()
                .filter(|v| v.kind == "review")
                .map(|v| v.label.clone())
                .collect(),
            rules: p.rule_structures.iter().map(|v| v.name.clone()).collect(),
            fields: p
                .field_definitions
                .iter()
                .map(|v| v.label.clone())
                .collect(),
            canvas_titles: p
                .canvas_skeleton
                .iter()
                .flat_map(|v| v.nodes.iter())
                .map(|v| v.title.clone())
                .collect(),
            tasks: e.tasks.clone(),
            warnings: vec!["STRUCTURE_ONLY".into()],
        }
    }
}
