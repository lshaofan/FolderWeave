use super::*;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PageQuery {
    space_id: String,
    project_id: String,
    folder_id: String,
    stable_id: String,
    catalog_revision: String,
    expected_revision: u64,
    source_version: String,
    page: u32,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    page: u32,
    page_count: u32,
    image_data_url: String,
}
fn unavailable() -> Error {
    Error::Query {
        code: "PDF_PAGE_UNAVAILABLE",
    }
}
impl Desktop {
    pub fn hub_excerpt_pdf_page(&self, s: &str, q: PageQuery) -> Result<Page> {
        if q.page == 0 || q.catalog_revision.is_empty() {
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
        if source.format() != "pdf" {
            return Err(invalid());
        }
        let (page_count, bytes) = source.pdf(&mut source.file(self, s)?, q.page, true)?;
        let image_data_url = format!("data:image/png;base64,{}", BASE64_STANDARD.encode(bytes));
        let mut inner = source.read.finish(self)?;
        source.proof.verify(self, s, &mut inner)?;
        source.check()?;
        Ok(Page {
            page: q.page,
            page_count,
            image_data_url,
        })
    }
}

impl Source {
    pub(super) fn pdf(
        &self,
        file: &mut fs::File,
        page: u32,
        render: bool,
    ) -> Result<(u32, Vec<u8>)> {
        let size = file.metadata().map_err(|_| BrowseError::ReadFailed)?.len();
        if !(8..=64 * 1024 * 1024).contains(&size) {
            return Err(unavailable());
        }
        file.rewind().map_err(|_| BrowseError::ReadFailed)?;
        let mut bytes = vec![0; size as usize];
        for chunk in bytes.chunks_mut(128 * 1024) {
            if !self.read.authorized() {
                return Err(BrowseError::AccessDenied.into());
            }
            file.read_exact(chunk)
                .map_err(|_| BrowseError::ReadFailed)?;
        }
        if !bytes.starts_with(b"%PDF-")
            || !bytes[bytes.len().saturating_sub(1024)..]
                .windows(5)
                .any(|s| s == b"%%EOF")
        {
            return Err(unavailable());
        }
        render_page(&bytes, page, render)
    }
}
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn render_page(bytes: &[u8], page: u32, render: bool) -> Result<(u32, Vec<u8>)> {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn FWExcerptPDF(
            bytes: *const u8,
            length: usize,
            index: u32,
            count: *mut u32,
            output: *mut u8,
            capacity: usize,
        ) -> usize;
    }
    let mut count = 0;
    let mut png = if render {
        vec![0; 12 * 1024 * 1024]
    } else {
        vec![]
    };
    let output = if render {
        png.as_mut_ptr()
    } else {
        std::ptr::null_mut()
    };
    // SAFETY: 输入和输出缓冲区在同步调用期间保持固定，原生层按容量拷贝，不保留指针。
    let n = unsafe {
        FWExcerptPDF(
            bytes.as_ptr(),
            bytes.len(),
            page,
            &mut count,
            output,
            png.len(),
        )
    };
    if count != 0 && page > count {
        return Err(invalid());
    }
    if n == 0 || (render && n > png.len()) {
        return Err(unavailable());
    }
    png.truncate(n);
    Ok((count, png))
}
#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
fn render_page(_: &[u8], _: u32, _: bool) -> Result<(u32, Vec<u8>)> {
    Err(unavailable())
}
