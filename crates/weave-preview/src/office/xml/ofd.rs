use super::*;
fn rect(text: &str) -> Option<[f64; 4]> {
    let mut parts = text.split_whitespace();
    let mut next = || parts.next()?.parse::<f64>().ok().filter(|n| n.is_finite());
    Some([next()?, next()?, next()?, next()?])
}

pub(super) fn parse(p: &mut Package) -> Option<Document> {
    let path = internal("", p.node("OFD.xml")?.first("DocRoot")?.value.trim())?;
    let document = p.node(&path)?;
    let default = document.first("PhysicalBox").and_then(|n| rect(&n.value));
    let mut pictures = BTreeMap::new();
    for part in ["PublicRes", "DocumentRes"] {
        let Some(res) = document
            .first(part)
            .and_then(|n| internal(&path, n.value.trim()))
        else {
            continue;
        };
        if let Some(resources) = p.node(&res) {
            let dir = resources.attr("BaseLoc").trim_end_matches('/');
            for media in resources.all("MultiMedia") {
                if let Some(file) = media
                    .first("MediaFile")
                    .filter(|_| media.attr("Type") == "Image")
                {
                    let target = if dir.is_empty() {
                        file.value.trim().into()
                    } else {
                        format!("{dir}/{}", file.value.trim())
                    };
                    if let Some(item) = internal(&res, &target) {
                        pictures.insert(media.attr("ID").to_owned(), item);
                    }
                }
            }
        }
    }
    let mut pages = vec![];
    let entries = document.first("Pages")?.all("Page");
    let total = entries.len();
    for entry in entries.into_iter().take(200) {
        let xml = p.node(&internal(&path, entry.attr("BaseLoc"))?)?;
        let [x0, y0, w, h] = xml
            .first("PhysicalBox")
            .and_then(|n| rect(&n.value))
            .or(default)
            .unwrap_or([0., 0., 210., 297.]);
        if !(1.0..=3000.).contains(&w) || !(1.0..=3000.).contains(&h) {
            return None;
        }
        let mut page = Page {
            page: pages.len() + 1,
            width: (w * 96. / 25.4).round() as u32,
            height: (h * 96. / 25.4).round() as u32,
            ..Default::default()
        };
        for n in xml.all("Layer").iter().flat_map(|n| &n.children).take(4096) {
            let text = n.joined("TextCode");
            if !text.is_empty() {
                if !page.text.is_empty() {
                    page.text.push('\n');
                }
                page.text.push_str(&text);
            }
            let Some([x, y, width, height]) = rect(n.attr("Boundary")) else {
                continue;
            };
            let Some(mut e) = positioned("text", [x - x0, y - y0, width, height], [w, h]) else {
                continue;
            };
            match n.name.as_str() {
                "TextObject" => {
                    e.text = text;
                    e.font_size = n
                        .num("Size")
                        .map(|s| (s * 96. / 25.4).round().clamp(6., 144.) as u32);
                }
                "ImageObject" => {
                    let Some(url) = pictures
                        .get(n.attr("ResourceID"))
                        .and_then(|item| p.picture(item))
                    else {
                        continue;
                    };
                    e.kind = "image".into();
                    e.image_data_url = url;
                }
                _ => continue,
            }
            page.elements.push(e);
        }
        pages.push(page);
    }
    let mut d = Document::pages(pages)?;
    d.page_count = Some(total);
    Some(d)
}
