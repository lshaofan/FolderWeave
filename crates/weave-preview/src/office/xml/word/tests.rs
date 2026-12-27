use super::*;
use std::io::Write;
fn document(body: &str, header: &str) -> Document {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let content = format!(
        r#"<w:document><w:body>{body}<w:sectPr><w:headerReference w:type="default" r:id="h"/><w:footerReference w:type="default" r:id="h"/></w:sectPr></w:body></w:document>"#
    );
    let hdr = format!("<w:hdr>{header}</w:hdr>");
    for (name,data) in [
        ("word/document.xml",content.as_bytes()),
        ("word/_rels/document.xml.rels",br#"<Relationships><Relationship Id="h" Target="header1.xml"/><Relationship Id="p" Target="media/p.png"/></Relationships>"#),
        ("word/header1.xml",hdr.as_bytes())
    ]{
        z.start_file(name,zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(data).unwrap();
    }
    z.start_file("word/media/p.png", zip::write::SimpleFileOptions::default())
        .unwrap();
    z.write_all(&STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=").unwrap()).unwrap();
    crate::office::parse("docx", &z.finish().unwrap().into_inner()).unwrap()
}
#[test]
fn filtered_word_runs_cover_headers_tables_and_images() {
    let pic = r#"<w:drawing><a:blip r:embed="p"/></w:drawing>"#;
    let runs = format!(
        r#"<w:p><w:del><w:r><w:t>机密1</w:t>{pic}</w:r></w:del><w:moveFrom><w:r><w:t>机密2</w:t>{pic}</w:r></w:moveFrom><w:r><w:rPr><w:vanish/></w:rPr><w:t>机密3</w:t>{pic}</w:r><w:r><w:rPr><w:vanish w:val="0"/></w:rPr><w:t>可见</w:t>{pic}</w:r></w:p>"#
    );
    let d = document(
        &format!("{runs}<w:tbl><w:tr><w:tc>{runs}</w:tc></w:tr></w:tbl>"),
        &runs,
    );
    assert!(!serde_json::to_string(&d).unwrap().contains("机密"));
    let p = &d.pages[0];
    assert!(p.text.starts_with("可见"));
    assert_eq!(p.elements.iter().filter(|e| e.kind == "image").count(), 1);
    assert_eq!(p.elements.iter().filter(|e| e.text == "可见").count(), 3);
}
#[test]
fn word_tables_beyond_layout_limits_keep_the_last_text() {
    let cell = "<w:tc><w:p><w:r><w:t>原值</w:t></w:r></w:p></w:tc>";
    for extra in [
        format!("<w:tr>{cell}</w:tr>").repeat(100) + "<w:tr>",
        format!("<w:tr>{}", cell.repeat(32)),
    ] {
        let doc = document(
            &format!(
                "<w:tbl>{extra}{}</w:tr></w:tbl>",
                cell.replace("原值", "最后一格")
            ),
            "",
        );
        assert!(doc.pages[0].text.contains("最后一格"));
        assert!(doc.pages[0].elements.is_empty());
    }
}

#[test]
fn rows28_deleted_table_row_propagates_to_body_and_header() {
    let table = r#"<w:tbl><w:tr><w:trPr><w:del w:id="88"/></w:trPr><w:tc><w:p><w:r><w:t>已删除款项</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:p><w:r><w:t>核定款项</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#;
    let d = document(table, table);
    let json = serde_json::to_string(&d).unwrap();
    assert!(!json.contains("已删除款项"));
    assert!(d.pages[0].text.contains("核定款项"));
}
