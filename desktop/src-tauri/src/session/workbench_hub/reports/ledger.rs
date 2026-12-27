//! 年度台账以已选项目的本地自然年为范围，只输出预览中逐格列出的文字。
use super::*;
#[cfg(test)]
mod tests;
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
enum Kind {
    Projects,
    Reviews,
    Contacts,
}
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    space_id: String,
    expected_revision: u64,
    year: u16,
    project_ids: Vec<String>,
    sheets: Vec<Kind>,
}
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
struct Sheet {
    kind: Kind,
    name: &'static str,
    columns: Vec<&'static str>,
    count: usize,
    rows: Vec<Vec<String>>,
}
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    preview_id: Uuid,
    year: u16,
    project_count: usize,
    sheets: Vec<Sheet>,
    warnings: BTreeSet<&'static str>,
    suggested_name: String,
}

use weave_app::{
    library::{local_date_ms, standard_day},
    work::review::CommentStatus,
};

fn stale() -> Error {
    WorkspaceError::StaleRevision.into()
}
fn large() -> Error {
    fault("REPORT_TOO_LARGE")
}
fn bad() -> Error {
    fault("INVALID_INPUT")
}

type Warnings = BTreeSet<&'static str>;

impl Sheet {
    fn new(kind: Kind) -> Self {
        let (name, columns) = match kind {
            Kind::Projects => (
                "项目",
                vec![
                    "项目序号",
                    "项目名称",
                    "项目编号",
                    "项目类型",
                    "阶段",
                    "开始日期",
                    "截止日期",
                    "进度",
                ],
            ),
            Kind::Reviews => (
                "审查",
                vec![
                    "项目序号",
                    "项目名称",
                    "审查序号",
                    "审查名称",
                    "阶段",
                    "计划日期",
                    "意见数",
                    "已解决",
                    "未解决",
                ],
            ),
            Kind::Contacts => (
                "联系人",
                vec![
                    "项目序号",
                    "项目名称",
                    "人员序号",
                    "单位",
                    "职位",
                    "项目角色",
                    "项目负责人",
                ],
            ),
        };
        Self {
            kind,
            name,
            columns,
            count: 0,
            rows: vec![],
        }
    }
    fn push(
        &mut self,
        row: Vec<String>,
        budget: &mut usize,
        warnings: &mut Warnings,
    ) -> Result<()> {
        if row.iter().any(|c| {
            c.chars()
                .any(|ch| ch.is_control() || matches!(ch, '\u{fffe}' | '\u{ffff}'))
        }) {
            return Err(bad());
        }
        if self.rows.len() >= 5000 || row.iter().any(|c| c.len() > 8192) {
            return Err(large());
        }
        *budget = budget
            .checked_sub(row.iter().map(|c| c.len() + 6).sum::<usize>())
            .ok_or_else(large)?;
        if row.iter().any(|v| v == "已隐去") {
            warnings.insert("REDACTED");
        }
        self.rows.push(row);
        self.count = self.rows.len();
        Ok(())
    }
}

impl Query {
    fn validate(&self) -> Result<()> {
        if !(1900..=9999).contains(&self.year)
            || self.sheets.is_empty()
            || self.sheets.len() > 3
            || self.sheets.iter().collect::<BTreeSet<_>>().len() != self.sheets.len()
            || self.project_ids.is_empty()
            || self
                .project_ids
                .iter()
                .any(|id| id.is_empty() || id.len() > 256)
            || self.project_ids.iter().collect::<BTreeSet<_>>().len() != self.project_ids.len()
        {
            return Err(bad());
        }
        if self.project_ids.len() > 1000 {
            return Err(large());
        }
        Ok(())
    }
    fn covers(&self, p: &HubProject, warnings: &mut Warnings) -> bool {
        let range = match (p.start_date.as_deref(), p.due_date.as_deref()) {
            (None, None) => {
                let Some(d) = local_date_ms(p.created_at).filter(|_| p.created_at > 0) else {
                    return false;
                };
                warnings.insert("CREATION_DATE_USED");
                return d.starts_with(&format!("{}-", self.year));
            }
            (Some(a), Some(b)) => (a, b),
            (Some(date), None) | (None, Some(date)) => (date, date),
        };
        if standard_day(range.0).is_none() || standard_day(range.1).is_none() || range.0 > range.1 {
            warnings.insert("PROJECT_DATE_INVALID");
            return false;
        }
        let year = self.year.to_string();
        &range.0[..4] <= year.as_str() && &range.1[..4] >= year.as_str()
    }
    fn project(&self, h: &Desktop, st: &mut HubState, id: Uuid) -> Result<(Preview, String)> {
        if st.revision != self.expected_revision {
            return Err(stale());
        }
        let mut warnings = Warnings::from(["PRIVATE_FIELDS_EXCLUDED", "CHECK_FREE_TEXT"]);
        // 审查按场次的本地计划年归属，不能先按项目排期排除年外补审。
        // 先核实用户指定的项目集合，再用同一批场次计算三表范围及审查明细。
        let selected: BTreeSet<_> = self.project_ids.iter().map(String::as_str).collect();
        let mut included = BTreeSet::new();
        for &key in &selected {
            let p = unique_target(st.projects.iter().filter(|p| p.id == key))?;
            if self.covers(p, &mut warnings) {
                included.insert(key);
            }
        }
        let reviews = if self.sheets.contains(&Kind::Reviews) {
            h.saved_contact_reviews(&st.space_id)?
        } else {
            vec![]
        };
        let mut by_project = BTreeMap::<_, Vec<_>>::new();
        let mut undated = BTreeSet::new();
        let year = format!("{}-", self.year);
        for r in &reviews {
            let Some(key) = r.project_id.as_deref().filter(|id| selected.contains(id)) else {
                continue;
            };
            let Some(date) = r
                .scheduled_at_ms
                .filter(|&ms| ms != 0)
                .and_then(local_date_ms)
            else {
                undated.insert(key);
                continue;
            };
            if date.starts_with(&year) {
                if included.insert(key) {
                    warnings.insert("REVIEW_EXTENDS_SCOPE");
                }
                by_project.entry(key).or_default().push((date, r));
            }
        }
        let projects: Vec<_> = self
            .project_ids
            .iter()
            .map(String::as_str)
            .filter(|key| included.contains(key))
            .collect();
        for project in &mut st.projects {
            if included.contains(project.id.as_str()) {
                project.canvas_meta.prepare_share_visibility();
            }
        }
        if projects.len() != self.project_ids.len() {
            warnings.insert("PROJECTS_EXCLUDED");
        }
        let by_id: BTreeMap<_, _> = st.projects.iter().map(|p| (p.id.as_str(), p)).collect();
        let hidden = |key: &str| {
            st.prefs
                .field_labels
                .get(key)
                .is_some_and(|f| f.visibility == "hidden")
        };
        // 所选项目共用一份否决集合，不能因未勾联系人表就从其他自由文本复述。
        let (hide_name, public) = scope_privacy(
            st,
            &projects.iter().map(|id| by_id[*id]).collect::<Vec<_>>(),
            hidden_member_values(st, &selected)?,
            "已隐去",
        );
        let field = |key: &str, value: &str| {
            if hidden(key) {
                "已隐去".to_string()
            } else {
                public(value)
            }
        };
        let mut sheets: BTreeMap<_, _> = self.sheets.iter().map(|&k| (k, Sheet::new(k))).collect();
        let mut reviewed = Vec::new();
        let mut people = BTreeMap::new();
        let mut budget = 2 * 1024 * 1024;
        if sheets.contains_key(&Kind::Contacts) {
            warnings.insert("CONTACTS_ANONYMIZED");
        }
        for (idx, &key) in projects.iter().enumerate() {
            let p = by_id[key];
            let number = format!("P{:03}", idx + 1);
            let name = if hide_name {
                "已隐去".into()
            } else {
                public(&p.name)
            };
            if let Some(sheet) = sheets.get_mut(&Kind::Projects) {
                let stage = st
                    .prefs
                    .stages
                    .iter()
                    .find(|s| s.id == p.stage_id)
                    .map(|s| s.name.as_str())
                    .unwrap_or_default();
                sheet.push(
                    vec![
                        number.clone(),
                        name.clone(),
                        field("code", &p.code),
                        field("projectType", &p.project_type),
                        field("stage", stage),
                        field("startDate", p.start_date.as_deref().unwrap_or_default()),
                        field("dueDate", p.due_date.as_deref().unwrap_or_default()),
                        field("progress", &format!("{}%", p.progress)),
                    ],
                    &mut budget,
                    &mut warnings,
                )?;
            }
            if let Some(sheet) = sheets.get_mut(&Kind::Reviews) {
                if undated.contains(key) {
                    warnings.insert("REVIEW_DATE_MISSING");
                }
                let mut sessions = by_project.remove(key).unwrap_or_default();
                sessions.sort_by_key(|(_, r)| r.scheduled_at_ms);
                for (date, r) in sessions {
                    reviewed.push(r);
                    let all = r.comments.len();
                    let solved = r
                        .comments
                        .iter()
                        .filter(|c| c.status == CommentStatus::Resolved)
                        .count();
                    sheet.push(
                        vec![
                            number.clone(),
                            name.clone(),
                            format!("R{:03}", sheet.count + 1),
                            public(&r.title),
                            public(&r.stage),
                            date,
                            all.to_string(),
                            solved.to_string(),
                            (all - solved).to_string(),
                        ],
                        &mut budget,
                        &mut warnings,
                    )?;
                }
            }
            if let Some(sheet) = sheets.get_mut(&Kind::Contacts) {
                let mut roles: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
                if let Some(id) = p.details.owner() {
                    roles.entry(id).or_default();
                }
                for a in st
                    .contact_assignments
                    .iter()
                    .filter(|a| a.project_id == key && a.kind == contacts::AssignmentKind::Project)
                {
                    roles
                        .entry(&a.contact_id)
                        .or_default()
                        .insert(public(&a.role));
                }
                for (id, role) in roles {
                    let c = st.contact(id)?;
                    let position = people.len() + 1;
                    let seq = *people.entry(id).or_insert(position);
                    sheet.push(
                        vec![
                            number.clone(),
                            name.clone(),
                            format!("C{seq:03}"),
                            field("members", c.org.as_deref().unwrap_or_default()),
                            field("members", c.title.as_deref().unwrap_or_default()),
                            if hidden("members") {
                                "已隐去".into()
                            } else {
                                role.into_iter().collect::<Vec<_>>().join("、")
                            },
                            if hidden("members") {
                                "已隐去"
                            } else if p.details.owner() == Some(id) {
                                "是"
                            } else {
                                "否"
                            }
                            .into(),
                        ],
                        &mut budget,
                        &mut warnings,
                    )?;
                }
            }
        }
        let preview = Preview {
            preview_id: id,
            year: self.year,
            project_count: projects.len(),
            sheets: sheets.into_values().collect(),
            warnings,
            suggested_name: format!("年度台账-{}.xlsx", self.year),
        };
        let digest =
            weave_app::sha256_hex(&serde_json::to_vec(&(&preview, &reviewed)).map_err(|_| bad())?);
        Ok((preview, digest))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Export {
    preview_id: Uuid,
}

#[derive(Default)]
pub(in crate::session) struct Cache {
    issued: Option<Arc<Issued>>,
    receipts: std::collections::VecDeque<Receipt>,
}
struct Issued {
    session: String,
    id: Uuid,
    query: Query,
    digest: String,
}
struct Receipt {
    operation: String,
    preview: Uuid,
    session: String,
    space: String,
    revision: u64,
    saved: Saved,
}
impl Issued {
    fn verify(&self, h: &Desktop, g: &HubWriteGuard) -> Result<Preview> {
        let mut st = h.load_hub_state_raw(&self.query.space_id)?;
        if st.operations.contains_key(&g.operation_id)
            || st.transfers.values().any(|b| b.reserves(&g.operation_id))
        {
            return Err(fault("OPERATION_CONFLICT"));
        }
        let (preview, digest) = self.query.project(h, &mut st, self.id)?;
        if digest != self.digest {
            return Err(stale());
        }
        Ok(preview)
    }
}

impl Cache {
    fn check(
        &self,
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
            return Err(bad());
        }
        if let Some(r) = self.receipts.iter().find(|r| r.operation == g.operation_id) {
            if r.preview != input.preview_id
                || r.session != s
                || r.space != g.space_id
                || r.revision != g.expected_revision
            {
                return Err(fault("OPERATION_CONFLICT"));
            }
            return Ok(Err(r.saved.clone()));
        }
        let issued = self.issued.clone().ok_or_else(stale)?;
        if issued.id != input.preview_id
            || issued.session != s
            || issued.query.space_id != g.space_id
            || issued.query.expected_revision != g.expected_revision
        {
            return Err(stale());
        }
        Ok(Ok(issued))
    }
}
impl Desktop {
    pub fn hub_annual_ledger_preview(&self, s: &str, query: Query) -> Result<Preview> {
        query.validate()?;
        let mut inner = self.active(s)?;
        if inner.store()?.current()?.active_id != query.space_id {
            return Err(WorkspaceError::StaleSession.into());
        }
        let mut st = self.load_hub_state_raw(&query.space_id)?;
        let id = Uuid::new_v4();
        let (preview, digest) = query.project(self, &mut st, id)?;
        // 票据只留输入及摘要。审批和落盘前都重新读取当前工作台与独立审查数据。
        inner.window(&self.label)?.annual_ledger.issued = Some(Arc::new(Issued {
            session: s.into(),
            id,
            query,
            digest,
        }));
        Ok(preview)
    }
    pub fn hub_annual_ledger_check(
        &self,
        s: &str,
        input: &Export,
        g: &HubWriteGuard,
    ) -> Result<std::result::Result<(String, &'static str), Saved>> {
        let (mut inner, space) = self.active_space_for_write(s)?;
        if g.space_id != space {
            return Err(WorkspaceError::StaleSession.into());
        }
        match inner
            .window(&self.label)?
            .annual_ledger
            .check(s, input, g)?
        {
            Err(saved) => Ok(Err(saved)),
            Ok(ticket) => Ok(Ok((ticket.verify(self, g)?.suggested_name, "xlsx"))),
        }
    }
    pub fn hub_annual_ledger_export_to(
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
        let cache = &mut inner.window(&self.label)?.annual_ledger;
        let ticket = match cache.check(s, input, g)? {
            Ok(ticket) => ticket,
            Err(saved) => return Ok(saved),
        };
        let preview = ticket.verify(self, g)?;
        let sheets = preview
            .sheets
            .iter()
            .map(|sheet| weave_preview::blank::LedgerSheet {
                name: sheet.name,
                columns: &sheet.columns,
                rows: &sheet.rows,
            })
            .collect::<Vec<_>>();
        let bytes =
            weave_preview::blank::ledger_xlsx(&sheets).map_err(|_| fault("REPORT_UNAVAILABLE"))?;
        let saved = publish(&self.root, dest, "xlsx", &bytes, || {
            ticket.verify(self, g).map(|_| ())
        })?;
        cache.issued = None;
        if cache.receipts.len() >= 64 {
            cache.receipts.pop_front();
        }
        cache.receipts.push_back(Receipt {
            operation: g.operation_id.clone(),
            preview: input.preview_id,
            session: s.into(),
            space,
            revision: g.expected_revision,
            saved: saved.clone(),
        });
        Ok(saved)
    }
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Registration {
    project_id: String,
    title: String,
    stage: String,
    scheduled_date: String,
    submitted_snapshot_id: String,
    initial_comment: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Registered {
    review_id: String,
    comment_id: Option<String>,
}
// 工作套件只存 Unix 毫秒。在 UTC 正午附近找可往返该本地日的时刻，
// 不借用当前时区偏移，以免夏令时及跨年日期落错。
fn scheduled_ms(date: &str) -> Result<u64> {
    let day = standard_day(date).filter(|day| *day >= 0).ok_or_else(bad)?;
    let noon = day * 86_400_000 + 43_200_000;
    (0..=14)
        .flat_map(|hours| [hours, -hours])
        .filter_map(|hours| u64::try_from(noon + hours * 3_600_000).ok())
        .find(|ms| *ms > 0 && local_date_ms(*ms).as_deref() == Some(date))
        .ok_or_else(bad)
}
impl Registration {
    fn build(&self) -> Result<weave_app::work::review::ReviewSession> {
        for (v, max) in [
            (&self.title, 256),
            (&self.stage, 128),
            (&self.submitted_snapshot_id, 256),
        ] {
            if v.trim().is_empty() || v.chars().count() > max || v.chars().any(char::is_control) {
                return Err(bad());
            }
        }
        let mut review = weave_app::work::review::ReviewSession::new(
            &self.title,
            &self.stage,
            &self.submitted_snapshot_id,
        )
        .map_err(|_| bad())?;
        review.project_id = Some(self.project_id.clone());
        review.scheduled_at_ms = Some(scheduled_ms(&self.scheduled_date)?);
        if let Some(text) = self
            .initial_comment
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            if text.chars().count() > 4096 || text.contains('\0') {
                return Err(bad());
            }
            // 意见只关联本场次，不把用户自述的送审版号解释为文件记录或授权。
            let anchor = format!("review:{}", review.id);
            review
                .add_comment(text, anchor, None, None, None)
                .map_err(|_| bad())?;
            review.comments.last_mut().ok_or_else(bad)?.status = CommentStatus::Pending;
        }
        Ok(review)
    }
}
impl Desktop {
    pub fn hub_annual_review_register(
        &self,
        s: &str,
        input: Registration,
        g: HubWriteGuard,
    ) -> Result<Registered> {
        let (_scope, space) = self.active_space_for_write(s)?;
        if g.space_id != space {
            return Err(WorkspaceError::StaleSession.into());
        }
        if g.operation_id.is_empty()
            || g.operation_id.len() > 128
            || !g
                .operation_id
                .bytes()
                .all(|v| v.is_ascii_alphanumeric() || b"-_:.".contains(&v))
        {
            return Err(bad());
        }
        let st = self.load_hub_state_raw(&space)?;
        let project = unique_target(st.projects.iter().filter(|p| p.id == input.project_id))?;
        if st.operations.contains_key(&g.operation_id)
            || st.transfers.values().any(|b| b.reserves(&g.operation_id))
        {
            return Err(fault("OPERATION_CONFLICT"));
        }
        let digest = weave_app::sha256_hex(
            &serde_json::to_vec(&(&space, project.created_at, g.expected_revision, &input))
                .map_err(|_| bad())?,
        );
        let review = self.register_review_once(&space, g.operation_id, digest, || {
            if st.revision != g.expected_revision {
                return Err(stale());
            }
            input.build()
        })?;
        Ok(Registered {
            review_id: review.id,
            comment_id: review.comments.first().map(|c| c.id.clone()),
        })
    }
}
