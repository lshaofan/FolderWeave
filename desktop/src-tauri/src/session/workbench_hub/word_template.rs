//! 工作台 DOCX 模板。原模板来自文件输入，另存目标仅允许系统对话框选择。
use super::*;
use weave_preview::word_template::{Binding, Failure, Field, Request, SIZE};
#[cfg(all(test, target_os = "macos"))]
mod tests;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    space_id: String,
    expected_revision: u64,
    project_id: String,
    template_base64: String,
    #[serde(default)]
    mappings: BTreeMap<String, String>,
    #[serde(default)]
    include_sensitive: bool,
}
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    preview_id: Uuid,
    fields: Vec<Field>,
    warnings: Vec<&'static str>,
    suggested_name: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Input {
    preview_id: Uuid,
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    saved: bool,
    file_name: String,
}

fn fault(code: &'static str) -> Error {
    Error::Query { code }
}
fn stale() -> Error {
    WorkspaceError::StaleRevision.into()
}

#[derive(Default)]
pub(in crate::session) struct Cache {
    nonce: Option<Uuid>,
    issued: Option<Issued>,
    saved: std::collections::VecDeque<Receipt>,
}
struct Issued {
    project_id: String,
    revision: u64,
    name: String,
    bytes: Vec<u8>,
}
struct Receipt {
    id: String,
    preview: Uuid,
    revision: u64,
    reply: Reply,
}

fn fields(p: &HubProject, prefs: &HubPrefs, reveal: bool) -> Result<BTreeMap<String, Binding>> {
    let progress = format!("{}%", p.progress);
    let data = [
        ("name", p.name.as_str()),
        ("code", &p.code),
        ("department", &p.department),
        ("location", &p.details.location),
        ("notes", &p.notes),
        ("projectType", &p.project_type),
        ("startDate", p.start_date.as_deref().unwrap_or_default()),
        ("dueDate", p.due_date.as_deref().unwrap_or_default()),
        ("progress", &progress),
    ];
    let mut result = BTreeMap::new();
    for (key, text) in data {
        if text.len() > 64 * 1024 {
            return Err(fault("TEMPLATE_TOO_LARGE"));
        }
        let sensitive = !text.trim().is_empty()
            && (matches!(key, "notes" | "department" | "location")
                || prefs
                    .field_labels
                    .get(key)
                    .is_some_and(|entry| entry.visibility == "hidden")
                || weave_app::diagnostics::restricted_export_text(text));
        let value = (!text.trim().is_empty() && (reveal || !sensitive)).then(|| text.into());
        result.insert(key.into(), Binding { value, sensitive });
    }
    Ok(result)
}
impl Desktop {
    fn template_state(&self, inner: &mut Inner, space: &str, revision: u64) -> Result<HubState> {
        if inner.store()?.current()?.active_id != space {
            return Err(WorkspaceError::StaleSession.into());
        }
        let state = self.load_hub_state_raw(space)?;
        if state.revision != revision {
            return Err(stale());
        }
        Ok(state)
    }
    pub fn hub_word_template_preview(&self, s: &str, q: Query) -> Result<Preview> {
        if q.template_base64.len() > SIZE.div_ceil(3) * 4 || q.mappings.len() > 256 {
            return Err(fault("TEMPLATE_TOO_LARGE"));
        }
        if q.mappings
            .iter()
            .any(|(k, v)| k.is_empty() || k.chars().count() > 128 || v.len() > 32)
        {
            return Err(fault("INVALID_INPUT"));
        }
        let preview_id = Uuid::new_v4();
        let values = {
            let mut inner = self.active(s)?;
            let state = self.template_state(&mut inner, &q.space_id, q.expected_revision)?;
            let mut projects = state.projects.iter().filter(|p| p.id == q.project_id);
            let project = projects.next().ok_or_else(|| fault("NOT_FOUND"))?;
            if projects.next().is_some() {
                return Err(fault("AMBIGUOUS"));
            }
            let values = fields(project, &state.prefs, q.include_sensitive)?;
            let cache = &mut inner.window(&self.label)?.word_template;
            cache.nonce = Some(preview_id);
            cache.issued = None;
            values
        };
        let req = Request {
            template_base64: q.template_base64,
            fields: values,
            mappings: q.mappings,
        };
        let active = || {
            self.active(s).is_ok_and(|mut i| {
                i.window(&self.label)
                    .is_ok_and(|w| w.word_template.nonce == Some(preview_id))
            })
        };
        let result = weave_preview::word_template::isolated(&req, active, cfg!(test))
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::Interrupted => stale(),
                std::io::ErrorKind::Unsupported
                | std::io::ErrorKind::PermissionDenied
                | std::io::ErrorKind::NotFound => fault("TEMPLATE_ENGINE_UNAVAILABLE"),
                std::io::ErrorKind::WouldBlock => fault("TEMPLATE_BUSY"),
                std::io::ErrorKind::OutOfMemory | std::io::ErrorKind::TimedOut => {
                    fault("TEMPLATE_TOO_LARGE")
                }
                _ => fault("INVALID_TEMPLATE"),
            })?
            .map_err(|e| {
                fault(match e {
                    Failure::Limit => "TEMPLATE_TOO_LARGE",
                    Failure::Invalid => "INVALID_TEMPLATE",
                    Failure::Unsafe => "UNSAFE_TEMPLATE",
                    Failure::Mapping => "INVALID_INPUT",
                })
            })?;
        let bytes = BASE64_STANDARD
            .decode(result.output)
            .map_err(|_| fault("INVALID_TEMPLATE"))?;
        let suggested_name = "项目文档.docx".to_string();
        let mut inner = self.active(s)?;
        self.template_state(&mut inner, &q.space_id, q.expected_revision)?;
        let cache = &mut inner.window(&self.label)?.word_template;
        if cache.nonce != Some(preview_id) {
            return Err(stale());
        }
        cache.issued = Some(Issued {
            project_id: q.project_id,
            revision: q.expected_revision,
            name: suggested_name.clone(),
            bytes,
        });
        Ok(Preview {
            preview_id,
            fields: result.fields,
            warnings: vec!["TEMPLATE_CONTENT_UNCHECKED"],
            suggested_name,
        })
    }

    fn template_receipt(
        &self,
        inner: &mut Inner,
        input: &Input,
        guard: &HubWriteGuard,
    ) -> Result<Option<Reply>> {
        if guard.operation_id.is_empty()
            || guard.operation_id.len() > 128
            || !guard
                .operation_id
                .bytes()
                .all(|v| v.is_ascii_alphanumeric() || b"-_:.".contains(&v))
        {
            return Err(fault("INVALID_INPUT"));
        }
        let state = self.template_state(inner, &guard.space_id, guard.expected_revision)?;
        let cache = &inner.window(&self.label)?.word_template;
        if let Some(old) = cache.saved.iter().find(|r| r.id == guard.operation_id) {
            if old.preview != input.preview_id || old.revision != state.revision {
                return Err(fault("OPERATION_CONFLICT"));
            }
            return Ok(Some(old.reply.clone()));
        }
        if state.operations.contains_key(&guard.operation_id) {
            return Err(fault("OPERATION_CONFLICT"));
        }
        let saved = cache.issued.as_ref().ok_or_else(stale)?;
        if cache.nonce != Some(input.preview_id)
            || saved.revision != state.revision
            || !state.projects.iter().any(|p| p.id == saved.project_id)
        {
            return Err(stale());
        }
        Ok(None)
    }

    pub fn hub_word_template_check(
        &self,
        s: &str,
        input: &Input,
        guard: &HubWriteGuard,
    ) -> Result<std::result::Result<String, Reply>> {
        let (mut inner, _) = self.active_space_for_write(s)?;
        if let Some(old) = self.template_receipt(&mut inner, input, guard)? {
            return Ok(Err(old));
        }
        Ok(Ok(inner
            .window(&self.label)?
            .word_template
            .issued
            .as_ref()
            .ok_or_else(stale)?
            .name
            .clone()))
    }
    pub fn hub_word_template_export_to(
        &self,
        s: &str,
        input: &Input,
        guard: &HubWriteGuard,
        dest: &Path,
    ) -> Result<Reply> {
        use weave_app::browser::{ContactOutput, OutputFailure};
        let map = |e| match e {
            OutputFailure::Occupied => fault("TARGET_EXISTS"),
            OutputFailure::Incomplete => fault("TEMPLATE_EXPORT_INCOMPLETE"),
            OutputFailure::Folder(e) => Error::Folder(e),
        };
        let (mut inner, _) = self.active_space_for_write(s)?;
        if let Some(old) = self.template_receipt(&mut inner, input, guard)? {
            return Ok(old);
        }
        let file_name = dest
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| fault("INVALID_INPUT"))?;
        originals::check_name(file_name)?;
        if !dest
            .extension()
            .is_some_and(|v| v.eq_ignore_ascii_case("docx"))
            || file_name.starts_with('.')
            || file_name.chars().any(char::is_control)
        {
            return Err(fault("INVALID_INPUT"));
        }
        let cache = &mut inner.window(&self.label)?.word_template;
        let preview = cache.issued.as_ref().ok_or_else(stale)?;
        ContactOutput::select(dest, &self.root)
            .map_err(map)?
            .save(&preview.bytes)
            .map_err(map)?;
        let reply = Reply {
            saved: true,
            file_name: file_name.into(),
        };
        cache.issued = None;
        if cache.saved.len() >= 64 {
            cache.saved.pop_front();
        }
        cache.saved.push_back(Receipt {
            id: guard.operation_id.clone(),
            preview: input.preview_id,
            revision: guard.expected_revision,
            reply: reply.clone(),
        });
        Ok(reply)
    }
}
