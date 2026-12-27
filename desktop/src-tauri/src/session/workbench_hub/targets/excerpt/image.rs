//! 大图裁剪不依赖全局协议跨域。只给核验过的原件返回一帧可由画布安全读取的像素。
use super::*;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    space_id: String,
    project_id: String,
    folder_id: String,
    stable_id: String,
    catalog_revision: String,
    expected_revision: u64,
    source_version: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    image_data_url: String,
}
fn unavailable() -> Error {
    Error::Query {
        code: "IMAGE_UNAVAILABLE",
    }
}
impl Desktop {
    pub fn hub_excerpt_image(&self, s: &str, q: Query) -> Result<Reply> {
        if q.catalog_revision.is_empty() {
            return Err(invalid());
        }
        let t = TodoTarget {
            space_id: q.space_id,
            project_id: q.project_id,
            folder_id: q.folder_id,
            stable_id: q.stable_id,
            kind: TargetKind::File,
        };
        let source = Source::open(self, s, &t, q.expected_revision, Some(&q.catalog_revision))?;
        if source.version != q.source_version {
            return Err(changed());
        }
        let ext = source.format();
        let format = match ext.as_str() {
            "jpeg" | "jpg" => "jpeg",
            "png" => "png",
            "webp" => "webp",
            _ => return Err(unavailable()),
        };
        let mut f = source.file(self, s)?;
        let size = f.metadata().map_err(|_| BrowseError::ReadFailed)?.len();
        if !(8..=64 * 1024 * 1024).contains(&size) {
            return Err(unavailable());
        }
        let mut data = vec![0; size as usize];
        for chunk in data.chunks_mut(128 * 1024) {
            if !source.read.authorized() {
                return Err(BrowseError::AccessDenied.into());
            }
            f.read_exact(chunk).map_err(|_| BrowseError::ReadFailed)?;
        }
        let meta = weave_preview::media::inspect_image_header(&data).map_err(|_| unavailable())?;
        if meta.format != format || u64::from(meta.width) * u64::from(meta.height) > 100_000_000 {
            return Err(unavailable());
        }
        source.check()?;
        let image_data_url = render(&data, format)?;
        let mut inner = source.read.finish(self)?;
        source.proof.verify(self, s, &mut inner)?;
        source.check()?;
        Ok(Reply { image_data_url })
    }
}
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn render(data: &[u8], _: &str) -> Result<String> {
    #[link(name = "ImageIO", kind = "framework")]
    unsafe extern "C" {
        fn FWExcerptBitmap(bytes: *const u8, length: usize, out: *mut u8, capacity: usize)
            -> usize;
    }
    let mut png = vec![0; 24 * 1024 * 1024];
    // SAFETY: 原生函数仅同步解码受限缓冲区，输出实际字节数不超过传入容量，不保留指针。
    let n = unsafe { FWExcerptBitmap(data.as_ptr(), data.len(), png.as_mut_ptr(), png.len()) };
    if n == 0 || n > png.len() {
        return Err(unavailable());
    }
    Ok(format!(
        "data:image/png;base64,{}",
        BASE64_STANDARD.encode(&png[..n])
    ))
}
#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
fn render(data: &[u8], format: &str) -> Result<String> {
    if data.len() > 16 * 1024 * 1024 || !matches!(format, "png" | "jpeg") {
        return Err(unavailable());
    }
    Ok(format!(
        "data:image/{format};base64,{}",
        BASE64_STANDARD.encode(data)
    ))
}
