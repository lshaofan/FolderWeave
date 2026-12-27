use super::*;
use projection::Item;
use std::collections::{HashMap, HashSet};
use targets::share::Request;
use targets::TargetKind;

fn parse(key: &str) -> Result<(&str, Vec<String>)> {
    let bad = || fault("INVALID_INPUT");
    let (folder, tail) = key.split_once("::").ok_or_else(bad)?;
    if folder.is_empty() || folder.contains(['/', ':', '\\']) {
        return Err(bad());
    }
    let path: Vec<_> = if tail.is_empty() {
        vec![]
    } else {
        tail.split('/').map(str::to_owned).collect()
    };
    if path.len() > 128
        || path.iter().any(|v| {
            matches!(v.as_str(), "" | "." | "..") || v.contains(['\\', ':']) || v.len() > 1024
        })
    {
        return Err(bad());
    }
    Ok((folder, path))
}

pub(super) fn collect(
    host: &Desktop,
    s: &str,
    inner: &mut Inner,
    st: &HubState,
    p: &HubProject,
    q: &Query,
    masked: &mut BTreeSet<String>,
) -> Result<Vec<Item>> {
    let meta = &p.canvas_meta;
    let mut folders: BTreeMap<&str, BTreeSet<Vec<String>>> = BTreeMap::new();
    let mut display = BTreeSet::new();
    let mut selected: BTreeSet<_> = q.keys.iter().cloned().collect();
    meta.extend_topic_aliases(&mut selected);
    let mut exclusions: BTreeSet<_> = q.exclude_keys.iter().cloned().collect();
    meta.extend_topic_aliases(&mut exclusions);
    let branch = if q.scope == Scope::Branch {
        q.keys
            .first()
            .filter(|k| k.contains("::"))
            .map(|k| parse(k))
            .transpose()?
    } else {
        None
    };
    let whole = q.scope == Scope::All
        || q.scope == Scope::Branch && q.keys.first() == Some(&format!("project:{}", p.id));
    for k in q
        .visible_keys
        .iter()
        .chain(q.keys.iter().filter(|k| k.contains("::")))
    {
        let (folder, path) = parse(k)?;
        // 可见列表可能来自整张大图。范围以外的文件不占预算，也无需打开；
        // 已存否决规则、遮罩来源及每个选中项的祖先仍由宿主单独核实。
        if !whole
            && !selected.contains(k)
            && !branch
                .as_ref()
                .is_some_and(|(id, base)| *id == folder && path.starts_with(base))
        {
            continue;
        }
        folders.entry(folder).or_default().insert(path.clone());
        display.insert((folder, path));
    }
    let mut paths = HashMap::new();
    let mut forbidden = HashSet::new();
    let excluded: HashSet<_> = q.exclude_keys.iter().map(String::as_str).collect();
    let refs: Vec<_> = meta
        .free_cards
        .iter()
        .filter_map(|card| {
            let t = &card.reference.as_ref()?.target;
            if card.kind != "reference" || t.space_id != st.space_id || t.project_id != p.id {
                return None;
            }
            let key = format!("card:{}", card.id);
            if projection::style(meta, &key).is_some()
                || card
                    .topic_key
                    .as_ref()
                    .is_some_and(|k| projection::style(meta, k).is_some())
            {
                forbidden.insert(t.stable_id.clone());
                return None;
            }
            if whole
                || selected.contains(&key)
                || masked.contains(&key)
                || exclusions.contains(&key)
                || card.topic_key.as_ref().is_some_and(|k| {
                    exclusions.contains(k) || (q.scope == Scope::Branch && selected.contains(k))
                })
            {
                Some((t, key))
            } else {
                None
            }
        })
        .collect();
    if !refs.is_empty() {
        let mut access = targets::activity_access::Access::new(host, st, p, s, inner)?;
        for (t, _) in &refs {
            access.request(t)
        }
        for (t, k) in refs {
            if let Some(path) = access.target(t) {
                folders
                    .entry(&t.folder_id)
                    .or_default()
                    .insert(path.clone());
                // 缩小选区后，已遮罩的位置可能不再出现在 visibleKeys，仍须按同根授权别名复查。
                if st.share_position_masked(&p.id, &t.folder_id, &path, masked) {
                    masked.insert(k.clone());
                }
                paths.insert(k, (t, path));
            }
        }
    }
    if folders.len() > 64 {
        return Err(fault("REPORT_TOO_LARGE"));
    }
    let request = Request {
        host,
        session: s,
        state: st,
        project: p,
        excluded: &excluded,
        forbidden: &forbidden,
        paths: host.load_private_paths(&st.space_id)?,
    };
    let mut eligible = HashMap::new();
    for (folder, wanted) in folders {
        if let Ok(labels) = request.labels(inner, folder, &wanted) {
            eligible.insert(folder, labels);
        }
    }
    let mut items = vec![];
    for (folder, path) in &display {
        let key = format!("{folder}::{}", path.join("/"));
        let found = eligible.get(folder).and_then(|map| map.get(path));
        let parent = (0..path.len())
            .rev()
            .find(|n| display.contains(&(*folder, path[..*n].to_vec())))
            .map(|n| format!("{folder}::{}", path[..n].join("/")));
        let blocked = if found.is_some() {
            None
        } else {
            (0..=path.len())
                .find_map(|n| {
                    let key = format!("{folder}::{}", path[..n].join("/"));
                    if q.exclude_keys.contains(&key) {
                        Some("excluded")
                    } else {
                        projection::style(meta, &key)
                    }
                })
                .or(Some("unverified"))
        };
        items.push(Item {
            key,
            parent,
            kind: if found.is_some_and(|r| r.directory) {
                "folder"
            } else {
                "file"
            },
            title: found.map(|r| r.title.clone()).unwrap_or_default(),
            content: String::new(),
            blocked,
            proof: found.map(|r| r.proof.clone()),
        });
    }
    for c in meta.free_cards.iter().filter(|c| c.kind == "reference") {
        let key = format!("card:{}", c.id);
        let found = paths.get(&key).and_then(|(t, path)| {
            eligible
                .get(t.folder_id.as_str())?
                .get(path)
                .filter(|label| {
                    label.directory == (t.kind == TargetKind::Folder)
                        && label.stable.contains(&t.stable_id)
                })
        });
        items.push(Item {
            key,
            parent: c.topic_key.clone(),
            kind: if found.is_some_and(|r| r.directory) {
                "folder"
            } else {
                "file"
            },
            title: found.map(|r| r.title.clone()).unwrap_or_default(),
            content: String::new(),
            blocked: found.is_none().then_some("unverified"),
            proof: found.map(|r| r.proof.clone()),
        });
    }
    Ok(items)
}
