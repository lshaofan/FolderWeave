use super::*;
use crate::cad::{measure_distance, measure_polygon_area, CadEntity};
use base64::{engine::general_purpose::STANDARD, Engine};

#[cfg(target_os = "macos")]
#[test]
#[ignore = "需手动安装已核验的 LibreDWG 0.14 与只读基准图纸"]
fn real_drawing_geometry_and_labels() {
    let root = std::path::PathBuf::from(std::env::var_os("WEAVE_CAD").unwrap());
    for name in ["矩形.dxf", "矩形.dwg", "双空间.dxf"] {
        let ext = name.rsplit_once('.').unwrap().1;
        let input = std::fs::read(root.join(name)).unwrap();
        let Preview::Drawing(mut doc) = isolated(ext, &input, || true, true).expect(name) else {
            panic!()
        };
        assert_eq!(doc.format, ext);
        assert!(doc
            .entities
            .iter()
            .any(|e| matches!(e,CadEntity::Text{content,..}if content=="审图甲")));
        let points: Vec<_> = doc
            .visible_entities()
            .iter()
            .filter_map(|e| match e {
                CadEntity::Line { start, layer, .. } if layer == "WALL" => Some((start.x, start.y)),
                _ => None,
            })
            .collect();
        assert_eq!(points.len(), 4);
        assert_eq!(measure_polygon_area(&points), 120000.);
        assert_eq!(measure_distance(points[0], points[2]), 500.);
        assert!(doc.set_layer_visible("NOTE", false));
        assert_eq!(doc.visible_entities().len(), 4);
        if name.starts_with("双") {
            doc.set_space(crate::cad::CadSpace::Layout);
            let [CadEntity::Line { start, end, .. }] = doc.visible_entities()[..] else {
                panic!()
            };
            assert_eq!(measure_distance((start.x, start.y), (end.x, end.y)), 5.);
        }
    }
}
#[test]
#[ignore = "需只读 RGB 8 位合成图原始和 RLE 样本"]
fn real_composites_keep_exact_alpha() {
    let root = std::path::PathBuf::from(std::env::var_os("WEAVE_CAD").unwrap());
    for name in ["透明区.psd", "压缩合成图.psd", "独立选区.psd"] {
        let bytes = std::fs::read(root.join(name)).unwrap();
        let Preview::Composite {
            width,
            height,
            data_url,
        } = parse("psd", &bytes).unwrap()
        else {
            panic!()
        };
        assert_eq!((width, height), (64, 40));
        let decoded = STANDARD
            .decode(data_url.split_once(',').unwrap().1)
            .unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(decoded))
            .read_info()
            .unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!(info.color_type, png::ColorType::Rgba);
        for (i, p) in buf.as_chunks::<4>().0.iter().enumerate() {
            assert_eq!(
                *p,
                [
                    34,
                    90,
                    160,
                    if name != "独立选区.psd" && i % 64 < 32 {
                        0
                    } else {
                        255
                    }
                ]
            );
        }
        assert!(parse("psd", &bytes[..bytes.len() - 1]).is_err());
    }
    assert!(parse("psd", &std::fs::read(root.join("无合成图.psd")).unwrap()).is_err());
}

#[test]
fn malformed_geometry_never_fabricates_an_origin_or_infinite_extent() {
    let document = |body: &str| format!("0\nSECTION\n2\nENTITIES\n0\n{body}0\nENDSEC\n0\nEOF\n");
    for body in [
        "LINE\n10\n1\n20\n0\n11\n4\n",
        "LINE\n10\n1\n20\n0\n11\n1e308\n21\n0\n",
        "LINE\n10\n1\n20\n0\n11\n4\n21\nNaN\n",
        "CIRCLE\n10\n1\n20\n0\n",
        "ARC\n10\n1\n20\n0\n40\n2\n50\n43\n",
    ] {
        assert!(parse("dxf", document(body).as_bytes()).is_err(), "{body}");
    }
    let data=document("LWPOLYLINE\n8\n轮廓\n410\n图纸布局一\n70\n1\n90\n4\n10\n0\n20\n0\n10\n3\n20\n0\n10\n3\n20\n4\n10\n0\n20\n4\n");
    let Preview::Drawing(doc) = parse("dxf", data.as_bytes()).unwrap() else {
        panic!()
    };
    assert_eq!(doc.active_space, crate::cad::CadSpace::Layout);
    let points: Vec<_> = doc
        .visible_entities()
        .iter()
        .map(|v| {
            let CadEntity::Line { start, .. } = v else {
                panic!()
            };
            (start.x, start.y)
        })
        .collect();
    assert_eq!(points.len(), 4);
    assert_eq!(measure_polygon_area(&points), 12.);
    assert_eq!(measure_distance(points[0], points[2]), 5.);
    assert!(parse("dxf", data.replace("70\n1", "42\n0.75\n70\n1").as_bytes()).is_err());
}
#[test]
fn malformed_psd_rows_do_not_consume_another_channel() {
    let mut bytes = b"8BPS\0\x01".to_vec();
    bytes.extend([0; 6]);
    bytes.extend(3u16.to_be_bytes());
    bytes.extend(1u32.to_be_bytes());
    bytes.extend(2u32.to_be_bytes());
    bytes.extend([0, 8, 0, 3]);
    bytes.extend([0; 12]);
    let mut row = bytes.clone();
    row.extend([0, 1, 0, 2, 0, 2, 0, 2, 255, 15, 255, 63, 255, 127]);
    assert!(parse("psd", &row).is_ok());
    row[46] = 254;
    assert!(parse("psd", &row).is_err());
    bytes.extend([0, 0, 1, 2, 3, 4, 5, 6]);
    assert!(parse("psd", &bytes).is_ok());
    // Version Info 明确标志没有真实合成数据时，末尾即使有占位像素也不可展示。
    let mut placeholder = bytes.clone();
    placeholder[30..34].copy_from_slice(&18u32.to_be_bytes());
    placeholder.splice(34..34, *b"8BIM\x04\x21\0\0\0\0\0\x05\0\0\0\x01\0\0");
    assert!(parse("psd", &placeholder).is_err());
    placeholder[50] = 1;
    assert!(parse("psd", &placeholder).is_ok());
    bytes[18..22].copy_from_slice(&u32::MAX.to_be_bytes());
    assert_eq!(
        parse("psd", &bytes).unwrap_err().kind(),
        io::ErrorKind::OutOfMemory
    );
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "仅在已核验 LibreDWG 本机组件可用时运行"]
fn revoked_dwg_reader_stops_conversion_and_releases_its_worker() {
    let root = std::path::PathBuf::from(std::env::var_os("WEAVE_CAD").unwrap());
    let input = std::fs::read(root.join("矩形.dwg")).unwrap();
    let calls = std::cell::Cell::new(0);
    let interrupted = isolated(
        "dwg",
        &input,
        || {
            calls.set(calls.get() + 1);
            calls.get() <= 2
        },
        true,
    )
    .unwrap_err();
    assert_eq!(interrupted.kind(), io::ErrorKind::Interrupted);
    assert!(matches!(
        isolated("dwg", &input, || true, true),
        Ok(Preview::Drawing(_))
    ));
}

#[test]
fn drawing_multiline_bounds_and_hidden_layers_preserve_selection() {
    let data="0\nSECTION\n2\nENTITIES\n0\nMTEXT\n8\n文字\n10\n1\n20\n2\n40\n10\n1\n甲乙丙\\P下一行\n0\nENDSEC\n0\nEOF\n";
    let Preview::Drawing(mut d) = parse("dxf", data.as_bytes()).unwrap() else {
        panic!()
    };
    let b = d.bounds();
    assert_eq!((b.max_x, b.max_y, b.min_y), (61.0, 15.0, -14.0));
    let svg = d.render_svg();
    assert!(svg.contains("甲乙丙") && svg.contains("下一行") && svg.contains("tspan"));
    assert!(d.set_layer_visible("文字", false));
    assert!(d.visible_entities().is_empty());
    assert!(!d.render_svg().contains("甲乙丙"));
}

fn synthetic_dxf(body: &str) -> io::Result<Preview> {
    let text=format!("0\nSECTION\n2\nENTITIES\n0\nLINE\n8\nA\n10\n1\n20\n1\n11\n2\n21\n2\n0\n{body}0\nENDSEC\n0\nEOF\n");
    parse("dxf", text.as_bytes())
}
#[test]
fn no_partial_or_overlaid_drawings_for_measurement() {
    let line = "LINE\n67\n1\n410\n会签页\n10\n0\n20\n1\n11\n2\n21\n3\n";
    assert!(synthetic_dxf(&format!("{line}0\n{line}")).is_ok());
    for unsupported in [
        format!("{line}0\n{}", line.replace("会签页", "立面图")),
        "INSERT\n2\n屋面\n10\n0\n20\n0\n".into(),
        "LWPOLYLINE\n90\n2\n70\n0\n10\n0\n20\n0\n42\n1\n10\n50\n20\n75\n".into(),
    ] {
        assert_eq!(
            synthetic_dxf(&unsupported).unwrap_err().kind(),
            io::ErrorKind::InvalidInput,
            "{unsupported}"
        );
    }
}
#[test]
fn hidden_entities_are_absent_from_all_drawing_content() {
    let Preview::Drawing(doc) = synthetic_dxf(
        "TEXT\n8\n不可见层\n60\n1\n10\n9\n20\n9\n1\n内部意见\n0\nINSERT\n60\n1\n2\n保密附图\n",
    )
    .unwrap() else {
        panic!()
    };
    assert_eq!(doc.entities.len(), 1);
    let shown = serde_json::to_string(&doc).unwrap() + &doc.render_svg();
    for value in ["不可见层", "内部意见", "保密附图"] {
        assert!(!shown.contains(value));
    }
}
#[test]
fn invalid_radii_and_unlocatable_layers_do_not_reach_the_canvas() {
    for kind in ["ARC", "CIRCLE"] {
        let entity = format!("{kind}\n8\nLABEL\n10\n1\n20\n1\n40\n0\n50\n2\n51\n3\n");
        assert!(synthetic_dxf(&entity).is_err());
        let ok = entity.replace("40\n0", "40\n2");
        assert!(synthetic_dxf(&ok.replace("LABEL", &"文".repeat(128))).is_ok());
        assert!(synthetic_dxf(&ok.replace("LABEL", &"文".repeat(129))).is_err());
    }
}

#[test]
fn unmarked_extra_psd_channel_is_not_transparency() {
    let mut bytes = b"8BPS\0\x01".to_vec();
    bytes.extend([0; 6]);
    bytes.extend(4u16.to_be_bytes());
    bytes.extend(1u32.to_be_bytes());
    bytes.extend(1u32.to_be_bytes());
    bytes.extend([0, 8, 0, 3]);
    bytes.extend([0; 14]);
    bytes.extend([34, 90, 160, 0]);
    let Preview::Composite { data_url, .. } = parse("psd", &bytes).unwrap() else {
        panic!()
    };
    let mut reader = png::Decoder::new(std::io::Cursor::new(
        STANDARD
            .decode(data_url.split_once(',').unwrap().1)
            .unwrap(),
    ))
    .read_info()
    .unwrap();
    let mut pixel = [0; 4];
    reader.next_frame(&mut pixel).unwrap();
    assert_eq!(pixel, [34, 90, 160, 255]);
}
