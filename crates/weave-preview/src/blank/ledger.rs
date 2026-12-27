//! 年度台账只写静态纯文本单元格，标题由宿主给定，不包含公式、链接或其他部件。
use super::*;

pub struct LedgerSheet<'a> {
    pub name: &'a str,
    pub columns: &'a [&'a str],
    pub rows: &'a [Vec<String>],
}
fn invalid() -> zip::result::ZipError {
    std::io::Error::from(std::io::ErrorKind::InvalidInput).into()
}

fn row<'a>(xml: &mut String, index: usize, cells: impl Iterator<Item = &'a str>) -> ZipResult<()> {
    xml.push_str(&format!(r#"<row r="{index}">"#));
    for (i, value) in cells.enumerate() {
        if value.len() > 8192
            || value
                .chars()
                .any(|ch| ch.is_control() || matches!(ch, '\u{fffe}' | '\u{ffff}'))
        {
            return Err(invalid());
        }
        let col = (b'A' + i as u8) as char;
        xml.push_str(&format!(
            r#"<c r="{col}{index}" t="inlineStr"><is><t xml:space="preserve">"#
        ));
        xml.push_str(&quick_xml::escape::escape(value));
        xml.push_str("</t></is></c>");
    }
    xml.push_str("</row>");
    Ok(())
}

pub fn ledger_xlsx(sheets: &[LedgerSheet<'_>]) -> ZipResult<Vec<u8>> {
    if !(1..=3).contains(&sheets.len()) {
        return Err(invalid());
    }
    let mut book = String::from(
        r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>"#,
    );
    let mut rels = String::from(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    );
    let mut parts = vec![];
    let mut budget = 32usize * 1024 * 1024;
    for (i, sheet) in sheets.iter().enumerate() {
        let n = i + 1;
        let name = sheet.name;
        let width = sheet.columns.len();
        if !matches!(name, "项目" | "审查" | "联系人")
            || sheets[..i].iter().any(|s| s.name == name)
            || !(1..=26).contains(&width)
            || sheet.rows.len() > 5000
        {
            return Err(invalid());
        }
        book.push_str(&format!(
            r#"<sheet name="{name}" sheetId="{n}" r:id="rId{n}"/>"#
        ));
        rels.push_str(&format!(r#"<Relationship Id="rId{n}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{n}.xml"/>"#));
        let mut xml = format!(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews><cols><col min="1" max="{width}" width="22" customWidth="1"/></cols><sheetData>"#
        );
        row(&mut xml, 1, sheet.columns.iter().copied())?;
        for (j, cells) in sheet.rows.iter().enumerate() {
            if cells.len() != width {
                return Err(invalid());
            }
            row(&mut xml, j + 2, cells.iter().map(String::as_str))?;
            if xml.len() > budget {
                return Err(invalid());
            }
        }
        xml.push_str("</sheetData></worksheet>");
        budget = budget.checked_sub(xml.len()).ok_or_else(invalid)?;
        parts.push((
            format!("xl/worksheets/sheet{n}.xml"),
            "spreadsheetml.worksheet",
            xml,
        ));
    }
    book.push_str("</sheets></workbook>");
    rels.push_str("</Relationships>");
    let main = "xl/workbook.xml";
    parts.push((main.into(), "spreadsheetml.sheet.main", book));
    parts.push(("xl/_rels/workbook.xml.rels".into(), "", rels));
    package(
        main,
        &parts
            .iter()
            .map(|(path, mime, xml)| (path.as_str(), *mime, xml.as_str()))
            .collect::<Vec<_>>(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn ledger_xlsx_reopens_three_ordered_static_text_sheets() {
        let values = vec![
            vec!["=1+3".to_string(), "+SUM(A1)".to_string()],
            vec!["@cmd".into(), "-1<&\">".into()],
        ];
        let sheets = ["项目", "审查", "联系人"].map(|name| LedgerSheet {
            name,
            columns: &["原始文本", "角色"],
            rows: &values,
        });
        let bytes = ledger_xlsx(&sheets).unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
        for i in 0..zip.len() {
            let mut part = zip.by_index(i).unwrap();
            let mut xml = String::new();
            part.read_to_string(&mut xml).unwrap();
            assert!(!xml.contains("TargetMode=\"External\""));
            if part.name().starts_with("xl/worksheets/") {
                assert_eq!(xml.matches("t=\"inlineStr\"").count(), 6);
                assert!(!xml.contains("<f") && !xml.contains("hyperlink"));
            }
        }
        let view = crate::documents::extract_office_zip_preview("xlsx", &bytes).unwrap();
        assert_eq!(view.sheets.len(), 3);
        for (actual, input) in view.sheets.iter().zip(&sheets) {
            assert_eq!(actual.name, input.name);
            assert_eq!(&actual.rows[1..], &values);
        }
    }
}
