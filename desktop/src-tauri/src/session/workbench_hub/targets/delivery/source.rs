use super::*;

pub(super) struct Root {
    pub(super) scan: TargetScan,
    q: HubTargetQuery,
    files: GraphFiles,
    scope: String,
    groups: Vec<Group>,
    hidden: HashSet<Vec<String>>,
    overlaps: Vec<Vec<String>>,
    alias_folders: BTreeSet<String>,
}
pub(super) fn sensitive(n: &str) -> bool {
    let stripped = strip_tokens(n);
    restricted_component(n) || (stripped != n && restricted_component(&stripped))
}

fn restricted_component(n: &str) -> bool {
    let folded = n.to_lowercase();
    [
        "私密",
        "内部",
        "机密",
        "保密",
        "敏感",
        "成本",
        "密码",
        "工资",
        "身份证",
        "银行卡",
        "通讯录",
        "confidential",
        "private",
        "internal",
        "secret",
        "password",
    ]
    .iter()
    .any(|s| folded.contains(s))
        || weave_app::diagnostics::restricted_export_text(n)
        || n.contains('@')
        || n.split(|c: char| !c.is_ascii_digit())
            .any(|s| s.len() >= 11)
}
impl Root {
    pub(super) fn visible(&self, state: &HubState, t: &TodoTarget, path: &[String]) -> bool {
        let Some(project) = state.projects.iter().find(|p| p.id == t.project_id) else {
            return false;
        };
        // 目录入口本身及每一级祖先也参与检查。兼容只保存路径隐藏设置的旧档。
        if !project
            .folders
            .iter()
            .any(|f| f.id == t.folder_id && !sensitive(&f.name))
            || !self
                .scan
                .root
                .0
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| !sensitive(n))
            || (0..=path.len()).any(|i| self.hidden.contains(&path[..i]))
        {
            return false;
        }
        // 同一项目的父、子根具有独立的版本和隐藏设置。重叠部分不扩大任一
        // 授权范围，也不通过另一入口推定它是可交付的独立文件。
        if !self.overlaps.is_empty() {
            let key = path
                .iter()
                .map(|p| TransferDir::name_key(p))
                .collect::<Vec<_>>();
            if self.overlaps.iter().any(|prefix| key.starts_with(prefix)) {
                return false;
            }
        }
        let meta = &project.canvas_meta;
        !meta
            .node_styles
            .get(&format!("{}::", t.folder_id))
            .is_some_and(|m| m.hidden)
            && !meta
                .node_styles
                .get(&format!("target:{}", t.stable_id))
                .is_some_and(|m| m.hidden)
            && path.iter().enumerate().all(|(i, n)| {
                let folder = t.kind == TargetKind::Folder || i + 1 < path.len();
                !n.starts_with('.')
                    && !sensitive(n)
                    && !should_hide_entry(n, folder, &state.prefs.file_display)
                    && pages::canvas_visible(&t.folder_id, meta, &path[..i], n, folder)
            })
    }
    pub(super) fn open(host: &Desktop, s: &str, state: &HubState, t: &TodoTarget) -> Result<Self> {
        if t.space_id != state.space_id {
            return Err(invalid());
        }
        let q = HubTargetQuery {
            space_id: t.space_id.clone(),
            project_id: t.project_id.clone(),
            folder_id: t.folder_id.clone(),
            kind: TargetKind::File,
            expected_revision: state.revision,
            selector: Selector::Record {
                stable_id: t.stable_id.clone(),
            },
        };
        q.validate()?;
        let mut inner = host.active(s)?;
        let raw = host.target_root(&mut inner, &q)?.0;
        let root = raw.canonicalize().map_err(BrowseError::from)?;
        let private = host.root.canonicalize().map_err(BrowseError::from)?;
        if root.starts_with(&private) || private.starts_with(&root) {
            return Err(BrowseError::AccessDenied.into());
        }
        let key = |p: &Path| {
            p.components()
                .map(|c| TransferDir::name_key(&c.as_os_str().to_string_lossy()))
                .collect::<Vec<_>>()
        };
        let here = key(&root);
        let paths = host.load_private_paths(&t.space_id)?;
        let mut overlaps = Vec::new();
        for (folder, binding) in &state.root_bindings {
            if binding.project_id != t.project_id || *folder == t.folder_id {
                continue;
            }
            let Some(path) = paths.get(folder) else {
                continue;
            };
            let other = key(&path.canonicalize().unwrap_or_else(|_| path.clone()));
            if here.starts_with(&other) {
                overlaps.push(Vec::new());
                break;
            }
            if let Some(tail) = other.strip_prefix(here.as_slice()) {
                overlaps.push(tail.to_vec());
            }
        }
        drop(inner);
        let (scan, graph) = host.scan_root(s, &q)?;
        if scan.root.0 != raw {
            return Err(stale());
        }
        let scope = q.scope(&scan.root.1)?;
        let hidden_ids: HashSet<_> = state
            .projects
            .iter()
            .filter(|p| p.id == t.project_id)
            .flat_map(|p| &p.canvas_meta.node_styles)
            .filter(|(_, v)| v.hidden)
            .filter_map(|(k, _)| k.strip_prefix("target:"))
            .collect();
        let mut keys = HashSet::new();
        let mut alias_folders = BTreeSet::new();
        // 同一物理根可因改名同时保留两个不同编号。在册和已撤编号都只能
        // 收窄本次交付范围，不能据此读取曾经授权的目录或恢复其关联。
        for (id, key, _) in state.project_grant_keys(&t.project_id) {
            if *key != scan.root.1 {
                keys.insert(key.as_str());
            } else if *id != q.folder_id {
                alias_folders.insert(id.clone());
            }
        }
        let files = graph.resolve(None)?;
        #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
        if let Some(action) = tests::AFTER_GRAPH.take() {
            action();
        }
        // 解码目录清单时其它窗口可以撤权。重新打开根及逐级核验祖先期间
        // 保持会话锁，随后释放锁，再用已核实的证据筛选清单。
        let (groups, exclusions) = {
            let mut inner = host.active(s)?;
            if !scan.authorized() {
                return Err(weave_app::browser::catalog::CatalogError::Cancelled.into());
            }
            #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
            tests::REOPEN.set(tests::REOPEN.get() + 1);
            let groups = versions::native_groups(&mut inner, s, &scan.browser, &scope)?;
            (groups, files.delivery_exclusions(&keys)?)
        };
        let mut hidden: HashSet<_> = exclusions.collect();
        for folder in std::iter::once(&q.folder_id).chain(&alias_folders) {
            if *folder != q.folder_id {
                let prefix = format!("{folder}::");
                for (k, v) in state
                    .projects
                    .iter()
                    .filter(|p| p.id == t.project_id)
                    .flat_map(|p| &p.canvas_meta.node_styles)
                {
                    if let Some(path) = k.strip_prefix(&prefix).filter(|_| v.hidden) {
                        hidden.insert(
                            path.split('/')
                                .filter(|s| !s.is_empty())
                                .map(String::from)
                                .collect(),
                        );
                    }
                }
            }
            if hidden_ids.is_empty() {
                continue;
            }
            let q = HubTargetQuery {
                folder_id: folder.clone(),
                ..q.clone()
            };
            let scope = q.scope(&scan.root.1)?;
            let folder_scope = HubTargetQuery {
                kind: TargetKind::Folder,
                ..q.clone()
            }
            .scope(&scan.root.1)?;
            if hidden_ids.contains(record_identity(&folder_scope, "root").as_str()) {
                hidden.insert(Vec::new());
            }
            for row in &scan.view.records {
                let domain = if row.kind == "folder" {
                    &folder_scope
                } else {
                    &scope
                };
                if std::iter::once(&row.id)
                    .chain(scan.aliases.get(&row.id).into_iter().flatten())
                    .any(|id| hidden_ids.contains(record_identity(domain, id).as_str()))
                {
                    hidden.insert(row.path.clone());
                }
            }
        }
        Ok(Self {
            hidden,
            overlaps,
            alias_folders,
            scan,
            files,
            scope,
            q,
            groups,
        })
    }
    pub(super) fn validate(&self, host: &Desktop, s: &str, inner: &mut Inner) -> Result<()> {
        self.scan.validate(host, s, inner, &self.q)?;
        if !self.files.current(&self.scan.browser, inner.store()?, s)
            || self.groups != versions::native_groups(inner, s, &self.scan.browser, &self.scope)?
        {
            return Err(stale());
        }
        Ok(())
    }
    pub(super) fn dir(&self, path: &[String]) -> Result<TransferDir> {
        let lease = self.scan.permission.clone();
        Ok(TransferDir::open_while(
            &self.scan.root.0,
            &self.scan.root.1,
            path,
            Arc::new(move || lease.strong_count() > 0),
        )?)
    }
    pub(super) fn resolve(&self, t: &TodoTarget) -> Result<Option<&Entry>> {
        let q = HubTargetQuery {
            kind: t.kind,
            selector: Selector::Record {
                stable_id: t.stable_id.clone(),
            },
            ..self.q.clone()
        };
        q.validate()?;
        let scope = q.scope(&self.scan.root.1)?;
        if t.kind == TargetKind::Folder && t.stable_id == record_identity(&scope, "root") {
            return Ok(None);
        }
        let row = q.select(&self.scan.view.records, |rid| {
            self.scan.stable_id(&scope, rid, &q.selector)
        })?;
        let wanted = HashSet::from([row.id.clone()]);
        if self
            .files
            .verified_record_ids_with(&wanted, || self.scan.before_record())?
            != wanted
        {
            return Err(fault("AMBIGUOUS"));
        }
        Ok(Some(row))
    }
    pub(super) fn folder(&self, state: &HubState, t: &TodoTarget) -> Result<Vec<String>> {
        if t.kind != TargetKind::Folder {
            return Err(invalid());
        }
        let path = self.resolve(t)?.map(|r| r.path.clone()).unwrap_or_default();
        if !self.visible(state, t, &path) {
            return Err(BrowseError::AccessDenied.into());
        }
        Ok(path)
    }
    pub(super) fn version<'a>(
        &'a self,
        state: &'a HubState,
        row: &Entry,
    ) -> Result<Option<(&'a Group, bool)>> {
        let mut ids = HashSet::from([record_identity(&self.scope, &row.id)]);
        if let Some(aliases) = self.scan.aliases.get(&row.id) {
            for a in aliases {
                if self
                    .scan
                    .aliases
                    .iter()
                    .any(|(r, x)| r != &row.id && x.contains(a))
                    || self
                        .scan
                        .view
                        .records
                        .iter()
                        .any(|r| &r.id == a && r.id != row.id)
                {
                    return Err(fault("AMBIGUOUS"));
                }
                ids.insert(record_identity(&self.scope, a));
            }
        }
        let mut result = None;
        let saved = state.version_index.get(&self.q.project_id);
        // 同一物理目录重新授权后作用域会变化。只比对已知原件的历史身份以阻止
        // 将未恢复的旧稿当作独立文件交付，不借此续接旧关系或恢复访问权。
        if let Some(index) = saved {
            let folders: BTreeSet<_> = index
                .groups
                .iter()
                .flat_map(|g| &g.members)
                .filter_map(|m| index.targets.get(m))
                .map(|t| &t.folder_id)
                .filter(|f| {
                    **f != self.q.folder_id
                        && (state.canvas_binding(&self.q.project_id, f).is_none()
                            || self.alias_folders.contains(*f))
                })
                .collect();
            for folder in folders {
                let old = HubTargetQuery {
                    folder_id: folder.clone(),
                    ..self.q.clone()
                }
                .scope(&self.scan.root.1)?;
                if std::iter::once(&row.id)
                    .chain(self.scan.aliases.get(&row.id).into_iter().flatten())
                    .any(|id| {
                        let prior = record_identity(&old, id);
                        index.groups.iter().any(|g| g.members.contains(&prior))
                    })
                {
                    return Err(fault("VERSION_CONFLICT"));
                }
            }
        }
        for group in self
            .groups
            .iter()
            .chain(saved.iter().flat_map(|v| &v.groups))
        {
            for m in &group.members {
                if ids.contains(m)
                    && result
                        .replace((group, group.final_id.as_ref() == Some(m)))
                        .is_some()
                {
                    return Err(fault("VERSION_CONFLICT"));
                }
            }
        }
        if let Some((g, _)) = result {
            if !g.valid()
                || g.members.iter().any(|id| {
                    self.groups
                        .iter()
                        .chain(saved.iter().flat_map(|v| &v.groups))
                        .filter(|h| h.members.contains(id))
                        .count()
                        != 1
                })
            {
                return Err(fault("VERSION_CONFLICT"));
            }
        }
        Ok(result)
    }
    pub(super) fn read(&self, state: &HubState, row: &Entry) -> Result<(String, Vec<u8>)> {
        self.read_original(state, row, None)
    }
    pub(super) fn read_original(
        &self,
        state: &HubState,
        row: &Entry,
        expected: Option<&weave_app::browser::TransferStamp>,
    ) -> Result<(String, Vec<u8>)> {
        let (name, path) = row.path.split_last().ok_or_else(invalid)?;
        let d = self.dir(path)?;
        let wanted = HashSet::from([row.id.clone()]);
        Ok(d.delivery_input(name, |stamp| {
            expected.is_none_or(|proof| proof.same_identity(stamp))
                && self
                    .files
                    .includes_transfer_file(&wanted, stamp)
                    .unwrap_or(false)
                && !state
                    .transfers
                    .values()
                    .any(|b| b.blocks_delivery(d.key(), name, Some(stamp)))
        })?)
    }
    pub(super) fn target(&self, t: &TodoTarget, row: &Entry) -> HubTarget {
        self.q.clone().answer(
            t.stable_id.clone(),
            row.path.clone(),
            self.scan.view.revision.clone(),
        )
    }
    fn add(&self, chosen: &mut BTreeMap<String, TodoTarget>, t: &TodoTarget) -> Result<()> {
        let row = self.resolve(t)?;
        if t.kind == TargetKind::File {
            let id = record_identity(&self.scope, &row.ok_or_else(invalid)?.id);
            if chosen.insert(id, t.clone()).is_some() {
                return Err(fault("DUPLICATE_SOURCE"));
            }
        } else {
            let parent = row.map_or(&[][..], |e| e.path.as_slice());
            for r in &self.scan.view.records {
                if r.kind != "file" || !r.path.starts_with(parent) {
                    continue;
                }
                let id = record_identity(&self.scope, &r.id);
                let target = TodoTarget {
                    stable_id: id.clone(),
                    kind: TargetKind::File,
                    ..t.clone()
                };
                if chosen.insert(id, target).is_some() {
                    return Err(fault("DUPLICATE_SOURCE"));
                }
                if chosen.len() > LIMIT {
                    return Err(fault("DELIVERY_LIMIT"));
                }
            }
        }
        Ok(())
    }
}

impl Prepared {
    pub(super) fn validate(&self, host: &Desktop, s: &str, inner: &mut Inner) -> Result<()> {
        self.peers.validate(host, s, inner)?;
        for root in self.roots.values() {
            root.validate(host, s, inner)?
        }
        Ok(())
    }
}

pub(super) const EXTRA: [&str; 3] = ["delivery-manifest.json", "SHA256SUMS.txt", "signoff.csv"];
fn strip_tokens(name: &str) -> String {
    let mut value = name.trim().to_owned();
    for token in ["（副本）", "(副本)", " - 副本", "【定稿】", "[定稿]"] {
        value = value.replace(token, "");
    }
    value
}
fn clean(name: &str) -> Option<String> {
    let value = strip_tokens(name);
    let trimmed = value.trim();
    (valid_name(trimmed)
        && !sensitive(trimmed)
        && !trimmed.starts_with(['=', '+', '-', '@'])
        && !trimmed
            .chars()
            .any(|c| matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')))
    .then(|| trimmed.to_owned())
}
impl Item {
    fn blocked(t: &TodoTarget, reason: &'static str) -> Self {
        Self {
            stable_id: t.stable_id.clone(),
            folder_id: t.folder_id.clone(),
            rel_path: None,
            output_name: None,
            size: None,
            sha256: None,
            group_id: None,
            final_id: None,
            blocked_reason: Some(reason),
            proof: String::new(),
        }
    }
}
impl Desktop {
    pub(super) fn prepare_delivery_package(
        &self,
        s: &str,
        q: &Query,
        id: String,
    ) -> Result<Prepared> {
        let state = self.delivery_state(s, &q.space_id, &q.project_id, q.expected_revision)?;
        let mut roots = BTreeMap::new();
        let mut peers = peers::Peers::default();
        let mut chosen = BTreeMap::new();
        let mut selected_dirs = Vec::new();
        for e in q.selection.iter().chain([&q.destination]) {
            let t = &e.target;
            if !roots.contains_key(&t.folder_id) {
                if roots.len() >= 32 {
                    return Err(fault("DELIVERY_LIMIT"));
                }
                let root = Root::open(self, s, &state, t)?;
                roots.insert(t.folder_id.clone(), root);
            }
            let root = &roots[&t.folder_id];
            if e.catalog_revision.as_ref() != Some(&root.scan.view.revision) {
                return Err(stale());
            }
        }
        let d = &q.destination.target;
        let destination = &roots[&d.folder_id];
        let dest_path = destination.folder(&state, d)?;
        let dest = destination.dir(&dest_path)?;
        let output = q.output();
        if dest.occupied(&output)? {
            return Err(fault("TARGET_EXISTS"));
        }
        if state
            .transfers
            .values()
            .any(|b| b.blocks_delivery(dest.key(), &output, None))
        {
            return Err(fault("TRANSFER_PENDING"));
        }
        for e in &q.selection {
            let t = &e.target;
            let root = &roots[&t.folder_id];
            if t.kind == TargetKind::Folder {
                let path = root.folder(&state, t)?;
                selected_dirs.push(root.scan.root.0.join(path.iter().collect::<PathBuf>()));
            }
            root.add(&mut chosen, t)?;
        }
        let out = destination
            .scan
            .root
            .0
            .join(dest_path.iter().collect::<PathBuf>())
            .canonicalize()
            .map_err(BrowseError::from)?;
        for dir in selected_dirs {
            if out.starts_with(dir.canonicalize().map_err(BrowseError::from)?) {
                return Err(fault("RECURSIVE_OUTPUT"));
            }
        }
        if chosen.len() > LIMIT {
            return Err(fault("DELIVERY_LIMIT"));
        }
        let mut items = vec![];
        let mut entries = BTreeMap::new();
        let mut risks = BTreeSet::new();
        let mut hashes = HashSet::new();
        let mut names: HashSet<_> = EXTRA.into_iter().map(TransferDir::name_key).collect();
        let mut bytes = 0;
        let mut budget = weave_app::archive::ArchiveLimits::default();
        let mut exclude: HashSet<_> = q.exclude.iter().collect();
        if exclude.len() != q.exclude.len() {
            return Err(invalid());
        }
        for t in chosen.values() {
            if exclude.remove(&t.stable_id) {
                continue;
            }
            let src = &roots[&t.folder_id];
            let row = match src.resolve(t) {
                Ok(Some(row)) => row,
                Err(Error::Query {
                    code: "AMBIGUOUS" | "NOT_FOUND",
                }) => {
                    items.push(Item::blocked(t, "UNVERIFIED"));
                    continue;
                }
                _ => return Err(stale()),
            };
            if !src.visible(&state, t, &row.path) {
                items.push(Item::blocked(t, "RESTRICTED"));
                continue;
            }
            let mut x = Item::blocked(t, "INVALID_NAME");

            let original = row.path.last().ok_or_else(invalid)?;
            let Some(name) = clean(original) else {
                items.push(x);
                continue;
            };
            x.rel_path = Some(row.path.clone());
            x.size = row.size;
            x.output_name = Some(name.clone());
            match src.version(&state, row) {
                Ok(Some((g, final_file))) => {
                    x.group_id = Some(g.id.clone());
                    if peers.conflict(self, s, &state, t, g)? {
                        x.blocked_reason = Some("VERSION_CONFLICT");
                        items.push(x);
                        continue;
                    }
                    if !final_file {
                        x.blocked_reason = Some(if g.final_id.is_some() {
                            "NOT_FINAL"
                        } else {
                            "NO_FINAL"
                        });
                        items.push(x);
                        continue;
                    }
                    x.final_id = g.final_id.clone();
                }
                Err(_) => {
                    x.blocked_reason = Some("VERSION_CONFLICT");
                    items.push(x);
                    continue;
                }
                Ok(None) => {}
            }
            if !names.insert(TransferDir::name_key(&name)) {
                x.blocked_reason = Some("DUPLICATE_NAME");
                items.push(x);
                continue;
            }
            if row
                .size
                .is_none_or(|n| n > 64 * MIB || n + bytes > 128 * MIB)
            {
                return Err(fault("DELIVERY_LIMIT"));
            }
            let (proof, data) = src.read(&state, row)?;
            if row.size != Some(data.len() as u64) {
                return Err(stale());
            }
            // 已识别的敏感内容不能通过接受风险放行。文件名只用于选择格式，
            // 即使扩展名被改成 txt 也检查实际容器和嵌套成员。
            bytes += data.len() as u64;
            if !privacy::permitted(&name, &data, &mut budget, 0) {
                items.push(Item::blocked(t, "RESTRICTED"));
                continue;
            }
            x.proof = proof;
            let hash = sha256_hex(&data);
            if !hashes.insert(hash.clone()) {
                x.blocked_reason = Some("DUPLICATE_CONTENT");
                items.push(x);
                continue;
            }
            x.sha256 = Some(hash);
            let ext = Path::new(&name)
                .extension()
                .and_then(|x| x.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            match ext.as_str() {
                "txt" | "md" if std::str::from_utf8(&data).is_ok() && !data.contains(&0) => {}
                "doc" | "docx" | "xls" | "xlsx" | "pptx" | "ppt" | "pdf" => {
                    risks.insert("DOCUMENT_HISTORY");
                }
                "jpg" | "jpeg" | "png" | "heic" | "tiff" | "mov" | "mp4" => {
                    risks.insert("LOCATION_METADATA");
                }
                _ => {
                    risks.insert("UNKNOWN_METADATA");
                }
            }
            entries.insert(name, data);
            x.blocked_reason = None;
            items.push(x);
        }
        if !exclude.is_empty() {
            return Err(invalid());
        }
        // 增量从原件重新预检，未变化项不得进入副本。基线只允许同项目已完成的交付。
        let baseline = if let Some(id) = &q.baseline {
            let record = state
                .deliveries
                .get(id)
                .filter(|r| r.summary.project_id == q.project_id)
                .ok_or_else(invalid)?;
            if items.iter().any(|x| {
                record.items.iter().any(|y| {
                    x.folder_id == y.target.folder_id
                        && x.stable_id == y.target.stable_id
                        && x.sha256.as_ref() == Some(&y.sha256)
                        && x.final_id == y.final_id
                        && x.group_id == y.group_id
                        && x.output_name.as_ref() == Some(&y.output_name)
                })
            }) {
                return Err(invalid());
            }
            Some(record.summary.created_at)
        } else {
            None
        };
        let output_paths = check::package_paths(
            &dest_path,
            &output,
            q.mode,
            entries.keys().map(String::as_str),
        );
        if !destination.permits_package(&state, d, &output_paths)
            || !destination.scan.browser.planned_files_visible(
                self.active(s)?.store()?,
                s,
                &output_paths,
            )?
        {
            return Err(invalid());
        }
        if dest.remaining() < bytes + 4096 {
            return Err(fault("NO_SPACE"));
        }
        let preview = Preview {
            preview_id: id,
            can_apply: !items.is_empty() && items.iter().all(|x| x.blocked_reason.is_none()),
            mode: q.mode,
            output_name: output,
            items,
            risks: risks.into_iter().collect(),
            destination_key: dest.key().into(),
            group_proof: digest((
                peers.proof()?,
                roots
                    .iter()
                    .map(|(k, r)| (k, &r.groups))
                    .collect::<Vec<_>>(),
            ))?,
        };
        Ok(Prepared {
            baseline,
            peers,
            roots,
            dest,
            dest_path,
            preview,
            entries,
        })
    }
}
impl Root {
    pub(super) fn recheck(&self, inner: &mut Inner, s: &str) -> Result<()> {
        if !self.scan.authorized()
            || !self.files.current(&self.scan.browser, inner.store()?, s)
            || self.groups != versions::native_groups(inner, s, &self.scan.browser, &self.scope)?
        {
            return Err(stale());
        }
        Ok(())
    }
}

// 模板只借用交付的多根可见性及物理身份核验，不读取文件正文或返回任何外部路径。
impl Desktop {
    pub(in crate::session::workbench_hub) fn template_directories(
        &self,
        s: &str,
        state: &HubState,
        t: &TodoTarget,
    ) -> Result<Vec<Vec<String>>> {
        let root = Root::open(self, s, state, t)?;
        if !root.visible(state, t, &[]) {
            return Ok(vec![]);
        }
        let mut wanted = HashSet::new();
        for row in &root.scan.view.records {
            if row.kind == "folder" && row.state == "present" && root.visible(state, t, &row.path) {
                wanted.insert(row.id.clone());
                if wanted.len() > 2000 {
                    return Err(fault("TEMPLATE_TOO_LARGE"));
                }
            }
        }
        let verified = root
            .files
            .verified_record_ids_with(&wanted, || root.scan.before_record())?;
        let mut paths: BTreeSet<Vec<String>> = root
            .scan
            .view
            .records
            .iter()
            .filter(|row| verified.contains(&row.id))
            .map(|row| row.path.clone())
            .collect();
        paths.insert(vec![]);
        let out = paths
            .iter()
            .filter(|p| (1..p.len()).all(|i| paths.contains(&p[..i])))
            .cloned()
            .collect();
        let mut inner = self.active(s)?;
        root.validate(self, s, &mut inner)?;
        Ok(out)
    }
}
