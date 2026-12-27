//! 画布只存空壳，证据及其授权绑定留在本机空间。每次读取都从原件身份重新求证。
use super::*;
use read_grant::{FolderRead, PreviewStamp};
use std::io::{Read, Seek};
use weave_app::{
    annotations::{source_digest, validate_anchor, SourceAnchor},
    graph::private_image::ImageScope,
};
mod anchors;
pub mod image;
pub mod pdf;
#[cfg(all(test, unix))]
mod tests;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Input {
    project_id: String,
    card_id: String,
    x: i32,
    y: i32,
    source: Selection,
    source_version: String,
    anchor: SourceAnchor,
    excerpt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text_offset: Option<u32>,
    image_data_url: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    space_id: String,
    project_id: String,
    expected_revision: u64,
    card_id: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    #[serde(default)]
    projection_version: u8,
    source: TodoTarget,
    #[serde(default)]
    format: String,
    file_key: String,
    captured_at: u64,
    captured_version: String,
    anchor: serde_json::Value,
    excerpt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text_offset: Option<u32>,
    sha256: String,
    image: Option<String>,
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<HubTarget>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_version: Option<String>,
    #[serde(flatten)]
    evidence: Option<Evidence>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Evidence {
    captured_at: u64,
    captured_version: String,
    sha256: String,
    anchor: serde_json::Value,
    excerpt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text_offset: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    image_data_url: Option<String>,
}
fn invalid() -> Error {
    Error::Query {
        code: "INVALID_INPUT",
    }
}
fn changed() -> Error {
    Error::Query {
        code: "SOURCE_CHANGED",
    }
}
fn blank(status: &'static str) -> Reply {
    Reply {
        status,
        ..Default::default()
    }
}
struct Source {
    read: FolderRead,
    proof: BatchProof,
    target: HubTarget,
    stamp: PreviewStamp,
    version: String,
}
impl Source {
    fn open(
        h: &Desktop,
        s: &str,
        t: &TodoTarget,
        rev: u64,
        expected: Option<&str>,
    ) -> Result<Self> {
        let (target, read, proof) = h.excerpt_target(s, t, rev, expected)?;
        let stamp = {
            let mut inner = h.active(s)?;
            read.check(h, &mut inner)?;
            read.stamp(&target.rel_path)?
        };
        let version = stamp.version().ok_or_else(changed)?;
        Ok(Self {
            target,
            read,
            proof,
            stamp,
            version,
        })
    }
    fn format(&self) -> String {
        self.target
            .rel_path
            .last()
            .and_then(|n| Path::new(n).extension())
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
    }
    fn file(&self, h: &Desktop, s: &str) -> Result<fs::File> {
        let mut inner = h.active(s)?;
        self.proof.verify(h, s, &mut inner)?;
        self.read
            .open_preview(h, &mut inner, &self.target.rel_path, &self.stamp)
    }
    fn digest(&self, file: &mut fs::File) -> Result<String> {
        file.rewind().map_err(|_| BrowseError::ReadFailed)?;
        let size = file.metadata().map_err(|_| BrowseError::ReadFailed)?.len();
        source_digest(file.take(size), || self.read.authorized())
            .map_err(|_| BrowseError::ReadFailed.into())
    }
    fn check(&self) -> Result<()> {
        if !self.read.authorized() || self.stamp != self.read.stamp(&self.target.rel_path)? {
            return Err(changed());
        }
        Ok(())
    }
}
impl Desktop {
    pub fn hub_excerpt_pin(&self, s: &str, input: Input, guard: HubWriteGuard) -> Result<HubState> {
        let t = &input.source.target;
        if t.kind != TargetKind::File
            || t.space_id != guard.space_id
            || t.project_id != input.project_id
            || input.source.catalog_revision.is_empty()
            || input.excerpt.chars().count() > 4096
            || input.excerpt.contains('\0')
            || !Uuid::parse_str(&input.card_id)
                .is_ok_and(|id| !id.is_nil() && id.to_string() == input.card_id)
            || validate_anchor(&input.anchor).is_err()
        {
            return Err(invalid());
        }
        let already = {
            let (_inner, space) = self.active_space_for_write(s)?;
            if space != guard.space_id {
                return Err(WorkspaceError::StaleSession.into());
            }
            self.load_hub_state_raw(&space)?
                .operations
                .contains_key(&guard.operation_id)
        };
        // 在会话锁外完成解析，上次已落盘的同键请求直接交统一回执检查。
        let prepared = if already {
            None
        } else {
            let source = Source::open(
                self,
                s,
                t,
                guard.expected_revision,
                Some(&input.source.catalog_revision),
            )?;
            if source.version != input.source_version {
                return Err(changed());
            }
            let mut file = source.file(self, s)?;
            source.validate(&mut file, &input.anchor, &input.excerpt, input.text_offset)?;
            let sha256 = source.digest(&mut file)?;
            Some((source, sha256))
        };
        self.guarded_hub_write(
            s,
            guard,
            "excerpt.pin",
            input,
            |_, _| Ok(vec![]),
            |st, i, pending| {
                let (source, sha256) = prepared.ok_or_else(changed)?;
                let p = unique_target(st.projects.iter().filter(|p| p.id == i.project_id))?;
                if st.excerpts.contains_key(&i.card_id)
                    || p.canvas_meta.free_cards.iter().any(|c| c.id == i.card_id)
                {
                    return Err(invalid());
                }
                let mut meta = p.canvas_meta.clone();
                let now = now_ms();
                let image = if let Some(url) = i.image_data_url {
                    let bytes = canvas::images::upload(&url)?;
                    let pending_image = self
                        .excerpt_scope(
                            &st.space_id,
                            &i.project_id,
                            &format!("excerpt/{}", i.card_id),
                        )
                        .stage(&bytes)
                        .map_err(|_| WorkspaceError::StorageError)?;
                    let id = pending_image.id().to_owned();
                    pending.images.push(pending_image);
                    Some(id)
                } else {
                    None
                };
                meta.free_cards.push(HubCanvasFreeCard {
                    id: i.card_id.clone(),
                    kind: "excerpt".into(),
                    x: i.x,
                    y: i.y,
                    created_at: now,
                    ..Default::default()
                });
                pending
                    .history
                    .advance(self, s, st, &i.project_id, &mut meta)?;
                source.check()?;
                let format = source.format();
                pending.proofs.push(source.proof);
                st.excerpts.insert(
                    i.card_id.clone(),
                    Record {
                        projection_version: 1,
                        format,
                        source: i.source.target,
                        file_key: source.stamp.key.ok_or_else(changed)?,
                        captured_at: now,
                        captured_version: source.version,
                        anchor: serde_json::to_value(i.anchor).map_err(|_| invalid())?,
                        excerpt: i.excerpt,
                        text_offset: i.text_offset,
                        sha256,
                        image,
                    },
                );
                let p = unique_target(st.projects.iter_mut().filter(|p| p.id == i.project_id))?;
                p.canvas_meta = meta;
                p.updated_at = now;
                Ok(Some(activity::Change {
                    object_kind: "canvas",
                    object_id: i.card_id,
                    project_id: Some(i.project_id),
                    reason: "canvas.excerpt.pinned",
                }))
            },
        )
    }
    fn excerpt_scope<'a>(
        &'a self,
        space: &'a str,
        project: &'a str,
        card: &'a str,
    ) -> ImageScope<'a> {
        ImageScope {
            root: &self.root,
            space,
            project,
            card,
        }
    }
    pub fn hub_excerpt_read(&self, s: &str, q: Query) -> Result<Reply> {
        let record = {
            let mut inner = self.active(s)?;
            if inner.store()?.current()?.active_id != q.space_id {
                return Err(WorkspaceError::StaleSession.into());
            }
            let mut state = self.load_hub_state_raw(&q.space_id)?;
            if state.revision != q.expected_revision {
                return Err(WorkspaceError::StaleRevision.into());
            }
            let project = unique_target(state.projects.iter().filter(|p| p.id == q.project_id))?;
            let card = unique_target(
                project
                    .canvas_meta
                    .free_cards
                    .iter()
                    .filter(|c| c.id == q.card_id && c.kind == "excerpt"),
            )?;
            let Some(r) = state.excerpts.remove(&q.card_id) else {
                return Ok(blank("unavailable"));
            };
            if r.source.space_id != q.space_id
                || r.source.project_id != q.project_id
                || r.captured_at != card.created_at
                || state
                    .canvas_binding(&q.project_id, &r.source.folder_id)
                    .is_none()
                || project
                    .canvas_meta
                    .node_styles
                    .get(&format!("card:{}", q.card_id))
                    .is_some_and(|x| x.hidden)
            {
                return Ok(blank("unavailable"));
            }
            r
        };
        let source = match Source::open(self, s, &record.source, q.expected_revision, None) {
            Ok(source) if source.stamp.key.as_ref() == Some(&record.file_key) => source,
            Ok(_)
            | Err(Error::Query {
                code: "NOT_FOUND" | "AMBIGUOUS",
            }) => return Ok(blank("missing")),
            Err(e @ Error::Workspace(_)) => return Err(e),
            Err(_) => return Ok(blank("unavailable")),
        };
        // 老版 Word 依赖最后渲染分页，OFD 按文件名排序。字节相同也不能推断旧页号。
        let old_doc = matches!(
            record.format.as_str(),
            "doc" | "dot" | "wps" | "wpt" | "rtf" | "docx" | "docm" | "dotx" | "ofd"
        ) && record.projection_version != 1;
        let wrong_slide = matches!(
            record.format.as_str(),
            "ppt" | "pptx" | "pptm" | "pps" | "ppsx" | "pot" | "dps" | "dpt"
        ) && record.anchor["type"] != "slideIndex";
        let wrong_drawing = matches!(record.format.as_str(), "dwg" | "dxf")
            && record.anchor["type"] != "cadCoordLayer";
        let mut current = !old_doc
            && !wrong_drawing
            && !wrong_slide
            && source.format() == record.format
            && (source.version == record.captured_version
                || source.digest(&mut source.file(self, s)?)? == record.sha256);
        // 旧版本在容器时长未知时曾允许钉选。即使文件字节未变，也须核实锚点再允许回跳。
        if current && record.anchor["type"] == "mediaTimeRange" {
            current = match serde_json::from_value(record.anchor.clone()) {
                Ok(SourceAnchor::MediaTimeRange { start_ms, end_ms }) => {
                    source.media_range(&mut source.file(self, s)?, start_ms, end_ms)
                }
                _ => false,
            };
        }
        let image_data_url = if let Some(id) = record.image {
            let bytes = self
                .excerpt_scope(
                    &q.space_id,
                    &q.project_id,
                    &format!("excerpt/{}", q.card_id),
                )
                .read(&id)
                .map_err(|_| Error::Query { code: "NOT_FOUND" })?;
            let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                "png"
            } else if bytes.starts_with(b"\xff\xd8") {
                "jpeg"
            } else {
                return Err(invalid());
            };
            Some(format!(
                "data:image/{mime};base64,{}",
                BASE64_STANDARD.encode(bytes)
            ))
        } else {
            None
        };
        let mut inner = source.read.finish(self)?;
        source.proof.verify(self, s, &mut inner)?;
        source.check()?;
        Ok(Reply {
            status: if current { "current" } else { "changed" },
            source_version: current.then_some(source.version),
            target: current.then_some(source.target),
            evidence: Some(Evidence {
                captured_at: record.captured_at,
                captured_version: record.captured_version,
                sha256: record.sha256,
                excerpt: record.excerpt,
                text_offset: record.text_offset,
                anchor: record.anchor,
                image_data_url,
            }),
        })
    }
}
