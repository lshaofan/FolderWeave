use super::*;
use std::collections::{HashMap, HashSet};

struct Scrub {
    secrets: BTreeSet<String>,
}
fn fold(value: &str) -> String {
    value.split_whitespace().collect::<String>().to_lowercase()
}
impl Scrub {
    fn new(st: &HubState, p: &HubProject) -> Self {
        let mut secrets = BTreeSet::new();
        let mut add = |s: &str| {
            let key = fold(s);
            if !key.is_empty() {
                secrets.insert(key);
            }
        };
        for c in st.contact_book.list_for_workspace(&st.space_id) {
            for text in [
                Some(c.name.as_str()),
                c.phone.as_deref(),
                c.email.as_deref(),
                c.wechat.as_deref(),
            ]
            .into_iter()
            .flatten()
            .chain(c.custom_fields.values().map(String::as_str))
            {
                add(text)
            }
        }
        for text in [&p.department, &p.details.location, &p.notes, &p.code] {
            add(text)
        }
        for m in &p.members {
            add(&m.name)
        }
        let progress = format!("{}%", p.progress);
        for (field, value) in [
            ("progress", progress.as_str()),
            ("name", p.name.as_str()),
            ("projectType", &p.project_type),
            ("startDate", p.start_date.as_deref().unwrap_or_default()),
            ("dueDate", p.due_date.as_deref().unwrap_or_default()),
        ] {
            if st
                .prefs
                .field_labels
                .get(field)
                .is_some_and(|f| f.visibility == "hidden")
            {
                add(value)
            }
        }
        for v in p.canvas_meta.node_styles.values() {
            add(&v.note)
        }
        let meta = &p.canvas_meta;
        for topic in &meta.topics {
            if style(meta, &format!("topic:{}", topic.id)).is_some() {
                add(&topic.name)
            }
        }
        for card in &meta.free_cards {
            if style(meta, &format!("card:{}", card.id)).is_some() {
                add(&card.title);
                add(&card.content)
            }
        }
        Self { secrets }
    }
    fn sensitive(&self, s: &str) -> bool {
        let flat = fold(s);
        // 闭合标签仍然是要显示的文字；渲染阶段对全部用户文本做 HTML 转义。
        let check = flat.replace("</", "<");
        check.contains(['/', '\\', '@', '¥', '￥', '$', '€', '£', '₩'])
            || [
                "金额",
                "报价",
                "收款",
                "付款",
                "预算",
                "单价",
                "总价",
                "微信",
                "电话",
                "联系人",
                "私人",
                "禁止导出",
                "未定稿",
                "草稿",
                "绝密",
                "password",
                "secret",
                "private",
                "internal",
            ]
            .iter()
            .any(|m| check.contains(m))
            || check.chars().any(|c| c.is_numeric())
                && ["元", "rmb", "cny", "usd"]
                    .iter()
                    .any(|m| check.contains(m))
            || weave_app::diagnostics::restricted_export_text(&check)
            || weave_app::diagnostics::restricted_export_text(s)
            || self.secrets.iter().any(|k| flat.contains(k))
            || s.chars().any(|c| {
                c.is_control() && !c.is_whitespace()
                    || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
    }
}

pub(super) struct Item {
    pub key: String,
    pub parent: Option<String>,
    pub kind: &'static str,
    pub title: String,
    pub content: String,
    pub proof: Option<String>,
    pub blocked: Option<&'static str>,
}

pub(super) fn style(meta: &HubProjectCanvasMeta, key: &str) -> Option<&'static str> {
    let style = meta.node_styles.get(key)?;
    if style.hidden && !style.share_restricted() {
        return Some("hidden");
    }
    if style
        .version_status
        .as_deref()
        .is_some_and(|v| !matches!(v, "" | "final"))
    {
        return Some("unverified");
    }
    match style.visibility {
        Some(Visibility::Private) => Some("private"),
        Some(Visibility::Internal) => Some("internal"),
        _ => None,
    }
}
fn check(q: &Query) -> Result<()> {
    if [q.keys.len(), q.exclude_keys.len(), q.mask_keys.len()]
        .into_iter()
        .any(|n| n > MAX_NODES)
        || q.visible_keys.len()
            > if q.scope == Scope::All {
                MAX_NODES
            } else {
                8192
            }
        || q.visible_keys.iter().map(String::len).sum::<usize>() > 8 * 1024 * 1024
    {
        return Err(fault("REPORT_TOO_LARGE"));
    }
    for list in [&q.keys, &q.visible_keys, &q.exclude_keys, &q.mask_keys] {
        let mut seen = HashSet::new();
        if list.iter().any(|k| {
            k.is_empty() || k.len() > 4096 || k.chars().any(char::is_control) || !seen.insert(k)
        }) {
            return Err(fault("INVALID_INPUT"));
        }
    }
    match q.scope {
        Scope::All if q.keys.is_empty() => Ok(()),
        Scope::Branch if q.keys.len() == 1 => Ok(()),
        Scope::Selection if !q.keys.is_empty() => Ok(()),
        _ => Err(fault("INVALID_INPUT")),
    }
}
pub(super) fn build(
    host: &Desktop,
    s: &str,
    inner: &mut Inner,
    st: &HubState,
    p: &HubProject,
    q: &Query,
) -> Result<Projection> {
    check(q)?;
    let meta = &p.canvas_meta;
    let project_key = format!("project:{}", p.id);
    let mut rows = vec![];
    let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
    // 拉出主题前后的引用分别指向 topic 和 card。仅在分享副本把同号主题合并。
    let mut aliases = HashMap::new();
    let mut topics = HashMap::new();
    let scrub = Scrub::new(st, p);
    let mut masked: BTreeSet<_> = q.mask_keys.iter().cloned().collect();
    for topic in &meta.topics {
        topics.insert(&topic.id, rows.len());
        rows.push(Item {
            key: format!("topic:{}", topic.id),
            parent: None,
            kind: "topic",
            title: topic.name.clone(),
            content: String::new(),
            proof: None,
            blocked: None,
        });
        if !topic.item_keys.is_empty() {
            *counts.entry("unverified").or_default() += topic.item_keys.len()
        }
    }
    for c in &meta.free_cards {
        if c.kind == "reference" {
            continue;
        }
        let kind = if c.kind == "text" { "text" } else { "topic" };
        let safe = matches!(c.kind.as_str(), "topic" | "text")
            && c.reference.is_none()
            && c.ref_folder_id.is_none()
            && c.ref_knowledge_id.is_none()
            && c.attachment_id.is_none()
            && c.ref_rel_path.is_empty()
            && c.image_data_url.is_none()
            && c.topic_key.is_none();
        if let Some(&index) = topics.get(&c.id).filter(|_| c.kind == "topic") {
            let topic = &mut rows[index];
            let key = format!("card:{}", c.id);
            topic.blocked = style(meta, &key).or_else(|| (!safe).then_some("unverified"));
            if scrub.sensitive(&c.title) {
                masked.insert(topic.key.clone());
            }
            topic.content = c.content.clone();
            aliases.insert(key, topic.key.clone());
            continue;
        }
        rows.push(Item {
            key: format!("card:{}", c.id),
            parent: c.topic_key.clone(),
            kind,
            title: c.title.clone(),
            content: c.content.clone(),
            proof: None,
            blocked: (!safe).then_some("unverified"),
        });
    }
    rows.extend(files::collect(host, s, inner, st, p, q, &mut masked)?);
    if q.scope == Scope::All && (rows.len() > MAX_NODES || meta.links.len() > 4000) {
        return Err(fault("REPORT_TOO_LARGE"));
    }
    for row in &mut rows {
        if let Some(parent) = row.parent.as_ref().and_then(|k| aliases.get(k)) {
            row.parent = Some(parent.clone());
        }
    }
    let selected: HashSet<_> = q.keys.iter().map(|k| aliases.get(k).unwrap_or(k)).collect();
    let by_key: HashMap<_, _> = rows.iter().map(|r| (&r.key, r)).collect();
    if by_key.len() != rows.len()
        || selected
            .iter()
            .any(|&k| k != &project_key && !by_key.contains_key(k))
    {
        return Err(fault("INVALID_INPUT"));
    }
    let mut excluded: BTreeSet<_> = q.exclude_keys.iter().cloned().collect();
    meta.extend_topic_aliases(&mut excluded);
    meta.extend_topic_aliases(&mut masked);
    let mut masked_proofs = HashSet::new();
    let mut excluded_proofs = HashSet::new();
    for r in &rows {
        if let Some(proof) = &r.proof {
            if masked.contains(&r.key) {
                masked_proofs.insert(proof);
            }
            if excluded.contains(&r.key)
                || r.parent
                    .as_ref()
                    .is_some_and(|parent| excluded.contains(parent))
            {
                excluded_proofs.insert(proof);
            }
        }
    }
    let mut out = Projection::default();
    let mut ids = HashMap::new();
    let mut parents = vec![];
    let denied = |key: &String| {
        if excluded.contains(key) {
            Some("excluded")
        } else {
            style(meta, key)
        }
    };
    let mut scoped_nodes = 0;
    for r in &rows {
        let mut blocked = denied(&project_key).or(r.blocked);
        let mut in_scope = q.scope == Scope::All
            || selected.contains(&r.key)
            || q.scope == Scope::Branch && selected.contains(&project_key);
        let mut walker = Some(r);
        let mut depth = 0;
        while let Some(current) = walker {
            depth += 1;
            if depth > 132 {
                return Err(fault("INVALID_INPUT"));
            }
            if q.scope == Scope::Branch && selected.contains(&current.key) {
                in_scope = true
            }
            blocked = blocked.or_else(|| denied(&current.key)).or(current.blocked);
            walker = current
                .parent
                .as_ref()
                .map(|key| {
                    by_key
                        .get(key)
                        .copied()
                        .ok_or_else(|| fault("INVALID_INPUT"))
                })
                .transpose()?;
        }
        if !in_scope {
            continue;
        }
        scoped_nodes += 1;
        if scoped_nodes > MAX_NODES {
            return Err(fault("REPORT_TOO_LARGE"));
        }
        if r.proof
            .as_ref()
            .is_some_and(|v| excluded_proofs.contains(v))
        {
            blocked = Some("excluded");
        }
        if let Some(reason) = blocked {
            *counts.entry(reason).or_default() += 1;
            continue;
        }
        if meta
            .node_styles
            .get(&r.key)
            .is_some_and(|style| !style.note.is_empty())
        {
            *counts.entry("note").or_default() += 1;
        }
        let mask = masked.contains(&r.key)
            || r.proof.as_ref().is_some_and(|v| masked_proofs.contains(v))
            || scrub.sensitive(&r.title)
            || scrub.sensitive(&r.content);
        if mask {
            masked.insert(r.key.clone());
        }
        let id = format!("n{}", out.nodes.len() + 1);
        if let Some(proof) = &r.proof {
            out.proofs.push(proof.clone());
        }
        ids.insert(&r.key, id.clone());
        parents.push(r.parent.as_ref());
        out.nodes.push(Node {
            source_key: r.key.clone(),
            id,
            parent_id: None,
            kind: r.kind,
            title: if mask {
                "已隐去".into()
            } else {
                r.title.clone()
            },
            content: if mask {
                String::new()
            } else {
                r.content.clone()
            },
            masked: mask,
        });
    }
    for (node, parent) in out.nodes.iter_mut().zip(parents) {
        node.parent_id = parent.and_then(|k| ids.get(k).cloned())
    }
    let mut scoped_links = 0;
    for l in &meta.links {
        let from = aliases.get(&l.from_key).unwrap_or(&l.from_key);
        let to = aliases.get(&l.to_key).unwrap_or(&l.to_key);
        if let (Some(a), Some(b)) = (ids.get(from), ids.get(to)) {
            scoped_links += 1;
            if scoped_links > 4000 {
                return Err(fault("REPORT_TOO_LARGE"));
            }
            if a != b
                && !l.hidden.unwrap_or(false)
                && l.from_target.is_none()
                && l.to_target.is_none()
                && !masked.contains(from)
                && !masked.contains(to)
                && !scrub.sensitive(&l.label)
            {
                out.links.push(Link {
                    from_id: a.clone(),
                    to_id: b.clone(),
                    label: l.label.clone(),
                });
                continue;
            }
        }
        if ids.contains_key(from) || ids.contains_key(to) || q.scope == Scope::All {
            *counts.entry("link").or_default() += 1
        }
    }
    out.exclusions = counts
        .into_iter()
        .map(|(reason, count)| Exclusion { reason, count })
        .collect();
    out.warnings = vec!["TEXT_ONLY", "REVIEW_REQUIRED"];
    Ok(out)
}
