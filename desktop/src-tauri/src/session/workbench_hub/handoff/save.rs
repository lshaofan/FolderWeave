use super::*;
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Export {
    preview_id: String,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AttachmentExport {
    package_id: String,
    todo_id: String,
    attachment_id: String,
}
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub saved: bool,
    pub file_name: String,
    pub package_id: String,
}
impl Outcome {
    fn saved(self) -> Result<Saved> {
        Ok(Saved {
            saved: true,
            file_name: self.file_name.ok_or_else(conflict)?,
            package_id: self.package_id,
        })
    }
}
fn extension(name: &str) -> Result<&str> {
    Ok(name.rsplit_once('.').ok_or_else(invalid)?.1)
}
impl AttachmentExport {
    fn get<'a>(&self, st: &'a HubState) -> Result<&'a Asset> {
        let r = st
            .handoff
            .records
            .get(&self.package_id)
            .filter(|v| !v.sent)
            .ok_or_else(restricted)?;
        let (key, task) = r
            .changed
            .iter()
            .filter_map(|k| Some((k, r.links.get(k)?)))
            .find(|(_, l)| l.kind == Kind::Task && l.id == self.todo_id && l.current(st).is_some())
            .ok_or_else(restricted)?;
        let asset = task
            .files
            .iter()
            .find(|a| a.info.id == self.attachment_id)
            .ok_or_else(restricted)?;
        // 保双时未改动的任务仅复用本机原收件的不可变附件，核对来源包和任务键。
        if !st
            .handoff
            .records
            .get(&asset.package_id)
            .filter(|source| !source.sent && source.changed.contains(key))
            .and_then(|source| source.links.get(key))
            .is_some_and(|origin| origin.kind == Kind::Task && origin.files.contains(asset))
        {
            return Err(restricted());
        }
        Ok(asset)
    }
}
impl Desktop {
    fn checked_send(
        &self,
        s: &str,
        input: &Export,
        g: &HubWriteGuard,
    ) -> Result<std::result::Result<(Arc<Ticket>, HubState), Saved>> {
        let (mut inner, space) = self.active_space_for_write(s)?;
        let st = self.load_hub_state_raw(&space)?;
        let (_, prior) = operation(&st, g, "handoff.export", input)?;
        if let Some(x) = prior {
            return Ok(Err(x.saved()?));
        }
        let t = inner
            .window(&self.label)?
            .handoff
            .clone()
            .ok_or_else(stale)?;
        t.check(s, &st, &input.preview_id)?;
        if !t.preview.can_apply || !matches!(t.intent, Intent::Send(_)) {
            return Err(invalid());
        }
        Ok(Ok((t, st)))
    }
    pub fn hub_handoff_export_check(
        &self,
        s: &str,
        input: &Export,
        g: &HubWriteGuard,
    ) -> Result<std::result::Result<String, Saved>> {
        Ok(self
            .checked_send(s, input, g)?
            .map(|(t, _)| t.preview.suggested_name.clone()))
    }
    pub fn hub_handoff_attachment_export_check(
        &self,
        s: &str,
        input: &AttachmentExport,
        g: &HubWriteGuard,
    ) -> Result<std::result::Result<String, Saved>> {
        let (_inner, space) = self.active_space_for_write(s)?;
        let st = self.load_hub_state_raw(&space)?;
        let (_, prior) = operation(&st, g, "handoff.attachment", input)?;
        if let Some(x) = prior {
            return Ok(Err(x.saved()?));
        }
        Ok(Ok(input.get(&st)?.info.name.clone()))
    }
    pub fn hub_handoff_export_to(
        &self,
        s: &str,
        input: &Export,
        g: &HubWriteGuard,
        path: &Path,
    ) -> Result<Saved> {
        let (ticket, mut snapshot) = match self.checked_send(s, input, g)? {
            Ok(x) => x,
            Err(saved) => return Ok(saved),
        };
        let Intent::Send(q) = &ticket.intent else {
            return Err(invalid());
        };
        outgoing::scrub(&mut snapshot);
        let output = q.build(self, s, &snapshot, ticket.preview.package_id.clone())?;
        if digest((&output.env.checksum, output.files.stamp()?))? != ticket.checksum {
            return Err(stale());
        }
        let bytes = serde_json::to_vec(&output.env).map_err(|_| invalid())?;
        let (mut inner, space) = self.active_space_for_write(s)?;
        let mut st = self.load_hub_state_raw(&space)?;
        let (hash, prior) = operation(&st, g, "handoff.export", input)?;
        if let Some(x) = prior {
            return x.saved();
        }
        if !inner
            .window(&self.label)?
            .handoff
            .as_ref()
            .is_some_and(|v| Arc::ptr_eq(&ticket, v))
        {
            return Err(stale());
        }
        let p = output.env.package;
        st.handoff.records.insert(
            p.package_id.clone(),
            Record {
                sent: true,
                kind: p.kind,
                base_package_id: p.base_package_id,
                receipt_for: p.receipt_for,
                checksum: output.env.checksum,
                created_at: now_ms(),
                links: output.links,
                changed: p.rows.iter().map(|r| r.key.clone()).collect(),
            },
        );
        let saved = Output {
            path,
            bytes: &bytes,
            extension: "fwhandoff",
            dispatch: true,
            package_id: p.package_id,
        }
        .publish(self, &mut st, g, hash, || {
            output.files.verify(self, s, &snapshot, &mut inner)
        })?;
        inner.window(&self.label)?.handoff = None;
        Ok(saved)
    }
    pub fn hub_handoff_attachment_export_to(
        &self,
        s: &str,
        input: &AttachmentExport,
        g: &HubWriteGuard,
        path: &Path,
    ) -> Result<Saved> {
        let (_inner, space) = self.active_space_for_write(s)?;
        let mut st = self.load_hub_state_raw(&space)?;
        let (hash, prior) = operation(&st, g, "handoff.attachment", input)?;
        if let Some(x) = prior {
            return x.saved();
        }
        let asset = input.get(&st)?;
        let bytes = asset
            .scope(self, &st.space_id)
            .read_handoff(&asset.object_id)
            .map_err(|_| fault("HANDOFF_CHECKSUM"))?;
        if sha256_hex(&bytes) != asset.info.sha256 {
            return Err(fault("HANDOFF_CHECKSUM"));
        }
        let ext = extension(&asset.info.name)?.to_string();
        Output {
            path,
            bytes: &bytes,
            extension: &ext,
            dispatch: false,
            package_id: input.package_id.clone(),
        }
        .publish(self, &mut st, g, hash, || Ok(()))
    }
}
struct Output<'a> {
    dispatch: bool,
    path: &'a Path,
    bytes: &'a [u8],
    extension: &'a str,
    package_id: String,
}
impl Output<'_> {
    fn publish(
        self,
        h: &Desktop,
        st: &mut HubState,
        g: &HubWriteGuard,
        hash: String,
        verify: impl FnOnce() -> Result<()>,
    ) -> Result<Saved> {
        let result = Outcome {
            package_id: self.package_id,
            file_name: Some(
                self.path
                    .file_name()
                    .and_then(|v| v.to_str())
                    .ok_or_else(invalid)?
                    .into(),
            ),
            already_imported: false,
        };
        record(st, g, hash, result.clone());
        let state_path = h.hub_state_path(&st.space_id);
        let stage = stage_bytes(&state_path, &h.encode_next_hub_state(st)?)?;
        // 两个目标可能不在同一文件系统。先同步不含附件正文或路径的待核实记录；
        // 对外发布后断电，必须由用户重新选中同一包才能补记发送。
        let mut original = None;
        let published = reports::publish(&h.root, self.path, self.extension, self.bytes, || {
            if self.dispatch {
                let mut before = h.load_hub_state_raw(&st.space_id)?;
                if before.revision != g.expected_revision
                    || before.handoff.pending.contains_key(&result.package_id)
                {
                    return Err(stale());
                }
                let old = Desktop::serialize_hub_state(&before)?;
                before.operations.insert(
                    g.operation_id.clone(),
                    HubWriteReceipt {
                        request_sha256: st.operations[&g.operation_id].request_sha256.clone(),
                        revision: before.revision,
                    },
                );
                before.handoff.pending.insert(
                    result.package_id.clone(),
                    recovery::Dispatch {
                        record: st.handoff.records[&result.package_id].clone(),
                        operation: g.operation_id.clone(),
                        bytes_hash: sha256_hex(self.bytes),
                        file_name: result.file_name.clone().ok_or_else(invalid)?,
                    },
                );
                atomic_write_bytes(&state_path, &Desktop::serialize_hub_state(&before)?)?;
                original = Some(old);
                #[cfg(unix)]
                fs::File::open(state_path.parent().ok_or_else(invalid)?)
                    .and_then(|f| f.sync_all())
                    .map_err(|_| WorkspaceError::StorageError)?;
            }
            verify()
        });
        if let Err(e) = published {
            let _ = fs::remove_file(stage);
            if let Some(old) = original {
                if matches!(
                    &e,
                    Error::Query {
                        code: "REPORT_EXPORT_INCOMPLETE"
                    }
                ) || atomic_write_bytes(&state_path, &old).is_err()
                {
                    return Err(fault("HANDOFF_OUTPUT_UNRECORDED"));
                }
            }
            return Err(e);
        }
        #[cfg(test)]
        if INTERRUPT.take() {
            return Err(fault("HANDOFF_OUTPUT_UNRECORDED"));
        }
        publish_staged(stage, &state_path).map_err(|_| fault("HANDOFF_OUTPUT_UNRECORDED"))?;
        result.saved()
    }
}

#[cfg(test)]
thread_local! {pub(super) static INTERRUPT:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
