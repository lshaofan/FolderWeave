//! 为安全中心提供纯只读的工作台空间快照，绝不触发自动备份、交接恢复或原件写入，也不暴露绝对路径。
use super::*;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use targets::{HubTargetQuery, Selector, TargetKind};
use weave_app::{
    first_save::versions::Group,
    health::{
        FileHealthEntry, FileHealthStatus, HealthCheckInput, ReferenceHealthEntry,
        VersionGroupHealthEntry,
    },
    output_guard::{OutputItem, Visibility},
};

pub(in crate::session) struct HubSafetyHistory {
    pub file_op_log_count: usize,
    pub business_timeline_count: usize,
}

fn has_windows_drive_prefix(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() < 2 {
        return false;
    }
    for i in 0..=bytes.len() - 2 {
        if bytes[i].is_ascii_alphabetic() && bytes[i + 1] == b':' {
            let left_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
            let right_is_sep = bytes
                .get(i + 2)
                .is_some_and(|next| matches!(next, b'/' | b'\\'));
            if left_ok && right_is_sep {
                return true;
            }
        }
    }
    false
}

/// 保守过滤自由文本中的任意路径特征（含中文标点紧贴的 Unix 路径、Windows 盘符、UNC 与家目录）。
fn looks_like_sensitive_path(text: &str) -> bool {
    text.chars().any(char::is_control)
        || text.contains('/')
        || text.contains('\\')
        || text.contains("~/")
        || text.contains("..")
        || has_windows_drive_prefix(text)
}

pub(in crate::session) fn sanitize_safety_label(
    primary: &str,
    fallback_prefix: &str,
    id: &str,
) -> String {
    let trimmed = primary.trim();
    if !trimmed.is_empty() && !looks_like_sensitive_path(trimmed) {
        return trimmed.to_owned();
    }
    let clean_id: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':'))
        .take(36)
        .collect();
    if clean_id.is_empty() {
        fallback_prefix.to_owned()
    } else {
        format!("{fallback_prefix} ({clean_id})")
    }
}

/// 对已验证的目录相对路径分段逐段校验，仅在全部为安全分段时拼接展示，否则脱敏回退。
pub(in crate::session) fn sanitize_safety_rel_path(
    segments: &[String],
    fallback_prefix: &str,
    id: &str,
) -> String {
    if !segments.is_empty()
        && segments
            .iter()
            .all(|seg| targets::references::valid_segment(seg) && !looks_like_sensitive_path(seg))
    {
        return segments.join("/");
    }
    sanitize_safety_label("", fallback_prefix, id)
}

fn scoped_id(project_id: &str, key: &str) -> String {
    format!("{project_id}::{key}")
}

fn visibility_rank(v: Visibility) -> u8 {
    match v {
        Visibility::Public => 0,
        Visibility::Internal => 1,
        Visibility::Private => 2,
    }
}

fn stricter_visibility(a: Visibility, b: Visibility) -> Visibility {
    if visibility_rank(a) >= visibility_rank(b) {
        a
    } else {
        b
    }
}

fn rel_is_descendant(candidate: &str, ancestor: &str) -> bool {
    if ancestor.is_empty() {
        return true;
    }
    candidate == ancestor
        || candidate
            .strip_prefix(ancestor)
            .is_some_and(|rest| rest.starts_with('/'))
}

struct ProbedFolder {
    available: bool,
    bound: bool,
    preview: Option<targets::versions::Preview>,
    live_file_ids: HashSet<String>,
    live_folder_ids: HashSet<String>,
    live_rel_paths: BTreeMap<String, String>,
    privacy_rel_identities: BTreeMap<String, Vec<String>>,
    native_groups: Vec<Group>,
}

struct VisibilityScope {
    private_keys: BTreeSet<String>,
    internal_keys: BTreeSet<String>,
    private_sources: BTreeSet<String>,
    internal_sources: BTreeSet<String>,
}

impl VisibilityScope {
    fn from_project(project: &HubProject, probed_folders: &HashMap<&str, ProbedFolder>) -> Self {
        let meta = &project.canvas_meta;
        let mut rel_to_stables: HashMap<String, Vec<String>> = HashMap::new();
        let mut stable_to_rels: HashMap<String, Vec<String>> = HashMap::new();

        // 使用完整已核验身份集（当前 ID + 历史别名 + 已确认 ID）建立双向同源映射，独立于旧路径授权集合。
        for (fid, probed) in probed_folders {
            if !probed.available {
                continue;
            }
            for (rel, stable_ids) in &probed.privacy_rel_identities {
                let rel_key = format!("{fid}::{rel}");
                for stable_id in stable_ids {
                    let target_key = format!("target:{stable_id}");
                    rel_to_stables
                        .entry(rel_key.clone())
                        .or_default()
                        .push(target_key.clone());
                    stable_to_rels
                        .entry(target_key)
                        .or_default()
                        .push(rel_key.clone());
                }
            }
        }

        let mut private_keys: BTreeSet<String> = meta
            .node_styles
            .iter()
            .filter(|(_, style)| style.visibility == Some(Visibility::Private))
            .map(|(k, _)| k.clone())
            .collect();
        let mut internal_keys: BTreeSet<String> = meta
            .node_styles
            .iter()
            .filter(|(_, style)| style.visibility == Some(Visibility::Internal))
            .map(|(k, _)| k.clone())
            .collect();

        meta.extend_topic_aliases(&mut private_keys);
        meta.extend_topic_aliases(&mut internal_keys);

        let expand = |keys: &mut BTreeSet<String>| -> BTreeSet<String> {
            let source_key = |key: &str| key.starts_with("target:") || key.contains("::");
            let mut sources: BTreeSet<String> =
                keys.iter().filter(|k| source_key(k)).cloned().collect();

            // 1) 根目录级限制（`folder:<fid>`）写入该目录空相对路径，供下方祖先传播统一覆盖全部子项。
            let restricted_folders: BTreeSet<String> = keys
                .iter()
                .filter_map(|k| k.strip_prefix("folder:").map(ToOwned::to_owned))
                .collect();
            for fid in &restricted_folders {
                sources.insert(format!("{fid}::"));
            }

            // 2) 主题可见性向下继承到旧主题条目与归属该主题的卡片
            for topic in &meta.topics {
                let topic_key = format!("topic:{}", topic.id);
                if keys.contains(&topic_key) {
                    for item_key in &topic.item_keys {
                        keys.insert(item_key.clone());
                        if source_key(item_key) {
                            sources.insert(item_key.clone());
                        }
                    }
                }
            }
            for card in &meta.free_cards {
                let card_key = format!("card:{}", card.id);
                let in_topic = card.topic_key.as_ref().is_some_and(|tk| keys.contains(tk));
                if in_topic {
                    keys.insert(card_key.clone());
                }
                if keys.contains(&card_key) {
                    if let Some(reference) = &card.reference {
                        sources.insert(format!("target:{}", reference.target.stable_id));
                    }
                    if let Some(folder_id) = &card.ref_folder_id {
                        sources.insert(format!("{folder_id}::{}", card.ref_rel_path.join("/")));
                    }
                }
            }

            // 3) 双向打通同源身份等价类：`target:<当前/别名/已确认 ID>` <-> `<folderId>::<relPath>` <-> 全部同源身份
            let initial_sources: Vec<String> = sources.iter().cloned().collect();
            for src in initial_sources {
                if let Some(target_keys) = rel_to_stables.get(&src) {
                    for tk in target_keys {
                        sources.insert(tk.clone());
                    }
                }
                if let Some(rel_keys) = stable_to_rels.get(&src) {
                    for rk in rel_keys {
                        sources.insert(rk.clone());
                        if let Some(peer_targets) = rel_to_stables.get(rk) {
                            for tk in peer_targets {
                                sources.insert(tk.clone());
                            }
                        }
                    }
                }
            }

            // 4) 祖先目录可见性传播：任一根目录或子目录受限时，按路径分段覆盖其全部后代条目及全部历史别名/已确认身份。
            let restricted_prefixes: Vec<(String, String)> = sources
                .iter()
                .filter_map(|src| {
                    let (fid, rel) = src.split_once("::")?;
                    Some((fid.to_owned(), rel.to_owned()))
                })
                .collect();
            for (fid, prefix) in &restricted_prefixes {
                if let Some(probed) = probed_folders.get(fid.as_str()) {
                    for (rel, stable_ids) in &probed.privacy_rel_identities {
                        if rel_is_descendant(rel, prefix) {
                            sources.insert(format!("{fid}::{rel}"));
                            for stable_id in stable_ids {
                                sources.insert(format!("target:{stable_id}"));
                            }
                        }
                    }
                }
            }

            // 5) 传播回所有指向受限来源或受限祖先目录的卡片
            for card in &meta.free_cards {
                let matches_source =
                    card.reference.as_ref().is_some_and(|r| {
                        sources.contains(&format!("target:{}", r.target.stable_id))
                    }) || card.ref_folder_id.as_ref().is_some_and(|fid| {
                        let rel = card.ref_rel_path.join("/");
                        restricted_folders.contains(fid)
                            || sources.contains(&format!("{fid}::{rel}"))
                            || restricted_prefixes
                                .iter()
                                .any(|(pfid, pfx)| pfid == fid && rel_is_descendant(&rel, pfx))
                    });
                if matches_source {
                    keys.insert(format!("card:{}", card.id));
                }
            }
            sources
        };

        let private_sources = expand(&mut private_keys);
        let internal_sources = expand(&mut internal_keys);

        Self {
            private_keys,
            internal_keys,
            private_sources,
            internal_sources,
        }
    }

    fn effective_for_key(&self, key: &str, source_keys: &[String]) -> Visibility {
        let mut vis = Visibility::Public;
        if self.internal_keys.contains(key)
            || self.internal_sources.contains(key)
            || source_keys
                .iter()
                .any(|src| self.internal_sources.contains(src))
        {
            vis = stricter_visibility(vis, Visibility::Internal);
        }
        if self.private_keys.contains(key)
            || self.private_sources.contains(key)
            || source_keys
                .iter()
                .any(|src| self.private_sources.contains(src))
        {
            vis = stricter_visibility(vis, Visibility::Private);
        }
        vis
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LegacyPathStatus {
    Present,
    Missing,
    VolumeOffline,
}

/// 校验旧版目录+相对路径引用在盘状态；对未绑定目录严格逐段拒绝符号链接并区分缺失、掉盘与读取错误。
fn legacy_rel_path_status(
    probed: &ProbedFolder,
    root_path: Option<&PathBuf>,
    rel_segments: &[String],
) -> Result<LegacyPathStatus> {
    if !probed.available {
        return Ok(LegacyPathStatus::VolumeOffline);
    }
    if rel_segments.is_empty() {
        return Ok(LegacyPathStatus::Present);
    }
    if !rel_segments
        .iter()
        .all(|seg| targets::references::valid_segment(seg))
    {
        return Ok(LegacyPathStatus::Missing);
    }
    if probed.bound {
        let rel = rel_segments.join("/");
        return Ok(if probed.live_rel_paths.contains_key(&rel) {
            LegacyPathStatus::Present
        } else {
            LegacyPathStatus::Missing
        });
    }
    let Some(root) = root_path else {
        return Ok(LegacyPathStatus::VolumeOffline);
    };
    let root_meta = match fs::symlink_metadata(root) {
        Ok(meta) => meta,
        Err(err) => {
            return match BrowseError::from(err) {
                BrowseError::VolumeOffline => Ok(LegacyPathStatus::VolumeOffline),
                other => Err(other.into()),
            };
        }
    };
    if root_meta.file_type().is_symlink() || !root_meta.is_dir() {
        return Err(BrowseError::AccessDenied.into());
    }
    let mut current = root.clone();
    for seg in rel_segments {
        current.push(seg);
        match fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => return Ok(LegacyPathStatus::Missing),
            Ok(_) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(LegacyPathStatus::Missing);
            }
            Err(err) => {
                return match BrowseError::from(err) {
                    BrowseError::VolumeOffline => Ok(LegacyPathStatus::VolumeOffline),
                    other => Err(other.into()),
                };
            }
        }
    }
    Ok(LegacyPathStatus::Present)
}

/// 统一核验旧版 `<folderId>::<relPath>` 节点的输出授权与来源键（未绑定目录不具稳定身份，外发一律阻断）。
fn verify_legacy_path_key(
    key: &str,
    probed_folders: &HashMap<&str, ProbedFolder>,
    paths: &BTreeMap<String, PathBuf>,
) -> Result<Option<(String, bool, Vec<String>)>> {
    let Some((fid, rel)) = key.split_once("::") else {
        return Ok(None);
    };
    let Some(probed) = probed_folders.get(fid) else {
        return Ok(None);
    };
    let segments: Vec<String> = if rel.is_empty() {
        Vec::new()
    } else {
        rel.split('/').map(ToOwned::to_owned).collect()
    };
    let present =
        legacy_rel_path_status(probed, paths.get(fid), &segments)? == LegacyPathStatus::Present;
    let authorized = probed.bound && present;
    let mut source_keys = vec![key.to_owned()];
    if let Some(stable_ids) = probed.privacy_rel_identities.get(rel) {
        for stable_id in stable_ids {
            source_keys.push(format!("target:{stable_id}"));
        }
    }
    Ok(Some((fid.to_owned(), authorized, source_keys)))
}

struct ProjectOutputCtx<'a> {
    project: &'a HubProject,
    project_label: &'a str,
    probed_folders: &'a HashMap<&'a str, ProbedFolder>,
    paths: &'a BTreeMap<String, PathBuf>,
    vis_scope: &'a VisibilityScope,
}

fn ensure_endpoint_item(
    nodes: &mut BTreeMap<String, OutputItem>,
    ctx: &ProjectOutputCtx<'_>,
    key: &str,
    endpoint: Option<&canvas::Endpoint>,
) -> Result<()> {
    let id = scoped_id(&ctx.project.id, key);
    if let Some(existing) = nodes.get_mut(&id) {
        // 对已注册的旧路径或带目标端点节点合并更严格的授权结果，避免样式节点跳过在盘校验。
        if let Some(ep) = endpoint {
            let ok = ctx
                .probed_folders
                .get(ep.target.folder_id.as_str())
                .is_some_and(|probed| {
                    probed.available
                        && probed.bound
                        && match ep.target.kind {
                            TargetKind::File => probed.live_file_ids.contains(&ep.target.stable_id),
                            TargetKind::Folder => {
                                probed.live_folder_ids.contains(&ep.target.stable_id)
                            }
                        }
                });
            existing.authorized &= ok;
        } else if let Some((_, ok, _)) = verify_legacy_path_key(key, ctx.probed_folders, ctx.paths)?
        {
            existing.authorized &= ok;
        }
        return Ok(());
    }

    let style = ctx.project.canvas_meta.node_styles.get(key);
    let has_internal_notes = style.is_some_and(|meta| !meta.note.trim().is_empty());

    if let Some(ep) = endpoint {
        let Some(probed) = ctx.probed_folders.get(ep.target.folder_id.as_str()) else {
            return Ok(());
        };
        let authorized = probed.available
            && probed.bound
            && match ep.target.kind {
                TargetKind::File => probed.live_file_ids.contains(&ep.target.stable_id),
                TargetKind::Folder => probed.live_folder_ids.contains(&ep.target.stable_id),
            };
        let source_key = format!("target:{}", ep.target.stable_id);
        let visibility = ctx.vis_scope.effective_for_key(key, &[source_key]);
        let folder_name = ctx
            .project
            .folders
            .iter()
            .find(|f| f.id == ep.target.folder_id)
            .map(|f| sanitize_safety_label(&f.name, "目录", &f.id))
            .unwrap_or_else(|| {
                sanitize_safety_label(&ep.target.folder_id, "目录", &ep.target.folder_id)
            });
        nodes.insert(
            id.clone(),
            OutputItem {
                id,
                label: format!("{} / {folder_name}", ctx.project_label),
                visibility,
                references: Vec::new(),
                authorized,
                has_absolute_path: true,
                has_gps: false,
                has_internal_notes,
                is_final: true,
            },
        );
        return Ok(());
    }

    let Some((fid, authorized, source_keys)) =
        verify_legacy_path_key(key, ctx.probed_folders, ctx.paths)?
    else {
        return Ok(());
    };
    let visibility = ctx.vis_scope.effective_for_key(key, &source_keys);
    let folder_name = ctx
        .project
        .folders
        .iter()
        .find(|f| f.id == fid)
        .map(|f| sanitize_safety_label(&f.name, "目录", &f.id))
        .unwrap_or_else(|| sanitize_safety_label(&fid, "目录", &fid));
    nodes.insert(
        id.clone(),
        OutputItem {
            id,
            label: format!("{} / {folder_name}", ctx.project_label),
            visibility,
            references: Vec::new(),
            authorized,
            has_absolute_path: true,
            has_gps: false,
            has_internal_notes,
            is_final: true,
        },
    );
    Ok(())
}

fn validate_project_filter(project_id: Option<&str>) -> Result<Option<&str>> {
    match project_id {
        None => Ok(None),
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed != raw {
                return Err(ProjectError::InvalidProject.into());
            }
            Ok(Some(trimmed))
        }
    }
}

impl Desktop {
    /// 核验显式指定的 `project_id` 在当前空间真实存在；当存在非空目录 `bound_root_key` 时，
    /// 进一步核验该项目确实绑定了该目录根，防止借非空游标绕过项目作用域。
    pub(in crate::session) fn verify_explicit_hub_project(
        &self,
        session: &str,
        project_id: &str,
        bound_root_key: Option<&str>,
    ) -> Result<()> {
        let trimmed = project_id.trim();
        if trimmed.is_empty() || trimmed != project_id {
            return Err(ProjectError::InvalidProject.into());
        }
        let mut inner = self.active(session)?;
        let store = inner.store()?;
        store.validate(session)?;
        let space_id = store.current()?.active_id;
        let state = self.load_hub_state_raw(&space_id)?;
        let project = state
            .projects
            .iter()
            .find(|p| p.id == trimmed)
            .ok_or(ProjectError::InvalidProject)?;
        if let Some(root_key) = bound_root_key {
            let owns_root = project.folders.iter().any(|folder| {
                state
                    .root_bindings
                    .get(&folder.id)
                    .is_some_and(|binding| binding.root_key == root_key)
            });
            if !owns_root {
                return Err(ProjectError::InvalidProject.into());
            }
        }
        Ok(())
    }

    fn load_hub_state_locked(&self, session: &str) -> Result<(String, HubState)> {
        let mut inner = self.active(session)?;
        let store = inner.store()?;
        store.validate(session)?;
        let space_id = store.current()?.active_id;
        let state = self.load_hub_state_raw(&space_id)?;
        Ok((space_id, state))
    }

    fn load_hub_readonly_locked(
        &self,
        session: &str,
    ) -> Result<(String, HubState, BTreeMap<String, PathBuf>)> {
        let mut inner = self.active(session)?;
        let store = inner.store()?;
        store.validate(session)?;
        let space_id = store.current()?.active_id;
        let state = self.load_hub_state_raw(&space_id)?;
        let paths = self.load_private_paths(&space_id)?;
        Ok((space_id, state, paths))
    }

    fn select_hub_projects<'a>(
        state: &'a HubState,
        filter_pid: Option<&str>,
    ) -> Result<Vec<&'a HubProject>> {
        match filter_pid {
            Some(pid) => {
                let found = state
                    .projects
                    .iter()
                    .find(|project| project.id == pid)
                    .ok_or(ProjectError::InvalidProject)?;
                Ok(vec![found])
            }
            None => Ok(state.projects.iter().collect()),
        }
    }

    fn probe_hub_folders<'a>(
        &self,
        session: &str,
        space_id: &str,
        state: &'a HubState,
        paths: &BTreeMap<String, PathBuf>,
        selected_projects: &[&'a HubProject],
    ) -> Result<HashMap<&'a str, HashMap<&'a str, ProbedFolder>>> {
        let mut probed_by_project: HashMap<&'a str, HashMap<&'a str, ProbedFolder>> =
            HashMap::new();
        for project in selected_projects {
            let mut folder_map = HashMap::new();
            for folder in &project.folders {
                let has_binding = state.root_bindings.contains_key(&folder.id);
                let probed = if has_binding {
                    // 保留完整 Result：仅明确缺失/卷离线转为离线，身份变化与权限拒绝原样透传。
                    let Some(path) = paths.get(&folder.id) else {
                        folder_map.insert(
                            folder.id.as_str(),
                            ProbedFolder {
                                available: false,
                                bound: true,
                                preview: None,
                                live_file_ids: HashSet::new(),
                                live_folder_ids: HashSet::new(),
                                live_rel_paths: BTreeMap::new(),
                                privacy_rel_identities: BTreeMap::new(),
                                native_groups: Vec::new(),
                            },
                        );
                        continue;
                    };
                    if let Some(expected) = state.root_bindings.get(&folder.id) {
                        match targets::RootBinding::selected(&project.id, path) {
                            Ok(current) if &current == expected => {}
                            Ok(_) => {
                                return Err(Error::Query {
                                    code: "IDENTITY_CHANGED",
                                });
                            }
                            Err(Error::Folder(BrowseError::VolumeOffline)) => {
                                folder_map.insert(
                                    folder.id.as_str(),
                                    ProbedFolder {
                                        available: false,
                                        bound: true,
                                        preview: None,
                                        live_file_ids: HashSet::new(),
                                        live_folder_ids: HashSet::new(),
                                        live_rel_paths: BTreeMap::new(),
                                        privacy_rel_identities: BTreeMap::new(),
                                        native_groups: Vec::new(),
                                    },
                                );
                                continue;
                            }
                            Err(err) => return Err(err),
                        }
                    }

                    let query = HubTargetQuery {
                        space_id: space_id.to_owned(),
                        project_id: project.id.clone(),
                        folder_id: folder.id.clone(),
                        expected_revision: state.revision,
                        kind: TargetKind::File,
                        selector: Selector::Entry { rel_path: vec![] },
                    };
                    match self.safety_probe_folder_targets(
                        session,
                        query,
                        &state.prefs.file_display,
                    ) {
                        Ok(probe) => ProbedFolder {
                            available: true,
                            bound: true,
                            preview: Some(probe.preview),
                            live_file_ids: probe.live_file_ids,
                            live_folder_ids: probe.live_folder_ids,
                            live_rel_paths: probe.live_rel_paths,
                            privacy_rel_identities: probe.privacy_rel_identities,
                            native_groups: probe.native_groups,
                        },
                        Err(Error::Folder(BrowseError::VolumeOffline)) => ProbedFolder {
                            available: false,
                            bound: true,
                            preview: None,
                            live_file_ids: HashSet::new(),
                            live_folder_ids: HashSet::new(),
                            live_rel_paths: BTreeMap::new(),
                            privacy_rel_identities: BTreeMap::new(),
                            native_groups: Vec::new(),
                        },
                        Err(err) => return Err(err),
                    }
                } else {
                    // 旧未绑定目录：统一复用 BrowseError::from 区分设备离线与权限/符号链接错误；外发仍视为未核验绑定。
                    let available = match paths.get(&folder.id) {
                        None => false,
                        Some(path) => match fs::symlink_metadata(path) {
                            Err(err) => match BrowseError::from(err) {
                                BrowseError::VolumeOffline => false,
                                other => return Err(other.into()),
                            },
                            Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => {
                                return Err(BrowseError::AccessDenied.into());
                            }
                            Ok(_) => match fs::read_dir(path) {
                                Ok(_) => true,
                                Err(err) => match BrowseError::from(err) {
                                    BrowseError::VolumeOffline => false,
                                    other => return Err(other.into()),
                                },
                            },
                        },
                    };
                    ProbedFolder {
                        available,
                        bound: false,
                        preview: None,
                        live_file_ids: HashSet::new(),
                        live_folder_ids: HashSet::new(),
                        live_rel_paths: BTreeMap::new(),
                        privacy_rel_identities: BTreeMap::new(),
                        native_groups: Vec::new(),
                    }
                };
                folder_map.insert(folder.id.as_str(), probed);
            }
            probed_by_project.insert(project.id.as_str(), folder_map);
        }
        Ok(probed_by_project)
    }

    fn verify_hub_snapshot_consistency(
        &self,
        session: &str,
        space_id: &str,
        expected_revision: u64,
        expected_paths: Option<&BTreeMap<String, PathBuf>>,
        probed_by_project: Option<&HashMap<&str, HashMap<&str, ProbedFolder>>>,
    ) -> Result<()> {
        let mut inner = self.active(session)?;
        let store = inner.store()?;
        store.validate(session)?;
        if store.current()?.active_id != space_id {
            return Err(WorkspaceError::StaleRevision.into());
        }
        let latest_state = self.load_hub_state_raw(space_id)?;
        if latest_state.revision != expected_revision {
            return Err(WorkspaceError::StaleRevision.into());
        }
        if let Some(paths) = expected_paths {
            let latest_paths = self.load_private_paths(space_id)?;
            if &latest_paths != paths {
                return Err(WorkspaceError::StaleRevision.into());
            }
        }
        if let Some(projects_map) = probed_by_project {
            for folder_map in projects_map.values() {
                for probed in folder_map.values() {
                    if let Some(preview) = &probed.preview {
                        preview.check(self, session, &mut inner)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// 三类历史纯只读统计：独立读取 Hub 持久化时间线、文件操作批次与审查轮次，不读取私有路径或扫描目录。
    pub(in crate::session) fn safety_hub_history(
        &self,
        session: &str,
        project_id: Option<&str>,
    ) -> Result<HubSafetyHistory> {
        let filter_pid = validate_project_filter(project_id)?;
        let (space_id, state) = self.load_hub_state_locked(session)?;
        let selected_projects = Self::select_hub_projects(&state, filter_pid)?;

        let mut review_event_count = 0usize;
        for project in &selected_projects {
            review_event_count =
                review_event_count.saturating_add(self.review_events(&state, project)?.len());
        }

        self.verify_hub_snapshot_consistency(session, &space_id, state.revision, None, None)?;

        let file_op_log_count = match filter_pid {
            Some(pid) => state
                .transfers
                .values()
                .filter(|batch| batch.touches_project(pid))
                .count(),
            None => state.transfers.len(),
        };
        let persisted_timeline_count = state
            .timeline
            .iter()
            .filter(|entry| {
                selected_projects
                    .iter()
                    .any(|project| activity::matches_project(project, entry))
            })
            .count();

        Ok(HubSafetyHistory {
            file_op_log_count,
            business_timeline_count: persisted_timeline_count.saturating_add(review_event_count),
        })
    }

    /// 健康检查纯只读诊断：不读取审查记录，不触发备份或项目初始化。
    pub(in crate::session) fn safety_hub_health(
        &self,
        session: &str,
        project_id: Option<&str>,
    ) -> Result<HealthCheckInput> {
        let filter_pid = validate_project_filter(project_id)?;
        let (space_id, state, paths) = self.load_hub_readonly_locked(session)?;
        let selected_projects = Self::select_hub_projects(&state, filter_pid)?;
        let probed_by_project =
            self.probe_hub_folders(session, &space_id, &state, &paths, &selected_projects)?;

        self.verify_hub_snapshot_consistency(
            session,
            &space_id,
            state.revision,
            Some(&paths),
            Some(&probed_by_project),
        )?;

        let live_knowledge_ids: HashSet<&str> = state
            .knowledge_pages
            .iter()
            .filter(|page| page.trashed_at.is_none())
            .map(|page| page.id.as_str())
            .collect();

        let mut health_input = HealthCheckInput::default();

        for project in &selected_projects {
            let project_label = sanitize_safety_label(&project.name, "项目", &project.id);
            let probed_folders = probed_by_project
                .get(project.id.as_str())
                .expect("project folder probe map");

            let mut all_live_files: HashSet<&str> = HashSet::new();
            for folder in &project.folders {
                let probed = probed_folders
                    .get(folder.id.as_str())
                    .expect("folder probe entry");
                if probed.available {
                    for sid in &probed.live_file_ids {
                        all_live_files.insert(sid.as_str());
                    }
                }

                let volume_id = format!("folder:{}", folder.id);
                let folder_name = sanitize_safety_label(&folder.name, "目录", &folder.id);
                let folder_label = format!("{project_label} / {folder_name}");
                if !probed.available {
                    health_input.offline_volumes.insert(volume_id.clone());
                }
                health_input.files.push(FileHealthEntry {
                    record_id: folder.id.clone(),
                    label: folder_label,
                    volume_id,
                    volume_offline: !probed.available,
                    status: if probed.available {
                        FileHealthStatus::Present
                    } else {
                        FileHealthStatus::Missing
                    },
                });
            }

            for card in &project.canvas_meta.free_cards {
                let card_name = sanitize_safety_label(&card.title, "卡片", &card.id);
                let card_label = format!("{project_label} / {card_name}");

                if let Some(endpoint) = &card.reference {
                    let target = &endpoint.target;
                    let same_scope =
                        target.space_id == state.space_id && target.project_id == project.id;
                    if !same_scope {
                        health_input.references.push(ReferenceHealthEntry {
                            node_id: format!("card:{}", card.id),
                            label: card_label.clone(),
                            target_record_id: target.stable_id.clone(),
                            target_exists: false,
                            volume_offline: false,
                        });
                    } else {
                        match probed_folders.get(target.folder_id.as_str()) {
                            None => {
                                health_input.references.push(ReferenceHealthEntry {
                                    node_id: format!("card:{}", card.id),
                                    label: card_label.clone(),
                                    target_record_id: target.stable_id.clone(),
                                    target_exists: false,
                                    volume_offline: false,
                                });
                            }
                            Some(probed) if !probed.available => {
                                health_input.references.push(ReferenceHealthEntry {
                                    node_id: format!("card:{}", card.id),
                                    label: card_label.clone(),
                                    target_record_id: target.stable_id.clone(),
                                    target_exists: false,
                                    volume_offline: true,
                                });
                            }
                            Some(probed) => {
                                let exists = match target.kind {
                                    TargetKind::File => {
                                        probed.live_file_ids.contains(&target.stable_id)
                                    }
                                    TargetKind::Folder => {
                                        probed.live_folder_ids.contains(&target.stable_id)
                                    }
                                };
                                if !exists {
                                    health_input.references.push(ReferenceHealthEntry {
                                        node_id: format!("card:{}", card.id),
                                        label: card_label.clone(),
                                        target_record_id: target.stable_id.clone(),
                                        target_exists: false,
                                        volume_offline: false,
                                    });
                                }
                            }
                        }
                    }
                }

                if let Some(ref_kid) = card.ref_knowledge_id.as_deref() {
                    if !live_knowledge_ids.contains(ref_kid) {
                        health_input.references.push(ReferenceHealthEntry {
                            node_id: format!("card:{}", card.id),
                            label: card_label.clone(),
                            target_record_id: ref_kid.to_owned(),
                            target_exists: false,
                            volume_offline: false,
                        });
                    }
                }

                if let Some(ref_fid) = card.ref_folder_id.as_deref() {
                    match probed_folders.get(ref_fid) {
                        Some(probed) if !probed.available => {
                            health_input.references.push(ReferenceHealthEntry {
                                node_id: format!("card:{}", card.id),
                                label: card_label.clone(),
                                target_record_id: ref_fid.to_owned(),
                                target_exists: false,
                                volume_offline: true,
                            });
                        }
                        Some(probed) => match legacy_rel_path_status(
                            probed,
                            paths.get(ref_fid),
                            &card.ref_rel_path,
                        )? {
                            LegacyPathStatus::Present => {}
                            LegacyPathStatus::VolumeOffline => {
                                health_input
                                    .offline_volumes
                                    .insert(format!("folder:{ref_fid}"));
                                health_input.references.push(ReferenceHealthEntry {
                                    node_id: format!("card:{}", card.id),
                                    label: card_label.clone(),
                                    target_record_id: ref_fid.to_owned(),
                                    target_exists: false,
                                    volume_offline: true,
                                });
                            }
                            LegacyPathStatus::Missing => {
                                health_input.references.push(ReferenceHealthEntry {
                                    node_id: format!("card:{}", card.id),
                                    label: card_label.clone(),
                                    target_record_id: ref_fid.to_owned(),
                                    target_exists: false,
                                    volume_offline: false,
                                });
                            }
                        },
                        None => {
                            health_input.references.push(ReferenceHealthEntry {
                                node_id: format!("card:{}", card.id),
                                label: card_label.clone(),
                                target_record_id: ref_fid.to_owned(),
                                target_exists: false,
                                volume_offline: false,
                            });
                        }
                    }
                }
            }

            if let Some(index) = state.version_index.get(&project.id) {
                for group in index.groups() {
                    let (final_available, volume_offline) = match group.final_id.as_deref() {
                        None => (true, false),
                        Some(fid) => match index.targets().get(fid) {
                            None => (false, false),
                            Some(target) => match probed_folders.get(target.folder_id.as_str()) {
                                Some(probed) if !probed.available => (false, true),
                                Some(probed) => {
                                    (probed.live_file_ids.contains(&target.stable_id), false)
                                }
                                None => (false, false),
                            },
                        },
                    };
                    let group_name = sanitize_safety_label(&group.name, "版本组", &group.id);
                    health_input.version_groups.push(VersionGroupHealthEntry {
                        group_id: group.id.clone(),
                        label: format!("{project_label} / {group_name}"),
                        final_record_id: group.final_id.clone(),
                        final_available,
                        volume_offline,
                    });
                }
            }

            for folder in &project.folders {
                let probed = probed_folders
                    .get(folder.id.as_str())
                    .expect("folder probe entry");
                for group in &probed.native_groups {
                    let final_available = group
                        .final_id
                        .as_deref()
                        .is_none_or(|fid| all_live_files.contains(fid));
                    let group_name = sanitize_safety_label(&group.name, "版本组", &group.id);
                    health_input.version_groups.push(VersionGroupHealthEntry {
                        group_id: group.id.clone(),
                        label: format!("{project_label} / {group_name}"),
                        final_record_id: group.final_id.clone(),
                        final_available,
                        volume_offline: false,
                    });
                }
            }
        }

        Ok(health_input)
    }

    /// 输出前隐私预检纯只读输入构建：不读取审查记录，完整传播主题、祖先目录与新旧同源可见性限制。
    pub(in crate::session) fn safety_hub_output_items(
        &self,
        session: &str,
        project_id: Option<&str>,
    ) -> Result<Vec<OutputItem>> {
        let filter_pid = validate_project_filter(project_id)?;
        let (space_id, state, paths) = self.load_hub_readonly_locked(session)?;
        let selected_projects = Self::select_hub_projects(&state, filter_pid)?;
        let probed_by_project =
            self.probe_hub_folders(session, &space_id, &state, &paths, &selected_projects)?;

        self.verify_hub_snapshot_consistency(
            session,
            &space_id,
            state.revision,
            Some(&paths),
            Some(&probed_by_project),
        )?;

        let live_knowledge_ids: HashSet<&str> = state
            .knowledge_pages
            .iter()
            .filter(|page| page.trashed_at.is_none())
            .map(|page| page.id.as_str())
            .collect();

        let mut output_items = Vec::new();

        for project in &selected_projects {
            let project_label = sanitize_safety_label(&project.name, "项目", &project.id);
            let probed_folders = probed_by_project
                .get(project.id.as_str())
                .expect("project folder probe map");
            let vis_scope = VisibilityScope::from_project(project, probed_folders);
            let mut nodes: BTreeMap<String, OutputItem> = BTreeMap::new();

            let project_node_key = format!("project:{}", project.id);
            let project_style = project.canvas_meta.node_styles.get(&project_node_key);
            let project_node_id = scoped_id(&project.id, &project_node_key);
            nodes.insert(
                project_node_id.clone(),
                OutputItem {
                    id: project_node_id,
                    label: project_label.clone(),
                    visibility: vis_scope.effective_for_key(&project_node_key, &[]),
                    references: Vec::new(),
                    authorized: true,
                    has_absolute_path: false,
                    has_gps: false,
                    has_internal_notes: !project.notes.trim().is_empty()
                        || project_style.is_some_and(|meta| !meta.note.trim().is_empty()),
                    is_final: true,
                },
            );

            for folder in &project.folders {
                let probed = probed_folders
                    .get(folder.id.as_str())
                    .expect("folder probe entry");
                let folder_name = sanitize_safety_label(&folder.name, "目录", &folder.id);
                let folder_label = format!("{project_label} / {folder_name}");
                let node_key = format!("folder:{}", folder.id);
                let style = project.canvas_meta.node_styles.get(&node_key);
                let id = scoped_id(&project.id, &node_key);
                let mut folder_sources = vec![format!("{}::", folder.id)];
                if let Some(root_sid) = probed.live_rel_paths.get("") {
                    folder_sources.push(format!("target:{root_sid}"));
                }
                nodes.insert(
                    id.clone(),
                    OutputItem {
                        id,
                        label: folder_label,
                        visibility: vis_scope.effective_for_key(&node_key, &folder_sources),
                        references: Vec::new(),
                        // 未绑定旧目录可浏览但无稳定绑定身份，外发输出一律要求已核验绑定。
                        authorized: probed.available && probed.bound,
                        has_absolute_path: true,
                        has_gps: false,
                        has_internal_notes: !project.notes.trim().is_empty()
                            || style.is_some_and(|meta| !meta.note.trim().is_empty()),
                        is_final: true,
                    },
                );
            }

            for card in &project.canvas_meta.free_cards {
                let card_name = sanitize_safety_label(&card.title, "卡片", &card.id);
                let card_label = format!("{project_label} / {card_name}");
                let mut card_authorized = true;
                let mut source_keys = Vec::new();

                if let Some(endpoint) = &card.reference {
                    let target = &endpoint.target;
                    source_keys.push(format!("target:{}", target.stable_id));
                    let same_scope =
                        target.space_id == state.space_id && target.project_id == project.id;
                    if !same_scope {
                        card_authorized = false;
                    } else {
                        match probed_folders.get(target.folder_id.as_str()) {
                            Some(probed) if probed.available && probed.bound => {
                                let exists = match target.kind {
                                    TargetKind::File => {
                                        probed.live_file_ids.contains(&target.stable_id)
                                    }
                                    TargetKind::Folder => {
                                        probed.live_folder_ids.contains(&target.stable_id)
                                    }
                                };
                                if !exists {
                                    card_authorized = false;
                                }
                            }
                            _ => {
                                card_authorized = false;
                            }
                        }
                    }
                }

                if let Some(ref_kid) = card.ref_knowledge_id.as_deref() {
                    if !live_knowledge_ids.contains(ref_kid) {
                        card_authorized = false;
                    }
                }

                if let Some(ref_fid) = card.ref_folder_id.as_deref() {
                    let rel = card.ref_rel_path.join("/");
                    source_keys.push(format!("{ref_fid}::{rel}"));
                    match probed_folders.get(ref_fid) {
                        Some(probed) if probed.available && probed.bound => {
                            if let Some(stable_ids) = probed.privacy_rel_identities.get(&rel) {
                                for stable_id in stable_ids {
                                    source_keys.push(format!("target:{stable_id}"));
                                }
                            }
                            if legacy_rel_path_status(
                                probed,
                                paths.get(ref_fid),
                                &card.ref_rel_path,
                            )? != LegacyPathStatus::Present
                            {
                                card_authorized = false;
                            }
                        }
                        _ => {
                            card_authorized = false;
                        }
                    }
                }

                let node_key = format!("card:{}", card.id);
                let style = project.canvas_meta.node_styles.get(&node_key);
                let id = scoped_id(&project.id, &node_key);
                nodes.insert(
                    id.clone(),
                    OutputItem {
                        id,
                        label: card_label,
                        visibility: vis_scope.effective_for_key(&node_key, &source_keys),
                        references: Vec::new(),
                        authorized: card_authorized,
                        has_absolute_path: card.reference.is_some() || card.ref_folder_id.is_some(),
                        has_gps: false,
                        has_internal_notes: !card.content.trim().is_empty()
                            || style.is_some_and(|meta| !meta.note.trim().is_empty()),
                        is_final: true,
                    },
                );
            }

            for topic in &project.canvas_meta.topics {
                let node_key = format!("topic:{}", topic.id);
                let style = project.canvas_meta.node_styles.get(&node_key);
                let id = scoped_id(&project.id, &node_key);
                let topic_name = sanitize_safety_label(&topic.name, "主题", &topic.id);
                nodes.insert(
                    id.clone(),
                    OutputItem {
                        id,
                        label: format!("{project_label} / {topic_name}"),
                        visibility: vis_scope.effective_for_key(&node_key, &[]),
                        references: Vec::new(),
                        authorized: true,
                        has_absolute_path: false,
                        has_gps: false,
                        has_internal_notes: style.is_some_and(|meta| !meta.note.trim().is_empty()),
                        is_final: true,
                    },
                );
            }

            for (node_key, style) in &project.canvas_meta.node_styles {
                let id = scoped_id(&project.id, node_key);
                if nodes.contains_key(&id) {
                    continue;
                }
                let mut source_keys = Vec::new();
                let authorized = match &style.target {
                    Some(ep) => {
                        source_keys.push(format!("target:{}", ep.target.stable_id));
                        probed_folders
                            .get(ep.target.folder_id.as_str())
                            .is_some_and(|probed| {
                                probed.available
                                    && probed.bound
                                    && match ep.target.kind {
                                        TargetKind::File => {
                                            probed.live_file_ids.contains(&ep.target.stable_id)
                                        }
                                        TargetKind::Folder => {
                                            probed.live_folder_ids.contains(&ep.target.stable_id)
                                        }
                                    }
                            })
                    }
                    None => {
                        if let Some((_, ok, keys)) =
                            verify_legacy_path_key(node_key, probed_folders, &paths)?
                        {
                            source_keys.extend(keys);
                            ok
                        } else if node_key.contains("::") {
                            // 含 `::` 但不属于本项目已知目录的旧路径节点一律拒绝放行。
                            false
                        } else {
                            true
                        }
                    }
                };
                nodes.insert(
                    id.clone(),
                    OutputItem {
                        id,
                        label: format!(
                            "{project_label} / {}",
                            sanitize_safety_label(node_key, "节点", node_key)
                        ),
                        visibility: vis_scope.effective_for_key(node_key, &source_keys),
                        references: Vec::new(),
                        authorized,
                        has_absolute_path: style.target.is_some() || node_key.contains("::"),
                        has_gps: false,
                        has_internal_notes: !style.note.trim().is_empty(),
                        is_final: true,
                    },
                );
            }

            let out_ctx = ProjectOutputCtx {
                project,
                project_label: &project_label,
                probed_folders,
                paths: &paths,
                vis_scope: &vis_scope,
            };
            for link in &project.canvas_meta.links {
                if link.hidden == Some(true) {
                    continue;
                }
                ensure_endpoint_item(
                    &mut nodes,
                    &out_ctx,
                    &link.from_key,
                    link.from_target.as_ref(),
                )?;
                ensure_endpoint_item(&mut nodes, &out_ctx, &link.to_key, link.to_target.as_ref())?;
                let from_id = scoped_id(&project.id, &link.from_key);
                let to_id = scoped_id(&project.id, &link.to_key);
                if let Some(from_item) = nodes.get_mut(&from_id) {
                    if !from_item.references.contains(&to_id) {
                        from_item.references.push(to_id);
                    }
                }
            }

            output_items.extend(nodes.into_values());
        }

        Ok(output_items)
    }
}
