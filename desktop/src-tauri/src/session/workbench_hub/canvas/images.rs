use super::*;
use weave_app::graph::private_image::{ImageScope, PendingImage};

pub(in super::super) fn upload(url: &str) -> Result<std::sync::Arc<[u8]>> {
    let (format, data) = if let Some(data) = url.strip_prefix("data:image/png;base64,") {
        (CaptureFormat::Png, data)
    } else if let Some(data) = url.strip_prefix("data:image/jpeg;base64,") {
        (CaptureFormat::Jpeg, data)
    } else {
        return Err(invalid());
    };
    if data.len() > 8 * 1024 * 1024 {
        return Err(Error::Query {
            code: "CANVAS_LIMIT",
        });
    }
    format
        .validated_content(data.to_owned())
        .ok_or_else(invalid)
}

impl Desktop {
    pub(in super::super) fn prepare_images(
        &self,
        state: &HubState,
        project_id: &str,
        meta: &mut HubProjectCanvasMeta,
        pending: &mut Vec<PendingImage>,
    ) -> Result<()> {
        let space = &state.space_id;
        let project = unique_target(state.projects.iter().filter(|p| p.id == project_id))?;
        let mut paths = None;
        for card in &mut meta.free_cards {
            if card.attachment_id.is_none() && card.image_data_url.is_none() {
                if !matches!(card.kind.as_str(), "image" | "video") {
                    continue;
                }
                // 目录媒体只保留已批准项目中的引用，编辑既有卡片时允许原件暂时离线。
                if project.canvas_meta.free_cards.iter().any(|c| {
                    c.id == card.id
                        && c.kind == card.kind
                        && c.attachment_id.is_none()
                        && c.content == card.content
                        && c.ref_folder_id == card.ref_folder_id
                        && c.ref_rel_path == card.ref_rel_path
                }) {
                    continue;
                }
                let folder = card.ref_folder_id.as_deref().ok_or_else(invalid)?;
                if card.ref_knowledge_id.is_some()
                    || card.ref_rel_path.is_empty()
                    || card.content != card.ref_rel_path.join(" / ")
                    || card.ref_rel_path.iter().any(|seg| seg.trim() != seg)
                {
                    return Err(invalid());
                }
                if paths.is_none() {
                    paths = Some(self.load_private_paths(space)?);
                }
                let root = state.checked_folder_path(
                    paths.as_ref().ok_or_else(invalid)?,
                    project_id,
                    folder,
                    true,
                )?;
                let path = resolve_bound_rel_path(&root, &card.ref_rel_path)?;
                let ext = path
                    .extension()
                    .and_then(|v| v.to_str())
                    .ok_or_else(invalid)?
                    .to_ascii_lowercase();
                if classify_preview_category(&ext) != card.kind
                    || !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file())
                {
                    return Err(invalid());
                }
                continue;
            }
            if card.kind != "image" {
                return Err(invalid());
            }
            let prior = project
                .canvas_meta
                .free_cards
                .iter()
                .find(|c| c.id == card.id && c.kind == "image");
            if !card.content.is_empty()
                || card.ref_folder_id.is_some()
                || !card.ref_rel_path.is_empty()
                || card.ref_knowledge_id.is_some()
            {
                return Err(invalid());
            }
            let scope = ImageScope {
                root: &self.root,
                space,
                project: &project.id,
                card: &card.id,
            };
            match (card.image_data_url.take(), card.attachment_id.as_deref()) {
                (Some(url), None) => {
                    let bytes = upload(&url)?;
                    let image = scope
                        .stage(&bytes)
                        .map_err(|_| WorkspaceError::StorageError)?;
                    card.attachment_id = Some(image.id().to_owned());
                    pending.push(image);
                }
                (None, Some(id)) => {
                    if !prior.is_some_and(|c| c.attachment_id.as_deref() == Some(id)) {
                        scope.read(id).map_err(|_| invalid())?;
                    }
                }
                _ => return Err(invalid()),
            }
        }
        Ok(())
    }

    pub fn hub_canvas_image_read(
        &self,
        session: &str,
        project_id: &str,
        card_id: &str,
        attachment_id: &str,
    ) -> Result<String> {
        let mut inner = self.active(session)?;
        let space = inner.store()?.current()?.active_id;
        let state = self.load_hub_state_raw(&space)?;
        let project = unique_target(state.projects.iter().filter(|p| p.id == project_id))?;
        let card = unique_target(
            project
                .canvas_meta
                .free_cards
                .iter()
                .filter(|c| c.id == card_id),
        )?;
        if card.kind != "image" || card.attachment_id.as_deref() != Some(attachment_id) {
            return Err(Error::Query { code: "NOT_FOUND" });
        }
        let bytes = ImageScope {
            root: &self.root,
            space: &space,
            project: project_id,
            card: card_id,
        }
        .read(attachment_id)
        .map_err(|_| Error::Query { code: "NOT_FOUND" })?;
        let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            "png"
        } else if bytes.starts_with(&[0xff, 0xd8]) {
            "jpeg"
        } else {
            return Err(invalid());
        };
        Ok(format!(
            "data:image/{mime};base64,{}",
            BASE64_STANDARD.encode(&bytes)
        ))
    }
}
