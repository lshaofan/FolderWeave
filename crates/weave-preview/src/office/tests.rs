use super::*;

#[test]
#[ignore = "指定只读的 L28 合成样本目录"]
fn real_office_samples() {
    let path = std::path::PathBuf::from(std::env::var_os("WEAVE_OFFICE_SAMPLES").unwrap());
    for file in ["分期说明.doc", "会签表.xls", "项目计划.ppt"] {
        let bytes = std::fs::read(path.join(file)).unwrap();
        let ext = file.rsplit_once('.').unwrap().1;
        let d = parse(ext, &bytes).expect(file);
        if ext == "xls" {
            assert_eq!(d.sheets[1].name, "核定明细");
            assert_eq!(d.sheets[1].rows[4][2], "第二张表核定");
            assert_eq!(d.sheets[1].rows[4][3], "52");
        } else {
            assert_eq!(d.pages.len(), 3);
            for page in &d.pages {
                assert!(
                    page.elements
                        .iter()
                        .any(|e| e.text.contains("A0") && e.width > 0),
                    "{file}: {page:?}"
                );
                if ext == "doc" {
                    assert_eq!((page.width, page.height), (816, 1056));
                    assert_eq!(page.elements[0].x, 1471);
                    assert_eq!(page.elements[0].bold, Some(true));
                }
            }
            for (i, p) in d.pages.iter().enumerate() {
                assert!(p.text.contains(&format!("A0{}", i + 1)));
            }
        }
    }
}

#[test]
#[ignore = "仅读本地 WPS 模板，不分发文件"]
fn wps_templates() {
    let root = std::path::PathBuf::from(std::env::var_os("WEAVE_WPS_SAMPLES").unwrap());
    for (file, expected) in [
        ("newchart.et", ""),
        ("wps/daily life/note.wpt", ""),
        ("wpp/general/training.dpt", "培训主题内容"),
        (
            "et/family_life/family_deposit_management_system.ett",
            "存款总计",
        ),
    ] {
        let data = std::fs::read(root.join(file)).unwrap();
        let doc = parse(file.rsplit_once('.').unwrap().1, &data).expect(file);
        assert!(
            serde_json::to_string(&doc).unwrap().contains(expected),
            "{file}"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn isolated_rtf_rejects_invalid_sources_and_observes_cancellation() {
    let data = br"{\rtf1\ansi VERIFIED}";
    let doc = isolated("rtf", data, || true, true).unwrap();
    assert!(doc.pages[0].text.contains("VERIFIED"));
    assert!(isolated("rtf", data, || false, true).is_err());
    assert!(isolated("ppt", b"not an office file", || true, true).is_err());
    assert!(isolated("docx", b"PK", || true, true).is_err());
}

#[test]
#[ignore = "指定只读的 L28 图文样本"]
fn real_static_layout() {
    let root = std::path::PathBuf::from(std::env::var_os("WEAVE_OFFICE_SAMPLES").unwrap());
    let read = |name: &str| {
        parse(
            name.rsplit_once('.').unwrap().1,
            &std::fs::read(root.join(name)).unwrap(),
        )
        .expect(name)
    };
    let doc = read("交付表.docx");
    assert_eq!(doc.pages.len(), 2);
    let items = &doc.pages[0].elements;
    assert!(items.iter().any(|e| e.text == "流转单 · 甲方资料"));
    assert!(items.iter().any(|e| e.text == "内部复核"));
    assert!(items
        .iter()
        .any(|e| e.kind == "image" && e.image_data_url.starts_with("data:image/png;base64,")));
    assert!(items
        .iter()
        .any(|e| e.kind == "table" && e.rows[1][1] == "13500"));
    assert!(doc.pages[1].text.contains("交付范围已确认"));
    let slides = read("示意图.pptx");
    for (page, title) in slides.pages.iter().zip(["阶段甲", "阶段乙"]) {
        assert!(page.elements.iter().any(|e| e.text == title));
        assert!(page.elements.iter().any(|e| e.kind == "image"
            && e.x == 1000
            && (2666..=2667).contains(&e.y)
            && e.width == 3000));
    }
    let book = read("费用柱图.xlsx");
    let s = &book.sheets[0];
    assert_eq!((s.frozen_rows, s.frozen_columns), (1, 1));
    let c = &s.charts[0];
    assert_eq!(c.kind, "bar");
    assert_eq!(c.title, "各阶段费用");
    assert_eq!(c.categories, ["初步", "概算", "核定"]);
    assert_eq!(
        serde_json::json!(c.series[0].values),
        serde_json::json!([20, 40, 35])
    );
    let ofd = read("审批.ofd");
    assert_eq!(ofd.pages.len(), 2);
    assert_eq!(ofd.pages[0].elements[0].text, "审批首页");
    assert!(ofd.pages[0].elements[0].x > 0);
}

#[cfg(target_os = "macos")]
#[test]
fn unsupported_structure_and_broken_container_are_distinct() {
    let empty = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()))
        .finish()
        .unwrap()
        .into_inner();
    for (input, expected) in [
        (empty.as_slice(), std::io::ErrorKind::InvalidInput),
        (&b"PK\x03\x04TRUNCATED"[..], std::io::ErrorKind::InvalidData),
    ] {
        assert_eq!(
            isolated("docx", input, || true, true).unwrap_err().kind(),
            expected
        );
    }
}

#[cfg(not(target_os = "macos"))]
#[test]
fn unavailable_sandbox_is_not_corruption() {
    assert_eq!(
        isolated("doc", b"x", || true, true).unwrap_err().kind(),
        std::io::ErrorKind::Unsupported
    );
}

#[cfg(target_os = "macos")]
#[test]
fn inherited_fd_in_host_does_not_reach_parser() {
    // 只在一次性测试父进程中创建可继承描述符，避免影响同进程中的 A15 并行用例。
    if std::env::var_os("FW_TEST_PARENT_FD").is_none() {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "office::tests::inherited_fd_in_host_does_not_reach_parser",
            ])
            .env("FW_TEST_PARENT_FD", "1")
            .status()
            .unwrap();
        assert!(result.success());
        return;
    }
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    let file = std::fs::File::open("/dev/null").unwrap();
    // SAFETY: dup 产生不带 CLOEXEC 的新句柄，由本测试独占。
    let raw = unsafe { libc::dup(file.as_raw_fd()) };
    assert!(raw > 2);
    let _guard = unsafe { OwnedFd::from_raw_fd(raw) };
    let preview = isolated("rtf", br"{\rtf1\ansi CONFIRMED}", || true, true).unwrap();
    assert!(preview.pages[0].text.contains("CONFIRMED"));
}

fn parts(items: &[(&str, &str)]) -> Vec<u8> {
    use std::io::Write;
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for &(name, content) in items {
        z.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(content.as_bytes()).unwrap();
    }
    z.finish().unwrap().into_inner()
}
#[test]
fn current_body_does_not_refresh_external_resources_or_emit_deleted_content() {
    let payload = parts(&[
        (
            "word/document.xml",
            r#"<w:document><w:body><w:p><w:r><w:t>已确认&amp;通过</w:t></w:r><w:del><w:r><w:t>旧修订</w:t></w:r></w:del><w:r><w:instrText>INCLUDETEXT "外链"</w:instrText></w:r><w:drawing><a:blip r:embed="p"/></w:drawing></w:p><w:p><w:r><w:br w:type="page"/><w:t>第二页</w:t></w:r></w:p></w:body></w:document>"#,
        ),
        (
            "word/_rels/document.xml.rels",
            r#"<Relationships><Relationship Id="p" Target="https://example.invalid/a" TargetMode="External"/></Relationships>"#,
        ),
        ("word/vbaProject.bin", "不应出现"),
    ]);
    let d = parse("docm", &payload).unwrap();
    assert_eq!(d.pages.len(), 2);
    assert_eq!(d.pages[0].text, "已确认&通过");
    let json = serde_json::to_string(&d).unwrap();
    for forbidden in ["外链", "旧修订", "不应出现", "example.invalid"] {
        assert!(!json.contains(forbidden));
    }
    assert!(parse(
        "docx",
        &parts(&[(
            "word/document.xml",
            r#"<!DOCTYPE x><document><body/></document>"#
        )])
    )
    .is_none());
    assert!(parse("docx", &payload[..payload.len() / 2]).is_none());
}
#[test]
fn hidden_sheet_is_not_projected_and_images_cannot_leave_the_package() {
    let book = parts(&[
        (
            "xl/workbook.xml",
            r#"<workbook><sheets><sheet name="未公开" r:id="x" state="veryHidden"/><sheet name="费用" r:id="y"/></sheets></workbook>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            r#"<Relationships><Relationship Id="x" Target="worksheets/sheet1.xml"/><Relationship Id="y" Target="worksheets/sheet2.xml"/></Relationships>"#,
        ),
        (
            "xl/worksheets/sheet1.xml",
            r#"<worksheet><sheetData><row><c t="inlineStr"><is><t>保密</t></is></c></row></sheetData></worksheet>"#,
        ),
        (
            "xl/worksheets/sheet2.xml",
            r#"<worksheet><sheetData><row r="5"><c r="C5"><f>1+2</f><v>3</v></c></row></sheetData></worksheet>"#,
        ),
    ]);
    let doc = parse("et", &book).unwrap();
    assert_eq!(doc.sheets.len(), 1);
    assert_eq!(doc.sheets[0].rows[4][2], "3");
    assert!(!serde_json::to_string(&doc).unwrap().contains("保密"));
    assert!(parse("xlsx", &book[..8]).is_none());
}

#[cfg(target_os = "macos")]
#[test]
fn isolation_refuses_an_active_job_after_authorization_is_lost() {
    use std::cell::Cell;
    let calls = Cell::new(0);
    let job = isolated(
        "rtf",
        br"{\rtf1\ansi bounded}",
        || {
            calls.set(calls.get() + 1);
            calls.get() < 3
        },
        true,
    );
    assert_eq!(job.unwrap_err().kind(), std::io::ErrorKind::Interrupted);
    assert!(calls.get() >= 3);
}

#[cfg(target_os = "macos")]
#[test]
fn rejected_payloads_report_capacity_and_revocation_without_starting_a_parser() {
    use std::io::ErrorKind;
    assert_eq!(
        isolated("docx", b"", || false, true).unwrap_err().kind(),
        ErrorKind::Interrupted
    );
    let oversized = vec![0u8; 20 * 1024 * 1024 + 1];
    assert_eq!(
        isolated("docx", &oversized, || true, true)
            .unwrap_err()
            .kind(),
        ErrorKind::OutOfMemory
    );
}

#[test]
fn sheet_limits_keep_visible_cells_and_report_omitted_columns_rows_and_tabs() {
    let names = (0..33)
        .map(|i| format!(r#"<sheet name="表{i}" r:id="s{i}"/>"#))
        .collect::<String>();
    let links = (0..33)
        .map(|i| {
            format!(
                r#"<Relationship Id="s{i}" Target="worksheets/sheet{}.xml"/>"#,
                i.min(2)
            )
        })
        .collect::<String>();
    let book = parts(&[
        (
            "xl/workbook.xml",
            &format!(
                r#"<workbook><sheets><sheet state="hidden" name="隐"/>{names}</sheets></workbook>"#
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            &format!("<Relationships>{links}</Relationships>"),
        ),
        (
            "xl/worksheets/sheet0.xml",
            r#"<worksheet><row r="1"><c r="BI1" t="inlineStr"><is><t>超出范围</t></is></c></row></worksheet>"#,
        ),
        (
            "xl/worksheets/sheet1.xml",
            r#"<worksheet><row r="1"><c r="A1"><v>10</v></c></row><row r="301"><c r="B301"><v>5</v></c></row></worksheet>"#,
        ),
        (
            "xl/worksheets/sheet2.xml",
            r#"<worksheet><row r="1"><c r="BH1"><v>10</v></c></row></worksheet>"#,
        ),
    ]);
    let d = parse("xlsx", &book).unwrap();
    assert!(d.sheets[0].truncated && d.sheets[0].rows.is_empty());
    assert_eq!(d.sheets[0].total_rows, 1);
    assert!(d.sheets[1].truncated);
    assert_eq!(d.sheets[1].rows.len(), 1);
    assert_eq!(d.sheets[2].rows[0][59], "10");
    assert!(!d.sheets[2].truncated);
    assert_eq!(d.sheets.len(), 32);
    assert_eq!(d.sheets.last().unwrap().name, "表31");
    assert!(d.warnings.iter().any(|s| s.contains("32")));
    assert!(d.warnings.iter().any(|s| s.contains("60")));
}
#[test]
fn grouped_slide_never_hides_its_nested_text_behind_partial_shapes() {
    let doc = parts(&[
        (
            "ppt/presentation.xml",
            r#"<p:presentation><p:sldIdLst><p:sldId id="10" r:id="a"/></p:sldIdLst></p:presentation>"#,
        ),
        (
            "ppt/_rels/presentation.xml.rels",
            r#"<Relationships><Relationship Id="a" Type="p/slide" Target="slides/slide1.xml"/></Relationships>"#,
        ),
        (
            "ppt/slides/slide1.xml",
            r#"<p:sld><p:spTree><p:sp><a:p><a:r><a:t>标题</a:t></a:r></a:p></p:sp><p:grpSp><p:sp><a:p><a:r><a:t>分组中文</a:t></a:r></a:p></p:sp></p:grpSp></p:spTree></p:sld>"#,
        ),
    ]);
    let d = parse("pptx", &doc).unwrap();
    assert_eq!(d.pages[0].text, "标题\n分组中文");
    assert!(d.pages[0].elements.is_empty());
    assert!(d.warnings.iter().any(|s| s.contains("文字")));
}

#[test]
fn unresolved_shared_cell_is_never_rendered_as_its_index() {
    let source = [
        (
            "xl/workbook.xml",
            r#"<workbook><sheets><sheet name="A" r:id="x"/></sheets></workbook>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            r#"<Relationships><Relationship Id="x" Target="worksheets/sheet1.xml"/></Relationships>"#,
        ),
        (
            "xl/worksheets/sheet1.xml",
            r#"<worksheet><row><c r="A1" t="s"><v>1</v></c></row></worksheet>"#,
        ),
    ];
    assert!(parse("xlsx", &parts(&source)).is_none());
    let mut src = source.to_vec();
    src.push((
        "xl/sharedStrings.xml",
        "<sst><si><t>仅有第零项</t></si></sst>",
    ));
    assert!(parse("xlsx", &parts(&src)).is_none());
    let long = format!(
        "<sst><si><t>{}</t></si><si><t>真实值</t></si></sst>",
        "x".repeat(8 * 1024 * 1024)
    );
    src[3].1 = &long;
    assert!(parse("xlsx", &parts(&src)).is_none());
}
#[test]
fn date1904_uses_the_correct_epoch() {
    let b = parts(&[
        (
            "xl/workbook.xml",
            r#"<workbook><workbookPr date1904="1"/><sheets><sheet name="A" r:id="x"/></sheets></workbook>"#,
        ),
        (
            "xl/styles.xml",
            r#"<styleSheet><cellXfs><xf numFmtId="14"/></cellXfs></styleSheet>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            r#"<Relationships><Relationship Id="x" Target="worksheets/sheet1.xml"/></Relationships>"#,
        ),
        (
            "xl/worksheets/sheet1.xml",
            r#"<worksheet><row><c r="A1" s="0"><v>1</v></c><c r="B1" s="0"><v>0</v></c></row></worksheet>"#,
        ),
    ]);
    assert_eq!(
        parse("xlsx", &b).unwrap().sheets[0].rows[0],
        ["1904-01-02", "1904-01-01"]
    );
}
#[test]
fn ofd_reports_pages_beyond_the_render_budget() {
    let b = parts(&[
        ("OFD.xml", "<OFD><DocRoot>m.xml</DocRoot></OFD>"),
        (
            "m.xml",
            &format!(
                "<Document><Pages>{}</Pages></Document>",
                r#"<Page BaseLoc="page.xml"/>"#.repeat(201)
            ),
        ),
        ("page.xml", "<Page><Layer/></Page>"),
    ]);
    let d = parse("ofd", &b).unwrap();
    assert_eq!(d.pages.len(), 200);
    assert!(d
        .warnings
        .iter()
        .any(|s| s.contains("201") && s.contains("200")));
}

#[cfg(target_os = "macos")]
#[test]
fn a_timeout_or_broken_worker_does_not_affect_other_jobs() {
    if std::env::var_os("FW_TIMEOUT_TEST").is_none() {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "office::tests::a_timeout_or_broken_worker_does_not_affect_other_jobs",
            ])
            .env("FW_TIMEOUT_TEST", "1")
            .status()
            .unwrap();
        assert!(result.success());
        return;
    }
    use std::io::ErrorKind;
    let stalled = std::thread::spawn(|| isolated("_stall", b"", || true, true));
    assert_eq!(
        isolated("_fail", b"", || true, true).unwrap_err().kind(),
        ErrorKind::UnexpectedEof
    );
    assert!(isolated("rtf", br"{\rtf1\ansi OTHER}", || true, true)
        .unwrap()
        .pages[0]
        .text
        .contains("OTHER"));
    assert_eq!(
        stalled.join().unwrap().unwrap_err().kind(),
        ErrorKind::TimedOut
    );
}

#[test]
#[cfg(target_os = "macos")]
fn escaped_936_rtf_keeps_chinese_without_cutting_raw_utf8() {
    for (data, want) in [
        (
            br"{\rtf1\ansi\ansicpg936 A\'d6\'d0\'ce\'c4B}".as_slice(),
            "A中文B",
        ),
        (
            r"{\rtf1\ansi 中文内容跨过旧窗口的末尾}".as_bytes(),
            "中文内容跨过旧窗口的末尾",
        ),
    ] {
        assert!(isolated("rtf", data, || true, true).expect(want).pages[0]
            .text
            .contains(want));
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "指定隔离 L28 图表、文字和修订样本"]
fn checked_chart_and_sensitive_office_samples() {
    let root = std::path::PathBuf::from(std::env::var_os("WEAVE_OFFICE_SAMPLES").unwrap());
    let read = |name: &str| {
        isolated(
            name.rsplit_once('.').unwrap().1,
            &std::fs::read(root.parent().unwrap().join(name)).unwrap(),
            || true,
            true,
        )
        .expect(name)
    };
    let d = read("sensitive28/文字可见性.docx");
    let json = serde_json::to_string(&d).unwrap();
    for s in [
        "页眉应显示",
        "页脚应显示",
        "正文应显示",
        "表格应显示",
        "可见说明",
    ] {
        assert!(json.contains(s), "{s}");
    }
    assert!(!json.contains("不得出现"));
    for name in ["sensitive28/表格2x33.docx", "sensitive28/表格101x2.docx"] {
        let p = &read(name).pages[0];
        assert!(p.text.contains("最后一格") && p.elements.is_empty());
    }
    assert_eq!(read("sensitive28/编码.rtf").pages[0].text.trim(), "A中文B");
    assert_eq!(read("pies28/饼图59.xlsx").sheets[0].charts.len(), 1);
    let bad = read("pies28/饼图60.xlsx");
    assert!(
        bad.sheets[0].charts.is_empty() && bad.warnings.iter().any(|w| w.contains("图表不可用"))
    );
}

#[test]
fn rows28_unicode_rtf_counts_placeholder_bytes_and_restores_group_state() {
    for (bytes, want) in [
        (
            br"{\rtf1\ansi\ansicpg1252\uc1 A\u233\'e9B}".as_slice(),
            "AéB",
        ),
        (br"{\rtf1\ansi\uc0 A\u20013B}", "A中B"),
        (
            br"{\rtf1\ansi\uc1 A\u20013\'e9{\uc0\u25991B}\u20013?C}",
            "A中文B中C",
        ),
        (br"{\rtf1\ansi\uc2\u20013\'d6\'d0B}", "中B"),
    ] {
        assert_eq!(parse("rtf", bytes).unwrap().pages[0].text.trim(), want);
    }
}
#[test]
#[cfg(target_os = "macos")]
#[ignore = "隔离合成三份旧值和占位符样本"]
fn rows28_real_documents_have_no_phantom_rows() {
    let base = std::path::PathBuf::from(std::env::var_os("WEAVE_OFFICE_SAMPLES").unwrap());
    let get = |name: &str| {
        isolated(
            name.rsplit_once('.').unwrap().1,
            &std::fs::read(base.parent().unwrap().join("rows28").join(name)).unwrap(),
            || true,
            true,
        )
        .unwrap()
    };
    assert_eq!(
        get("文字可见性.docx").pages[0]
            .text
            .split_whitespace()
            .collect::<String>(),
        "正文应显示表格应显示可见说明"
    );
    assert_eq!(get("编码.rtf").pages[0].text.trim(), "A中文B");
    assert_eq!(get("顺序.xlsx").sheets[0].rows[0], ["7", "52"]);
    let pie = get("饼图60.xlsx");
    assert!(
        pie.sheets[0].charts.is_empty() && pie.warnings.iter().any(|w| w.contains("图表不可用"))
    );
}
