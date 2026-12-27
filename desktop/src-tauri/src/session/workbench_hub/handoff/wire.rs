use super::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Full,
    Delta,
    Receipt,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Kind {
    Task,
    Project,
    Knowledge,
    Library,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Attachment {
    pub id: String,
    pub name: String,
    pub size: usize,
    pub sha256: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct File {
    pub info: Attachment,
    pub data: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Step {
    pub title: String,
    pub done: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Body {
    Task {
        task_kind: String,
        priority: String,
        completed: bool,
        progress: u8,
        start_date: Option<String>,
        due_date: Option<String>,
        role: Option<String>,
        project_key: Option<String>,
        subtasks: Vec<Step>,
        attachments: Vec<File>,
    },
    Project {
        code: String,
        project_type: String,
        start_date: Option<String>,
        due_date: Option<String>,
    },
    Knowledge {
        content: String,
    },
    Library {
        code: String,
        date: String,
        source_org: String,
    },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Row {
    pub key: String,
    pub title: String,
    pub body: Body,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Package {
    pub package_id: String,
    pub kind: Mode,
    pub base_package_id: Option<String>,
    pub base_checksum: Option<String>,
    pub receipt_for: Option<String>,
    pub receipt_checksum: Option<String>,
    pub rows: Vec<Row>,
    pub removed: Vec<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Envelope {
    pub version: u32,
    pub package: Package,
    pub checksum: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub preview_id: String,
    pub package_id: String,
    pub kind: Mode,
    pub base_package_id: Option<String>,
    pub receipt_for: Option<String>,
    pub(super) items: Vec<Item>,
    pub warnings: Vec<&'static str>,
    pub can_apply: bool,
    pub already_imported: bool,
    pub recover_export: bool,
    pub suggested_name: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Item {
    pub key: String,
    pub kind: Kind,
    pub title: String,
    pub change: &'static str,
    pub local_title: Option<String>,
    pub local_task_id: Option<String>,
    pub local_project_id: Option<String>,
    pub source_project_key: Option<String>,
    #[serde(skip)]
    pub explicit_project: bool,
    pub local_assignee_id: Option<String>,
    pub role: Option<String>,
    pub due_date: Option<String>,
    pub detail: String,
    pub attachments: Vec<Attachment>,
}
impl Row {
    pub fn item(&self, change: &'static str, local_title: Option<String>) -> Item {
        let mut item = Item {
            key: self.key.clone(),
            kind: self.kind(),
            title: self.title.clone(),
            change,
            local_title,
            local_task_id: None,
            local_project_id: None,
            source_project_key: None,
            explicit_project: false,
            local_assignee_id: None,
            role: None,
            due_date: None,
            detail: String::new(),
            attachments: vec![],
        };
        item.detail = match &self.body {
            Body::Task {
                task_kind,
                priority,
                start_date,
                due_date,
                role,
                progress,
                completed,
                subtasks,
                attachments,
                ..
            } => {
                item.role = role.clone();
                item.due_date = due_date.clone();
                item.attachments = attachments.iter().map(|f| f.info.clone()).collect();
                let steps = subtasks
                    .iter()
                    .map(|s| format!("{} {}", if s.done { "☑" } else { "☐" }, s.title))
                    .collect::<Vec<_>>()
                    .join("\n");
                format!(
                    "{task_kind} · {priority} · {}% · {} · {}\n{steps}",
                    progress,
                    if *completed { "已完成" } else { "未完成" },
                    start_date.as_deref().unwrap_or_default()
                )
            }
            Body::Project {
                code,
                project_type,
                start_date,
                due_date,
            } => {
                item.due_date = due_date.clone();
                format!(
                    "{code} · {project_type} · {}",
                    start_date.as_deref().unwrap_or_default()
                )
            }
            Body::Knowledge { content } => content.clone(),
            Body::Library {
                code,
                date,
                source_org,
            } => format!("{code} · {date} · {source_org}"),
        };
        item
    }
    pub fn kind(&self) -> Kind {
        match self.body {
            Body::Task { .. } => Kind::Task,
            Body::Project { .. } => Kind::Project,
            Body::Knowledge { .. } => Kind::Knowledge,
            Body::Library { .. } => Kind::Library,
        }
    }
}
fn key(k: &str) -> bool {
    k.len() == 64
        && k.bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
}
fn id(k: &str) -> bool {
    Uuid::parse_str(k).is_ok_and(|u| u.get_version_num() == 4 && u.to_string() == k)
}
pub(super) fn unsafe_text(t: &str, multi: bool) -> bool {
    t.chars().any(|c| {
        (c.is_control() && !(multi && matches!(c, '\n' | '\r' | '\t')))
            || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
    }) || t.contains(['/', '\\', '@'])
        || weave_app::diagnostics::restricted_export_text(t)
}
impl Envelope {
    pub fn decode(text: &str) -> Result<Self> {
        if text.len() > PACKAGE_LIMIT {
            return Err(limit());
        }
        #[derive(Deserialize)]
        struct Header {
            version: u32,
        }
        if serde_json::from_str::<Header>(text)
            .map_err(|_| invalid())?
            .version
            != 1
        {
            return Err(fault("HANDOFF_VERSION"));
        }
        let env: Self = serde_json::from_str(text).map_err(|_| invalid())?;
        if digest(&env.package)? != env.checksum {
            return Err(fault("HANDOFF_CHECKSUM"));
        }
        env.package.validate(None)?;
        Ok(env)
    }
}
// 严格限于规范编号：推荐标准的分隔符不等价于文件路径。
fn standard_code(code: &str) -> bool {
    let Some((prefix, number)) = code.split_once("/T ") else {
        return false;
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    (matches!(
        prefix,
        "GB" | "JGJ"
            | "CJJ"
            | "JT"
            | "JTG"
            | "JC"
            | "DL"
            | "SL"
            | "NY"
            | "HJ"
            | "CECS"
            | "YB"
            | "SY"
            | "NB"
            | "LY"
            | "HG"
            | "QB"
            | "SJ"
            | "GA"
            | "YD"
            | "MT"
            | "CJ"
            | "JG"
            | "FZ"
            | "HY"
            | "TB"
            | "DZ"
            | "SH"
            | "GBZ"
    ) || prefix
        .strip_prefix("DB")
        .is_some_and(|s| (2..=4).contains(&s.len()) && digits(s)))
        && number.split_once('-').is_some_and(|(id, year)| {
            id.len() <= 16 && id.split('.').all(digits) && year.len() == 4 && digits(year)
        })
}

impl Package {
    pub fn validate(&self, scrub: Option<files::Validator<'_>>) -> Result<()> {
        if !id(&self.package_id) || self.rows.len() + self.removed.len() > ITEM_LIMIT * 2 {
            return Err(invalid());
        }
        match self.kind {
            Mode::Receipt if !self.rows.is_empty() || !self.removed.is_empty() => {
                return Err(invalid())
            }
            Mode::Full if self.rows.is_empty() || !self.removed.is_empty() => return Err(invalid()),
            _ => (),
        }
        for (required, reference, check) in [
            (
                self.kind == Mode::Receipt,
                &self.receipt_for,
                &self.receipt_checksum,
            ),
            (
                self.kind == Mode::Delta,
                &self.base_package_id,
                &self.base_checksum,
            ),
        ] {
            if required != reference.is_some()
                || required != check.is_some()
                || reference
                    .as_ref()
                    .is_some_and(|r| !id(r) || r == &self.package_id)
                || check.as_ref().is_some_and(|r| !key(r))
            {
                return Err(invalid());
            }
        }
        let text = |v: &str, max: usize, required: bool| -> Result<()> {
            if v.len() > max {
                return Err(limit());
            }
            if required && v.trim().is_empty() {
                return Err(invalid());
            }
            if unsafe_text(v, max > 4096)
                || (!v.trim().is_empty()
                    && scrub.is_some_and(|f| f(v, reports::Exposure::Text).is_empty()))
            {
                return Err(restricted());
            }
            Ok(())
        };
        let mut total = 0;
        let mut keys = BTreeSet::new();
        let mut files = BTreeSet::new();
        let mut budget = Default::default();
        for k in &self.removed {
            if !key(k) || !keys.insert(k) {
                return Err(invalid());
            }
        }
        for row in &self.rows {
            if !key(&row.key) || !keys.insert(&row.key) {
                return Err(invalid());
            }
            text(&row.title, 512, true)?;
            match &row.body {
                Body::Task {
                    task_kind,
                    priority,
                    start_date,
                    due_date,
                    role,
                    progress,
                    project_key,
                    subtasks,
                    attachments,
                    ..
                } => {
                    if !matches!(task_kind.as_str(), "todo" | "task")
                        || !matches!(priority.as_str(), "low" | "medium" | "high" | "urgent")
                        || *progress > 100
                        || project_key.as_ref().is_some_and(|k| !key(k))
                    {
                        return Err(invalid());
                    }
                    todo_details::check_dates(start_date.as_deref(), due_date.as_deref())?;
                    if let Some(r) = role {
                        if r.trim() != r {
                            return Err(invalid());
                        }
                        text(r, 128, true)?
                    }
                    if subtasks.len() > 200 || attachments.len() > 32 {
                        return Err(limit());
                    }
                    for sub in subtasks {
                        text(&sub.title, 512, true)?
                    }
                    for f in attachments {
                        let info = &f.info;
                        total += info.size.min(FILE_LIMIT + 1);
                        if info.size == 0
                            || info.size > FILE_LIMIT
                            || total > TOTAL_LIMIT
                            || files.len() >= 100
                        {
                            return Err(limit());
                        }
                        if !key(&info.id) || !files.insert(&info.id) {
                            return Err(invalid());
                        }
                        text(&info.name, 255, true)?;
                        let bytes = BASE64_STANDARD.decode(&f.data).map_err(|_| invalid())?;
                        if bytes.len() != info.size || sha256_hex(&bytes) != info.sha256 {
                            return Err(fault("HANDOFF_CHECKSUM"));
                        }
                        files::check_file(&info.name, &bytes, &mut budget, scrub)?;
                    }
                }
                Body::Project {
                    code,
                    project_type,
                    start_date,
                    due_date,
                } => {
                    text(code, 256, false)?;
                    text(project_type, 256, false)?;
                    todo_details::check_dates(start_date.as_deref(), due_date.as_deref())?;
                }
                Body::Knowledge { content } => text(content, 256 * 1024, false)?,
                Body::Library {
                    code,
                    date,
                    source_org,
                } => {
                    if standard_code(code) {
                        if weave_app::diagnostics::restricted_export_text(code)
                            || scrub.is_some_and(|f| {
                                f(code, reports::Exposure::StandardCode).is_empty()
                            })
                        {
                            return Err(restricted());
                        }
                    } else {
                        text(code, 256, false)?;
                    }
                    text(source_org, 512, false)?;
                    text(date, 10, false)?;
                    if !date.is_empty() {
                        standards::validate(&[row.library()?])?;
                    }
                }
            }
        }
        Ok(())
    }
    pub fn preview(&self) -> Preview {
        let mut warnings = vec!["NOT_AUTHENTICATED"];
        if !self.removed.is_empty() {
            warnings.push("LOCAL_ITEMS_RETAINED")
        }
        if self
            .rows
            .iter()
            .any(|r| matches!(&r.body,Body::Task{attachments,..} if !attachments.is_empty()))
        {
            warnings.push("CHECK_ATTACHMENTS")
        }
        Preview {
            preview_id: uuid(),
            package_id: self.package_id.clone(),
            kind: self.kind,
            base_package_id: self.base_package_id.clone(),
            receipt_for: self.receipt_for.clone(),
            items: vec![],
            warnings,
            can_apply: true,
            already_imported: false,
            recover_export: false,
            suggested_name: format!(
                "{}-{}.fwhandoff",
                if self.kind == Mode::Receipt {
                    "交接回执"
                } else {
                    "任务交接"
                },
                &self.package_id[..8]
            ),
        }
    }
}
