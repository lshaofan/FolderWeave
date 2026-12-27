//! 原件的备注与分支色只认已核实的稳定身份。路径键仍保存钉选、隐藏等原有显示设置。
use super::*;

fn annotation(style: Option<&HubCanvasNodeMeta>) -> (&str, Option<&str>) {
    style
        .map(|s| (s.note.as_str(), s.color.as_deref()))
        .unwrap_or_default()
}

impl HubProjectCanvasMeta {
    // 无目录修订的改动只可能来自本窗历史。仍需扫描原件，并在提交前另验完整快照摘要。
    pub(super) fn style_edits(
        &self,
        state: &HubState,
        project: &HubProject,
    ) -> Result<Vec<Endpoint>> {
        let old = &project.canvas_meta.node_styles;
        let next = &self.node_styles;
        let mut changes = vec![];
        for key in next
            .keys()
            .chain(old.keys().filter(|k| !next.contains_key(*k)))
        {
            let prior = old.get(key);
            let now = next.get(key);
            if prior == now {
                continue;
            }
            let before = prior.and_then(|s| s.target.as_ref());
            let after = now.and_then(|s| s.target.as_ref());
            if let Some(e) = after.or(before) {
                let t = &e.target;
                if t.space_id != state.space_id
                    || t.project_id != project.id
                    || *key != format!("target:{}", t.stable_id)
                    || before.is_some_and(|v| v.target != *t)
                    || e.catalog_revision.as_deref() == Some("")
                    || now.is_some_and(|style| {
                        style.target.is_none()
                            || style.pinned
                            || style.hidden
                            || style.version_status.is_some()
                            || style.sort_mode.is_some()
                            || style.note.chars().count() > 4096
                            || style.note.contains('\0')
                            || style.color.as_deref().is_some_and(|c| {
                                !matches!(
                                    c,
                                    "blue"
                                        | "green"
                                        | "amber"
                                        | "orange"
                                        | "red"
                                        | "pink"
                                        | "purple"
                                        | "indigo"
                                        | "cyan"
                                        | "gray"
                                )
                            })
                    })
                {
                    return Err(invalid());
                }
                changes.push(e.clone());
            } else if key.starts_with("target:") || key.starts_with("legacy-root:") {
                return Err(invalid());
            } else if let Some((folder, path)) = key.split_once("::") {
                if annotation(prior) == annotation(now) {
                    continue;
                }
                if !path.is_empty() {
                    return Err(invalid());
                }
                let target = state.canvas_root_target(&project.id, folder)?;
                // 新提交可以主动清掉旧根值，回放旧根值则必须核验本窗历史。
                if annotation(now) == ("", None)
                    && next
                        .get(&format!("target:{}", target.stable_id))
                        .and_then(|style| style.target.as_ref())
                        .is_some_and(|e| e.target == target && e.catalog_revision.is_some())
                {
                    continue;
                }
                changes.push(Endpoint {
                    target,
                    catalog_revision: None,
                });
            }
        }
        Ok(changes)
    }

    pub(super) fn publish_styles(&mut self, state: &HubState, edits: &[Endpoint]) -> Result<()> {
        for e in edits.iter().filter(|e| e.catalog_revision.is_some()) {
            let t = &e.target;
            if t.kind == targets::TargetKind::Folder
                && *t == state.canvas_root_target(&t.project_id, &t.folder_id)?
            {
                if let Some(legacy) = self.node_styles.get_mut(&format!("{}::", t.folder_id)) {
                    legacy.note.clear();
                    legacy.color = None;
                }
            }
        }
        self.node_styles.retain(|_, style| {
            if let Some(e) = &mut style.target {
                e.catalog_revision = None;
                !style.note.is_empty() || style.color.is_some() || style.share_restricted()
            } else {
                true
            }
        });
        Ok(())
    }
}

// 旧根键只有 folderId，同路径重选不同目录时这个 ID 仍会沿用。
// 保留原备注和颜色，但无可靠根身份时不把它们投影到当前根，也不触碰其他显示偏好。
impl HubProjectCanvasMeta {
    pub(in super::super) fn isolate_root_style(&mut self, folder: &str) {
        self.forget_orders(folder);
        let Some(style) = self.node_styles.get_mut(&format!("{folder}::")) else {
            return;
        };
        if style.note.is_empty() && style.color.is_none() {
            return;
        }
        let archive = HubCanvasNodeMeta {
            note: std::mem::take(&mut style.note),
            color: style.color.take(),
            ..Default::default()
        };
        self.node_styles
            .insert(format!("legacy-root:{}", Uuid::new_v4()), archive);
    }
}

impl HubState {
    // 只随私有备份记录不可逆的作用域摘要，不复制路径或恢复目录授权。
    pub(in super::super) fn root_style_anchors(&self) -> BTreeMap<String, String> {
        let mut anchors = BTreeMap::new();
        for project in &self.projects {
            for folder in &project.folders {
                let key = format!("{}::", folder.id);
                if annotation(project.canvas_meta.node_styles.get(&key)) != ("", None)
                    || project
                        .canvas_meta
                        .orders
                        .iter()
                        .any(|o| o.root.target.folder_id == folder.id)
                {
                    if let Ok(root) = self.canvas_root_target(&project.id, &folder.id) {
                        anchors.insert(folder.id.clone(), root.stable_id);
                    }
                }
            }
        }
        anchors
    }
    pub(in super::super) fn restore_root_styles(
        &mut self,
        current: &HubState,
        anchors: &BTreeMap<String, String>,
    ) {
        for project in &mut self.projects {
            for folder in &project.folders {
                if !anchors.get(&folder.id).is_some_and(|id| {
                    current
                        .canvas_root_target(&project.id, &folder.id)
                        .is_ok_and(|root| root.stable_id == *id)
                }) {
                    project.canvas_meta.isolate_root_style(&folder.id);
                }
            }
        }
    }
}
