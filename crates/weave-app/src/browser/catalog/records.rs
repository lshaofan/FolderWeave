//! 目录证据独立于对外记录。只在当前授权根内比较系统文件标识。
use super::Entry;
use cap_fs_ext::MetadataExt;
use cap_std::{fs::Metadata, time::SystemTime};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, time::UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Identity {
    folder: bool,
    number: u64,
    created: Option<i128>,
}

fn stamp(time: SystemTime) -> i128 {
    time.into_std().duration_since(UNIX_EPOCH).map_or_else(
        |e| -(e.duration().as_nanos() as i128),
        |d| d.as_nanos() as i128,
    )
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Record {
    pub entry: Entry,
    /// 其他空间先发布了项目绑定时，保留本空间早先用于标签和属性的 ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space_record_id: Option<String>,
    // 另一个空间确认重连时，本空间的原件和目标都可能已被使用。仅本机目录保存两边的旧 ID。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    other_space_ids: Vec<String>,
    pub hidden: bool,
    // review 同时保留旧记录和新候选，不能从展示状态或路径推断本次扫描是否在位。
    #[serde(default)]
    pub available: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    displaced: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub renamed_from: Vec<Vec<String>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub history_limited: bool,
    #[serde(skip)]
    pub(super) renamed: bool,
    pub identity: Identity,
    modified: Option<i128>,
    pub links: u64,
}

impl Identity {
    pub fn from_metadata(meta: &Metadata) -> Self {
        Self {
            folder: meta.is_dir(),
            number: meta.ino(),
            created: meta.created().ok().map(stamp),
        }
    }

    pub(crate) fn folder_key(&self, volume: &[u8]) -> Option<String> {
        (self.folder && self.reliable())
            .then(|| super::super::project_root::object_keys(volume, self.number, self.created).0)
    }

    pub(crate) fn file_parts(&self) -> Option<(u64, i128)> {
        (self.is_file() && self.reliable()).then_some((self.number, self.created?))
    }
    pub(crate) fn is_file(&self) -> bool {
        !self.folder
    }

    pub fn reliable(&self) -> bool {
        self.number != 0 && self.created.is_some()
    }
}

/// 原件读取还需核对扫描时的纳秒级修改时间。展示用的毫秒时间精度不足。
pub(crate) struct FileStamp {
    identity: Identity,
    modified: i128,
}

impl FileStamp {
    pub(crate) fn matches(&self, meta: &Metadata) -> bool {
        meta.is_file()
            && meta.nlink() == 1
            && Identity::from_metadata(meta) == self.identity
            && meta.modified().ok().map(stamp) == Some(self.modified)
    }
}
impl Record {
    pub(crate) fn space_ids(&self) -> impl Iterator<Item = &String> {
        self.space_record_id.iter().chain(&self.other_space_ids)
    }

    pub(crate) fn set_space_ids(&mut self, ids: Vec<String>) {
        let mut seen = std::collections::HashSet::new();
        let mut ids = ids
            .into_iter()
            .filter(|id| id != &self.entry.id && seen.insert(id.clone()));
        self.space_record_id = ids.next();
        self.other_space_ids = ids.collect();
    }

    pub(crate) fn unchanged(&self, meta: &Metadata) -> bool {
        self.identity == Identity::from_metadata(meta)
            && self.modified.is_some()
            && self.modified == meta.modified().ok().map(stamp)
            && (meta.is_dir()
                || (meta.is_file() && meta.nlink() == 1 && self.entry.size == Some(meta.len())))
    }
    pub(crate) fn file_stamp(&self) -> Option<FileStamp> {
        Some(FileStamp {
            identity: self.identity.clone(),
            modified: self.modified?,
        })
    }

    pub(crate) fn seed(id: String, path: Vec<String>, identity: Identity, links: u64) -> Self {
        Self {
            entry: Entry {
                id,
                path,
                kind: if identity.folder { "folder" } else { "file" }.into(),
                state: "present".into(),
                size: None,
                modified_ms: None,
            },
            space_record_id: None,
            other_space_ids: Vec::new(),
            hidden: false,
            available: false,
            displaced: false,
            renamed_from: Vec::new(),
            history_limited: false,
            renamed: false,
            identity,
            modified: None,
            links,
        }
    }

    // 只用于编码预算，不作为身份，不提交目录。大小、编号和时间均按 JSON 最长形式计。
    pub(super) fn copy_bound(path: Vec<String>) -> Self {
        let mut row = Self::seed(
            "0".repeat(36),
            path,
            Identity {
                folder: false,
                number: u64::MAX,
                created: Some(i128::MIN),
            },
            1,
        );
        row.entry.size = Some(u64::MAX);
        row.entry.modified_ms = Some(i64::MIN);
        row.modified = Some(i128::MIN);
        row
    }
    pub fn new(path: Vec<String>, meta: &Metadata) -> Self {
        let folder = meta.is_dir();
        let identity = Identity::from_metadata(meta);
        Self {
            space_record_id: None,
            other_space_ids: Vec::new(),
            hidden: false,
            available: true,
            displaced: false,
            renamed_from: Vec::new(),
            history_limited: false,
            renamed: false,
            entry: Entry {
                id: uuid::Uuid::new_v4().to_string(),
                path,
                kind: if folder { "folder" } else { "file" }.into(),
                state: if identity.reliable() {
                    "present"
                } else {
                    "review"
                }
                .into(),
                size: meta.is_file().then_some(meta.len()),
                modified_ms: meta
                    .modified()
                    .ok()
                    .and_then(|t| i64::try_from(stamp(t).div_euclid(1_000_000)).ok()),
            },
            identity,
            modified: meta.modified().ok().map(stamp),
            links: if folder { 1 } else { meta.nlink() },
        }
    }
}

fn keep_identity(record: &mut Record, prior: Record, unique: bool) {
    let returned = unique && prior.displaced && !prior.available;
    // 原件回到原名时，仍须和先前只在这里出现过的候选区分。改名或链接歧义使原位证明失效。
    record.displaced = unique && prior.displaced && record.entry.path == prior.entry.path;
    record.renamed_from = prior.renamed_from;
    if !prior.hidden && prior.entry.path != record.entry.path {
        record.renamed = true;
        record.renamed_from.push(prior.entry.path);
    }
    record.entry.id = prior.entry.id;
    record.space_record_id = prior.space_record_id;
    record.other_space_ids = prior.other_space_ids;
    // 候选反复出现不等于用户已确认。
    if prior.entry.state == "review" && !returned {
        record.entry.state = prior.entry.state;
    }
}

pub(super) fn reconcile(
    prior: Vec<Record>,
    mut current: Vec<Record>,
    hidden: &std::collections::HashSet<Vec<String>>,
) -> Vec<Record> {
    let mut previous = HashMap::<_, HashMap<_, _>>::new();
    for item in prior {
        previous
            .entry(item.identity.clone())
            .or_default()
            .insert(item.entry.path.clone(), item);
    }
    let mut observed = HashMap::<_, Vec<_>>::new();
    for item in &mut current {
        observed
            .entry(item.identity.clone())
            .or_default()
            .push(item);
    }
    for (identity, mut group) in observed {
        let Some(candidates) = previous.get_mut(&identity) else {
            continue;
        };
        // 同一身份前后各只有一条，且没有其他硬链接，才能跨路径认领。
        if group.len() == 1
            && candidates.len() == 1
            && group[0].links == 1
            && identity.reliable()
            && candidates.values().all(|old| old.links == 1)
        {
            keep_identity(group[0], candidates.drain().next().unwrap().1, true);
            continue;
        }
        // 有歧义时仅保留原位的独立目录项，不能用剩余项推断改名。
        group.retain_mut(|item| {
            if let Some(old) = candidates.remove(&item.entry.path) {
                keep_identity(item, old, false);
                false
            } else {
                true
            }
        });
        if !group.is_empty() && !candidates.is_empty() {
            for entry in group.into_iter().chain(candidates.values_mut()) {
                entry.entry.state = "review".into();
            }
        }
    }
    let mut paths: HashMap<_, _> = current
        .iter_mut()
        .map(|record| (record.entry.path.clone(), record))
        .collect();
    let mut unmatched = vec![];
    for mut old in previous.into_values().flat_map(HashMap::into_values) {
        old.available = false;
        old.hidden = (1..=old.entry.path.len()).any(|end| hidden.contains(&old.entry.path[..end]));
        if old.hidden {
            unmatched.push(old);
            continue;
        }
        if let Some(replacement) = paths.get_mut(&old.entry.path) {
            if old.entry.state != "review" && old.links == 1 && old.identity.reliable() {
                old.displaced = true;
            }
            old.entry.state = "review".into();
            if !replacement.displaced {
                replacement.entry.state = "review".into();
            }
        } else if old.entry.state != "review" {
            old.entry.state = "missing".into();
        }
        unmatched.push(old);
    }
    current.extend(unmatched);
    current.sort_by(|a, b| {
        a.entry
            .path
            .cmp(&b.entry.path)
            .then(a.entry.id.cmp(&b.entry.id))
    });
    current
}

// 只在宿主已核实受控移动的同一实体时调用。旧同名候选保持原状态，不参与改号或回放。
impl Record {
    pub(super) fn assign_renamed_path(&mut self, path: Vec<String>, displaced: bool) {
        if self.entry.path != path {
            self.renamed_from
                .push(std::mem::replace(&mut self.entry.path, path));
            self.renamed = true;
        }
        self.entry.state = "present".into();
        self.available = true;
        self.displaced = displaced;
    }
}
