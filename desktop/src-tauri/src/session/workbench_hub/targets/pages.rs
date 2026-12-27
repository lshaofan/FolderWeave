//! 目录预览只持有本窗口的短期只读快照。折叠、展开、分组和继续读取都使用同一组直接子项。
use super::*;
use read_grant::FolderRead;
use std::sync::Weak;
use std::time::{Duration, Instant};
use weave_app::browser::catalog::CatalogError;
use weave_app::browser::directory::{Child, Directory, ListingPage};
mod labels;
mod order;
pub(super) use order::sort_key;
mod summary;
#[cfg(test)]
mod tests;

const PAGE: usize = 200;
const ROWS: usize = 120_000;
const MAX_AGE: Duration = Duration::from_secs(120);
fn invalid() -> Error {
    Error::Query {
        code: "INVALID_INPUT",
    }
}
fn stale() -> Error {
    WorkspaceError::StaleRevision.into()
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Mode {
    None,
    Type,
    Date,
    Tag,
    Version,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    space_id: String,
    expected_revision: u64,
    project_id: String,
    folder_id: String,
    rel_path: Vec<String>,
    group_by: Mode,
    #[serde(default)]
    include_order: bool,
    #[serde(default)]
    show_hidden: bool,
    #[serde(default)]
    summary_only: bool,
    #[serde(default)]
    offset: usize,
    snapshot_id: Option<String>,
    group_key: Option<String>,
    include_name: Option<String>,
}
#[derive(Clone, Serialize)]
struct Count {
    key: String,
    label: String,
    count: usize,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    #[serde(skip_serializing_if = "Option::is_none")]
    order_root_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    order_proof: Option<order::Proof>,
    #[serde(flatten)]
    listing: HubFolderEntriesReply,
    snapshot_id: String,
    scope: &'static str,
    complete: bool,
    file_count: usize,
    folder_count: usize,
    offset: usize,
    group_by: Mode,
    group_key: Option<String>,
    matched_count: usize,
    types: Vec<Count>,
    groups: Vec<Count>,
}
#[derive(Default)]
struct Bucket {
    label: String,
    indices: Vec<usize>,
}
type Buckets = BTreeMap<String, Bucket>;

// 窗口独占代次。换代时所有弱凭据一并失效，PreviewStop 唤醒仍在排队的任务。
#[derive(Default)]
pub(in crate::session) struct Epoch {
    active: Arc<()>,
    tasks: Vec<(Weak<tasks::PreviewTask>, tasks::PreviewStop)>,
}
struct Permit(Weak<()>);
impl Permit {
    fn active(&self) -> bool {
        self.0.strong_count() > 0
    }
    fn check(&self) -> Result<()> {
        if self.active() {
            Ok(())
        } else {
            Err(CatalogError::Cancelled.into())
        }
    }
}
impl Desktop {
    fn page_read(&self, s: &str, project: &str, folder: &str) -> Result<(FolderRead, Permit)> {
        let mut inner = self.active(s)?;
        let read = FolderRead::capture(self, &mut inner, &self.label, s, project, folder)?;
        let epoch = &inner.window(&self.label)?.folder_epoch;
        Ok((read, Permit(Arc::downgrade(&epoch.active))))
    }
}
pub(in crate::session) struct Snapshot {
    permit: Permit,
    id: String,
    created: Instant,
    read: FolderRead,
    dir: Directory,
    revision: u64,
    path: Vec<String>,
    show: bool,
    mode: Mode,
    labels: String,
    rows: ListingPage,
    order: Option<order::Projection>,
    groups: Buckets,
    types: Vec<Count>,
    files: usize,
}
fn ext(row: &Child) -> String {
    if row.folder {
        return String::new();
    }
    Path::new(&row.name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_lowercase()
}
fn same_extension(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
        || ((!a.is_ascii() || !b.is_ascii()) && a.to_lowercase() == b.to_lowercase())
}

// 每个条目只生成一次键。数字按有效位数、有效数字比较，不受整数范围限制。
fn natural_name_key(name: &str) -> Vec<u8> {
    let folded;
    let mut tail = if name.is_ascii() {
        name.as_bytes()
    } else {
        folded = name.to_lowercase();
        folded.as_bytes()
    };
    let mut key = Vec::with_capacity(2 * name.len() + 2 * size_of::<usize>() + 1);
    while let Some((&first, rest)) = tail.split_first() {
        if !first.is_ascii_digit() {
            key.push(first.to_ascii_lowercase());
            tail = rest;
            continue;
        }
        let end = tail
            .iter()
            .position(|b| !b.is_ascii_digit())
            .unwrap_or(tail.len());
        let (digits, rest) = tail.split_at(end);
        let start = digits.iter().position(|&b| b != b'0').unwrap_or(end);
        key.push(b'0');
        key.extend_from_slice(&(end - start).to_be_bytes());
        key.extend_from_slice(&digits[start..]);
        tail = rest;
    }
    // 合法文件名不含 NUL。仅前导零或大小写不同的条目依次按长度和原名定序。
    key.push(0);
    key.extend_from_slice(&name.len().to_be_bytes());
    key.extend_from_slice(name.as_bytes());
    key
}
fn node(folder: &str, path: &[String], name: &str) -> String {
    let mut key = format!("{folder}::");
    for seg in path {
        key.push_str(seg);
        key.push('/');
    }
    key.push_str(name);
    key
}
pub(super) fn visible(
    read: &FolderRead,
    meta: &HubProjectCanvasMeta,
    show: bool,
    path: &[String],
    name: &str,
    folder: bool,
) -> bool {
    show || (!should_hide_entry(name, folder, &read.display)
        && canvas_visible(&read.folder, meta, path, name, folder))
}
pub(super) fn canvas_visible(
    folder_id: &str,
    meta: &HubProjectCanvasMeta,
    path: &[String],
    name: &str,
    folder: bool,
) -> bool {
    (meta.node_styles.is_empty()
        || !meta
            .node_styles
            .get(&node(folder_id, path, name))
            .is_some_and(|m| m.hidden))
        && (folder
            || !Path::new(name)
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| meta.hidden_exts.iter().any(|e| same_extension(e, ext))))
}
fn bucket(groups: &mut Buckets, key: &str, label: &str, i: usize) {
    let b = groups.entry(key.to_owned()).or_insert_with(|| Bucket {
        label: label.to_owned(),
        indices: vec![],
    });
    if b.indices.last() != Some(&i) {
        b.indices.push(i);
    }
}
fn category_label(key: &str) -> &'static str {
    match key {
        "image" => "图片",
        "pdf" => "PDF",
        "document" => "文档",
        "spreadsheet" => "表格",
        "presentation" => "演示",
        "cad" => "CAD",
        "video" => "视频",
        "audio" => "音频",
        "archive" => "压缩包",
        "code" => "代码",
        _ => "其他",
    }
}

impl Snapshot {
    // 保持既有发布契约。已经形成的快照若失去原授权，按过期结果拒绝，不重开根。
    fn finish<'a>(&self, host: &'a Desktop) -> Result<MutexGuard<'a, Inner>> {
        self.read
            .finish_checked(host, || self.permit.check().map_err(|_| stale()))
    }

    fn create(
        host: &Desktop,
        s: &str,
        q: &Query,
        read: FolderRead,
        permit: Permit,
        state: &HubState,
    ) -> Result<Self> {
        let meta =
            &unique_target(state.projects.iter().filter(|p| p.id == q.project_id))?.canvas_meta;
        // 大目录共用已有扫描调度器，限并发并响应撤权、窗口销毁与节能降载。
        let task = {
            let mut inner = host.active(s)?;
            permit.check()?;
            let (task, stop) = inner.tasks.preview_task()?;
            let task = Arc::new(task);
            let epoch = &mut inner.window(&host.label)?.folder_epoch;
            epoch.tasks.retain(|(t, _)| t.strong_count() > 0);
            epoch.tasks.push((Arc::downgrade(&task), stop));
            task
        };
        #[cfg(test)]
        tests::stage(tests::Stage::Queued);
        task.ready(&host.root)?;
        #[cfg(test)]
        tests::stage(tests::Stage::Ready);
        permit.check()?;
        let has_order = meta
            .orders
            .iter()
            .any(|o| o.root.target.folder_id == q.folder_id);
        let track = (q.include_order || has_order)
            && !meta
                .node_styles
                .get(&format!("{}::", q.folder_id))
                .is_some_and(|style| style.hidden)
            && q.rel_path
                .iter()
                .enumerate()
                .all(|(i, n)| visible(&read, meta, false, &q.rel_path[..i], n, true));
        if q.include_order && !track {
            return Err(BrowseError::AccessDenied.into());
        }
        let expected = q.order_revision(host, s, &permit)?;
        let (mut dir, revision) = {
            let mut inner = host.active(s)?;
            permit.check()?;
            #[cfg(test)]
            tests::stage(tests::Stage::Opening);
            let mut dir = Directory::open(&read.root, &read.observed_key, &host.root)?;
            dir.prepare(inner.store()?, s)?;
            let rev = if track {
                dir.capture_order(inner.store()?, s)?
            } else {
                None
            };
            if expected.is_some() && expected != rev {
                return Err(stale());
            }
            (dir, rev)
        };
        let mut rows = dir.read_while(
            &q.rel_path,
            ROWS,
            |path, n, d| {
                #[cfg(test)]
                tests::stage(tests::Stage::Enumerate);
                visible(&read, meta, q.show_hidden, path, n, d)
            },
            |n| task.checkpoint(n).is_ok(),
            || permit.active(),
        )?;
        permit.check()?;
        let order = order::Projection::arrange(
            q,
            &read,
            meta,
            &mut rows,
            dir.take_order_ids(|| permit.active())?,
            revision,
        )?;
        let labels = labels::Labels::load(host, s, q, state, &mut dir, &read, &permit)?;
        let mut files = 0;
        let mut groups = BTreeMap::new();
        let mut types = BTreeMap::<_, usize>::new();
        for (i, row) in rows.entries.iter().enumerate() {
            permit.check()?;
            if row.folder {
                if q.group_by != Mode::None {
                    bucket(&mut groups, "folder", "目录", i);
                }
                continue;
            }
            files += 1;
            let key = classify_preview_category(&ext(row));
            *types.entry(key).or_default() += 1;
            match q.group_by {
                Mode::None => {}
                Mode::Type => bucket(&mut groups, key, category_label(key), i),
                Mode::Date => {
                    if let Some(secs) = row.modified {
                        let ymd = yyyymmdd_from_ms(secs.saturating_mul(1000));
                        let month = format!("{}-{}", &ymd[..4], &ymd[4..6]);
                        bucket(&mut groups, &month, &format!("{month} UTC"), i);
                    } else {
                        bucket(&mut groups, "unknown", "日期未知", i);
                    }
                }
                Mode::Tag | Mode::Version => {
                    if let Some(values) = labels.files.get(&row.name) {
                        for (key, label) in values {
                            bucket(&mut groups, key, label, i);
                        }
                    } else if q.group_by == Mode::Tag {
                        bucket(&mut groups, "untagged", "无标签", i);
                    } else {
                        let status = meta
                            .node_styles
                            .get(&node(&read.folder, &q.rel_path, &row.name))
                            .and_then(|m| m.version_status.as_deref());
                        let (key, label) = match status {
                            Some("final") => ("final", "定稿"),
                            Some("review") => ("review", "待审"),
                            Some("draft") => ("draft", "草稿"),
                            _ => ("ungrouped", "未分组"),
                        };
                        bucket(&mut groups, key, label, i);
                    }
                }
            }
        }
        let types = types
            .into_iter()
            .map(|(key, count)| Count {
                key: key.into(),
                label: category_label(key).into(),
                count,
            })
            .collect();
        Ok(Self {
            permit,
            labels: labels.revision,
            id: Uuid::new_v4().to_string(),
            created: Instant::now(),
            read,
            dir,
            revision: state.revision,
            path: q.rel_path.clone(),
            show: q.show_hidden,
            mode: q.group_by,
            rows,
            order,
            groups,
            types,
            files,
        })
    }

    fn view(&self, q: &Query) -> Result<View> {
        self.permit.check()?;
        if self.mode != q.group_by
            || self.read.space != q.space_id
            || self.read.project != q.project_id
            || self.read.folder != q.folder_id
            || self.revision != q.expected_revision
            || self.show != q.show_hidden
            || self.path != q.rel_path
            || self.created.elapsed() > MAX_AGE
        {
            return Err(stale());
        }
        let group = q
            .group_key
            .as_ref()
            .map(|k| self.groups.get(k).ok_or_else(invalid))
            .transpose()?;
        let all = &self.rows.entries;
        let n = group.map_or(all.len(), |b| b.indices.len());
        if q.offset > n {
            return Err(invalid());
        }
        let index = |i: usize| group.map_or(i, |b| b.indices[i]);
        let to_entry = |i: usize| {
            let r = &all[i];
            let mut path = self.path.clone();
            path.push(r.name.clone());
            HubDirEntry {
                rank: self.order.as_ref().map(|_| i + 1),
                stable_id: self.order.as_ref().and_then(|o| o.id(&r.name)).cloned(),
                current_stable_id: self
                    .order
                    .as_ref()
                    .and_then(|o| o.current_ids.get(&r.name))
                    .cloned(),
                reason_before: self
                    .order
                    .as_ref()
                    .and_then(|o| o.reasons.get(&r.name))
                    .cloned(),
                name: r.name.clone(),
                kind: if r.folder { "folder" } else { "file" }.into(),
                ext: ext(r),
                size_bytes: (!r.folder).then_some(r.size),
                child_count: None,
                modified_at: r.modified,
                rel_path: path,
            }
        };
        let end = if q.summary_only {
            0
        } else {
            (q.offset + PAGE).min(n)
        };
        let mut entries: Vec<_> = (q.offset..end).map(|i| to_entry(index(i))).collect();
        if let Some(name) = &q.include_name {
            if let Some(i) = (end..n).map(index).find(|&i| &all[i].name == name) {
                entries.push(to_entry(i));
            }
        }
        let listing = HubFolderEntriesReply {
            folder_id: self.read.folder.clone(),
            rel_path: self.path.clone(),
            total_count: all.len(),
            truncated: end < n,
            entries,
        };
        let groups = self
            .groups
            .iter()
            .map(|(k, b)| Count {
                key: k.clone(),
                label: b.label.clone(),
                count: b.indices.len(),
            })
            .collect();
        Ok(View {
            order_root_id: self.order.as_ref().map(|o| o.root_id.clone()),
            order_proof: if q.include_order {
                Some(
                    self.order
                        .as_ref()
                        .ok_or_else(stale)?
                        .proof(q, &self.rows)?,
                )
            } else {
                None
            },
            listing,
            snapshot_id: self.id.clone(),
            scope: "direct",
            complete: self.rows.complete,
            file_count: self.files,
            folder_count: all.len() - self.files,
            types: self.types.clone(),
            groups,
            group_by: self.mode,
            group_key: q.group_key.clone(),
            offset: q.offset,
            matched_count: n,
        })
    }
}
impl Query {
    fn direct(
        state: &HubState,
        p: &str,
        f: &str,
        path: Vec<String>,
        show: bool,
        name: Option<&str>,
    ) -> Self {
        Query {
            space_id: state.space_id.clone(),
            project_id: p.into(),
            folder_id: f.into(),
            expected_revision: state.revision,
            rel_path: path,
            group_by: Mode::None,
            include_order: false,
            show_hidden: show,
            offset: 0,
            summary_only: false,
            include_name: name.map(Into::into),
            snapshot_id: None,
            group_key: None,
        }
    }
}

impl Desktop {
    pub fn hub_folder_page(&self, s: &str, q: Query) -> Result<View> {
        self.folder_request(s, q, true)
    }
    pub(in crate::session::workbench_hub) fn direct_entries(
        &self,
        s: &str,
        p: &str,
        f: &str,
        path: Vec<String>,
        show: bool,
        name: Option<&str>,
    ) -> Result<HubFolderEntriesReply> {
        let space_id = self.active(s)?.store()?.current()?.active_id;
        let q = Query::direct(&self.load_hub_state_raw(&space_id)?, p, f, path, show, name);
        Ok(self.folder_request(s, q, false)?.listing)
    }
    fn folder_request(&self, s: &str, q: Query, retain: bool) -> Result<View> {
        if (q.include_order
            && (q.group_by != Mode::None
                || q.show_hidden
                || q.summary_only
                || q.snapshot_id.is_some()))
            || ((q.offset > 0 || q.group_key.is_some()) && q.snapshot_id.is_none())
            || (q.summary_only && q.offset > 0)
            || q.include_name.as_ref().is_some_and(|n| {
                q.offset != 0
                    || q.summary_only
                    || n.trim().is_empty()
                    || matches!(n.as_str(), "." | "..")
                    || n.chars()
                        .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':'))
            })
        {
            return Err(invalid());
        }
        let (read, permit) = self.page_read(s, &q.project_id, &q.folder_id)?;
        #[cfg(test)]
        tests::stage(tests::Stage::Captured);
        permit.check()?;
        if read.space != q.space_id {
            return Err(WorkspaceError::StaleSession.into());
        }
        let state = self.load_hub_state_raw(&read.space)?;
        if state.revision != q.expected_revision {
            return Err(stale());
        }
        let mut snap = if let Some(id) = &q.snapshot_id {
            let mut inner = self.active(s)?;
            let cache = &mut inner.window(&self.label)?.folder_pages;
            let pos = cache.iter().position(|x| x.id == *id).ok_or_else(stale)?;
            let old = cache.remove(pos).ok_or_else(stale)?;
            permit.check()?;
            old.permit.check()?;
            if old.read != read {
                return Err(stale());
            }
            old
        } else {
            Snapshot::create(self, s, &q, read, permit, &state)?
        };
        let view = snap.view(&q)?;
        let mut inner = snap.finish(self)?;
        if self.load_hub_state_raw(&q.space_id)?.revision != q.expected_revision {
            return Err(stale());
        }
        snap.dir.verify(inner.store()?, s).map_err(|_| stale())?;
        snap.check_labels(inner.store()?, s)?;
        if retain {
            let cache = &mut inner.window(&self.label)?.folder_pages;
            cache.retain(|old| old.revision == snap.revision && old.created.elapsed() <= MAX_AGE);
            while cache.len() >= 6
                || cache.iter().map(|x| x.rows.entries.len()).sum::<usize>()
                    + snap.rows.entries.len()
                    > ROWS * 2
            {
                cache.pop_front();
            }
            snap.created = Instant::now();
            cache.push_back(snap);
        }
        Ok(view)
    }
}
