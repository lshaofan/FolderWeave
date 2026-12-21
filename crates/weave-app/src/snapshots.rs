//! 项目级内容寻址快照元数据。正文按 SHA-256 流式存于项目 `snapshots/` 目录，不进入数据库。
use crate::project::{ProjectError, ProjectError::*};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use uuid::Uuid;

pub const MAX_SNAPSHOT_BYTES: u64 = 200 * 1024 * 1024;
const FORMAT_VERSION: u32 = 1;
const MAX_MS: u64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct BlobRef {
    pub sha256: String,
    pub size: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SnapshotTrigger {
    Manual,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SnapshotRecord {
    pub id: String,
    pub record_id: String,
    pub path: Vec<String>,
    pub sha256: String,
    pub size: u64,
    pub captured_at_ms: u64,
    pub trigger: SnapshotTrigger,
    pub protected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SnapshotReceipt {
    pub id: String,
    pub digest: String,
    pub snapshot_id: String,
    pub reused_blob: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SnapshotCatalog {
    pub version: u32,
    pub records: Vec<SnapshotRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub operations: Vec<SnapshotReceipt>,
}

pub(crate) fn valid_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub(crate) fn valid_uuid(value: &str) -> bool {
    Uuid::try_parse(value).is_ok_and(|u| !u.is_nil() && u.to_string() == value)
}

pub(crate) fn valid_uuid_v4(value: &str) -> bool {
    Uuid::try_parse(value).is_ok_and(|u| {
        u.get_version_num() == 4
            && u.get_variant() == uuid::Variant::RFC4122
            && u.to_string() == value
    })
}

pub(crate) fn valid_tmp_name(value: &str) -> bool {
    value.strip_prefix(".tmp-").is_some_and(valid_uuid)
}

pub(crate) fn valid_note(value: &str) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.chars().count() <= 120
        && !value.chars().any(char::is_control)
}

impl SnapshotCatalog {
    pub(crate) fn new() -> Self {
        Self {
            version: FORMAT_VERSION,
            records: Vec::new(),
            operations: Vec::new(),
        }
    }

    pub(crate) fn parse(
        data: &str,
        metadata: Option<&crate::metadata::Catalog>,
    ) -> Result<Self, ProjectError> {
        #[derive(Deserialize)]
        struct Header {
            version: u32,
        }
        let header: Header = serde_json::from_str(data).map_err(|_| InvalidProject)?;
        if header.version > FORMAT_VERSION {
            return Err(NewerFormat);
        }
        let catalog: Self = serde_json::from_str(data).map_err(|_| InvalidProject)?;
        catalog.validate(metadata)?;
        Ok(catalog)
    }

    pub(crate) fn encode(&self) -> Result<String, ProjectError> {
        serde_json::to_string(self).map_err(|_| InvalidProject)
    }

    pub(crate) fn validate(
        &self,
        metadata: Option<&crate::metadata::Catalog>,
    ) -> Result<(), ProjectError> {
        if self.version > FORMAT_VERSION {
            return Err(NewerFormat);
        }
        if self.version != FORMAT_VERSION || self.records.is_empty() {
            return Err(InvalidProject);
        }
        let Some(metadata) = metadata else {
            return Err(InvalidProject);
        };
        let mut record_ids = HashSet::with_capacity(self.records.len());
        let mut blob_sizes = BTreeMap::<&str, u64>::new();
        for record in &self.records {
            if !valid_uuid(&record.id)
                || !record_ids.insert(record.id.as_str())
                || !valid_uuid(&record.record_id)
                || !crate::first_save::catalog::valid_path(&record.path)
                || !valid_sha256(&record.sha256)
                || record.size > MAX_SNAPSHOT_BYTES
                || !(1..=MAX_MS).contains(&record.captured_at_ms)
                || record.note.as_deref().is_some_and(|n| !valid_note(n))
            {
                return Err(InvalidProject);
            }
            match record.trigger {
                SnapshotTrigger::Manual => {
                    if !record.protected {
                        return Err(InvalidProject);
                    }
                }
            }
            if let Some(prev) = blob_sizes.insert(record.sha256.as_str(), record.size) {
                if prev != record.size {
                    return Err(InvalidProject);
                }
            }
            let tracked = metadata
                .review_bindings
                .iter()
                .chain([&metadata.bindings])
                .filter(|bindings| bindings.tracks_version_file(&record.record_id))
                .count();
            if tracked != 1 {
                return Err(InvalidProject);
            }
        }
        let mut op_ids = HashSet::with_capacity(self.operations.len());
        for op in &self.operations {
            if !valid_uuid_v4(&op.id)
                || !op_ids.insert(op.id.as_str())
                || !valid_sha256(&op.digest)
                || !valid_uuid(&op.snapshot_id)
                || !record_ids.contains(op.snapshot_id.as_str())
            {
                return Err(InvalidProject);
            }
        }
        Ok(())
    }

    pub(crate) fn blobs(&self) -> Vec<BlobRef> {
        let mut map = BTreeMap::<&str, u64>::new();
        for record in &self.records {
            map.entry(record.sha256.as_str()).or_insert(record.size);
        }
        map.into_iter()
            .map(|(sha256, size)| BlobRef {
                sha256: sha256.to_owned(),
                size,
            })
            .collect()
    }

    pub(crate) fn referenced_records(&self) -> impl Iterator<Item = &String> {
        self.records.iter().map(|record| &record.record_id)
    }
}
