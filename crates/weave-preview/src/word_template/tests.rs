use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use std::io::{Cursor, Read, Write};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

// 此层验证 DOCX 结构，宿主用例另以真实交付隐私规则覆盖完整工作进程。
fn render(input: Request) -> Result<Rendered, Failure> {
    package::generate(input, |_, _| false)
}
fn request(bytes: &[u8]) -> Request {
    Request {
        template_base64: STANDARD.encode(bytes),
        fields: [
            ("name", Some("样机<&>资料"), false),
            ("code", Some("XD-28"), false),
            ("department", None, true),
            ("notes", None, true),
            ("startDate", None, false),
        ]
        .into_iter()
        .map(|(key, text, sensitive)| {
            (
                key.to_string(),
                Binding {
                    value: text.map(Into::into),
                    sensitive,
                },
            )
        })
        .collect(),
        mappings: BTreeMap::new(),
    }
}
fn body(bytes: &[u8], name: &str) -> String {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = String::new();
    zip.by_name(name).unwrap().read_to_string(&mut out).unwrap();
    out
}
fn sample(content: &str) -> Vec<u8> {
    let bytes = crate::blank::docx().unwrap();
    let mut zip = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = ZipWriter::new(Cursor::new(vec![]));
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).unwrap();
        out.start_file(f.name(), SimpleFileOptions::default())
            .unwrap();
        let mut data = String::new();
        f.read_to_string(&mut data).unwrap();
        out.write_all(data.replace("<w:p/>", content).as_bytes())
            .unwrap();
    }
    out.finish().unwrap().into_inner()
}
#[test]
fn across_styles_preserves_other_runs_and_escapes_values() {
    let from = sample(
        r#"<w:p><w:r><w:t>前{{项目</w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t>名称}}，{{project.code}}后</w:t></w:r></w:p><w:p><w:r><w:t>{{project.name}} {{未匹配}} {{对接部门}} {{开始日期}} {{委托单位}}</w:t></w:r></w:p>"#,
    );
    let done = render(request(&from)).unwrap();
    let text = body(&STANDARD.decode(done.output).unwrap(), "word/document.xml");
    assert!(
        text.contains("前样机&lt;&amp;&gt;资料")
            && text.contains("<w:i/>")
            && text.contains("，XD-28后")
    );
    assert!(text.contains("{{未匹配}} {{对接部门}} {{开始日期}} {{委托单位}}"));
    for (key, want) in [
        ("开始日期", "missing"),
        ("对接部门", "sensitive"),
        ("委托单位", "unknown"),
        ("项目名称", "filled"),
    ] {
        assert_eq!(
            done.fields.iter().find(|f| f.key == key).unwrap().status,
            want
        );
    }
}
#[test]
fn no_substitution_in_hidden_or_executable_fields() {
    for xml in [
        r#"<w:p><w:r><w:rPr><w:vanish/></w:rPr><w:t>{{项目名称}}</w:t></w:r></w:p>"#,
        r#"<w:p><w:del><w:r><w:t>{{项目名称}}</w:t></w:r></w:del></w:p>"#,
        r#"<w:p><w:fldSimple w:instr="DDEAUTO"/></w:p>"#,
        r#"<w:p><w:r><w:instrText> INCLUDETEXT </w:instrText></w:r></w:p>"#,
    ] {
        assert_eq!(render(request(&sample(xml))).unwrap_err(), Failure::Unsafe);
    }
}
#[test]
#[ignore = "需本机合成的带页眉、页脚、表格和外链的三份样本"]
fn real_docx_replacements_and_forbidden_parts() {
    let dir = std::path::PathBuf::from(std::env::var_os("WEAVE_WORD").unwrap());
    let read = |name: &str| std::fs::read(dir.join(name)).unwrap();
    for name in ["外部引用.docx", "宏标志.docx"] {
        assert_eq!(render(request(&read(name))).unwrap_err(), Failure::Unsafe);
    }
    let bytes = read("情况说明.docx");
    let mut input = request(&bytes);
    input
        .mappings
        .insert("project.client".into(), "department".into());
    input.fields.get_mut("department").unwrap().value = Some("甲 & 乙 <联合>".into());
    let r = render(input).unwrap();
    for (key, n) in [
        ("project.name", 4),
        ("project.code", 3),
        ("missing", 1),
        ("project.client", 1),
    ] {
        assert_eq!(r.fields.iter().find(|f| f.key == key).unwrap().count, n);
    }
    let saved = STANDARD.decode(r.output).unwrap();
    let xml = body(&saved, "word/document.xml");
    assert!(xml.contains("{{missing}}") && xml.contains("甲 &amp; 乙 &lt;联合&gt;"));
    assert_eq!(body(&saved, "word/header1.xml").matches("样机").count(), 2);
    assert!(body(&saved, "word/footer1.xml").contains("XD-28"));
    assert_eq!(xml.matches("XD-28").count(), 2);
    assert_eq!(xml.matches("样机").count(), 2);
}

#[test]
fn only_well_formed_visible_parts_may_receive_project_values() {
    for xml in [
        r#"<w:p xmlns:w="urn:unrelated"><w:r><w:t>{{name}}</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:t>{{name}}</w:t></w:r></w:p></w:body><w:body>"#,
        r#"<w:p><w:r bad="1" bad="2"><w:t>{{name}}</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:t>{{name}}</w:t><w:pict><v:imagedata xmlns:v="urn:schemas-microsoft-com:vml" src="https&#58;//example.invalid/img"/></w:pict></w:r></w:p>"#,
        r#"<w:p><w:r><w:t>{{name}}</w:t></w:r></w:p><w:customXml><w:p><w:r><w:t>{{name}}</w:t></w:r></w:p></w:customXml>"#,
    ] {
        assert!(
            matches!(
                render(request(&sample(xml))),
                Err(Failure::Unsafe | Failure::Invalid)
            ),
            "{xml}"
        );
    }
}
#[test]
fn reject_overflow_and_non_template_mapping_without_replacing_inserted_placeholders() {
    let xml =
        "<w:p><w:r><w:rPr><w:vanish w:val=\"0\"/></w:rPr><w:t>{{name}}/{{code}}</w:t></w:r></w:p>";
    let mut req = request(&sample(xml));
    req.fields.get_mut("name").unwrap().value = Some("{{code}} </w:t> &amp;".into());
    let done = render(req).unwrap();
    let text = body(&STANDARD.decode(done.output).unwrap(), "word/document.xml");
    assert!(text.contains("{{code}} &lt;/w:t&gt; &amp;amp;/XD-28"));
    let mut req = request(&sample(xml));
    req.mappings.insert("other".into(), "name".into());
    assert_eq!(render(req).unwrap_err(), Failure::Mapping);
    let mut req = request(&sample(xml));
    req.mappings.insert("code".into(), "absolutePath".into());
    assert_eq!(render(req).unwrap_err(), Failure::Mapping);
    assert_eq!(
        render(request(&sample(&xml.repeat(4097)))).unwrap_err(),
        Failure::Limit
    );
    assert_eq!(
        render(request(&sample(&" ".repeat(SIZE + 1)))).unwrap_err(),
        Failure::Limit
    );
}

#[test]
fn outer_paragraph_resumes_after_textbox() {
    let xml = r#"<w:p><w:r><w:pict><v:shape xmlns:v="urn:schemas-microsoft-com:vml"><v:textbox><w:txbxContent><w:p><w:r><w:t>{{name}}</w:t></w:r></w:p></w:txbxContent></v:textbox></v:shape></w:pict></w:r><w:r><w:t>{{code}} {{extra}}</w:t></w:r></w:p>"#;
    let r = render(request(&sample(xml))).unwrap();
    assert_eq!(r.fields.len(), 3);
    let output = body(&STANDARD.decode(r.output).unwrap(), "word/document.xml");
    assert!(output.contains("XD-28 {{extra}}"));
    assert!(output.contains("样机&lt;&amp;&gt;资料"));
}

#[test]
#[ignore = "使用指定的第一/偶页、元数据样本"]
fn no_private_package_parts_and_no_inactive_references() {
    let dir = std::path::PathBuf::from(std::env::var_os("WEAVE_PRIVATE_WORD").unwrap());
    let read = |n: &str| request(&std::fs::read(dir.join(n)).unwrap());
    for n in ["隐藏首页.docx", "隐藏偶页.docx", "内部批注.docx"] {
        assert!(matches!(render(read(n)), Err(Failure::Unsafe)), "{n}");
    }
    let bytes = STANDARD
        .decode(render(read("元数据.docx")).unwrap().output)
        .unwrap();
    let mut zip = ZipArchive::new(Cursor::new(bytes)).unwrap();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).unwrap();
        assert!(!f.name().starts_with("docProps/") && !f.name().starts_with("customXml/"));
        let mut raw = String::new();
        f.read_to_string(&mut raw).unwrap();
        for needle in ["作者私密哨兵", "thumbnail.jpeg", "docProps/", "customXml/"] {
            assert!(!raw.contains(needle), "{} {needle}", f.name());
        }
    }
}

fn append_parts(docx: Vec<u8>, entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new_append(Cursor::new(docx)).unwrap();
    for (path, data) in entries {
        zip.start_file(*path, SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn first_and_even_headers_need_matching_section_and_document_settings() {
    let mut doc = crate::blank::docx().unwrap();
    let mut zip = ZipArchive::new(Cursor::new(&doc)).unwrap();
    let mut out = ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).unwrap();
        out.start_file(f.name(), SimpleFileOptions::default())
            .unwrap();
        let mut data = String::new();
        f.read_to_string(&mut data).unwrap();
        out.write_all(data.replace("<w:sectPr/>",r#"<w:sectPr xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:headerReference w:type="first" r:id="first"/><w:footerReference w:type="even" r:id="second"/><w:titlePg w:val="true"/></w:sectPr>"#).as_bytes()).unwrap();
    }
    drop(zip);
    doc = out.finish().unwrap().into_inner();
    let graph = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="first" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/header" Target="header1.xml"/><Relationship Id="second" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer" Target="footer1.xml"/><Relationship Id="settings" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings" Target="settings.xml"/></Relationships>"#;
    let header=br#"<w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:p><w:r><w:t>{{name}}</w:t></w:r></w:p></w:hdr>"#;
    let footer=br#"<w:ftr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:p><w:r><w:t>{{code}}</w:t></w:r></w:p></w:ftr>"#;
    for (enabled, fake) in [("on", false), ("off", false), ("on", true)] {
        let edges = if fake {
            graph.replace("relationships/settings", "fake/settings")
        } else {
            graph.to_owned()
        };
        let settings = format!(
            r#"<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:evenAndOddHeaders w:val="{enabled}"/></w:settings>"#
        );
        let input = append_parts(
            doc.clone(),
            &[
                ("word/_rels/document.xml.rels", edges.as_bytes()),
                ("word/header1.xml", header),
                ("word/footer1.xml", footer),
                ("word/settings.xml", settings.as_bytes()),
            ],
        );
        let value = render(request(&input));
        if enabled == "on" && !fake {
            assert_eq!(value.unwrap().fields.len(), 2);
        } else {
            assert_eq!(value.unwrap_err(), Failure::Unsafe);
        }
    }
}

#[test]
fn checks_combined_static_text_attributes_and_removes_xml_comments() {
    for xml in [
        r#"<w:p><w:r><w:t>AB</w:t></w:r><w:r><w:t>&#67;D</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:t><![CDATA[ABCD]]></w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:drawing><wp:docPr xmlns:wp="urn:wp" descr="ABC&#68;"/></w:drawing></w:r></w:p>"#,
    ] {
        assert_eq!(
            package::generate(request(&sample(xml)), |s, _| s.contains("ABCD")).unwrap_err(),
            Failure::Unsafe
        );
    }
    let doc = sample("<w:p><!--不得保留--></w:p>");
    let r = render(request(&doc)).unwrap();
    assert!(!body(&STANDARD.decode(r.output).unwrap(), "word/document.xml").contains("不得保留"));
}
#[test]
fn embedded_images_reject_exif_text_and_trailing_data() {
    let mut clean = Vec::new();
    png::Encoder::new(&mut clean, 1, 1)
        .write_header()
        .unwrap()
        .write_image_data(&[77])
        .unwrap();
    let doc = sample("<w:p/>");
    let run = |path: &str, b: &[u8]| render(request(&append_parts(doc.clone(), &[(path, b)])));
    run("word/media/photo.png", &clean).unwrap();
    for tag in [b"tEXt", b"eXIf", b"zTXt", b"iTXt"] {
        let mut extra = clean.clone();
        extra.splice(
            33..33,
            [0u8; 4]
                .iter()
                .chain(tag.iter())
                .chain([0; 4].iter())
                .copied(),
        );
        assert_eq!(
            run("word/media/photo.png", &extra).unwrap_err(),
            Failure::Unsafe
        );
    }
    clean.extend_from_slice(b"private");
    assert_eq!(
        run("word/media/photo.png", &clean).unwrap_err(),
        Failure::Unsafe
    );
    for location in [2, 7] {
        let mut jpeg = b"\xff\xd8\xff\xda\0\x02b\xff\xd9".to_vec();
        jpeg.splice(location..location, b"\xff\xe1\0\x06Exif".iter().copied());
        assert_eq!(
            run("word/media/photo.jpg", &jpeg).unwrap_err(),
            Failure::Unsafe
        );
    }
}

#[test]
fn final_static_and_dynamic_combinations_need_a_separate_check() {
    for (body,name,code) in [
        ("{{name}}@example.invalid","alice",""),
        ("{{name}}{{code}}","1380013","8000"),
        ("{{name}}</w:t></w:r><w:hyperlink><w:r><w:t>@example.invalid</w:t></w:r></w:hyperlink><w:r><w:t>","alice","")
    ]{
        let source=sample(&format!("<w:p><w:r><w:t>{body}</w:t></w:r></w:p>"));
        let mut q=request(&source);
        q.fields.get_mut("name").unwrap().value=Some(name.into());
        q.fields.get_mut("code").unwrap().value=Some(code.into());
        let result=package::generate(q, |text,_|text.contains("alice@example.invalid")||text.contains("13800138000"));
        assert!(matches!(result,Err(Failure::Unsafe)),"{body}");
    }
}

#[test]
fn aliased_disabled_flags_do_not_enable_hidden_word_parts() {
    for hidden in ["titlePg", "vanish"] {
        let source = sample(&format!(
            r#"<w:p xmlns:x="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:pPr><w:sectPr><w:{hidden} x:val="0"/></w:sectPr></w:pPr></w:p>"#
        ));
        assert!(
            matches!(
                render(request(&source)),
                Err(Failure::Unsafe | Failure::Invalid)
            ),
            "{hidden}"
        );
    }
}
