//! I04 诊断报告生成与本地脱敏导出（Q113）。
//!
//! 严格遵循冻结红线：
//! - 覆盖五大健康分区：`environment`、`preview_engines`、`database`、`tasks`、`index_health`；
//! - `auto_upload == false`（零自动上报，纯本地生成与导出）；
//! - `preview_before_export == true`（导出前必须完成预览确认）；
//! - 默认脱敏 5 类敏感信息：绝对路径、文件名、正文摘录、个人联系方式、凭据/密钥；
//! - 导出强制 `create_new(true)` 排他无覆盖写入，并附带 `RedactionAudit` 证明输出零残留。

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fmt,
    fs::OpenOptions,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::OnceLock,
};

pub const DIAGNOSTICS_CONTRACT: &str = "folderweave.platform-release.v1";

pub const REDACTED_PATH: &str = "[REDACTED_PATH]";
pub const REDACTED_FILE: &str = "[REDACTED_FILE]";
pub const REDACTED_CREDENTIAL: &str = "[REDACTED_CREDENTIAL]";
pub const REDACTED_PII: &str = "[REDACTED_PII]";
pub const REDACTED_BODY: &str = "[REDACTED_BODY]";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticSection {
    Environment,
    PreviewEngines,
    Database,
    Tasks,
    IndexHealth,
}

impl DiagnosticSection {
    pub const ALL: [Self; 5] = [
        Self::Environment,
        Self::PreviewEngines,
        Self::Database,
        Self::Tasks,
        Self::IndexHealth,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RedactedCategory {
    FileNames,
    AbsolutePaths,
    FileBody,
    PersonalInfo,
    Credentials,
}

impl RedactedCategory {
    pub const ALL: [Self; 5] = [
        Self::FileNames,
        Self::AbsolutePaths,
        Self::FileBody,
        Self::PersonalInfo,
        Self::Credentials,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthStatus {
    Healthy,
    Degraded,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DiagnosticError {
    AutoUploadForbidden,
    PreviewNotConfirmed,
    AlreadyExists,
    RedactionLeakDetected,
    SerializationError,
    IoError,
}

impl fmt::Display for DiagnosticError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::AutoUploadForbidden => "诊断报告严禁自动联网上报",
            Self::PreviewNotConfirmed => "导出诊断报告前必须先完成本地脱敏预览确认",
            Self::AlreadyExists => "目标导出路径已存在文件，拒绝覆盖",
            Self::RedactionLeakDetected => "导出前审计发现未脱敏敏感片段，已阻断写入",
            Self::SerializationError => "诊断报告序列化失败",
            Self::IoError => "诊断报告本地写入失败",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for DiagnosticError {}

impl From<io::Error> for DiagnosticError {
    fn from(err: io::Error) -> Self {
        match err.kind() {
            io::ErrorKind::AlreadyExists => Self::AlreadyExists,
            _ => Self::IoError,
        }
    }
}

struct RedactionPatterns {
    body_block: Regex,
    body_kv: Regex,
    bearer: Regex,
    credential_kv: Regex,
    api_token_prefix: Regex,
    recovery_key: Regex,
    email: Regex,
    phone: Regex,
    quoted_win_path: Regex,
    quoted_unix_path: Regex,
    win_backslash_path: Regex,
    win_slash_path: Regex,
    unc_path: Regex,
    unix_abs_path: Regex,
    file_name: Regex,
}

fn patterns() -> &'static RedactionPatterns {
    static PATTERNS: OnceLock<RedactionPatterns> = OnceLock::new();
    PATTERNS.get_or_init(|| RedactionPatterns {
        body_block: Regex::new(r"(?s)<<<BODY.*?BODY>>>").expect("valid body block regex"),
        body_kv: Regex::new(
            r#"(?i)\b(body_excerpt|file_content|file_body|body|snippet|content|excerpt)\s*([:=])\s*(?:"[^"]*"|'[^']*'|[^\r\n]+)"#,
        )
        .expect("valid body kv regex"),
        bearer: Regex::new(r"(?i)\bBearer\s+[A-Za-z0-9._\-+/=]{6,}").expect("valid bearer regex"),
        credential_kv: Regex::new(
            r#"(?i)\b(password|passwd|pwd|token|api[_-]?key|secret|access[_-]?key|private[_-]?key|recovery[_-]?key|authorization|key)\s*([:=])\s*(?:"[^"]*"|'[^']*'|[^\s,;]+)"#,
        )
        .expect("valid credential kv regex"),
        api_token_prefix: Regex::new(r"\b(?:sk-|ghp_|fwk_|pat_|xox[baprs]-)[A-Za-z0-9_-]{6,}\b")
            .expect("valid api token regex"),
        recovery_key: Regex::new(r"\b[A-Z0-9]{4}(?:-[A-Z0-9]{4}){3,}\b")
            .expect("valid recovery key regex"),
        email: Regex::new(r"\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b")
            .expect("valid email regex"),
        phone: Regex::new(
            r"(?:\+\d{1,3}[\s-]?)?(?:\b1[3-9]\d(?:[\s-]?\d{4}){2}\b|\(?\d{3}\)?[\s.-]\d{3}[\s.-]\d{4}\b)",
        )
        .expect("valid phone regex"),
        quoted_win_path: Regex::new(r#""[A-Za-z]:\\[^"\r\n]+""#)
            .expect("valid quoted windows path regex"),
        quoted_unix_path: Regex::new(
            r#""/(?:Users|home|Volumes|var|tmp|opt|etc|mnt|private|Library|Applications|System|srv|root)/[^"\r\n]+""#,
        )
        .expect("valid quoted unix path regex"),
        win_backslash_path: Regex::new(r#"\b[A-Za-z]:\\[^\s"'`,;)\]}]+"#)
            .expect("valid windows path regex"),
        win_slash_path: Regex::new(r#"\b[A-Za-z]:/[^\s"'`,;)\]}]+"#)
            .expect("valid windows slash path regex"),
        unc_path: Regex::new(r#"\\\\[A-Za-z0-9._-]+\\[^\s"'`,;)\]}]+"#)
            .expect("valid unc path regex"),
        unix_abs_path: Regex::new(
            r#"/(?:Users|home|Volumes|var|tmp|opt|etc|mnt|private|Library|Applications|System|srv|root)(?:/[^\s"'`,;)\]}]+)+"#,
        )
        .expect("valid unix abs path regex"),
        file_name: Regex::new(
            r"(?i)[\p{L}\p{N}_\-().]+\.(?:dwg|dxf|pdf|docx?|xlsx?|pptx?|ofd|png|jpe?g|tiff?|webp|bmp|svg|heic|mp4|mov|mkv|avi|wav|mp3|txt|md|markdown|csv|tsv|json|yaml|yml|toml|xml|html?|zip|tar|gz|7z|rar|fwproject|fwbackup|fwspace|fwcanvas|fwtemplate|fwtheme|fwplugin|sqlite|sqlite3|db|wal|shm|key|pem|p12|pfx|env|log|ini|cfg|conf|bak|psd|ai|sketch|fig|step|stp|iges|igs|stl|obj|glb|gltf)\b",
        )
        .expect("valid file name regex"),
    })
}

fn replace_and_count(regex: &Regex, input: &str, replacement: &str, counter: &mut usize) -> String {
    let matches = regex.find_iter(input).count();
    if matches == 0 {
        return input.to_owned();
    }
    *counter += matches;
    regex.replace_all(input, replacement).into_owned()
}

/// 对任意日志或错误文本执行确定性脱敏，并统计各类别脱敏次数。
pub fn redact_sensitive_text_with_counts(
    input: &str,
) -> (String, BTreeMap<RedactedCategory, usize>) {
    let p = patterns();
    let mut counts: BTreeMap<RedactedCategory, usize> = RedactedCategory::ALL
        .iter()
        .map(|cat| (*cat, 0usize))
        .collect();

    let mut out = input.to_owned();

    // 1. 正文摘录（优先处理，避免正文内部混入其他片段泄露）
    let body_count = counts.get_mut(&RedactedCategory::FileBody).unwrap();
    out = replace_and_count(&p.body_block, &out, REDACTED_BODY, body_count);
    out = replace_and_count(
        &p.body_kv,
        &out,
        &format!("$1$2{REDACTED_BODY}"),
        body_count,
    );

    // 2. 凭据 / 令牌 / 恢复密钥
    let cred_count = counts.get_mut(&RedactedCategory::Credentials).unwrap();
    out = replace_and_count(
        &p.bearer,
        &out,
        &format!("Bearer {REDACTED_CREDENTIAL}"),
        cred_count,
    );
    out = replace_and_count(
        &p.credential_kv,
        &out,
        &format!("$1$2{REDACTED_CREDENTIAL}"),
        cred_count,
    );
    out = replace_and_count(&p.api_token_prefix, &out, REDACTED_CREDENTIAL, cred_count);
    out = replace_and_count(&p.recovery_key, &out, REDACTED_CREDENTIAL, cred_count);

    // 3. 个人联系方式（邮箱、手机号/电话）
    let pii_count = counts.get_mut(&RedactedCategory::PersonalInfo).unwrap();
    out = replace_and_count(&p.email, &out, REDACTED_PII, pii_count);
    out = replace_and_count(&p.phone, &out, REDACTED_PII, pii_count);

    // 4. Unix / Windows / UNC 绝对路径（先处理带引号的含空格路径，再处理普通路径）
    let path_count = counts.get_mut(&RedactedCategory::AbsolutePaths).unwrap();
    out = replace_and_count(
        &p.quoted_win_path,
        &out,
        &format!("\"{REDACTED_PATH}\""),
        path_count,
    );
    out = replace_and_count(
        &p.quoted_unix_path,
        &out,
        &format!("\"{REDACTED_PATH}\""),
        path_count,
    );
    out = replace_and_count(&p.win_backslash_path, &out, REDACTED_PATH, path_count);
    out = replace_and_count(&p.win_slash_path, &out, REDACTED_PATH, path_count);
    out = replace_and_count(&p.unc_path, &out, REDACTED_PATH, path_count);
    out = replace_and_count(&p.unix_abs_path, &out, REDACTED_PATH, path_count);

    // 5. 错误信息中的独立文件名
    let file_count = counts.get_mut(&RedactedCategory::FileNames).unwrap();
    out = replace_and_count(&p.file_name, &out, REDACTED_FILE, file_count);

    (out, counts)
}

/// 对输入文本执行确定性脱敏：
/// - 绝对路径 -> `[REDACTED_PATH]`
/// - 文件名 -> `[REDACTED_FILE]`
/// - 凭据/密钥 -> `[REDACTED_CREDENTIAL]`
/// - 邮箱与电话 -> `[REDACTED_PII]`
/// - 显式正文字段 -> `[REDACTED_BODY]`
pub fn redact_sensitive_text(input: &str) -> String {
    redact_sensitive_text_with_counts(input).0
}

/// 交付件不能沿用日志的整段替换。复用联系方式、绝对路径和凭据规则，
/// 只返回阻断判定，不把命中的原文带入诊断、IPC 或交付历史。
pub fn restricted_export_text(text: &str) -> bool {
    restricted_template_text(text, &[])
}

/// 模板仅能放行完全落在同一个已明确确认字段内的命中。
/// confirmed 是渲染器按顺序产生的区间，无客户端或模板提供的位置。
pub fn restricted_template_text(text: &str, confirmed: &[std::ops::Range<usize>]) -> bool {
    static MARKERS: OnceLock<Regex> = OnceLock::new();
    let p = patterns();
    let markers=MARKERS.get_or_init(||Regex::new(
            r"(?i)私密|内部|机密|保密|敏感|成本|工资|身份证|银行卡|通讯录|密码|禁止外传|confidential|\b(private|internal|secret)\b|gps(latitude|longitude)|(?:dc:creator|cp:lastmodifiedby)>\s*[^<\s]|[a-z0-9._%+-]+@[a-z0-9.-]+\.[a-z]{2,}|1[3-9]\d[ -]?\d{4}[ -]?\d{4}|file:/+|[a-z]:\\[^\s]+"
        ).expect("固定交付隐私标记"));
    let rules = [
        &p.bearer,
        &p.credential_kv,
        &p.api_token_prefix,
        &p.recovery_key,
        &p.email,
        &p.phone,
        &p.win_backslash_path,
        &p.win_slash_path,
        &p.unc_path,
        &p.unix_abs_path,
        markers,
    ];
    if confirmed.is_empty() {
        return rules.iter().any(|rule| rule.is_match(text));
    }
    rules.iter().any(|rule| {
        rule.find_iter(text).any(|hit| {
            let index = confirmed.partition_point(|span| span.end <= hit.start());
            !confirmed
                .get(index)
                .is_some_and(|span| span.start <= hit.start() && span.end >= hit.end())
        })
    })
}

fn has_residual_sensitive_pattern(text: &str) -> bool {
    let p = patterns();
    p.body_block.is_match(text)
        || p.bearer.is_match(text)
        || p.api_token_prefix.is_match(text)
        || p.recovery_key.is_match(text)
        || p.email.is_match(text)
        || p.phone.is_match(text)
        || p.win_backslash_path.is_match(text)
        || p.win_slash_path.is_match(text)
        || p.unc_path.is_match(text)
        || p.unix_abs_path.is_match(text)
        || p.file_name.is_match(text)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawDiagnosticError {
    pub section: DiagnosticSection,
    pub code: String,
    pub message: String,
    #[serde(default)]
    pub source_path: Option<String>,
    #[serde(default)]
    pub body_excerpt: Option<String>,
    #[serde(default)]
    pub file_content: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedactedDiagnosticError {
    pub section: DiagnosticSection,
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    /// 显式正文与文件内容字段永不输出原文，存在时统一落为 `[REDACTED_BODY]`。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body_excerpt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_content: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticSectionSnapshot {
    pub section: DiagnosticSection,
    pub status: HealthStatus,
    pub summary: String,
    pub metrics: BTreeMap<String, String>,
}

/// 脱敏诊断报告（导出前须经本地预览确认）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticReport {
    pub contract: String,
    pub auto_upload: bool,
    pub preview_before_export: bool,
    pub preview_confirmed: bool,
    pub redacted_by_default: Vec<RedactedCategory>,
    pub sections: BTreeMap<DiagnosticSection, DiagnosticSectionSnapshot>,
    pub errors: Vec<RedactedDiagnosticError>,
    pub redaction_counts: BTreeMap<RedactedCategory, usize>,
}

impl DiagnosticReport {
    /// 生成本地脱敏预览 JSON 并标记用户已预览确认。
    pub fn preview_and_confirm(&mut self) -> Result<String, DiagnosticError> {
        let rendered = self.render_redacted_json()?;
        self.preview_confirmed = true;
        Ok(rendered)
    }

    pub fn render_redacted_json(&self) -> Result<String, DiagnosticError> {
        serde_json::to_string_pretty(self).map_err(|_| DiagnosticError::SerializationError)
    }
}

/// 诊断报告构建器（强制关闭自动上报、默认覆盖全部 5 个分区并执行全字段脱敏）。
#[derive(Clone, Debug)]
pub struct DiagnosticReportBuilder {
    pub auto_upload: bool,
    pub preview_before_export: bool,
    sections: BTreeMap<DiagnosticSection, DiagnosticSectionSnapshot>,
    raw_errors: Vec<RawDiagnosticError>,
}

impl Default for DiagnosticReportBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl DiagnosticReportBuilder {
    pub fn new() -> Self {
        Self {
            auto_upload: false,
            preview_before_export: true,
            sections: BTreeMap::new(),
            raw_errors: Vec::new(),
        }
    }

    pub fn with_section(
        mut self,
        section: DiagnosticSection,
        status: HealthStatus,
        summary: impl Into<String>,
        metrics: BTreeMap<String, String>,
    ) -> Self {
        self.sections.insert(
            section,
            DiagnosticSectionSnapshot {
                section,
                status,
                summary: summary.into(),
                metrics,
            },
        );
        self
    }

    pub fn add_error(mut self, error: RawDiagnosticError) -> Self {
        self.raw_errors.push(error);
        self
    }

    pub fn build(self) -> DiagnosticReport {
        let mut total_counts: BTreeMap<RedactedCategory, usize> = RedactedCategory::ALL
            .iter()
            .map(|cat| (*cat, 0usize))
            .collect();

        fn merge_counts(
            target: &mut BTreeMap<RedactedCategory, usize>,
            delta: BTreeMap<RedactedCategory, usize>,
        ) {
            for (cat, count) in delta {
                *target.entry(cat).or_insert(0) += count;
            }
        }

        let mut clean_sections = BTreeMap::new();
        for section in DiagnosticSection::ALL {
            let raw_snapshot =
                self.sections
                    .get(&section)
                    .cloned()
                    .unwrap_or_else(|| DiagnosticSectionSnapshot {
                        section,
                        status: HealthStatus::Healthy,
                        summary: "ok".to_owned(),
                        metrics: BTreeMap::new(),
                    });

            let (clean_summary, delta_summary) =
                redact_sensitive_text_with_counts(&raw_snapshot.summary);
            merge_counts(&mut total_counts, delta_summary);

            let mut clean_metrics = BTreeMap::new();
            for (k, v) in raw_snapshot.metrics {
                let lower_k = k.to_ascii_lowercase();
                if lower_k.contains("body_excerpt")
                    || lower_k.contains("file_content")
                    || lower_k.contains("body")
                    || lower_k.contains("excerpt")
                    || lower_k.contains("snippet")
                {
                    *total_counts.entry(RedactedCategory::FileBody).or_insert(0) += 1;
                    clean_metrics.insert(k, REDACTED_BODY.to_owned());
                } else if lower_k.contains("password")
                    || lower_k.contains("passwd")
                    || lower_k.contains("pwd")
                    || lower_k.contains("token")
                    || lower_k.contains("secret")
                    || lower_k.contains("api_key")
                    || lower_k.ends_with("_key")
                    || lower_k == "key"
                    || lower_k.contains("credential")
                    || lower_k.contains("authorization")
                {
                    *total_counts
                        .entry(RedactedCategory::Credentials)
                        .or_insert(0) += 1;
                    clean_metrics.insert(k, REDACTED_CREDENTIAL.to_owned());
                } else if lower_k.contains("filename") || lower_k.contains("file_name") {
                    *total_counts.entry(RedactedCategory::FileNames).or_insert(0) += 1;
                    clean_metrics.insert(k, REDACTED_FILE.to_owned());
                } else if lower_k.contains("path")
                    || lower_k.contains("folder")
                    || lower_k.ends_with("_dir")
                    || lower_k == "dir"
                {
                    *total_counts
                        .entry(RedactedCategory::AbsolutePaths)
                        .or_insert(0) += 1;
                    clean_metrics.insert(k, REDACTED_PATH.to_owned());
                } else if lower_k.contains("email")
                    || lower_k.contains("mail")
                    || lower_k.contains("phone")
                    || lower_k.contains("mobile")
                {
                    *total_counts
                        .entry(RedactedCategory::PersonalInfo)
                        .or_insert(0) += 1;
                    clean_metrics.insert(k, REDACTED_PII.to_owned());
                } else {
                    let (clean_v, delta_v) = redact_sensitive_text_with_counts(&v);
                    merge_counts(&mut total_counts, delta_v);
                    clean_metrics.insert(k, clean_v);
                }
            }

            clean_sections.insert(
                section,
                DiagnosticSectionSnapshot {
                    section,
                    status: raw_snapshot.status,
                    summary: clean_summary,
                    metrics: clean_metrics,
                },
            );
        }

        let mut clean_errors = Vec::with_capacity(self.raw_errors.len());
        for err in self.raw_errors {
            let (clean_msg, delta_msg) = redact_sensitive_text_with_counts(&err.message);
            merge_counts(&mut total_counts, delta_msg);

            let clean_source_path = err.source_path.map(|_| {
                *total_counts
                    .entry(RedactedCategory::AbsolutePaths)
                    .or_insert(0) += 1;
                REDACTED_PATH.to_owned()
            });

            let clean_body_excerpt = err.body_excerpt.map(|_| {
                *total_counts.entry(RedactedCategory::FileBody).or_insert(0) += 1;
                REDACTED_BODY.to_owned()
            });

            let clean_file_content = err.file_content.map(|_| {
                *total_counts.entry(RedactedCategory::FileBody).or_insert(0) += 1;
                REDACTED_BODY.to_owned()
            });

            clean_errors.push(RedactedDiagnosticError {
                section: err.section,
                code: err.code,
                message: clean_msg,
                source_path: clean_source_path,
                body_excerpt: clean_body_excerpt,
                file_content: clean_file_content,
            });
        }

        DiagnosticReport {
            contract: DIAGNOSTICS_CONTRACT.to_owned(),
            auto_upload: false,
            preview_before_export: true,
            preview_confirmed: false,
            redacted_by_default: RedactedCategory::ALL.to_vec(),
            sections: clean_sections,
            errors: clean_errors,
            redaction_counts: total_counts,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedactionAudit {
    pub exported_path: PathBuf,
    pub bytes_written: usize,
    pub auto_upload: bool,
    pub preview_confirmed: bool,
    pub redaction_counts: BTreeMap<RedactedCategory, usize>,
    pub residual_sensitive_hits: usize,
    pub verified_clean: bool,
}

/// 排他无覆盖导出本地脱敏诊断报告。
///
/// 强制检查：
/// 1. `report.auto_upload == false`；
/// 2. `report.preview_confirmed == true`；
/// 3. 导出前复扫渲染正文，确保零敏感模式残留；
/// 4. 使用 `OpenOptions::create_new(true)` 排他写入，绝不覆盖目标位置已有文件。
pub fn export_diagnostic_report_exclusive(
    report: &DiagnosticReport,
    dest_path: &Path,
) -> Result<RedactionAudit, DiagnosticError> {
    if report.auto_upload {
        return Err(DiagnosticError::AutoUploadForbidden);
    }
    if !report.preview_confirmed {
        return Err(DiagnosticError::PreviewNotConfirmed);
    }

    let rendered = report.render_redacted_json()?;
    if has_residual_sensitive_pattern(&rendered) {
        return Err(DiagnosticError::RedactionLeakDetected);
    }

    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest_path)?;
    file.write_all(rendered.as_bytes())?;
    file.sync_all()?;

    Ok(RedactionAudit {
        exported_path: dest_path.to_path_buf(),
        bytes_written: rendered.len(),
        auto_upload: false,
        preview_confirmed: true,
        redaction_counts: report.redaction_counts.clone(),
        residual_sensitive_hits: 0,
        verified_clean: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn template_approval_is_scoped_to_the_exact_inserted_value() {
        let address = "alice@example.invalid";
        let text = format!("{address} / {address}");
        let first = 0..address.len();
        let last = text.len() - address.len()..text.len();
        assert!(!restricted_template_text(
            &text,
            &[first.clone(), last.clone()]
        ));
        assert!(restricted_template_text(
            &text,
            std::slice::from_ref(&first)
        ));
        assert!(restricted_template_text(&text, std::slice::from_ref(&last)));
        assert!(restricted_template_text("13800138000", &[0..3, 3..11]));
        assert!(restricted_export_text(address));
    }

    #[test]
    fn diagnostics_matches_release_contract_fixture() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../tests/platform-release-v1.json")).unwrap();
        let builder = DiagnosticReportBuilder::new();
        assert_eq!(
            builder.auto_upload,
            fixture["diagnostics"]["autoUpload"].as_bool().unwrap()
        );
        assert_eq!(
            builder.preview_before_export,
            fixture["diagnostics"]["previewBeforeExport"]
                .as_bool()
                .unwrap()
        );
        assert_eq!(
            serde_json::to_value(DiagnosticSection::ALL).unwrap(),
            fixture["diagnostics"]["sections"]
        );
        assert_eq!(
            serde_json::to_value(RedactedCategory::ALL).unwrap(),
            fixture["diagnostics"]["redactedByDefault"]
        );
    }

    #[test]
    fn i04_redacts_paths_files_credentials_pii_and_body_deterministically() {
        let raw = concat!(
            "unix=/Users/linwei/Projects/Riverside/总平面图_v3.dwg ",
            "home=/home/alice/secret/budget.xlsx ",
            "vol=/Volumes/StudioNAS/Archive/contract.pdf ",
            "win=C:\\Users\\linwei\\Documents\\报价清单_2026.xlsx ",
            "standalone=消防审查回复表.ofd ",
            "auth=Bearer eyJhbGciOiJIUzI1NiJ9.payload.sig ",
            "password=sample_secret_123 token=tok_998877 secret=s3cr3t key=my_private_key ",
            "api=sk-live9988776655 recovery=ABCD-EFGH-JKLM-NPQR ",
            "mail=linwei.architect@example.com phone=+86 13800138000 ",
            "body_excerpt=\"甲方内部核定单价 1280 元/平米，禁止外发\""
        );

        let scrubbed = redact_sensitive_text(raw);
        let scrubbed_again = redact_sensitive_text(raw);
        assert_eq!(scrubbed, scrubbed_again);

        assert!(scrubbed.contains(REDACTED_PATH));
        assert!(scrubbed.contains(REDACTED_FILE));
        assert!(scrubbed.contains(REDACTED_CREDENTIAL));
        assert!(scrubbed.contains(REDACTED_PII));
        assert!(scrubbed.contains(REDACTED_BODY));

        for leaked in [
            "/Users/linwei",
            "/home/alice",
            "/Volumes/StudioNAS",
            "C:\\Users\\linwei",
            "消防审查回复表.ofd",
            "eyJhbGciOiJIUzI1NiJ9",
            "sample_secret_123",
            "tok_998877",
            "s3cr3t",
            "my_private_key",
            "sk-live9988776655",
            "ABCD-EFGH-JKLM-NPQR",
            "linwei.architect@example.com",
            "13800138000",
            "甲方内部核定单价",
        ] {
            assert!(
                !scrubbed.contains(leaked),
                "sensitive token leaked into redacted output: {leaked}\nfull: {scrubbed}"
            );
        }
    }

    #[test]
    fn i04_export_requires_preview_blocks_overwrite_and_proves_zero_leaks() {
        let dir = tempdir().unwrap();
        let report_path = dir.path().join("diag-report.json");

        let mut env_metrics = BTreeMap::new();
        env_metrics.insert("networkHandles".into(), "0".into());
        env_metrics.insert("body_excerpt".into(), "绝密合同正文不得出现".into());

        let mut report = DiagnosticReportBuilder::new()
            .with_section(
                DiagnosticSection::Environment,
                HealthStatus::Healthy,
                "macOS offline runtime ready",
                env_metrics,
            )
            .add_error(RawDiagnosticError {
                section: DiagnosticSection::PreviewEngines,
                code: "CAD_PARSE_TIMEOUT".into(),
                message: "failed on /Users/linwei/Docs/主楼结构图.dwg with token=fwk_secret_991122 and mail=ops@example.com"
                    .into(),
                source_path: Some("/Users/linwei/Docs/主楼结构图.dwg".into()),
                body_excerpt: Some("结构承重参数私密正文".into()),
                file_content: Some("RAW_FILE_BYTES_NEVER_EMIT".into()),
            })
            .build();

        assert_eq!(report.sections.len(), 5);
        assert!(!report.auto_upload);
        assert!(report.preview_before_export);
        assert!(!report.preview_confirmed);

        // Failure-first: exporting before preview confirmation is rejected
        assert_eq!(
            export_diagnostic_report_exclusive(&report, &report_path),
            Err(DiagnosticError::PreviewNotConfirmed)
        );
        assert!(!report_path.exists());

        // Preview and confirm
        let preview = report.preview_and_confirm().unwrap();
        assert!(report.preview_confirmed);
        assert!(preview.contains(REDACTED_BODY));
        assert!(!preview.contains("绝密合同正文不得出现"));
        assert!(!preview.contains("结构承重参数私密正文"));
        assert!(!preview.contains("RAW_FILE_BYTES_NEVER_EMIT"));

        // Exclusive export succeeds
        let audit = export_diagnostic_report_exclusive(&report, &report_path).unwrap();
        assert!(audit.verified_clean);
        assert!(!audit.auto_upload);
        assert!(audit.preview_confirmed);
        assert_eq!(audit.residual_sensitive_hits, 0);
        assert!(audit.bytes_written > 0);

        let disk_content = fs::read_to_string(&report_path).unwrap();
        for forbidden in [
            "/Users/linwei",
            "主楼结构图.dwg",
            "fwk_secret_991122",
            "ops@example.com",
            "绝密合同正文",
            "结构承重参数私密正文",
            "RAW_FILE_BYTES_NEVER_EMIT",
        ] {
            assert!(!disk_content.contains(forbidden));
        }

        // Failure-first: zero-overwrite guard rejects writing to existing file
        assert_eq!(
            export_diagnostic_report_exclusive(&report, &report_path),
            Err(DiagnosticError::AlreadyExists)
        );
        assert_eq!(fs::read_to_string(&report_path).unwrap(), disk_content);
    }

    #[test]
    fn i09_redaction_covers_professional_format_extensions_in_errors() {
        let pro_err = concat!(
            "preview error on blueprint.dwg, plan.dxf, spec.pdf, invoice.ofd, ",
            "proposal.docx, estimate.xlsx, deck.pptx, model.step, render.png"
        );
        let scrubbed = redact_sensitive_text(pro_err);
        for name in [
            "blueprint.dwg",
            "plan.dxf",
            "spec.pdf",
            "invoice.ofd",
            "proposal.docx",
            "estimate.xlsx",
            "deck.pptx",
            "model.step",
            "render.png",
        ] {
            assert!(!scrubbed.contains(name), "failed to redact {name}");
        }
    }

    #[test]
    fn i04_i07_tampered_report_leak_blocked_and_batch_redaction_clean() {
        let dir = tempdir().unwrap();
        let leaked_path = dir.path().join("should-not-exist.json");

        // Quoted paths with spaces are scrubbed cleanly
        let quoted = r#"open "C:\Users\Lin Wei\My Docs\contract.pdf" and "/Users/Lin Wei/Private Plans/a.dwg""#;
        let scrubbed_quoted = redact_sensitive_text(quoted);
        assert!(!scrubbed_quoted.contains("Lin Wei"));
        assert!(!scrubbed_quoted.contains("contract.pdf"));
        assert!(!scrubbed_quoted.contains("a.dwg"));

        // Export guard blocks any tampered report carrying unredacted sensitive patterns
        let mut tampered = DiagnosticReportBuilder::new().build();
        tampered.preview_and_confirm().unwrap();
        tampered.errors.push(RedactedDiagnosticError {
            section: DiagnosticSection::Tasks,
            code: "TAMPERED".into(),
            message: "leaked /Users/alice/secret.pdf".into(),
            source_path: None,
            body_excerpt: None,
            file_content: None,
        });
        assert_eq!(
            export_diagnostic_report_exclusive(&tampered, &leaked_path),
            Err(DiagnosticError::RedactionLeakDetected)
        );
        assert!(!leaked_path.exists());

        // I07 batch redaction throughput & determinism check (500 synthetic error entries)
        let mut builder = DiagnosticReportBuilder::new();
        for idx in 0..500 {
            builder = builder.add_error(RawDiagnosticError {
                section: DiagnosticSection::IndexHealth,
                code: format!("ERR_{idx}"),
                message: format!(
                    "item {idx} path=/Users/bench/proj/file_{idx}.pdf auth=Bearer tok_{idx:08} key=ABCD-EFGH-JKLM-NPQR"
                ),
                source_path: Some(format!("/Users/bench/proj/file_{idx}.pdf")),
                body_excerpt: Some(format!("secret body {idx}")),
                file_content: None,
            });
        }
        let mut batch_report = builder.build();
        batch_report.preview_and_confirm().unwrap();
        let batch_out = dir.path().join("batch-diag.json");
        let audit = export_diagnostic_report_exclusive(&batch_report, &batch_out).unwrap();
        assert!(audit.verified_clean);
        assert_eq!(audit.residual_sensitive_hits, 0);
        assert_eq!(batch_report.errors.len(), 500);
    }

    #[test]
    fn i04_metric_sensitive_keys_redact_bare_secrets_and_paths() {
        let mut metrics = BTreeMap::new();
        metrics.insert("password".into(), "bare_pass_val".into());
        metrics.insert("api_key".into(), "bare_key_val".into());
        metrics.insert("token".into(), "bare_tok_val".into());
        metrics.insert("vault_dir".into(), "relative_secret_dir".into());
        metrics.insert("filename".into(), "internal_doc".into());
        metrics.insert("owner_email".into(), "bare_contact".into());

        let report = DiagnosticReportBuilder::new()
            .with_section(
                DiagnosticSection::Environment,
                HealthStatus::Healthy,
                "ok",
                metrics,
            )
            .build();
        let json = serde_json::to_string(&report).unwrap();
        for bare in [
            "bare_pass_val",
            "bare_key_val",
            "bare_tok_val",
            "relative_secret_dir",
            "internal_doc",
            "bare_contact",
        ] {
            assert!(!json.contains(bare), "metric key failed to redact {bare}");
        }
    }
}
