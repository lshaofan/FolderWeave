use super::*;
use crate::documents::{
    parse_xlsx_date_style_flags, parse_xlsx_shared_strings, parse_xlsx_sheet_rows,
};

fn cell(s: &str) -> Option<(usize, usize)> {
    let s = s.replace('$', "");
    let i = s.find(|ch: char| ch.is_ascii_digit())?;
    let col = s.as_bytes()[..i].iter().try_fold(0usize, |n, c| {
        if !c.is_ascii_uppercase() {
            return None;
        }
        n.checked_mul(26)?.checked_add(usize::from(c - b'A') + 1)
    })?;
    Some((
        s[i..].parse::<usize>().ok()?.checked_sub(1)?,
        col.checked_sub(1)?,
    ))
}
// 图表只读当前表的有界单行/列区域。禁止外链、其他工作表和函数执行。
fn values(node: &Node, s: &Sheet) -> Option<Vec<String>> {
    if let Some(f) = node.first("f") {
        let (sheet, range) = f.value.split_once('!')?;
        if sheet.trim_matches('\'').replace("''", "'") != s.name {
            return None;
        }
        let (first, last) = range.split_once(':').unwrap_or((range, range));
        let (r, c) = cell(first)?;
        let (r2, c2) = cell(last)?;
        if (r != r2 && c != c2)
            || r2 < r
            || c2 < c
            || r2 >= s.rows.len()
            || c2 >= crate::documents::XLSX_PREVIEW_COLUMNS
        {
            return None;
        }
        let mut out = vec![];
        for row in &s.rows[r..=r2] {
            for col in c..=c2 {
                out.push(row.get(col).cloned().unwrap_or_default());
            }
        }
        return Some(out);
    }
    if node.all("v").len() > 300 {
        return None;
    }
    Some(
        node.all("v")
            .into_iter()
            .take(300)
            .map(|n| n.value.clone())
            .collect(),
    )
}
fn chart(xml: &Node, s: &Sheet) -> Option<Chart> {
    let area = xml.first("plotArea")?;
    let n = area
        .children
        .iter()
        .find(|n| matches!(n.name.as_str(), "barChart" | "lineChart" | "pieChart"))?;
    let mut chart = Chart {
        kind: n.name.strip_suffix("Chart")?.into(),
        title: xml
            .first("title")
            .map(|n| n.joined("t"))
            .unwrap_or_default(),
        ..Default::default()
    };
    let series = n.all("ser");
    if series.len() > 16 {
        return None;
    }
    for ser in series {
        let data = values(ser.child("val")?, s)?;
        let categories = if let Some(cat) = ser.child("cat") {
            values(cat, s)?
        } else {
            (1..=data.len()).map(|i| i.to_string()).collect()
        };
        if data.len() != categories.len()
            || (!chart.categories.is_empty() && categories != chart.categories)
        {
            return None;
        }
        chart.categories = categories;
        let name = ser
            .child("tx")
            .and_then(|n| values(n, s))
            .and_then(|v| v.into_iter().next())
            .unwrap_or_default();
        // 公式没有缓存结果、缺数或数值未投影时，不能把残缺数据画成完整比例。
        if data.is_empty() {
            return None;
        }
        let values = data
            .into_iter()
            .map(|v| v.trim().parse().ok().map(Some))
            .collect::<Option<Vec<_>>>()?;
        chart.series.push(Series { name, values });
    }
    (!chart.series.is_empty()).then_some(chart)
}
fn enrich(p: &mut Package, xml: &Node, name: &str, s: &mut Sheet) -> Option<()> {
    if let Some(pane) = xml
        .first("pane")
        .filter(|pane| matches!(pane.attr("state"), "frozen" | "frozenSplit"))
    {
        s.frozen_rows = (pane.num("ySplit").unwrap_or_default() as usize).min(s.rows.len());
        s.frozen_columns = (pane.num("xSplit").unwrap_or_default() as usize).min(128);
    }
    let mut skipped = false;
    if let Some(drawing) = xml.first("drawing") {
        let links = p.links(name)?;
        let path = links.get(drawing.attr("r:id"))?;
        let rels = p.links(path)?;
        let root = p.node(path)?;
        let refs = root.all("chart");
        skipped = refs.len() > 8;
        for reference in refs.into_iter().take(8) {
            if let Some(c) = rels
                .get(reference.attr("r:id"))
                .and_then(|path| p.node(path))
                .and_then(|n| chart(&n, s))
            {
                s.charts.push(c)
            } else {
                skipped = true;
            }
        }
    }
    (!skipped).then_some(())
}
pub(super) fn parse(p: &mut Package) -> Option<Document> {
    let workbook = p.node("xl/workbook.xml")?;
    let links = p.links("xl/workbook.xml")?;
    let read = |p: &mut Package, name: &str| String::from_utf8(p.read(name, 8 * 1024 * 1024)?).ok();
    let shared = read(p, "xl/sharedStrings.xml")
        .map(|s| parse_xlsx_shared_strings(&s))
        .unwrap_or_default();
    let styles = read(p, "xl/styles.xml")
        .map(|s| parse_xlsx_date_style_flags(&s))
        .unwrap_or_default();
    let mut d = Document::default();
    let date1904 = workbook
        .first("workbookPr")
        .is_some_and(|n| matches!(n.attr("date1904"), "1" | "true"));
    for n in workbook.all("sheet") {
        if !matches!(n.attr("state"), "" | "visible") {
            continue;
        }
        let path = links.get(n.attr("r:id"))?;
        if !path.starts_with("xl/worksheets/") {
            continue;
        }
        if d.sheets.len() == 32 {
            d.truncated = true;
            break;
        }
        let xml = read(p, path)?;
        let (rows, total_rows, truncated) =
            parse_xlsx_sheet_rows(&xml, &shared, &styles, date1904)?;
        let mut s = Sheet {
            name: n.attr("name").into(),
            rows,
            total_rows,
            truncated,
            ..Default::default()
        };
        let sheet_tree = tree(xml.as_bytes())?;
        if sheet_tree.name != "worksheet" {
            return None;
        }
        if enrich(p, &sheet_tree, path, &mut s).is_none() {
            d.warnings
                .push("部分工作表布局或图表不可用，未计算公式或读取外部数据。".into());
        }
        d.sheets.push(s);
    }
    d.default_sheet_index = d.sheets.iter().position(|s| s.rows.len() > 1).unwrap_or(0);
    (!d.sheets.is_empty()).then_some(d)
}

#[cfg(test)]
mod tests;
