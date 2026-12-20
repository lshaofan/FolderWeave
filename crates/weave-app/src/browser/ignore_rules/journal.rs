//! 每行一份完整规则。只追加到已识别的文件，不截断或替换任何已有目录项。
use super::{validate, IgnoreEdit, IgnoreError, Result, Rule};
use crate::{
    browser::{identity, is_link},
    safe_fs::read_with_metadata,
};
use cap_fs_ext::{FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
use cap_std::fs::{Dir, Metadata, OpenOptions};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{self, Read, Write};

const LIMIT: usize = 4 * 1024 * 1024;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Record {
    version: u32,
    owner: String,
    serial: u64,
    rules: Vec<Rule>,
    follow_git: Option<bool>,
}

pub(super) struct Journal {
    dir: Dir,
    name: String,
    owner: String,
    existing: Option<((u64, u64), u64, String)>,
    pub serial: u64,
    pub interrupted: bool,
    record: Option<Record>,
}

impl From<io::Error> for IgnoreError {
    fn from(_: io::Error) -> Self {
        Self::StorageError
    }
}

fn regular(meta: &Metadata) -> bool {
    !is_link(meta) && meta.is_file() && meta.nlink() == 1
}

impl Journal {
    pub fn read(dir: &Dir, name: String, owner: &str) -> Result<Self> {
        let mut journal = Self {
            dir: dir.try_clone()?,
            name,
            owner: owner.to_owned(),
            existing: None,
            serial: 0,
            interrupted: false,
            record: None,
        };
        let metadata = match dir.symlink_metadata(&journal.name) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(journal),
            other => other?,
        };
        if !regular(&metadata) {
            return Err(IgnoreError::InvalidRules);
        }
        let (bytes, opened) = read_with_metadata(dir, journal.name.as_ref(), LIMIT)?;
        if !regular(&opened) || identity(&metadata) != identity(&opened) {
            return Err(IgnoreError::InvalidRules);
        }
        journal.existing = Some((
            identity(&opened),
            opened.len(),
            crate::browser::project_root::hex_digest(Sha256::new().chain_update(&bytes)),
        ));
        // 换行符是提交标记。尾部未完成时保留最后一份完整配置，禁止再追加或截断。
        let end = bytes
            .iter()
            .rposition(|&c| c == b'\n')
            .ok_or(IgnoreError::InvalidRules)?;
        journal.interrupted = end + 1 != bytes.len();
        for line in bytes[..end].split(|&c| c == b'\n') {
            let record: Record =
                serde_json::from_slice(line).map_err(|_| IgnoreError::InvalidRules)?;
            if record.version != 1 || record.owner != owner || record.serial <= journal.serial {
                return Err(IgnoreError::InvalidRules);
            }
            validate(&record.rules)?;
            journal.serial = record.serial;
            journal.record = Some(record);
        }
        Ok(journal)
    }

    pub fn stamp(&self) -> String {
        format!("{}:{:?}", self.name, self.existing)
    }
    pub fn rules(&self) -> Vec<Rule> {
        self.record
            .as_ref()
            .map(|r| r.rules.clone())
            .unwrap_or_default()
    }
    pub fn follow_git(&self) -> Option<bool> {
        self.record.as_ref().and_then(|r| r.follow_git)
    }

    pub fn append(&self, edit: &IgnoreEdit, recheck: impl FnOnce() -> Result<()>) -> Result<()> {
        if self.interrupted {
            return Err(IgnoreError::ReadOnly);
        }
        let record = Record {
            version: 1,
            owner: self.owner.clone(),
            serial: self
                .serial
                .checked_add(1)
                .ok_or(IgnoreError::InvalidRules)?,
            rules: edit.rules.clone(),
            follow_git: edit.is_global().then_some(edit.follow_git),
        };
        let mut bytes = serde_json::to_vec(&record).map_err(|_| IgnoreError::InvalidRules)?;
        bytes.push(b'\n');
        let size = self.existing.as_ref().map_or(0, |(_, size, _)| *size);
        if size + bytes.len() as u64 > LIMIT as u64 {
            return Err(IgnoreError::StorageError);
        }
        let mut options = OpenOptions::new();
        options
            .read(true)
            .append(true)
            .follow(FollowSymlinks::No)
            .create_new(self.existing.is_none());
        #[cfg(unix)]
        {
            use cap_fs_ext::OpenOptionsExt;
            options
                .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY)
                .mode(0o600);
        }
        recheck()?;
        let file = self
            .dir
            .open_with(&self.name, &options)
            .map_err(|e| match e.kind() {
                io::ErrorKind::AlreadyExists | io::ErrorKind::NotFound => IgnoreError::RulesChanged,
                _ => IgnoreError::StorageError,
            })?;
        let opened = file.metadata()?;
        if !regular(&opened)
            || opened.len() != size
            || self
                .existing
                .as_ref()
                .is_some_and(|(id, _, _)| identity(&opened) != *id)
        {
            return Err(IgnoreError::RulesChanged);
        }
        // 锁与写入共用同一个句柄。不得在已有文件上调用 truncate。
        let check = || -> Result<()> {
            let live = self.dir.symlink_metadata(&self.name)?;
            if !regular(&live) || identity(&live) != identity(&opened) {
                return Err(IgnoreError::RulesChanged);
            }
            Ok(())
        };
        // Windows 的独占锁也约束当前进程的其他句柄，因此锁后必须从同一文件读回。
        let mut file = file.into_std();
        file.try_lock().map_err(|_| IgnoreError::RulesChanged)?;
        if let Some((_, _, digest)) = &self.existing {
            let mut previous = Vec::new();
            (&mut file).take(size + 1).read_to_end(&mut previous)?;
            if previous.len() as u64 != size
                || crate::browser::project_root::hex_digest(Sha256::new().chain_update(&previous))
                    != *digest
            {
                return Err(IgnoreError::RulesChanged);
            }
        }
        check()?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        check()?;
        if file.metadata()?.len() != size + bytes.len() as u64 {
            return Err(IgnoreError::RulesChanged);
        }
        Ok(())
    }
}
