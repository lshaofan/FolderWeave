use super::*;
fn rectangle(x: f64, y: f64, w: f64, h: f64) -> bool {
    x + w <= 1.0 + f64::EPSILON && y + h <= 1.0 + f64::EPSILON
}
fn cell(s: &str) -> Option<(usize, usize)> {
    let at = s.find(|c: char| c.is_ascii_digit())?;
    let col = s.as_bytes()[..at].iter().fold(0, |v, ch| {
        v * 26 + usize::from(ch.to_ascii_uppercase() - b'A' + 1)
    });
    Some((s[at..].parse().ok()?, col))
}
fn range(rows: &[Vec<String>], start: &str, end: &str) -> bool {
    let (Some((r, c)), Some((rr, cc))) = (cell(start), cell(end)) else {
        return false;
    };
    r <= rr && c <= cc && rr <= rows.len() && rows.iter().any(|row| row.len() >= cc)
}
impl Source {
    pub(super) fn media_range(&self, file: &mut fs::File, start: u64, end: u64) -> bool {
        end > start
            && end <= 7 * 24 * 3600 * 1000
            && weave_preview::media::checked_duration_ms(file, || self.read.authorized())
                .is_some_and(|duration| end <= duration)
    }

    pub(super) fn validate(
        &self,
        file: &mut fs::File,
        anchor: &SourceAnchor,
        excerpt: &str,
        text_offset: Option<u32>,
    ) -> Result<()> {
        use SourceAnchor::*;
        if text_offset.is_some() && (!matches!(anchor, CodeLineRange { .. }) || excerpt.is_empty())
        {
            return Err(invalid());
        }
        let preview = Desktop::read_file_preview(
            &self.read,
            self.target.rel_path.clone(),
            file.try_clone().map_err(|_| BrowseError::ReadFailed)?,
            &self.stamp,
        )?;
        let page_exists = |n: u32| preview.pages.iter().any(|p| p.page == n as usize);
        let ok = match anchor {
            PdfPageRect {
                page,
                x,
                y,
                width,
                height,
            } if rectangle(*x, *y, *width, *height) => match preview.kind.as_str() {
                "pdf" => {
                    self.pdf(file, *page, false)?;
                    true
                }
                "document"
                    if !matches!(
                        preview.ext.as_str(),
                        "ppt" | "pptx" | "pptm" | "pps" | "ppsx" | "pot" | "dps" | "dpt"
                    ) =>
                {
                    page_exists(*page)
                }
                _ => false,
            },
            CadCoordLayer {
                layer,
                x,
                y,
                space,
                hidden_layers,
                ..
            } if preview.kind == "cad" => {
                use weave_preview::cad::CadSpace;
                let mut doc = preview.cad.ok_or_else(invalid)?;
                let which = match space.as_deref() {
                    None | Some("model") => CadSpace::Model,
                    Some("layout") => CadSpace::Layout,
                    _ => return Err(invalid()),
                };
                if let Some(hidden) = hidden_layers {
                    let layers = doc
                        .layers
                        .iter()
                        .map(|l| &l.name)
                        .collect::<std::collections::HashSet<_>>();
                    if hidden.iter().any(|l| !layers.contains(l)) {
                        return Err(invalid());
                    }
                }
                doc.set_space(which);
                for state in &mut doc.layers {
                    state.visible = true;
                }
                let bounds = doc.bounds();
                doc.entities
                    .iter()
                    .any(|e| e.space() == which && e.layer() == layer)
                    && (bounds.min_x..=bounds.max_x).contains(x)
                    && (bounds.min_y..=bounds.max_y).contains(y)
            }
            ImageRect {
                x,
                y,
                width,
                height,
            } => preview.kind == "image" && rectangle(*x, *y, *width, *height),
            SheetCellRange {
                sheet,
                start_cell,
                end_cell,
            } if preview.kind == "table" => {
                if preview.sheets.is_empty() {
                    sheet == "Sheet1" && range(&preview.rows, start_cell, end_cell)
                } else {
                    let rows = unique_target(preview.sheets.iter().filter(|s| s.name == *sheet))?;
                    range(&rows.rows, start_cell, end_cell)
                }
            }
            SlideIndex { slide } => {
                matches!(
                    preview.ext.as_str(),
                    "pptx" | "ppt" | "pptm" | "pps" | "ppsx" | "pot" | "dps" | "dpt"
                ) && page_exists(*slide)
            }
            MediaTimeRange { start_ms, end_ms }
                if matches!(preview.kind.as_str(), "audio" | "video") =>
            {
                self.media_range(file, *start_ms, *end_ms)
            }
            CodeLineRange {
                start_line,
                end_line,
            } => preview.text.as_ref().is_some_and(|text| {
                let lines: Vec<_> = text.lines().collect();
                let Some(range) = lines.get((*start_line - 1) as usize..*end_line as usize) else {
                    return false;
                };
                let selected = range.join("\n");
                let fragment = excerpt.replace("\r\n", "\n");
                match text_offset {
                    None => selected.contains(&fragment),
                    Some(offset) => {
                        // WebKit 的 Range 用 UTF-16 计数。只接受落在完整字符起点且逐字一致的片段。
                        let mut units = 0;
                        selected.char_indices().any(|(index, c)| {
                            let found = units == offset as usize
                                && selected[index..].starts_with(&fragment);
                            units += c.len_utf16();
                            found
                        })
                    }
                }
            }),
            MarkdownHeading {
                heading,
                paragraph_index,
            } if preview.kind == "markdown" => preview.text.as_ref().is_some_and(|text| {
                text.split("\n\n")
                    .nth(*paragraph_index as usize)
                    .is_some_and(|p| p.trim().trim_start_matches('#').trim() == heading)
            }),
            _ => false,
        };
        if !ok {
            return Err(invalid());
        }
        Ok(())
    }
}
