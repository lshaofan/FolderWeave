//! 交接与交付走同一条稳定身份、重叠授权和定稿校验路径。仅接受任务已关联的原件。
use super::*;
use crate::session::workbench_hub::handoff::{limit, restricted, FILE_LIMIT, TOTAL_LIMIT};
#[derive(Default)]
pub(in crate::session::workbench_hub) struct Files {
    roots: BTreeMap<(String, String), source::Root>,
    peers: peers::Peers,
    proofs: Vec<(TodoTarget, String, String)>,
    total: usize,
}
use crate::session::workbench_hub::reports::Exposure;
pub(in crate::session::workbench_hub) type Validator<'a> = &'a dyn Fn(&str, Exposure) -> String;
fn known_private(data: &[u8], check: Validator<'_>) -> bool {
    let raw = String::from_utf8_lossy(data);
    !raw.trim().is_empty() && check(&raw, Exposure::Container).is_empty()
}
pub(in crate::session::workbench_hub) fn check_file(
    name: &str,
    data: &[u8],
    budget: &mut weave_app::archive::ArchiveLimits,
    public: Option<Validator<'_>>,
) -> Result<()> {
    let ext = name
        .rsplit_once('.')
        .map(|p| p.1.to_ascii_lowercase())
        .unwrap_or_default();
    let format = match ext.as_str() {
        "txt" | "md" | "csv" => std::str::from_utf8(data).is_ok() && !data.contains(&0),
        "png" => {
            data.starts_with(b"\x89PNG\r\n\x1a\n")
                && weave_preview::media::inspect_image_header(data).is_ok()
        }
        "jpg" | "jpeg" => {
            data.starts_with(b"\xff\xd8\xff")
                && weave_preview::media::inspect_image_header(data).is_ok()
        }
        "pdf" => {
            let plain =
                weave_preview::documents::pdf_export_text(data, weave_app::archive::bounded_zlib)
                    .ok_or_else(restricted)?;
            if weave_app::diagnostics::restricted_export_text(&plain)
                || public.is_some_and(|check| {
                    !plain.trim().is_empty() && check(&plain, Exposure::Text).is_empty()
                })
            {
                return Err(restricted());
            }
            data.starts_with(b"%PDF-")
                && ![
                    "/JavaScript",
                    "/Launch",
                    "/EmbeddedFile",
                    "/OpenAction",
                    "/URI",
                ]
                .iter()
                .any(|s| data.windows(s.len()).any(|w| w == s.as_bytes()))
        }
        "docx" | "xlsx" | "pptx" => data.starts_with(b"PK\x03\x04") && office(data, &ext, public)?,
        _ => false,
    };
    if matches!(ext.as_str(), "pdf" | "png" | "jpg" | "jpeg")
        && public.is_some_and(|f| known_private(data, f))
    {
        return Err(restricted());
    }
    if matches!(ext.as_str(), "txt" | "md" | "csv")
        && public.is_some_and(|check| {
            std::str::from_utf8(data)
                .is_ok_and(|text| !text.trim().is_empty() && check(text, Exposure::Text).is_empty())
        })
    {
        return Err(restricted());
    }
    if !format
        || !valid_name(name)
        || name.contains(['/', '\\', ':'])
        || source::sensitive(name)
        || !privacy::permitted(name, data, budget, 0)
    {
        return Err(restricted());
    }
    Ok(())
}
fn office(data: &[u8], ext: &str, public: Option<Validator<'_>>) -> Result<bool> {
    let part = match ext {
        "docx" => "word/document.xml",
        "xlsx" => "xl/workbook.xml",
        _ => "ppt/presentation.xml",
    };
    let mut found = false;
    let clean =
        weave_app::archive::inspect_zip_members(data, &mut Default::default(), |name, body, _| {
            found |= name == part;
            if public.is_some_and(|f| known_private(body, f)) {
                return false;
            }
            // 同一段可能横跨多个样式。电子表格与文档仅扫描有界的文字投影，
            // 不解释外部实体、宏、嵌入对象或旧批注。
            if name.ends_with(".xml") {
                let Ok(raw) = std::str::from_utf8(body) else {
                    return false;
                };
                if raw.contains("macroEnabled") || name.to_lowercase().contains("comments") {
                    return false;
                }
                let Some((plain, attrs)) = weave_preview::documents::xml_export_text(raw) else {
                    return false;
                };
                if weave_app::diagnostics::restricted_export_text(&plain)
                    || weave_app::diagnostics::restricted_export_text(&attrs)
                    || public.is_some_and(|check| {
                        !plain.trim().is_empty() && check(&plain, Exposure::Text).is_empty()
                            || !attrs.trim().is_empty()
                                && check(&attrs, Exposure::Container).is_empty()
                    })
                {
                    return false;
                }
            }
            !name.to_lowercase().contains("vbaproject")
                && !name.contains("/embeddings/")
                && (!name.ends_with(".rels")
                    || !String::from_utf8_lossy(body)
                        .to_ascii_lowercase()
                        .contains("external"))
        })
        .map_err(|_| restricted())?;
    Ok(found && clean)
}
impl Files {
    pub(in crate::session::workbench_hub) fn stamp(&self) -> Result<String> {
        digest(&self.proofs)
    }
    pub(in crate::session::workbench_hub) fn fetch(
        &mut self,
        h: &Desktop,
        s: &str,
        st: &HubState,
        t: &TodoTarget,
        public: &dyn Fn(&str) -> String,
    ) -> Result<(String, Vec<u8>)> {
        if t.kind != TargetKind::File || t.space_id != st.space_id {
            return Err(restricted());
        }
        let key = (t.project_id.clone(), t.folder_id.clone());
        if !self.roots.contains_key(&key) {
            if self.roots.len() >= 32 {
                return Err(limit());
            }
            self.roots
                .insert(key.clone(), source::Root::open(h, s, st, t)?);
        }
        let src = &self.roots[&key];
        let row = src.resolve(t)?.ok_or_else(restricted)?;
        let name = row.path.last().ok_or_else(invalid)?;
        if !src.visible(st, t, &row.path) || public(name).is_empty() {
            return Err(restricted());
        }
        if let Some((group, final_file)) = src.version(st, row)? {
            if self.peers.conflict(h, s, st, t, group)? {
                return Err(fault("VERSION_CONFLICT"));
            }
            if !final_file {
                return Err(fault("NOT_FINAL"));
            }
        }
        if row
            .size
            .is_none_or(|n| n > FILE_LIMIT as u64 || self.total + n as usize > TOTAL_LIMIT)
        {
            return Err(limit());
        }
        let (proof, data) = src.read(st, row)?;
        if Some(data.len() as u64) != row.size {
            return Err(stale());
        }
        self.total += data.len();
        self.proofs.push((t.clone(), proof, sha256_hex(&data)));
        Ok((name.clone(), data))
    }
    pub(in crate::session::workbench_hub) fn verify(
        &self,
        h: &Desktop,
        s: &str,
        st: &HubState,
        inner: &mut Inner,
    ) -> Result<()> {
        for root in self.roots.values() {
            root.validate(h, s, inner)?;
        }
        self.peers.validate(h, s, inner)?;
        for (t, proof, hash) in &self.proofs {
            let src = &self.roots[&(t.project_id.clone(), t.folder_id.clone())];
            let row = src.resolve(t)?.ok_or_else(stale)?;
            let (id, data) = src.read(st, row)?;
            if &id != proof || sha256_hex(&data) != *hash {
                return Err(stale());
            }
        }
        for root in self.roots.values() {
            root.validate(h, s, inner)?;
        }
        Ok(())
    }
}
