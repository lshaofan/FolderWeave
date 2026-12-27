//! 分支过程只取已登记的续写证据，不按文件名或成员顺序推断来源。
use super::*;

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    space_id: String,
    project_id: String,
    expected_revision: u64,
    group_id: String,
    end_id: String,
    cutoff: String,
    #[serde(default)]
    include_reasons: bool,
    #[serde(default)]
    include_recipients: bool,
    #[serde(default)]
    include_changes: bool,
    #[serde(default)]
    include_paths: bool,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    preview_id: Uuid,
    count: usize,
    delivery_count: usize,
    lines: Vec<String>,
    suggested_name: String,
}
use std::collections::VecDeque;
use weave_app::library::{local_date_ms, standard_day};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Export {
    preview_id: Uuid,
    format: reports::Format,
}

#[derive(Default)]
pub(in crate::session) struct Cache {
    requested: Option<Uuid>,
    preview: Option<Arc<Ticket>>,
    receipts: VecDeque<Receipt>,
}
struct Receipt {
    operation: String,
    session: String,
    space: String,
    revision: u64,
    id: Uuid,
    format: &'static str,
    saved: reports::Saved,
}
struct Ticket {
    session: String,
    query: Query,
    preview: Preview,
    proof: String,
}
struct Plan {
    state: HubState,
    roots: BTreeMap<String, source::Root>,
}
fn unavailable() -> Error {
    fault("PROCESS_UNAVAILABLE")
}
fn limit() -> Error {
    fault("REPORT_TOO_LARGE")
}
fn day(at: u64) -> Result<String> {
    local_date_ms(at)
        .filter(|_| at > 0)
        .ok_or_else(|| fault("DATE_UNAVAILABLE"))
}

impl Query {
    fn chain<'a>(&self, st: &'a HubState) -> Result<Vec<transfer::ProcessEdge<'a>>> {
        if standard_day(&self.cutoff).is_none() {
            return Err(invalid());
        }
        let index = st
            .version_index
            .get(&self.project_id)
            .ok_or_else(unavailable)?;
        let group = index
            .groups
            .iter()
            .find(|v| v.id == self.group_id)
            .ok_or_else(unavailable)?;
        let mut edges = BTreeMap::new();
        for edge in st
            .transfers
            .values()
            .filter_map(|b| b.process_edge(&self.project_id, &self.group_id))
        {
            if edges.insert(edge.end, edge).is_some() {
                return Err(unavailable());
            }
        }
        let mut next = self.end_id.as_str();
        let mut chain = vec![];
        let mut seen = HashSet::new();
        loop {
            if !seen.insert(next) || !group.members.iter().any(|id| id == next) {
                return Err(unavailable());
            }
            let Some(edge) = edges.remove(next) else {
                break;
            };
            next = edge.base;
            chain.push(edge);
            if chain.len() > 1000 {
                return Err(limit());
            }
        }
        if chain.is_empty() {
            return Err(unavailable());
        }
        chain.reverse();
        if chain
            .windows(2)
            .any(|e| e[0].at > e[1].at || !e[0].copy.same_identity(e[1].original))
        {
            return Err(unavailable());
        }
        for e in &chain {
            day(e.at)?;
        }
        Ok(chain)
    }
    fn open(&self, h: &Desktop, s: &str) -> Result<Plan> {
        let state =
            h.delivery_state(s, &self.space_id, &self.project_id, self.expected_revision)?;
        let chain = self.chain(&state)?;
        let index = &state.version_index[&self.project_id];
        let mut roots = BTreeMap::new();
        for id in std::iter::once(chain[0].base).chain(chain.iter().map(|e| e.end)) {
            let t = index.targets.get(id).ok_or_else(unavailable)?;
            if !roots.contains_key(&t.folder_id) {
                if roots.len() >= 32 {
                    return Err(limit());
                }
                roots.insert(t.folder_id.clone(), source::Root::open(h, s, &state, t)?);
            }
        }
        Ok(Plan { state, roots })
    }
}

struct Content {
    lines: Vec<String>,
    steps: usize,
    deliveries: Vec<String>,
    proof: String,
}
impl Plan {
    fn check(&self, h: &Desktop, s: &str, inner: &mut Inner, content: &Content) -> Result<()> {
        let st = &self.state;
        if inner.store()?.current()?.active_id != st.space_id
            || h.load_hub_state_raw(&st.space_id)?.revision != st.revision
        {
            return Err(stale());
        }
        for root in self.roots.values() {
            root.validate(h, s, inner)?;
        }
        if let Some(id) = content.deliveries.first() {
            let project = &st.deliveries[id].summary.project_id;
            let p = unique_target(st.projects.iter().filter(|p| p.id == *project))?;
            let mut access = activity_access::Access::new(h, st, p, s, inner)?;
            for key in &content.deliveries {
                st.deliveries[key].request_activity(&mut access);
            }
            if content
                .deliveries
                .iter()
                .any(|key| !st.deliveries[key].visible_in_activity(&mut access))
            {
                return Err(unavailable());
            }
        }
        Ok(())
    }
    fn content(&self, q: &Query) -> Result<Content> {
        let st = &self.state;
        let chain = q.chain(st)?;
        let index = &st.version_index[&q.project_id];
        let p = unique_target(st.projects.iter().filter(|p| p.id == q.project_id))?;
        let (hide_name, public) = reports::privacy(st, p);
        let title = if hide_name {
            "已隐去".into()
        } else {
            public(&p.name)
        };
        let mut lines = vec![format!("{title} · 分支过程记录"), String::new()];
        let mut proofs = vec![];
        let mut count = 0;
        let mut deliveries = vec![];
        let mut size = 0u64;
        let mut used = 0usize;
        // 首件取首次续写时的基准凭据。中间件取其发布时的凭据，不能用下一次
        // 续写时的内容掩盖已经发生的后改。截止日只裁剪事件，不回写历史。
        for (i, id) in std::iter::once(chain[0].base)
            .chain(chain.iter().map(|e| e.end))
            .enumerate()
        {
            let edge = &chain[i.saturating_sub(1)];
            let expected = if i == 0 { edge.original } else { edge.copy };
            let mut date = day(edge.at)?;
            // 更早的交付只改变基准展示日，首次续写的证据从续写当日独立生效。
            let recorded_by_cutoff = date <= q.cutoff;
            let t = &index.targets[id];
            let root = &self.roots[&t.folder_id];
            let row = root.resolve(t)?.ok_or_else(unavailable)?;
            if !root.visible(st, t, &row.path)
                || !root
                    .version(st, row)?
                    .is_some_and(|(g, _)| g.id == q.group_id)
            {
                return Err(unavailable());
            }
            let mut sent = vec![];
            for (key, r) in &st.deliveries {
                if r.summary.project_id != q.project_id {
                    continue;
                }
                // 交付时选择的可能是提升后的主编号。定稿保留组内旧号，
                // 还要在同一空间、项目、根中核对新旧编号确为同一条记录。
                for item in r.items.iter().filter(|x| {
                    x.group_id.as_ref() == Some(&q.group_id) && x.final_id.as_deref() == Some(id)
                }) {
                    if day(r.summary.created_at)? > q.cutoff {
                        continue;
                    }
                    if item.target.space_id != t.space_id
                        || item.target.project_id != t.project_id
                        || item.target.folder_id != t.folder_id
                        || item.target.kind != t.kind
                        || (item.target != *t
                            && !root
                                .resolve(&item.target)?
                                .is_some_and(|sent| sent.id == row.id))
                    {
                        return Err(unavailable());
                    }
                    sent.push((r.summary.created_at, key, r, item));
                }
            }
            sent.sort_by_key(|e| (e.0, e.1));
            // 基准可能在首次续写前就已正式交付。按实际交付日纳入，
            // 不提前显示未来续写，也不拿截止日后的基准摘要作历史对比。
            let earlier_delivery = sent.first().filter(|(at, _, _, _)| i == 0 && *at < edge.at);
            if let Some((at, _, _, _)) = earlier_delivery {
                date = day(*at)?;
            }
            if date > q.cutoff {
                continue;
            }
            let (fingerprint, bytes) = root.read_original(st, row, Some(expected))?;
            size += bytes.len() as u64;
            if size > 256 * MIB {
                return Err(limit());
            }
            let hash = sha256_hex(&bytes);
            proofs.push(digest((&row.path, fingerprint, &hash))?);
            let name = public(row.path.last().ok_or_else(unavailable)?);
            count += 1;
            let label = if earlier_delivery.is_some() {
                "基准（交付时核实）"
            } else if i == 0 {
                "基准（首次续写核实）"
            } else {
                "续写"
            };
            let mut line = format!("{count}. {date}　{label}　{name}");
            if q.include_paths {
                let path = row
                    .path
                    .iter()
                    .map(|v| public(v))
                    .collect::<Vec<_>>()
                    .join("/");
                line.push_str(&format!("　当前相对路径：{path}"));
            }
            if q.include_reasons && i > 0 {
                line.push_str(&format!("　原因：{}", public(edge.reason)));
                if !edge.source.is_empty() {
                    line.push_str(&format!("　反馈来源：{}", public(edge.source)));
                }
            }
            if q.include_changes
                && recorded_by_cutoff
                && !expected.matches_snapshot(&hash, bytes.len() as u64)
            {
                line.push_str(if i == 0 {
                    "　已后改（与首次续写时不同）"
                } else {
                    "　已后改（与登记时不同）"
                });
            }
            used += line.len();
            lines.push(line);
            for (at, key, r, item) in sent {
                deliveries.push(key.clone());
                let mut line = format!("　{}　交付", day(at)?);
                if q.include_recipients {
                    line.push_str(&format!("　交付对象：{}", public(&r.summary.recipient)));
                }
                if q.include_changes && item.sha256 != hash {
                    line.push_str("　交付后已修改");
                }
                used += line.len();
                lines.push(line);
            }
            if used > 1024 * 1024 || lines.len() > 5000 {
                return Err(limit());
            }
        }
        if count == 0 {
            return Err(fault("PROCESS_EMPTY"));
        }
        lines[1] = format!(
            "截至 {} · 共 {count} 步 · {} 次交付",
            q.cutoff,
            deliveries.len()
        );
        Ok(Content {
            proof: digest((&proofs, &deliveries, &lines))?,
            lines,
            steps: count,
            deliveries,
        })
    }
}
impl Desktop {
    pub fn hub_process_report_preview(&self, s: &str, q: Query) -> Result<Preview> {
        let id = Uuid::new_v4();
        {
            let mut inner = self.active(s)?;
            let cache = &mut inner.window(&self.label)?.process_report;
            cache.requested = Some(id);
            cache.preview = None;
        }
        let plan = q.open(self, s)?;
        let content = plan.content(&q)?;
        let mut inner = self.active(s)?;
        plan.check(self, s, &mut inner, &content)?;
        let cache = &mut inner.window(&self.label)?.process_report;
        if cache.requested != Some(id) {
            return Err(stale());
        }
        let preview = Preview {
            preview_id: id,
            count: content.steps,
            delivery_count: content.deliveries.len(),
            lines: content.lines,
            suggested_name: format!("分支过程记录-{}", q.cutoff),
        };
        cache.preview = Some(Arc::new(Ticket {
            session: s.to_owned(),
            query: q,
            preview: preview.clone(),
            proof: content.proof,
        }));
        Ok(preview)
    }
}

impl Desktop {
    fn process_ticket(
        &self,
        inner: &mut Inner,
        s: &str,
        input: &Export,
        g: &HubWriteGuard,
    ) -> Result<std::result::Result<Arc<Ticket>, reports::Saved>> {
        if !matches!(input.format, reports::Format::Docx | reports::Format::Pdf)
            || g.operation_id.is_empty()
            || g.operation_id.len() > 128
            || !g
                .operation_id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_:.".contains(&c))
        {
            return Err(invalid());
        }
        let cache = &inner.window(&self.label)?.process_report;
        if let Some(r) = cache
            .receipts
            .iter()
            .find(|r| r.operation == g.operation_id)
        {
            if r.session != s
                || r.space != g.space_id
                || r.revision != g.expected_revision
                || r.id != input.preview_id
                || r.format != input.format.extension()
            {
                return Err(fault("OPERATION_CONFLICT"));
            }
            return Ok(Err(r.saved.clone()));
        }
        let current = cache.preview.clone().ok_or_else(stale)?;
        if current.session != s
            || current.query.expected_revision != g.expected_revision
            || current.query.space_id != g.space_id
            || current.preview.preview_id != input.preview_id
        {
            return Err(stale());
        }
        let state = self.load_hub_state_raw(&g.space_id)?;
        if state.revision != g.expected_revision {
            return Err(stale());
        }
        if state.operations.contains_key(&g.operation_id)
            || state
                .transfers
                .values()
                .any(|b| b.reserves(&g.operation_id))
        {
            return Err(fault("OPERATION_CONFLICT"));
        }
        Ok(Ok(current))
    }
    pub fn hub_process_report_check(
        &self,
        s: &str,
        input: &Export,
        g: &HubWriteGuard,
    ) -> Result<std::result::Result<(String, &'static str), reports::Saved>> {
        let (mut inner, space) = self.active_space_for_write(s)?;
        if space != g.space_id {
            return Err(WorkspaceError::StaleSession.into());
        }
        let ext = input.format.extension();
        Ok(self
            .process_ticket(&mut inner, s, input, g)?
            .map(|t| (format!("{}.{ext}", t.preview.suggested_name), ext)))
    }
    pub fn hub_process_report_export_to(
        &self,
        s: &str,
        input: &Export,
        g: &HubWriteGuard,
        dest: &Path,
    ) -> Result<reports::Saved> {
        let ticket = {
            let (mut inner, space) = self.active_space_for_write(s)?;
            if space != g.space_id {
                return Err(WorkspaceError::StaleSession.into());
            }
            match self.process_ticket(&mut inner, s, input, g)? {
                Ok(t) => t,
                Err(saved) => return Ok(saved),
            }
        };
        let plan = ticket.query.open(self, s)?;
        let content = plan.content(&ticket.query)?;
        if content.proof != ticket.proof {
            return Err(stale());
        }
        let bytes = input.format.render(&ticket.preview.lines)?;
        let (mut inner, space) = self.active_space_for_write(s)?;
        if space != g.space_id {
            return Err(WorkspaceError::StaleSession.into());
        }
        if let Err(saved) = self.process_ticket(&mut inner, s, input, g)? {
            return Ok(saved);
        }
        plan.check(self, s, &mut inner, &content)?;
        let format = input.format.extension();
        let saved = reports::publish(&self.root, dest, format, &bytes, || {
            let current = plan.content(&ticket.query)?;
            if current.proof != ticket.proof {
                return Err(stale());
            }
            plan.check(self, s, &mut inner, &current)
        })?;
        let receipts = &mut inner.window(&self.label)?.process_report.receipts;
        if receipts.len() >= 64 {
            receipts.pop_front();
        }
        receipts.push_back(Receipt {
            operation: g.operation_id.clone(),
            session: s.to_owned(),
            space,
            revision: g.expected_revision,
            id: input.preview_id,
            format,
            saved: saved.clone(),
        });
        Ok(saved)
    }
}
