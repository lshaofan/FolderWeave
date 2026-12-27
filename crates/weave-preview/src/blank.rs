//! 本地新建使用的最小空白 Office Open XML 文档。
use std::io::{Cursor, Write};
use zip::{result::ZipResult, write::SimpleFileOptions, CompressionMethod, ZipWriter};

fn package(main: &str, parts: &[(&str, &str, &str)]) -> ZipResult<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let mut write = |name: &str, xml: &str| -> ZipResult<()> {
        zip.start_file(
            name,
            SimpleFileOptions::default()
                .compression_method(CompressionMethod::Stored)
                .last_modified_time(zip::DateTime::default()),
        )?;
        zip.write_all(xml.as_bytes())?;
        Ok(())
    };
    let mut types = String::from(
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>"#,
    );
    write(
        "_rels/.rels",
        &format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="{main}"/></Relationships>"#
        ),
    )?;
    for &(name, mime, xml) in parts {
        if !mime.is_empty() {
            types.push_str(&format!(r#"<Override PartName="/{name}" ContentType="application/vnd.openxmlformats-officedocument.{mime}+xml"/>"#));
        }
        write(name, xml)?;
    }
    types.push_str("</Types>");
    write("[Content_Types].xml", &types)?;
    Ok(zip.finish()?.into_inner())
}

pub fn docx() -> ZipResult<Vec<u8>> {
    let main = "word/document.xml";
    package(
        main,
        &[(
            main,
            "wordprocessingml.document.main",
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p/><w:sectPr/></w:body></w:document>"#,
        )],
    )
}
/// 静态段落，正文按 XML 文本写入。没有模板、可执行域、链接或外部部件。
pub fn report_docx(lines: &[String]) -> ZipResult<Vec<u8>> {
    let mut xml = String::from(
        r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
    );
    for (i, line) in lines.iter().enumerate() {
        let style = if i == 0 {
            r#"<w:b/><w:sz w:val="32"/>"#
        } else {
            r#"<w:sz w:val="22"/>"#
        };
        xml.push_str("<w:p><w:r><w:rPr>");
        xml.push_str(style);
        xml.push_str(r#"</w:rPr><w:t xml:space="preserve">"#);
        xml.push_str(&quick_xml::escape::escape(line));
        xml.push_str("</w:t></w:r></w:p>");
    }
    xml.push_str("<w:sectPr/></w:body></w:document>");
    let main = "word/document.xml";
    package(main, &[(main, "wordprocessingml.document.main", &xml)])
}

pub fn xlsx() -> ZipResult<Vec<u8>> {
    let main = "xl/workbook.xml";
    package(
        main,
        &[
            (
                main,
                "spreadsheetml.sheet.main",
                r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="工作表1" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
            ),
            (
                "xl/_rels/workbook.xml.rels",
                "",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#,
            ),
            (
                "xl/worksheets/sheet1.xml",
                "spreadsheetml.worksheet",
                r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/></worksheet>"#,
            ),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read};

    #[test]
    fn blank_packages_reopen_offline_and_have_deterministic_bytes() {
        for (make, main, text) in [
            (docx as fn() -> _, "word/document.xml", "<w:p/>"),
            (xlsx, "xl/workbook.xml", "工作表1"),
        ] {
            let bytes = make().unwrap();
            assert_eq!(bytes, make().unwrap());
            let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
            let mut read = |name: &str| {
                let mut xml = String::new();
                zip.by_name(name).unwrap().read_to_string(&mut xml).unwrap();
                assert!(!xml.contains("TargetMode=\"External\""));
                xml
            };
            assert!(read("[Content_Types].xml").contains(&format!("/{main}")));
            assert!(read("_rels/.rels").contains(main));
            assert!(read(main).contains(text));
            if main.starts_with("xl/") {
                assert!(read("xl/_rels/workbook.xml.rels").contains("worksheets/sheet1.xml"));
                assert!(read("xl/worksheets/sheet1.xml").contains("<sheetData/>"));
            }
        }
    }
}

mod ledger;
pub use ledger::{ledger_xlsx, LedgerSheet};
