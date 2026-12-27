use super::*;

fn entry(name: &str) -> Entry {
    Entry {
        id: "fixture".into(),
        path: vec!["资料".into(), name.into()],
        kind: "file".into(),
        state: "present".into(),
        size: Some(2_097_152),
        modified_ms: Some(1_769_990_399_999),
    }
}

#[test]
fn unordered_case_insensitive_terms_and_quoted_phrase() {
    let name = "报告 Final Contract.pdf";
    let entry = entry(name);
    let fields = [("name", name.into()), ("note", "讨论 中文证据".into())];
    let cancelled = AtomicBool::new(false);
    let hit = Query::parse("证据 \"final CONTRACT\" 报告")
        .unwrap()
        .matches(&entry, "示例", &fields, &cancelled)
        .unwrap()
        .unwrap();
    assert_eq!(hit.source, "name");
    assert_eq!(hit.excerpt, name);
    assert_eq!(hit.ranges, [[0, 2], [3, 17]]);
    assert!(Query::parse("\"合同 报告\"")
        .unwrap()
        .matches(&entry, "示例", &fields, &cancelled)
        .unwrap()
        .is_none());
}

#[test]
fn filters_exclusions_and_date_boundaries() {
    let name = "进度报告.PDF";
    let mut entry = entry(name);
    let fields = [("name", name.into()), ("tag", "进行 中".into())];
    let cancelled = AtomicBool::new(false);
    let matches = |q, entry: &Entry| {
        Query::parse(q)
            .unwrap()
            .matches(entry, "示例", &fields, &cancelled)
            .unwrap()
            .is_some()
    };
    let filters = "ext:.pdf type:file size:>=2MB modified:2026-01-01..2026-02-01 tag:\"进行 中\" status:present project:示例 !草稿";
    entry.modified_ms = Some(1_769_990_399_999);
    assert!(matches(filters, &entry));
    assert!(matches("modified:2026-02-01", &entry));
    entry.modified_ms = Some(1_769_990_400_000);
    assert!(!matches(filters, &entry));
    assert!(!matches("!tag:\"进行 中\"", &entry));
    for invalid in [
        "!",
        "type:nope",
        "size:99999999999999999999TB",
        "modified:2026-02-29",
        "modified:2026-02-01..2026-01-01",
        "tag:",
    ] {
        assert_eq!(
            Query::parse(invalid).err(),
            Some("INVALID_QUERY"),
            "{invalid}"
        );
    }
}

#[test]
fn regex_errors_can_be_corrected_and_ranges_are_scalar_offsets() {
    let name = "🗂 资料第42号.pdf";
    let entry = entry(name);
    let fields = [("name", name.into())];
    let cancelled = AtomicBool::new(false);
    assert_eq!(Query::parse(r#"regex:"([""#).err(), Some("INVALID_REGEX"));
    let hit = Query::parse(r#"regex:"第\d+号\.PDF$""#)
        .unwrap()
        .matches(&entry, "示例", &fields, &cancelled)
        .unwrap()
        .unwrap();
    assert_eq!(hit.ranges, [[4, 12]]);
    let fields = [("note", r#"他说 "收到" \ 结束"#.into())];
    assert!(Query::parse(r#""\"收到\" \\""#)
        .unwrap()
        .matches(&entry, "示例", &fields, &cancelled)
        .unwrap()
        .is_some());
}

#[test]
fn chinese_variants_pinyin_and_exact_ranking() {
    let words = ["重庆音乐", "重慶音樂", "chongqingyinyue", "cqyy"];
    let name = "🗂重庆音乐.m4a";
    let entry = entry(name);
    let fields = [("name", name.into())];
    let cancelled = AtomicBool::new(false);
    let results: Vec<_> = words
        .into_iter()
        .map(|word| {
            Query::parse(word)
                .unwrap()
                .matches(&entry, "示例", &fields, &cancelled)
                .unwrap()
                .expect(word)
        })
        .collect();
    assert!(results.iter().all(|hit| hit.ranges == [[1, 5]]));
    assert!(results[0].rank < results[1].rank);
    assert!(results[1].rank < results[2].rank);
    assert!(results[2].rank < results[3].rank);
    assert!(Query::parse("!cqyy")
        .unwrap()
        .matches(&entry, "示例", &fields, &cancelled)
        .unwrap()
        .is_none());
}

#[test]
fn pinyin_umlaut_aliases_and_initials_keep_scalar_highlights() {
    let name = "🗂绿色旅行.pdf";
    let entry = entry(name);
    let fields = [("name", name.into())];
    let cancelled = AtomicBool::new(false);
    let search = |query| {
        Query::parse(query)
            .unwrap()
            .matches(&entry, "示例", &fields, &cancelled)
            .unwrap()
    };
    let ascii = search("lvselvxing").unwrap();
    assert_eq!(ascii.ranges, [[1, 5]]);
    for query in ["lüselüxing", "LÜSELÜXING", "lu\u{308}selu\u{308}xing"] {
        let hit = search(query).expect(query);
        assert_eq!(hit.rank, ascii.rank);
        assert_eq!(hit.ranges, [[1, 5]]);
    }
    let initials = search("lslx").unwrap();
    assert!(ascii.rank < initials.rank);
    assert_eq!(initials.ranges, [[1, 5]]);
    assert!(search("\"lüselüxing\"").is_none());
    assert!(search("!lvselvxing").is_none());
}

#[test]
fn project_attributes_filter_without_entering_full_text() {
    let name = "元件.pdf";
    let entry = entry(name);
    let fields = [
        ("name", name.into()),
        ("project", "機構實驗".into()),
        ("status", "inProgress".into()),
    ];
    let cancelled = AtomicBool::new(false);
    let matches = |q| {
        Query::parse(q)
            .unwrap()
            .matches(&entry, "示例", &fields, &cancelled)
            .unwrap()
            .is_some()
    };
    assert!(matches("status:INPROGRESS project:机构实验 status:present"));
    assert!(!matches("机构实验"));
    assert!(!matches(r#"regex:"inProgress""#));
}

#[test]
fn one_edit_fuzzy_matches_rank_after_literal_and_keep_original_highlights() {
    let name = "🗂 Contract.pdf";
    let entry = entry(name);
    let fields = [("name", name.into())];
    let cancelled = AtomicBool::new(false);
    let search = |q| {
        Query::parse(q)
            .unwrap()
            .matches(&entry, "示例", &fields, &cancelled)
            .unwrap()
    };
    let typo = search("contrcat").unwrap();
    assert_eq!(typo.ranges, [[2, 10]]);
    assert!(search("Contract").unwrap().rank < typo.rank);
    assert!(search("contarct").is_some());
    assert!(search("contrat").is_some());
    assert!(search("conttact").is_some());
    assert!(search("contractt").is_some());
    assert!(search("cxract").is_none());
    assert!(search("\"contrcat\"").is_none());
    assert!(search("!contrcat").is_some());
}

#[test]
fn fixed_synthetic_corpus_preserves_ranking_and_exclusions() {
    #[derive(serde::Deserialize)]
    struct Corpus {
        version: u32,
        root: String,
        records: Vec<Record>,
        queries: Vec<Case>,
    }

    #[derive(serde::Deserialize)]
    struct Record {
        #[serde(flatten)]
        entry: Entry,
        #[serde(default)]
        tags: Vec<String>,
        #[serde(default)]
        notes: Vec<String>,
        body: Option<String>,
    }

    #[derive(serde::Deserialize)]
    struct Case {
        input: String,
        ids: Option<Vec<String>>,
        error: Option<String>,
    }

    let fixture: Corpus =
        serde_json::from_str(include_str!("../../../../../tests/search-query-v1.json")).unwrap();
    assert_eq!(fixture.version, 1);
    let cancelled = AtomicBool::new(false);
    for case in fixture.queries {
        let query = Query::parse(&case.input);
        if let Some(error) = &case.error {
            assert_eq!(query.err(), Some(error.as_str()), "{}", case.input);
            continue;
        }
        let query = query.unwrap();
        let mut found = Vec::new();
        for rec in &fixture.records {
            let mut fields = vec![
                ("name", rec.entry.path.last().unwrap().clone()),
                (
                    "path",
                    format!("{}/{}", fixture.root, rec.entry.path.join("/")),
                ),
            ];
            fields.extend(rec.tags.iter().map(|value| ("tag", value.clone())));
            fields.extend(rec.notes.iter().map(|value| ("note", value.clone())));
            fields.extend(rec.body.iter().map(|value| ("body", value.clone())));
            if let Some(hit) = query
                .matches(&rec.entry, &fixture.root, &fields, &cancelled)
                .unwrap()
            {
                found.push((hit.rank, rec.entry.id.clone()));
            }
        }
        found.sort();
        let ids: Vec<_> = found.into_iter().map(|(_, id)| id).collect();
        assert_eq!(ids, case.ids.unwrap(), "{}", case.input);
    }
}

#[test]
fn long_queries_are_bounded_and_long_body_keeps_tail_highlights() {
    assert_eq!(
        Query::parse(&"中".repeat(1366)).err(),
        Some("INVALID_QUERY")
    );
    assert_eq!(Query::parse(&"x ".repeat(33)).err(), Some("INVALID_QUERY"));
    assert_eq!(
        Query::parse(r#"regex:"(\w{1000000})""#).err(),
        Some("INVALID_REGEX")
    );
    let entry = entry("合成样本.txt");
    let body = "重".repeat(349_510) + "🗂 证据点";
    let fields = [("body", body)];
    let query = Query::parse("证据点").unwrap();
    let cancelled = AtomicBool::new(false);
    let hit = query
        .matches(&entry, "示例", &fields, &cancelled)
        .unwrap()
        .unwrap();
    assert_eq!(hit.source, "body");
    assert!(hit.excerpt.chars().count() <= 160);
    let [start, end] = hit.ranges[0];
    assert_eq!(
        hit.excerpt
            .chars()
            .skip(start)
            .take(end - start)
            .collect::<String>(),
        "证据点"
    );

    let query = Query::parse("zhongzhongzhongzhongzhongzhongzhongzhongX").unwrap();
    std::thread::scope(|scope| {
        let worker = scope.spawn(|| query.matches(&entry, "示例", &fields, &cancelled));
        std::thread::park_timeout(std::time::Duration::from_millis(3));
        cancelled.store(true, std::sync::atomic::Ordering::Release);
        assert!(matches!(
            worker.join().unwrap(),
            Err(CatalogError::Cancelled)
        ));
    });
}

#[test]
fn filter_keys_ignore_ascii_case_with_quotes_and_exclusion() {
    let name = "Aa.txt";
    let entry = entry(name);
    let fields = [("name", name.into()), ("tag", "进行 中".into())];
    let cancelled = AtomicBool::new(false);
    let search = |query| {
        Query::parse(query)
            .unwrap()
            .matches(&entry, "示例", &fields, &cancelled)
            .unwrap()
            .is_some()
    };
    assert!(search("EXT:txt TaG:\"进行 中\" REGEX:\"(?-i:^Aa)\\.txt$\""));
    assert!(!search("!EXT:txt"));
    assert!(!search("Regex:\"(?-i:^aa)\\.txt$\""));
    assert!(!search("\"EXT:txt\""));
}

#[test]
fn smart_attribute_requires_an_unescaped_separator() {
    for input in [
        r"attr:成本\=预算",
        r#"attr:"成本\\=预算""#,
        r"attr:成本\=预算=",
    ] {
        assert_eq!(Query::parse(input).err(), Some("INVALID_QUERY"), "{input}");
    }
}
