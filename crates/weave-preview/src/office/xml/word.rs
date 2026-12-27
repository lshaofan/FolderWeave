use super::*;

// 仅按可核实的分页符分段。行高为静态估算，不能凭估算添加用作回跳的页号。
struct Layout {
    width: f64,
    height: f64,
    left: f64,
    top: f64,
    line_width: f64,
    header: String,
    footer: String,
}
impl Layout {
    fn init(p: &mut Package, doc: &Node, links: &Links) -> Self {
        let dim = doc.first("pgSz");
        let margin = doc.first("pgMar");
        let width = dim
            .and_then(|n| n.num("w"))
            .map(|n| n / 15.)
            .unwrap_or(794.)
            .clamp(160., 5000.);
        let height = dim
            .and_then(|n| n.num("h"))
            .map(|n| n / 15.)
            .unwrap_or(1123.)
            .clamp(160., 5000.);
        let edge = |key: &str, max: f64| {
            margin
                .and_then(|n| n.num(key))
                .map(|n| n / 15.)
                .unwrap_or(80.)
                .clamp(0., max * 0.4)
        };
        let left = edge("left", width);
        let mut part = |key: &str| {
            doc.all(key)
                .into_iter()
                .find(|n| n.attr("type") == "default")
                .and_then(|n| links.get(n.attr("r:id")))
                .and_then(|name| p.node(name))
                .map(visible)
                .map(|n| n.joined("t").chars().take(1024).collect())
                .unwrap_or_default()
        };
        Self {
            width,
            height,
            left,
            top: edge("top", height),
            line_width: width - left - edge("right", width),
            header: part("headerReference"),
            footer: part("footerReference"),
        }
    }
    fn page(&self, num: usize) -> Page {
        let mut page = Page {
            page: num,
            width: self.width as u32,
            height: self.height as u32,
            ..Default::default()
        };
        for (line, y) in [
            (&self.header, self.top * 0.35),
            (&self.footer, self.height - 46.),
        ] {
            if let Some(mut e) = self
                .item("text", y, self.line_width, 24.)
                .filter(|_| !line.is_empty())
            {
                e.text = line.clone();
                e.font_size = Some(13);
                page.elements.push(e);
            }
        }
        page
    }
    fn item(&self, kind: &str, y: f64, w: f64, h: f64) -> Option<Element> {
        positioned(kind, [self.left, y, w, h], [self.width, self.height])
    }
}
// 各读取入口共用同一个已过滤的树，避免文字与图像、页眉、表格的修订视图不同。
fn visible(mut root: Node) -> Node {
    fn filter(n: &mut Node) {
        n.children.retain(|c| {
            if c.name == "tr" && c.child("trPr").and_then(|pr| pr.child("del")).is_some() {
                return false;
            }
            !matches!(
                c.name.as_str(),
                "del" | "moveFrom" | "instrText" | "delText" | "delInstrText"
            ) && !(c.name == "r"
                && c.child("rPr")
                    .and_then(|p| p.child("vanish"))
                    .is_some_and(|v| !matches!(v.attr("val"), "0" | "false" | "off")))
        });
        for c in &mut n.children {
            filter(c);
        }
    }
    filter(&mut root);
    root
}
fn paragraph(n: &Node, parts: &mut Vec<String>) {
    match n.name.as_str() {
        "del" | "moveFrom" | "instrText" | "drawing" => {}
        "t" => parts.last_mut().unwrap().push_str(&n.value),
        "br" if n.attr("type") == "page" => parts.push(String::new()),
        "br" | "cr" => parts.last_mut().unwrap().push('\n'),
        "tab" => parts.last_mut().unwrap().push('\t'),
        _ => {
            for child in &n.children {
                paragraph(child, parts);
            }
        }
    }
}
fn append(page: &mut Page, text: &str) {
    if !page.text.is_empty() {
        page.text.push('\n');
    }
    page.text.push_str(text);
}
pub(super) fn parse(p: &mut Package) -> Option<Document> {
    let doc = visible(p.node("word/document.xml")?);
    let links = p.links("word/document.xml")?;
    let body = doc.first("body")?;
    let layout = Layout::init(p, body, &links);
    let mut pages = vec![];
    let mut page = layout.page(1);
    let mut y = layout.top;
    let mut overflow = false;
    let mut incomplete = false;
    for node in &body.children {
        if node.name == "tbl" {
            let mut rows = vec![];
            for row in node.all("tr") {
                let cells: Vec<_> = row.all("tc").into_iter().map(|c| c.joined("t")).collect();
                overflow |= cells.len() > 32;
                rows.push(cells);
            }
            overflow |= rows.len() > 100;
            let h = rows.len() as f64 * 32.;
            for row in &rows {
                append(&mut page, &row.join("\t"));
            }
            if let Some(mut e) = layout.item("table", y, layout.line_width, h) {
                e.rows = rows;
                page.elements.push(e);
            }
            y += h + 8.;
        } else if node.name == "p" {
            let mut parts = vec![String::new()];
            paragraph(node, &mut parts);
            let before = node
                .first("pageBreakBefore")
                .is_some_and(|p| !matches!(p.attr("val"), "0" | "false" | "off"));
            for (i, line) in parts.iter().enumerate() {
                if i > 0 || (before && !page.text.is_empty()) {
                    if pages.len() >= 199 {
                        return None;
                    }
                    pages.push(page);
                    page = layout.page(pages.len() + 1);
                    y = layout.top;
                }
                if line.is_empty() {
                    continue;
                }
                append(&mut page, line);
                let heading = node.first("pStyle").is_some_and(|n| {
                    n.attr("val").starts_with("Heading") || n.attr("val") == "Title"
                });
                let font = node
                    .first("sz")
                    .and_then(|n| n.num("val"))
                    .map(|n| (n * 2. / 3.).clamp(6., 144.))
                    .unwrap_or(if heading { 24. } else { 16. });
                let h = line
                    .lines()
                    .map(|l| ((l.chars().count() as f64 * font / layout.line_width).ceil()).max(1.))
                    .sum::<f64>()
                    * font
                    * 1.5;
                if let Some(mut e) = layout.item("text", y, layout.line_width, h) {
                    e.text = line.clone();
                    e.font_size = Some(font.round() as u32);
                    e.bold = Some(
                        heading
                            || node
                                .first("b")
                                .is_some_and(|n| !matches!(n.attr("val"), "false" | "0")),
                    );
                    e.align = match node.first("jc").map(|n| n.attr("val")) {
                        Some("center") => "center",
                        Some("right" | "end") => "right",
                        _ => "left",
                    }
                    .into();
                    if let Some(c) = node
                        .first("color")
                        .map(|n| n.attr("val"))
                        .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                    {
                        e.color = format!("#{}", c.to_ascii_uppercase());
                    }
                    page.elements.push(e);
                }
                y += h + 8.;
            }
            for pic in node.all("drawing") {
                let Some(data) = pic
                    .first("blip")
                    .and_then(|n| links.get(n.attr("r:embed")))
                    .and_then(|item| p.picture(item))
                else {
                    incomplete = true;
                    continue;
                };
                let dim = pic.first("extent");
                let w = dim.and_then(|n| n.num("cx")).unwrap_or(2_742_000.) / 9525.;
                let h = dim.and_then(|n| n.num("cy")).unwrap_or(1_828_000.) / 9525.;
                let scale = (layout.line_width / w).min(1.);
                if let Some(mut e) = layout.item("image", y, w * scale, h * scale) {
                    e.image_data_url = data;
                    page.elements.push(e);
                }
                y += h * scale + 8.;
            }
        }
        if y > layout.height - 36. {
            overflow = true;
        }
    }
    pages.push(page);
    if overflow {
        // 超出估算的版心时保留完整正文，不能让后续段落在静态页面上悄然消失。
        for page in &mut pages {
            page.elements.clear();
        }
    }
    let mut d = Document::pages(pages)?;
    d.warnings
        .push("按文档显式分页，行距和换行仅供参考。".into());
    if incomplete {
        d.warnings.push("部分图片未显示，未加载外部资源。".into());
    }
    Some(d)
}

#[cfg(test)]
mod tests;
