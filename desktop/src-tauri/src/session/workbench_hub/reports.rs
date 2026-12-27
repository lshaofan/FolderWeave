//! 报告写入只接收已审阅的行或已生成的工作簿字节。业务选择、授权与重复确认由各报告核对。
use super::*;
use weave_app::browser::{ContactOutput, OutputFailure};

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Format {
    Markdown,
    Pdf,
    Docx,
}

fn fault(code: &'static str) -> Error {
    Error::Query { code }
}

impl Format {
    pub(super) fn extension(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Docx => "docx",
            Self::Pdf => "pdf",
        }
    }
    pub(super) fn render(self, lines: &[String]) -> Result<Vec<u8>> {
        if lines.is_empty() || lines.iter().map(|s| s.len() + 1).sum::<usize>() > 1024 * 1024 {
            return Err(fault("REPORT_TOO_LARGE"));
        }
        match self {
            Self::Markdown => {
                let mut text = String::new();
                for (i, line) in lines.iter().enumerate() {
                    if i == 0 {
                        text.push_str("# ")
                    }
                    for ch in line.chars() {
                        if "\\`*_{}[]<>()#+!|&~".contains(ch) {
                            text.push('\\')
                        }
                        text.push(ch);
                    }
                    text.push_str("\n\n");
                }
                Ok(text.into_bytes())
            }
            Self::Docx => {
                weave_preview::blank::report_docx(lines).map_err(|_| fault("REPORT_UNAVAILABLE"))
            }
            Self::Pdf => pdf(lines),
        }
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn pdf(lines: &[String]) -> Result<Vec<u8>> {
    unsafe extern "C" {
        fn FWReportPDF(input: *const u8, length: usize, out: *mut u8, capacity: usize) -> usize;
    }
    let s = lines.join("\n\n");
    if s.len() > 1024 * 1024 {
        return Err(fault("REPORT_TOO_LARGE"));
    }
    let mut out = vec![0; 16 * 1024 * 1024];
    // SAFETY: 两个缓冲区在同步调用中独占或只读。系统框架按容量复制，不保留任何指针。
    let len = unsafe { FWReportPDF(s.as_ptr(), s.len(), out.as_mut_ptr(), out.len()) };
    if len == 0 || len > out.len() {
        return Err(fault("REPORT_UNAVAILABLE"));
    }
    out.truncate(len);
    Ok(out)
}
#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
fn pdf(_: &[String]) -> Result<Vec<u8>> {
    Err(fault("REPORT_UNAVAILABLE"))
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub saved: bool,
    pub file_name: String,
}

pub(in crate::session) fn publish(
    root: &Path,
    dest: &Path,
    ext: &str,
    bytes: &[u8],
    verify: impl FnOnce() -> Result<()>,
) -> Result<Saved> {
    let name = dest
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| fault("INVALID_INPUT"))?;
    originals::check_name(name)?;
    if !dest
        .extension()
        .is_some_and(|v| v.eq_ignore_ascii_case(ext))
        || name.starts_with('.')
        || name.chars().any(char::is_control)
    {
        return Err(fault("INVALID_INPUT"));
    }
    let mut validation = Ok(());
    let outcome = ContactOutput::select(dest, root).and_then(|output| {
        output.save_report(bytes, || {
            validation = verify();
            validation.is_ok()
        })
    });
    match outcome {
        Ok(()) => Ok(Saved {
            saved: true,
            file_name: name.into(),
        }),
        Err(OutputFailure::Incomplete) => Err(fault("REPORT_EXPORT_INCOMPLETE")),
        Err(OutputFailure::Occupied) => Err(fault("TARGET_EXISTS")),
        Err(OutputFailure::Folder(e)) => {
            validation?;
            Err(e.into())
        }
    }
}

// 只与本空间已知号码比较，保留非分隔字符，避免跨词拼接日期、编号等独立数字。
fn phone_key(text: &str) -> String {
    text.chars()
        .filter_map(|ch| match ch {
            '０'..='９' => char::from_u32(ch as u32 - '０' as u32 + '0' as u32),
            '（' | '）' | '(' | ')' | '-' | '－' | '‐' | '‑' | '–' | '—' | '.' | '·' | '+'
            | '＋' => None,
            c if c.is_whitespace() => None,
            _ => Some(ch),
        })
        .collect()
}

fn folded(text: &str) -> String {
    text.split_whitespace().collect::<String>().to_lowercase()
}

// 对外报告共用字段隐藏与敏感值策略。事件日期由宿主从证据生成，不作为自填文字筛选。
pub(super) fn privacy(st: &HubState, p: &HubProject) -> (bool, impl Fn(&str) -> String) {
    scope_privacy(st, &[p], Vec::new(), "已隐去")
}

// 以真实项目关系确定隐值，未关联的同名人员单位不进入此集合。
pub(super) fn hidden_member_values<'a>(
    st: &'a HubState,
    selected: &BTreeSet<&str>,
) -> Result<Vec<&'a str>> {
    let mut private = Vec::new();
    if st
        .prefs
        .field_labels
        .get("members")
        .is_some_and(|f| f.visibility == "hidden")
    {
        let mut linked: BTreeSet<_> = st
            .projects
            .iter()
            .filter(|p| selected.contains(p.id.as_str()))
            .filter_map(|p| p.details.owner())
            .collect();
        for assignment in &st.contact_assignments {
            if selected.contains(assignment.project_id.as_str()) {
                private.push(assignment.role.as_str());
                linked.insert(assignment.contact_id.as_str());
            }
        }
        for id in linked {
            let c = st.contact(id)?;
            private.extend(c.org.as_deref());
            private.extend(c.title.as_deref());
        }
    }
    Ok(private)
}

pub(super) fn scope_privacy<'a>(
    st: &'a HubState,
    projects: &[&'a HubProject],
    secrets: Vec<&'a str>,
    redacted: &'static str,
) -> (bool, impl Fn(&str) -> String) {
    let (hidden, check) = scope_checker(st, projects, secrets, redacted);
    (hidden, move |text| check(text, Exposure::Text))
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Exposure {
    Text,
    StandardCode,
    // 二进制容器中的 XML 与 PDF 语法含斜杠等标点，原始字节只筛本空间已知值。
    Container,
}

pub(super) fn scope_checker<'a>(
    st: &'a HubState,
    projects: &[&'a HubProject],
    mut secrets: Vec<&'a str>,
    redacted: &'static str,
) -> (bool, impl Fn(&str, Exposure) -> String) {
    let mut phones = BTreeSet::new();
    for c in st.contact_book.list_for_workspace(&st.space_id) {
        if let Some(value) = c.phone.as_deref() {
            let digits = phone_key(value);
            if digits.len() >= 7 && digits.bytes().all(|b| b.is_ascii_digit()) {
                phones.insert(digits);
            }
        }
        secrets.extend(
            [
                Some(c.name.as_str()),
                c.phone.as_deref(),
                c.wechat.as_deref(),
                c.email.as_deref(),
            ]
            .into_iter()
            .flatten()
            .chain(c.custom_fields.values().map(String::as_str)),
        );
    }
    let hidden = |key: &str| {
        st.prefs
            .field_labels
            .get(key)
            .is_some_and(|f| f.visibility == "hidden")
    };
    let mut progress_values = Vec::new();
    for &p in projects {
        // 外发投影已合并同号主题与卡片的隐藏标记。自填理由、文件名等也不能
        // 重新带出这些标签、正文和原本不属于公开报告的节点备注。
        let meta = &p.canvas_meta;
        secrets.extend(meta.node_styles.values().map(|style| style.note.as_str()));
        let restricted = |k: &str| {
            meta.node_styles.get(k).is_some_and(|v| {
                v.hidden
                    || v.share_restricted()
                    || v.version_status
                        .as_deref()
                        .is_some_and(|s| !matches!(s, "" | "final"))
            })
        };
        for topic in &meta.topics {
            if restricted(&format!("topic:{}", topic.id)) {
                secrets.push(&topic.name);
            }
        }
        for card in &meta.free_cards {
            if restricted(&format!("card:{}", card.id))
                || card.topic_key.as_deref().is_some_and(restricted)
            {
                secrets.extend([card.title.as_str(), card.content.as_str()]);
            }
        }
        secrets.extend([
            p.department.as_str(),
            p.notes.as_str(),
            p.details.location.as_str(),
        ]);
        secrets.extend(p.members.iter().map(|m| m.name.as_str()));
        if hidden("progress") {
            progress_values.push(format!("{}%", p.progress));
        }
        for (key, text) in [
            ("code", p.code.as_str()),
            ("name", &p.name),
            ("projectType", &p.project_type),
            ("startDate", p.start_date.as_deref().unwrap_or_default()),
            ("dueDate", p.due_date.as_deref().unwrap_or_default()),
        ] {
            if hidden(key) {
                secrets.push(text)
            }
        }
    }
    let normalize = |value: &str| value.split_whitespace().collect::<Vec<_>>().join(" ");
    let secrets: BTreeSet<String> = secrets
        .into_iter()
        .chain(progress_values.iter().map(String::as_str))
        .map(folded)
        .filter(|v| !v.is_empty())
        .collect();
    let public = move |value: &str, mode: Exposure| -> String {
        let text = normalize(value);
        let flat = folded(&text);
        let digits = phone_key(&text);
        if mode != Exposure::Container
            && ((mode == Exposure::Text && text.contains('/'))
                || text.contains(['¥', '￥', '$', '£', '€', '₩'])
                || [
                    "电话",
                    "联系人",
                    "绝密",
                    "password",
                    "secret",
                    "private",
                    "internal",
                    "报价",
                    "金额",
                    "单价",
                    "总价",
                    "人民币",
                    "成本",
                    "预算",
                    "收款",
                    "付款",
                ]
                .iter()
                .any(|key| flat.contains(key))
                || text.chars().any(|ch| ch.is_numeric())
                    && (text.contains('元')
                        || text.contains("万元")
                        || text.contains("RMB")
                        || text.contains("CNY")
                        || text.contains("USD"))
                || text.contains('\\')
                || text.contains("禁止导出")
                || text.contains("私人")
                || text.contains("微信")
                || weave_app::diagnostics::restricted_export_text(&text)
                || weave_app::diagnostics::restricted_export_text(&flat))
            || phones.iter().any(|number| digits.contains(number))
            || secrets.iter().any(|s| flat.contains(s))
        {
            return redacted.into();
        }
        text
    };
    (hidden("name"), public)
}

pub mod ledger;
