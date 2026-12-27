//! 只处理用户选择的 UTF-8 文本。预览不落盘，确认时重新解析并丢弃外部身份和指派。
use super::*;
use weave_app::work::contacts::{export_spreadsheet_csv, export_vcard, import_csv, import_vcard};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Format {
    Csv,
    Vcard,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewQuery {
    space_id: String,
    expected_revision: u64,
    format: Format,
    text: String,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportInput {
    format: Format,
    text: String,
    preview_id: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    pub preview_id: String,
    pub rows: Vec<PreviewRow>,
    pub added: usize,
    pub duplicates: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewRow {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    org: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    group: Option<String>,
    tags: Vec<String>,
    pub duplicate: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExportQuery {
    space_id: String,
    expected_revision: u64,
    format: Format,
    #[serde(default)]
    include_private: bool,
    preview_id: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportPreview {
    pub preview_id: String,
    pub count: usize,
    pub text: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportReply {
    pub count: usize,
    bytes_written: usize,
}

impl ExportQuery {
    pub fn extension(&self) -> &'static str {
        match self.format {
            Format::Csv => "csv",
            Format::Vcard => "vcf",
        }
    }
}

fn parsed(format: Format, raw: &str, space: &str) -> Result<Vec<Contact>> {
    if raw.len() > 1024 * 1024 || raw.contains('\0') {
        return Err(invalid());
    }
    let input = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let mut contacts = match format {
        Format::Csv => import_csv(input),
        Format::Vcard => import_vcard(input),
    }
    .map_err(|_| invalid())?;
    if contacts.is_empty() || contacts.len() > 2000 {
        return Err(invalid());
    }
    for c in &mut contacts {
        c.id = Uuid::new_v4().to_string();
        c.workspace_id = Some(space.to_owned());
        c.roles.clear();
        normalize(c)?;
    }
    Ok(contacts)
}

fn classify(state: &HubState, items: Vec<Contact>) -> impl Iterator<Item = (Contact, bool)> {
    let mut keys: BTreeSet<_> = state
        .contact_book
        .list_for_workspace(&state.space_id)
        .into_iter()
        .map(identity)
        .collect();
    items.into_iter().map(move |c| {
        let dup = !keys.insert(identity(&c));
        (c, dup)
    })
}

fn proof(
    nonce: Uuid,
    session: &str,
    state: &HubState,
    format: Format,
    raw: &str,
) -> Result<String> {
    let payload = serde_json::to_vec(&(
        nonce.to_string(),
        session,
        &state.space_id,
        state.revision,
        format,
        raw,
    ))
    .map_err(|_| invalid())?;
    Ok(weave_app::sha256_hex(&payload))
}

impl Desktop {
    pub fn hub_contacts_import_preview(
        &self,
        session: &str,
        q: PreviewQuery,
    ) -> Result<ImportPreview> {
        self.hub_require_session(session)?;
        let items = parsed(q.format, &q.text, &q.space_id)?;
        let mut inner = self.active(session)?;
        let state = self.contact_state(&mut inner, &q.space_id, q.expected_revision)?;
        let nonce = *inner
            .window(&self.label)?
            .contact_import_nonce
            .get_or_insert_with(Uuid::new_v4);
        let preview_id = proof(nonce, session, &state, q.format, &q.text)?;
        let rows: Vec<_> = classify(&state, items)
            .map(|(c, duplicate)| PreviewRow {
                name: c.name,
                org: c.org,
                title: c.title,
                group: c.group,
                tags: c.tags,
                duplicate,
            })
            .collect();
        let duplicates = rows.iter().filter(|row| row.duplicate).count();
        Ok(ImportPreview {
            preview_id,
            added: rows.len() - duplicates,
            duplicates,
            rows,
        })
    }

    pub fn hub_contacts_import(
        &self,
        session: &str,
        input: ImportInput,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        let nonce = self
            .active(session)?
            .window(&self.label)?
            .contact_import_nonce;
        self.guarded_hub_write(
            session,
            guard,
            "contacts.import",
            input,
            |_, _| Ok(vec![]),
            |state, body, _| {
                if body.preview_id
                    != proof(
                        nonce.ok_or_else(invalid)?,
                        session,
                        state,
                        body.format,
                        &body.text,
                    )?
                {
                    return Err(invalid());
                }
                let items = parsed(body.format, &body.text, &state.space_id)?;
                let pending: Vec<_> = classify(state, items)
                    .filter_map(|(c, duplicate)| (!duplicate).then_some(c))
                    .collect();
                if pending.is_empty() {
                    return Err(duplicate());
                }
                for c in pending {
                    state.contact_book.add(c).map_err(|_| invalid())?;
                }
                Ok(Some(change(
                    Uuid::new_v4().to_string(),
                    None,
                    "contacts.imported",
                )))
            },
        )
    }

    fn prepare_contact_export(
        &self,
        inner: &mut Inner,
        session: &str,
        q: &ExportQuery,
        seed: Uuid,
    ) -> Result<ExportPreview> {
        let state = self.contact_state(inner, &q.space_id, q.expected_revision)?;
        if inner.store()?.current()?.mode == AccessMode::ReadOnly {
            return Err(WorkspaceError::ReadOnly.into());
        }
        let nonce = *inner
            .window(&self.label)?
            .contact_import_nonce
            .get_or_insert_with(Uuid::new_v4);
        let mut exported = Vec::new();
        for c in state.contact_book.list_for_workspace(&q.space_id) {
            let mut export = if q.include_private {
                c.clone()
            } else {
                let summary = c.redacted();
                let mut redacted = Contact::new(summary.name).map_err(|_| invalid())?;
                redacted.org = summary.org;
                redacted.title = summary.title;
                redacted.group = summary.group;
                redacted
            };
            // 预览与另存使用相同临时 ID，不导出本地联系人身份。
            let hash = weave_app::sha256_hex(format!("{nonce}:{seed}:{}", c.id).as_bytes());
            export.id = Uuid::parse_str(&hash[..32])
                .map_err(|_| invalid())?
                .to_string();
            export.roles.clear();
            exported.push(export);
        }
        if exported.is_empty() {
            return Err(missing());
        }
        let bytes = match q.format {
            Format::Csv => format!("\u{feff}{}", export_spreadsheet_csv(&exported)),
            Format::Vcard => export_vcard(&exported),
        };
        let payload = serde_json::to_vec(&(
            "contact-export",
            nonce.to_string(),
            session,
            &q.space_id,
            state.revision,
            q.format,
            q.include_private,
            seed.to_string(),
            &bytes,
        ))
        .map_err(|_| invalid())?;
        Ok(ExportPreview {
            preview_id: format!("{seed}.{}", weave_app::sha256_hex(&payload)),
            count: exported.len(),
            text: bytes,
        })
    }
    pub fn hub_contacts_export_preview(
        &self,
        session: &str,
        q: ExportQuery,
    ) -> Result<ExportPreview> {
        if q.preview_id.is_some() {
            return Err(invalid());
        }
        let mut inner = self.active(session)?;
        self.prepare_contact_export(&mut inner, session, &q, Uuid::new_v4())
    }
    pub fn hub_contacts_export_to(
        &self,
        session: &str,
        q: ExportQuery,
        dest: &Path,
    ) -> Result<ExportReply> {
        use weave_app::browser::{ContactOutput, OutputFailure};
        let map = |err| match err {
            OutputFailure::Folder(e) => Error::Folder(e),
            OutputFailure::Occupied => Error::Query {
                code: "TARGET_EXISTS",
            },
            OutputFailure::Incomplete => Error::Query {
                code: "CONTACT_EXPORT_INCOMPLETE",
            },
        };
        let target = ContactOutput::select(dest, &self.root).map_err(map)?;
        let mut inner = self.active(session)?;
        let id = q.preview_id.as_deref().ok_or_else(invalid)?;
        let seed = id
            .split_once('.')
            .and_then(|(s, _)| Uuid::parse_str(s).ok())
            .ok_or_else(invalid)?;
        let preview = self.prepare_contact_export(&mut inner, session, &q, seed)?;
        if id != preview.preview_id {
            return Err(invalid());
        }
        if !dest
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case(q.extension()))
        {
            return Err(invalid());
        }
        originals::check_name(
            dest.file_name()
                .and_then(|s| s.to_str())
                .ok_or_else(invalid)?,
        )?;
        let bytes = preview.text;
        target.save(bytes.as_bytes()).map_err(map)?;
        Ok(ExportReply {
            count: preview.count,
            bytes_written: bytes.len(),
        })
    }
}
