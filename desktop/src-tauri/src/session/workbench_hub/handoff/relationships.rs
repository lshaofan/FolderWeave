//! 任务跟随的是包里的项目键。只有明确改挂本机项目才固定为本机身份。
//! 项目保双时，未重新发送的任务从接收时的公开投影重建，不复制本机后续修改。
use super::*;

pub(super) struct Projects<'a> {
    base: Option<&'a Record>,
    incoming: BTreeSet<&'a str>,
}
impl<'a> Projects<'a> {
    pub(super) fn review(st: &HubState, p: &'a Package, base: Option<&'a Record>) -> Self {
        let incoming = p
            .rows
            .iter()
            .filter(|r| r.kind() == Kind::Project)
            .filter(|r| {
                let Some(prior) = base.and_then(|b| b.links.get(&r.key)) else {
                    return true;
                };
                prior
                    .current(st)
                    .is_none_or(|(_, hash)| hash != prior.local_hash)
            })
            .map(|r| r.key.as_str())
            .collect();
        Self { base, incoming }
    }
    fn explicit(&self, m: &LocalMapping) -> bool {
        m.explicit_project.unwrap_or_else(|| {
            // 旧版未记显式标志。同号且同代的项目继续跟随原始包内项目。
            let Some((id, time)) = &m.project else {
                return false;
            };
            m.source_project
                .as_ref()
                .and_then(|k| self.base?.links.get(k))
                .is_none_or(|link| link.id != *id || link.created_at != *time)
        })
    }
    pub(super) fn assign(
        &self,
        st: &HubState,
        item: &mut Item,
        old: Option<&LocalMapping>,
        key: Option<&str>,
        selected: Option<&str>,
        repeated: bool,
    ) -> Result<()> {
        let explicit = old
            .filter(|m| self.explicit(m))
            .and_then(|m| m.project.as_ref());
        let previous = explicit
            .filter(|(id, time)| {
                st.projects
                    .iter()
                    .any(|p| p.id == *id && p.created_at == *time)
            })
            .map(|(id, _)| id.as_str());
        if let Some(id) = selected.or(previous) {
            item.explicit_project = true;
            item.local_project_id = Some(id.into());
        } else if explicit.is_some() && !repeated {
            // 明确的本机目标已失效时不能悄悄切回包内项目。
            return Err(base_err());
        } else if let Some(k) = key {
            if self.incoming.contains(k) {
                item.local_project_id = None;
                item.source_project_key = Some(k.to_owned());
            } else if let Some(link) = self
                .base
                .and_then(|b| b.links.get(k))
                .filter(|l| l.kind == Kind::Project && l.current(st).is_some())
            {
                item.local_project_id = Some(link.id.clone());
            } else if !repeated {
                return Err(base_err());
            }
        } else {
            item.local_project_id = None;
        }
        Ok(())
    }

    pub(super) fn companions(&self, st: &HubState, package: &Package) -> Result<Vec<Row>> {
        let mut extra = vec![];
        let Some(base) = self.base else {
            return Ok(extra);
        };
        if self.incoming.is_empty() {
            return Ok(extra);
        }
        for (key, link) in &base.links {
            if link.kind != Kind::Task
                || package.removed.contains(key)
                || package.rows.iter().any(|r| r.key == *key)
            {
                continue;
            }
            let Some(mapping) = &link.mapping else {
                continue;
            };
            let Some(source) = mapping.source_project.as_deref() else {
                continue;
            };
            if !self.incoming.contains(source) {
                continue;
            }
            if self.explicit(mapping)
                && mapping.project.as_ref().is_some_and(|(id, at)| {
                    st.projects
                        .iter()
                        .any(|p| p.id == *id && p.created_at == *at)
                })
            {
                continue;
            }
            if let Some(row) = st.handoff.tasks.get(&link.source_hash) {
                let Body::Task {
                    project_key,
                    role,
                    attachments,
                    ..
                } = &row.body
                else {
                    return Err(base_err());
                };
                if row.key != *key
                    || *role != mapping.role
                    || *project_key != mapping.source_project
                    || !attachments
                        .iter()
                        .map(|v| &v.info)
                        .eq(link.files.iter().map(|v| &v.info))
                {
                    return Err(base_err());
                }
                extra.push(row.clone());
                continue;
            }
            // 老版接收记录没有独立投影，只允许从完全未改动的同代任务恢复。
            let t = st
                .todos
                .iter()
                .find(|t| t.id == link.id && t.created_at == link.created_at)
                .ok_or_else(base_err)?;
            if digest(t)? != link.local_hash {
                return Err(base_err());
            }
            let attachments = link
                .files
                .iter()
                .map(|f| File {
                    info: f.info.clone(),
                    data: String::new(),
                })
                .collect();
            extra.push(Row {
                key: key.clone(),
                title: t.title.clone(),
                body: outgoing::task_details(
                    t,
                    mapping.role.clone(),
                    t.due_date.clone(),
                    Some(source.to_owned()),
                    attachments,
                ),
            });
        }
        Ok(extra)
    }
}
