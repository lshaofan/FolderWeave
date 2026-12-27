use super::*;

fn bounds(n: &Node) -> Option<[f64; 4]> {
    let at = n.first("xfrm")?;
    let off = at.child("off")?;
    let ext = at.child("ext")?;
    Some([
        off.num("x")?,
        off.num("y")?,
        ext.num("cx")?.max(600.),
        ext.num("cy")?.max(600.),
    ])
}

fn project(p: &mut Package, n: &Node, links: &Links, size: [f64; 2]) -> Option<Element> {
    let [w, h] = size;
    let title = n
        .first("ph")
        .is_some_and(|ph| matches!(ph.attr("type"), "title" | "ctrTitle"));
    let rect = bounds(n).unwrap_or(if title {
        [w * 0.05, h * 0.04, w * 0.9, h * 0.18]
    } else {
        [w * 0.05, h * 0.25, w * 0.9, h * 0.65]
    });
    let mut e = positioned("text", rect, size)?;
    if let Some(pic) = n.first("blip") {
        e.kind = "image".into();
        e.image_data_url = p.picture(links.get(pic.attr("r:embed"))?)?;
    } else if let Some(table) = n.first("tbl") {
        e.kind = "table".into();
        e.rows = table.table();
    } else {
        e.text = n
            .all("p")
            .into_iter()
            .map(|a| a.joined("t"))
            .collect::<Vec<_>>()
            .join("\n");
        if e.text.trim().is_empty() {
            e.kind = if n.name == "cxnSp" { "line" } else { "rect" }.into();
        }
        if let Some(f) = n.child("spPr").and_then(|s| s.child("solidFill")) {
            e.fill = f.color();
        }
        let font = n.first("rPr").or_else(|| n.first("defRPr"));
        if let Some(f) = font {
            e.bold = Some(matches!(f.attr("b"), "1" | "true"));
            e.color = f.color();
        }
        e.font_size = Some(
            font.and_then(|f| f.num("sz"))
                .map(|n| (n / 75.).round().clamp(6., 160.) as u32)
                .unwrap_or(if title { 36 } else { 22 }),
        );
        e.align = match n.first("pPr").map(|f| f.attr("algn")) {
            Some("ctr") => "center",
            Some("r") => "right",
            None if title => "center",
            _ => "left",
        }
        .into();
    }
    Some(e)
}

pub(super) fn parse(p: &mut Package) -> Option<Document> {
    let order = crate::documents::presentation_order(&mut p.zip, 4 * 1024 * 1024)?;
    let presentation = p.node("ppt/presentation.xml")?;
    let s = presentation.first("sldSz");
    let w = s.and_then(|n| n.num("cx")).unwrap_or(9144000.);
    let h = s.and_then(|n| n.num("cy")).unwrap_or(5143500.);
    if !(10000.0..=100_000_000.).contains(&w) || !(10000.0..=100_000_000.).contains(&h) {
        return None;
    }
    let mut pages = vec![];
    let total = presentation.first("sldIdLst")?.all("sldId").len();
    for part in order {
        let n = p.node(&part)?;
        let links = p.links(&part)?;
        let mut page = Page {
            page: pages.len() + 1,
            width: (w / 9525.).round() as u32,
            height: (h / 9525.).round() as u32,
            ..Default::default()
        };
        let tree = n.first("spTree").unwrap_or(&n);
        page.text = tree
            .all("t")
            .iter()
            .map(|t| t.value.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        for shape in tree
            .children
            .iter()
            .filter(|s| matches!(s.name.as_str(), "sp" | "pic" | "graphicFrame" | "cxnSp"))
            .take(1024)
        {
            if let Some(e) = project(p, shape, &links, [w, h]) {
                page.elements.push(e);
            }
        }
        // 分组变换或缺失的文本框不能只显示其余元素，否则会掩盖整段内容。
        let shown = page
            .elements
            .iter()
            .map(|e| {
                if e.kind == "table" {
                    e.rows.iter().flatten().cloned().collect::<String>()
                } else {
                    e.text.clone()
                }
            })
            .collect::<String>();
        let plain = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        if plain(&shown) != plain(&page.text)
            || tree.first("grpSp").is_some()
            || tree.children.len() > 1026
        {
            page.elements.clear();
        }
        pages.push(page);
    }
    let mut d = Document::pages(pages)?;
    d.page_count = Some(total);
    Some(d)
}
