use super::*;
use std::io::Write;
fn pie(categories: &str, values: &str) -> Document {
    pie_with(categories, values, "<v>10</v>")
}
fn pie_with(categories: &str, values: &str, amount: &str) -> Document {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let series=format!("<chart><plotArea><pieChart><ser><cat><strRef><f>Sheet!{categories}</f></strRef></cat><val><numRef><f>Sheet!{values}</f></numRef></val></ser></pieChart></plotArea></chart>");
    for (name, data) in [
        (
            "xl/workbook.xml",
            r#"<workbook><sheets><sheet name="Sheet" r:id="x"/></sheets></workbook>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            r#"<Relationships><Relationship Id="x" Target="worksheets/sheet1.xml"/></Relationships>"#,
        ),
        (
            "xl/worksheets/sheet1.xml",
            r#"<worksheet><sheetData><row r="1"><c r="BG1"><v>5</v></c><c r="BH1"><v>10</v></c><c r="BI1"><v>90</v></c></row><row r="2"><c r="A2"><v>1</v></c><c r="B2"><v>2</v></c></row><row r="300"><c r="A300"><v>50</v></c></row><row r="301"><c r="A301"><v>100</v></c></row></sheetData><drawing r:id="d"/></worksheet>"#,
        ),
        (
            "xl/worksheets/_rels/sheet1.xml.rels",
            r#"<Relationships><Relationship Id="d" Target="../drawings/d.xml"/></Relationships>"#,
        ),
        (
            "xl/drawings/d.xml",
            r#"<drawing><chart r:id="c"/></drawing>"#,
        ),
        (
            "xl/drawings/_rels/d.xml.rels",
            r#"<Relationships><Relationship Id="c" Target="../charts/chart1.xml"/></Relationships>"#,
        ),
        ("xl/charts/chart1.xml", &series),
    ] {
        z.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(data.replace("<v>10</v>", amount).as_bytes())
            .unwrap();
    }
    crate::office::parse("xlsx", &z.finish().unwrap().into_inner()).unwrap()
}
#[test]
fn pie_refuses_partial_ranges_across_both_axes() {
    let good = pie("$A$2:$B$2", "$BG$1:$BH$1");
    assert_eq!(
        serde_json::json!(good.sheets[0].charts[0].series[0].values),
        serde_json::json!([5, 10])
    );
    for (categories, values) in [
        ("$A$2:$B$2", "$BH$1:$BI$1"),
        ("$BH$1:$BI$1", "$BG$1:$BH$1"),
        ("$A$2:$B$2", "$A$300:$A$301"),
        ("$A$300:$A$301", "$BG$1:$BH$1"),
    ] {
        let d = pie(categories, values);
        assert!(d.sheets[0].charts.is_empty(), "{categories} {values}");
        assert!(d.warnings.iter().any(|w| w.contains("图表不可用")));
    }
}

#[test]
fn rows28_corrupt_coordinates_never_move_or_replace_the_original_cell() {
    let parse = |body: &str| {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, item) in [
            (
                "xl/workbook.xml",
                r#"<workbook><sheets><sheet name="Sheet" r:id="a"/></sheets></workbook>"#,
            ),
            (
                "xl/_rels/workbook.xml.rels",
                r#"<Relationships><Relationship Id="a" Target="worksheets/one.xml"/></Relationships>"#,
            ),
            ("xl/worksheets/one.xml", body),
        ] {
            z.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(item.as_bytes()).unwrap();
        }
        crate::office::parse("xlsx", &z.finish().unwrap().into_inner())
    };
    for bad in [
        r#"<worksheet><row r="1"><c r="C5"><v>1</v></c></row></worksheet>"#,
        r#"<worksheet><row r="1"><c><v>1</v></c></row><row r="1"><c><v>2</v></c></row></worksheet>"#,
        r#"<worksheet><row><c r="C1"><v>1</v></c><c r="C1"><v>2</v></c></row></worksheet>"#,
        r#"<worksheet><row><c r="C1"><v>1</v></c></row>"#,
        r#"<worksheet><row><c r="C1"><v>1</v></c><c r="D3"><v>2</v></c></row></worksheet>"#,
    ] {
        assert!(parse(bad).is_none(), "{bad}");
    }
    for ghost in [
        r#"<!-- <row r="7"><c r="A7"><v>99</v></c></row> -->"#,
        r#"<![CDATA[<row r="7"><c r="A7"><v>99</v></c></row>]]>"#,
    ] {
        let d=parse(&format!("<worksheet><sheetData>{ghost}<row><c><v>7</v></c><c><v>52</v></c></row></sheetData></worksheet>")).unwrap();
        assert_eq!(d.sheets[0].rows, vec![vec!["7", "52"]]);
    }
    let ok=parse(r#"<worksheet><row><c><v>1</v></c><c><v>2</v></c></row><row><c r="C5"><v>3</v></c></row></worksheet>"#).unwrap();
    assert_eq!(ok.sheets[0].rows[0], ["1", "2"]);
    assert_eq!(ok.sheets[0].rows[4][2], "3");
}
#[test]
fn rows28_pie_never_assumes_zero_for_missing_formula_cache() {
    let cached = pie_with("$A$2:$B$2", "$BG$1:$BH$1", "<f>1-1</f><v>0</v>");
    assert_eq!(
        serde_json::json!(cached.sheets[0].charts[0].series[0].values),
        serde_json::json!([5, 0])
    );
    let missing = pie_with("$A$2:$B$2", "$BG$1:$BH$1", "<f>45+45</f>");
    assert!(missing.sheets[0].charts.is_empty());
    assert!(missing.warnings.iter().any(|w| w.contains("图表不可用")));
}
