use super::*;
use reports::{Format, Saved};
use std::collections::VecDeque;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportQuery {
    #[serde(flatten)]
    filter: Query,
    format: Format,
}
impl ReportQuery {
    // 本地动态照常可查；报告从预览到另存前复核都使用同一外发规则。
    fn state(&self, h: &Desktop, inner: &mut Inner) -> Result<HubState> {
        let mut st = self.filter.state(h, inner)?;
        unique_target(
            st.projects
                .iter_mut()
                .filter(|p| p.id == self.filter.project_id),
        )?
        .canvas_meta
        .prepare_share_visibility();
        Ok(st)
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Export {
    preview_id: Uuid,
}
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    preview_id: Uuid,
    count: usize,
    lines: Vec<String>,
    suggested_name: String,
}
#[derive(Default)]
pub(in crate::session) struct Cache {
    nonce: Option<Uuid>,
    issued: Option<Arc<Issued>>,
    receipts: VecDeque<Receipt>,
}
struct Issued {
    session: String,
    query: ReportQuery,
    preview: Preview,
    digest: String,
    bytes: Vec<u8>,
}
struct Receipt {
    operation: String,
    preview: Uuid,
    space: String,
    revision: u64,
    result: Saved,
}

fn fault(code: &'static str) -> Error {
    Error::Query { code }
}
fn stale() -> Error {
    WorkspaceError::StaleRevision.into()
}

fn action_label(action: &str) -> &'static str {
    match action {
        "project.created" => "建立项目",
        "project.stageChanged" => "调整阶段",
        "project.lifecycleChanged" => "项目状态变更",
        "todo.completed" => "完成任务",
        "versions.created" => "建立版本组",
        "versions.added" => "新增版本",
        "versions.removed" => "移出版本",
        "versions.final.changed" => "调整定稿",
        "versions.continued" => "从版本续写",
        "file.create" => "新建",
        "file.rename" => "改名",
        "file.batchRename" => "批量改名",
        "file.copy" => "复制",
        "file.move" => "移动",
        "file.trash" => "回收",
        "file.restore" => "恢复",
        "file.undo" => "撤销文件操作",
        "file.redo" => "重做文件操作",
        "delivery.created" => "交付",
        "review.round" => "审查",
        "manual.added" => "手动记录",
        _ => "项目动态",
    }
}

impl Desktop {
    fn report_lines(
        &self,
        st: &HubState,
        q: &Query,
        s: &str,
        inner: &mut Inner,
    ) -> Result<(Vec<String>, usize, String)> {
        let (Some(from), Some(to)) = (&q.from, &q.to) else {
            return Err(fault("INVALID_INPUT"));
        };
        let view = self.activity_view(st, q, s, inner)?;
        let p = unique_target(st.projects.iter().filter(|p| p.id == q.project_id))?;
        let (hide_name, public) = reports::privacy(st, p);
        let count = view.events.len();
        if count > 5000 {
            return Err(fault("REPORT_TOO_LARGE"));
        }
        let title = if hide_name {
            "已隐去".into()
        } else {
            public(&p.name)
        };
        let mut lines = vec![
            format!("{title} · 工作小结"),
            format!("{from} 至 {to} · 共 {count} 条动态"),
        ];
        let mut used = 0;
        for e in view.events.iter().rev() {
            let mut line = format!(
                "{}　{}　{}",
                e.date,
                action_label(&e.action),
                if e.object_kind == "project" && hide_name {
                    "已隐去".into()
                } else {
                    public(&e.title)
                }
            );
            if !e.reason.is_empty() {
                line.push('　');
                line.push_str(&public(&e.reason));
            }
            used += line.len() + 2;
            if used > 1024 * 1024 {
                return Err(fault("REPORT_TOO_LARGE"));
            }
            lines.push(line);
        }
        let digest = weave_app::sha256_hex(
            &serde_json::to_vec(&view.events).map_err(|_| WorkspaceError::StorageError)?,
        );
        Ok((lines, count, digest))
    }
    pub fn hub_activity_report_preview(&self, s: &str, query: ReportQuery) -> Result<Preview> {
        let preview_id = Uuid::new_v4();
        let (lines, count, digest) = {
            let mut inner = self.active(s)?;
            let st = query.state(self, &mut inner)?;
            let cache = &mut inner.window(&self.label)?.activity_report;
            cache.nonce = Some(preview_id);
            cache.issued = None;
            self.report_lines(&st, &query.filter, s, &mut inner)?
        };
        let bytes = query.format.render(&lines)?;
        let mut inner = self.active(s)?;
        let st = query.state(self, &mut inner)?;
        if inner.window(&self.label)?.activity_report.nonce != Some(preview_id)
            || self.report_lines(&st, &query.filter, s, &mut inner)?.2 != digest
        {
            return Err(stale());
        }
        let suggested_name = format!("工作小结.{}", query.format.extension());
        let preview = Preview {
            preview_id,
            count,
            lines,
            suggested_name,
        };
        inner.window(&self.label)?.activity_report.issued = Some(Arc::new(Issued {
            session: s.into(),
            query,
            preview: preview.clone(),
            digest,
            bytes,
        }));
        Ok(preview)
    }
    fn activity_receipt(
        &self,
        inner: &mut Inner,
        s: &str,
        input: &Export,
        g: &HubWriteGuard,
    ) -> Result<std::result::Result<Arc<Issued>, Saved>> {
        if g.operation_id.is_empty()
            || g.operation_id.len() > 128
            || !g
                .operation_id
                .bytes()
                .all(|v| v.is_ascii_alphanumeric() || b"-_:.".contains(&v))
        {
            return Err(fault("INVALID_INPUT"));
        }
        let cache = &inner.window(&self.label)?.activity_report;
        if let Some(r) = cache
            .receipts
            .iter()
            .find(|r| r.operation == g.operation_id)
        {
            if r.preview != input.preview_id
                || r.space != g.space_id
                || r.revision != g.expected_revision
            {
                return Err(fault("OPERATION_CONFLICT"));
            }
            return Ok(Err(r.result.clone()));
        }
        let current = cache.issued.clone().ok_or_else(stale)?;
        let filter = &current.query.filter;
        if current.preview.preview_id != input.preview_id
            || current.session != s
            || filter.space_id != g.space_id
            || filter.expected_revision != g.expected_revision
        {
            return Err(stale());
        }
        let st = current.query.state(self, inner)?;
        if st.operations.contains_key(&g.operation_id)
            || st.transfers.values().any(|b| b.reserves(&g.operation_id))
        {
            return Err(fault("OPERATION_CONFLICT"));
        }
        current.validate(self, &st, inner)?;
        Ok(Ok(current))
    }
    pub fn hub_activity_report_check(
        &self,
        s: &str,
        input: &Export,
        g: &HubWriteGuard,
    ) -> Result<std::result::Result<(String, &'static str), Saved>> {
        let (mut inner, space) = self.active_space_for_write(s)?;
        if g.space_id != space {
            return Err(WorkspaceError::StaleSession.into());
        }
        Ok(self
            .activity_receipt(&mut inner, s, input, g)?
            .map(|issued| {
                (
                    issued.preview.suggested_name.clone(),
                    issued.query.format.extension(),
                )
            }))
    }
    pub fn hub_activity_report_export_to(
        &self,
        s: &str,
        input: &Export,
        g: &HubWriteGuard,
        dest: &Path,
    ) -> Result<Saved> {
        let (mut inner, space) = self.active_space_for_write(s)?;
        if g.space_id != space {
            return Err(WorkspaceError::StaleSession.into());
        }
        let current = match self.activity_receipt(&mut inner, s, input, g)? {
            Ok(i) => i,
            Err(saved) => return Ok(saved),
        };
        let saved = reports::publish(
            &self.root,
            dest,
            current.query.format.extension(),
            &current.bytes,
            || {
                let st = current.query.state(self, &mut inner)?;
                current.validate(self, &st, &mut inner)
            },
        )?;
        let cache = &mut inner.window(&self.label)?.activity_report;
        cache.issued = None;
        if cache.receipts.len() >= 64 {
            cache.receipts.pop_front();
        }
        cache.receipts.push_back(Receipt {
            operation: g.operation_id.clone(),
            preview: input.preview_id,
            space,
            revision: g.expected_revision,
            result: saved.clone(),
        });
        Ok(saved)
    }
}

impl Issued {
    fn validate(&self, h: &Desktop, st: &HubState, inner: &mut Inner) -> Result<()> {
        let (lines, _, digest) = h.report_lines(st, &self.query.filter, &self.session, inner)?;
        if self.digest != digest || self.preview.lines != lines {
            return Err(stale());
        }
        Ok(())
    }
}
