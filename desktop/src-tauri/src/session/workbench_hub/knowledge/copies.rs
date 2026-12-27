//! 阅读副本只取当前空间未删除页，不带私有草稿、历史、联系人及其他业务记录。
use super::*;
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Format {
    Bundle,
    Html,
    Docx,
    Pdf,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    space_id: String,
    expected_revision: u64,
    format: Format,
    page_ids: Vec<String>,
    include_attachments: bool,
}
impl Query {
    pub fn extension(&self) -> &'static str {
        match self.format {
            Format::Bundle => "zip",
            Format::Html => "html",
            Format::Docx => "docx",
            Format::Pdf => "pdf",
        }
    }
}
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
fn markdown(text: &str) -> String {
    let mut result = String::new();
    for c in text.chars() {
        if c.is_ascii_punctuation() {
            result.push('\\');
        }
        result.push(c);
    }
    result
}
fn bundle(
    host: &Desktop,
    space: &str,
    pages: &[&HubKnowledgePage],
    include_attachments: bool,
) -> Result<Vec<u8>> {
    let ids: BTreeMap<_, _> = pages
        .iter()
        .enumerate()
        .map(|(n, p)| (p.id.as_str(), n + 1))
        .collect();
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut remaining = 128usize * 1024 * 1024;
    let mut index = String::from("# 织档\n\n");
    let mut add = |path: String, data: &[u8]| -> Result<()> {
        remaining = remaining.checked_sub(data.len()).ok_or_else(limit)?;
        zip.start_file(path, SimpleFileOptions::default())
            .map_err(|_| invalid())?;
        zip.write_all(data).map_err(|_| invalid())
    };
    for (n, page) in pages.iter().enumerate() {
        let title = markdown(&page.title);
        index.push_str(&format!("- [{title}](pages/{}.md)\n", n + 1));
        let mut body = format!("# {title}\n\n");
        if let Some(parent) = page.parent_id.as_deref().and_then(|id| ids.get(id)) {
            body.push_str(&format!("[上级页面]({parent}.md)\n\n"));
        }
        body.push_str(&markdown(&page.content));
        for r in &page.references {
            if r.kind == Kind::Page {
                if let Some(id) = ids.get(r.target_id.as_str()) {
                    body.push_str(&format!(
                        "\n\n[{}]({id}.md)",
                        markdown(&pages[*id - 1].title)
                    ));
                }
            }
        }
        let mut j = 0;
        assets::walk(&mut page.blocks.clone(), &mut |b| {
            if !include_attachments || b.attachment_path.is_none() {
                return Ok(());
            }
            j += 1;
            let data = BASE64_STANDARD
                .decode(host.read_knowledge_asset(space, &page.id, b)?)
                .map_err(|_| invalid())?;
            let name = markdown(b.attachment_name.as_deref().unwrap_or("附件"));
            let asset = format!("assets/{}-{}.bin", n + 1, j);
            add(asset.clone(), &data)?;
            body.push_str(&format!("\n\n[{name}](../{asset})"));
            Ok(())
        })?;
        add(format!("pages/{}.md", n + 1), body.as_bytes())?;
    }
    add("index.md".into(), index.as_bytes())?;
    Ok(zip.finish().map_err(|_| invalid())?.into_inner())
}
impl Desktop {
    pub fn knowledge_reading_copy(
        &self,
        session: &str,
        q: Query,
        dest: &Path,
    ) -> Result<reports::Saved> {
        let mut inner = self.active(session)?;
        let check = |inner: &mut Inner| -> Result<HubState> {
            if inner.store()?.current()?.active_id != q.space_id {
                return Err(WorkspaceError::StaleSession.into());
            }
            let state = self.load_hub_state_raw(&q.space_id)?;
            if state.revision != q.expected_revision {
                return Err(WorkspaceError::StaleRevision.into());
            }
            Ok(state)
        };
        let mut state = check(&mut inner)?;
        let allowed: std::collections::HashSet<_> = q.page_ids.iter().collect();
        // 索引正文会自动追加附件名。阅读副本独立生成正文，避免把未授权的附件名写出。
        for page in &mut state.knowledge_pages {
            if !allowed.contains(&page.id) || page.trashed_at.is_some() || page.blocks.is_empty() {
                continue;
            }
            let mut blocks = page.blocks.clone();
            assets::walk(&mut blocks, &mut |block| {
                if block.attachment_name.as_ref() == Some(&block.text) {
                    block.text.clear();
                }
                block.attachment_name = None;
                Ok(())
            })?;
            page.content =
                KnowledgePage::new("page", KnowledgeScope::Space, &page.title, blocks).plain_text();
        }
        let pages: Vec<_> = state
            .knowledge_pages
            .iter()
            .filter(|p| p.trashed_at.is_none() && allowed.contains(&p.id))
            .collect();
        if pages.is_empty() || pages.len() != q.page_ids.len() {
            return Err(missing());
        }
        let bytes = match q.format {
            Format::Bundle => bundle(self, &q.space_id, &pages, q.include_attachments)?,
            Format::Html => {
                let mut text =
                    String::from("<!doctype html><meta charset=utf-8><title>织档</title>");
                for page in pages {
                    text.push_str(&format!(
                        "<article><h1>{}</h1><pre>{}</pre></article>",
                        escape(&page.title),
                        escape(&page.content)
                    ));
                }
                text.into_bytes()
            }
            Format::Pdf | Format::Docx => {
                let format = if matches!(q.format, Format::Pdf) {
                    reports::Format::Pdf
                } else {
                    reports::Format::Docx
                };
                let mut lines = vec!["织档".to_owned()];
                for p in pages {
                    lines.push(p.title.clone());
                    lines.extend(p.content.lines().map(str::to_owned));
                }
                format.render(&lines)?
            }
        };
        reports::publish(&self.root, dest, q.extension(), &bytes, || {
            check(&mut inner).map(|_| ())
        })
    }
}
