//! 只用本次目录中已核实的在位记录作证。关系和引用仍按实例 ID 回跳，不把位置当身份。
use super::super::super::canvas::Endpoint;
use super::*;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Requested {
    files: HashSet<String>,
    folders: HashSet<String>,
    references: HashSet<String>,
}

#[derive(Default)]
pub(super) struct Sources {
    // 稳定身份 → 本次目录记录 ID、名称。确认过的新件单独区分，只能给对应引用作证。
    matched: HashMap<String, Source>,
}
struct Source {
    record: String,
    name: String,
    kind: TargetKind,
    reviewed: bool,
}
impl Sources {
    pub(super) fn ids(&self) -> impl Iterator<Item = &String> {
        self.matched
            .values()
            .map(|source| &source.record)
            .filter(|id| *id != "root")
    }
    pub(super) fn uses_review(&self) -> bool {
        self.matched.values().any(|source| source.reviewed)
    }
    pub(super) fn observe(
        &mut self,
        requested: &Requested,
        row: &Entry,
        scope: &str,
        aliases: &HashMap<String, Vec<String>>,
    ) {
        let (kind, ids) = match row.kind.as_str() {
            "file" => (TargetKind::File, &requested.files),
            "folder" => (TargetKind::Folder, &requested.folders),
            _ => return,
        };
        if ids.is_empty() {
            return;
        }
        let mut accept = |stable: String, review: bool| {
            if ids.contains(&stable) && (!review || requested.references.contains(&stable)) {
                self.matched.insert(
                    stable,
                    Source {
                        record: row.id.clone(),
                        name: row.path.last().cloned().unwrap_or_default(),
                        kind,
                        reviewed: review,
                    },
                );
            }
        };
        if row.state == "present" {
            for id in std::iter::once(&row.id).chain(aliases.get(&row.id).into_iter().flatten()) {
                accept(record_identity(scope, id), false);
            }
        } else if row.state == "review" && !requested.references.is_empty() {
            accept(reviewed_identity(scope, &row.id), true);
        }
    }

    pub(super) fn verified_name(
        &self,
        t: &TodoTarget,
        verified: &HashSet<String>,
        reference: bool,
    ) -> Option<&str> {
        let source = self.matched.get(&t.stable_id)?;
        (source.kind == t.kind
            && (!source.reviewed || reference)
            && (source.record == "root" || verified.contains(&source.record)))
        .then_some(&source.name)
    }
}

impl Search<'_> {
    pub(super) fn requested(&self, p: &HubProject) -> HashMap<String, Requested> {
        let mut by_folder = HashMap::<String, Requested>::new();
        let mut select = |t: &TodoTarget, reference: bool| {
            if t.space_id != self.state.space_id || t.project_id != p.id {
                return;
            }
            let ids = by_folder.entry(t.folder_id.clone()).or_default();
            match t.kind {
                TargetKind::File => ids.files.insert(t.stable_id.clone()),
                TargetKind::Folder => ids.folders.insert(t.stable_id.clone()),
            };
            if reference {
                ids.references.insert(t.stable_id.clone());
            }
        };
        if self.wants(Kind::Link) {
            for l in &p.canvas_meta.links {
                if !l.hidden.unwrap_or(false) && !l.label.is_empty() {
                    for e in [&l.from_target, &l.to_target].into_iter().flatten() {
                        select(&e.target, false);
                    }
                }
            }
        }
        if self.wants(Kind::Card) || self.wants(Kind::Link) {
            for c in &p.canvas_meta.free_cards {
                if let Some(e) = &c.reference {
                    select(&e.target, true);
                }
            }
        }
        by_folder
    }

    pub(super) fn canvas(&mut self, p: &HubProject, roots: &[files::Root]) -> Result<()> {
        let meta = &p.canvas_meta;
        let visible = |key: &str| !meta.node_styles.get(key).is_some_and(|n| n.hidden);
        let note = |key: &str| {
            meta.node_styles
                .get(key)
                .map(|n| n.note.clone())
                .unwrap_or_default()
        };
        let mut endpoints = BTreeSet::new();
        let project = format!("project:{}", p.id);
        if visible(&project) {
            endpoints.insert(project);
        }
        for t in &meta.topics {
            let key = format!("topic:{}", t.id);
            if !visible(&key) {
                continue;
            }
            if meta
                .free_cards
                .iter()
                .any(|c| c.kind == "topic" && c.id == t.id)
            {
                if !visible(&format!("card:{}", t.id)) {
                    continue;
                }
            } else {
                self.matcher().add(
                    Kind::Topic,
                    &t.id,
                    &t.name,
                    Some(p),
                    p.updated_at,
                    vec![("note", note(&key))],
                )?;
            }
            endpoints.insert(key);
        }
        for c in &meta.free_cards {
            let key = format!("card:{}", c.id);
            if c.ref_folder_id.is_some()
                || c.reference.is_some()
                || matches!(c.kind.as_str(), "reference" | "excerpt")
                || !visible(&key)
            {
                continue;
            }
            let page =
                if c.kind == "knowledge" {
                    let Some(page) = self.state.knowledge_pages.iter().find(|k| {
                        Some(&k.id) == c.ref_knowledge_id.as_ref() && k.trashed_at.is_none()
                    }) else {
                        continue;
                    };
                    Some(page.title.clone())
                } else {
                    None
                };
            let text = if matches!(c.kind.as_str(), "note" | "text" | "url") {
                c.content.as_str()
            } else {
                ""
            };
            let title = if let Some(title) = page.as_deref() {
                title
            } else if c.title.is_empty() {
                text.lines().next().unwrap_or_default()
            } else {
                &c.title
            };
            let mut fields = vec![("note", text.into()), ("note", note(&key))];
            if c.kind == "topic" {
                let topic = format!("topic:{}", c.id);
                if !visible(&topic) {
                    continue;
                }
                fields.push(("note", note(&topic)));
            }
            self.matcher()
                .add(Kind::Card, &c.id, title, Some(p), c.created_at, fields)?;
            endpoints.insert(key);
        }
        for c in &meta.free_cards {
            let Some(e) = &c.reference else {
                continue;
            };
            let key = format!("card:{}", c.id);
            if c.kind != "reference"
                || !visible(&key)
                || c.topic_key.as_ref().is_some_and(|k| !endpoints.contains(k))
            {
                continue;
            }
            if let Some(name) = roots.iter().find_map(|r| r.name_for(&e.target, true)) {
                self.matcher().add(
                    Kind::Card,
                    &c.id,
                    name,
                    Some(p),
                    c.created_at,
                    vec![("note", note(&key))],
                )?;
                endpoints.insert(key);
            }
        }
        let resolved = |key: &str, endpoint: Option<&Endpoint>| match endpoint {
            None => endpoints.contains(key),
            Some(e) => {
                key == format!("target:{}", e.target.stable_id)
                    && visible(key)
                    && roots.iter().any(|r| r.name_for(&e.target, false).is_some())
            }
        };
        for l in &meta.links {
            if !l.hidden.unwrap_or(false)
                && !l.label.is_empty()
                && resolved(&l.from_key, l.from_target.as_ref())
                && resolved(&l.to_key, l.to_target.as_ref())
            {
                self.matcher()
                    .add(Kind::Link, &l.id, &l.label, Some(p), p.updated_at, vec![])?;
            }
        }
        Ok(())
    }
}
