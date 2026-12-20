//! 按标签持有写权。共享卷须有独立验证的发布能力，不能由前端选择介质类型。
use crate::{
    browser::{AuthorizedRoot, Browser, StorageHint},
    first_save::{ProjectScope, ProjectView},
    project::{image::Image, ProjectError, ProjectError::*},
};
use serde::Serialize;
use std::{
    fs::{File, TryLockError},
    io::{Read, Seek, Write},
};
use uuid::Uuid;
use SharingState::*;

type Result<T> = std::result::Result<T, ProjectError>;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SharingState {
    Local,
    Unverified,
    Available,
    Busy,
    Editing,
}

#[derive(Debug, Serialize)]
pub struct SharingView {
    pub state: SharingState,
    pub editor: Option<String>,
    pub generation: Option<String>,
}

impl SharingView {
    fn idle(state: SharingState) -> Self {
        Self {
            state,
            editor: None,
            generation: None,
        }
    }
}

// 仅隔离测试夹具能提供这两个本机句柄。即使同为 APFS/NTFS，也不能据此
// 推断网络挂载的锁语义。没有真实卷的发布点验证时，宿主只能使用 default。
struct LocalMedium {
    key: String,
    lease: File,
    owner: File,
}

#[derive(Eq, PartialEq, Serialize, serde::Deserialize)]
struct Owner {
    editor: String,
    generation: String,
}

struct Grant {
    owner: Owner,
    baseline: Option<[u8; 32]>,
}

#[derive(Default)]
pub struct Sharing {
    medium: Option<LocalMedium>,
    grant: Option<Grant>,
}

impl LocalMedium {
    fn owner(&mut self) -> Result<Owner> {
        self.owner.rewind()?;
        let mut bytes = Vec::new();
        (&mut self.owner).take(1025).read_to_end(&mut bytes)?;
        if bytes.len() > 1024 {
            return Err(StorageChanged);
        }
        serde_json::from_slice(&bytes).map_err(|_| StorageChanged)
    }

    // 短暂串行读取/登记姓名。等待另一端结束这段操作，绝不等待它结束编辑。
    fn synchronized<T>(&mut self, op: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        self.owner.lock()?;
        let result = op(self);
        self.owner.unlock()?;
        result
    }

    // 独占句柄一直保留到显式释放、标签销毁或进程退出。
    fn check(&mut self, candidate: Option<&Owner>) -> Result<Option<Owner>> {
        self.synchronized(|medium| match medium.lease.try_lock() {
            Ok(()) => {
                let recorded = if let Some(owner) = candidate {
                    medium.record(owner)
                } else {
                    Ok(())
                };
                if candidate.is_none() || recorded.is_err() {
                    medium.lease.unlock()?;
                }
                recorded.map(|()| None)
            }
            Err(TryLockError::WouldBlock) => medium.owner().map(Some),
            Err(TryLockError::Error(e)) => Err(e.into()),
        })
    }

    fn record(&mut self, owner: &Owner) -> Result<()> {
        self.owner.rewind()?;
        self.owner.set_len(0)?;
        self.owner
            .write_all(&serde_json::to_vec(owner).map_err(|_| StorageError)?)?;
        Ok(())
    }
}

fn baseline(root: &AuthorizedRoot) -> Result<Option<[u8; 32]>> {
    Ok(Image::at(&root.dir, ".folderweave")?.map(|image| image.fingerprint))
}

impl Sharing {
    /// 宿主在进入写入命令之前也可能发现目录失联。重连后必须重新申请。
    pub fn invalidate(&mut self) {
        if self.grant.take().is_some() {
            if let Some(medium) = &self.medium {
                let _ = medium.lease.unlock();
            }
        }
    }

    fn checked_root(&mut self, browser: &Browser, cursor: &str) -> Result<AuthorizedRoot> {
        let root = browser
            .project_root(cursor)
            .map_err(ProjectError::Root)
            .inspect_err(|_| self.invalidate())?;
        if let Some(medium) = &self.medium {
            if medium.key != root.key {
                self.invalidate();
                return Err(IdentityChanged);
            }
        }
        if !root.writable {
            self.invalidate();
        }
        Ok(root)
    }

    fn verify(&mut self, root: &AuthorizedRoot) -> Result<()> {
        let result = (|| {
            let medium = self.medium.as_mut().ok_or(ReadOnly)?;
            let grant = self.grant.as_ref().ok_or(ReadOnly)?;
            if grant.owner != medium.synchronized(LocalMedium::owner)? {
                return Err(ReadOnly);
            }
            if grant.baseline != baseline(root)? {
                return Err(StorageChanged);
            }
            Ok(())
        })();
        result.inspect_err(|_| self.invalidate())
    }

    pub fn ensure_local(&self, browser: &Browser) -> Result<()> {
        if self.medium.is_some() || !browser.root_writable().map_err(ProjectError::Root)? {
            return Err(ReadOnly);
        }
        Ok(())
    }

    pub fn status(&mut self, browser: &Browser, cursor: &str) -> Result<SharingView> {
        self.inspect(browser, cursor, None)
    }

    pub fn acquire(
        &mut self,
        browser: &Browser,
        cursor: &str,
        editor: &str,
    ) -> Result<SharingView> {
        let editor = editor.trim();
        if editor.is_empty() || editor.chars().count() > 40 || editor.chars().any(char::is_control)
        {
            return Err(ReadOnly);
        }
        self.inspect(browser, cursor, Some(editor))
    }

    fn inspect(
        &mut self,
        browser: &Browser,
        cursor: &str,
        editor: Option<&str>,
    ) -> Result<SharingView> {
        let root = self.checked_root(browser, cursor)?;
        if !root.writable {
            return if editor.is_none() {
                Ok(SharingView::idle(Unverified))
            } else {
                Err(ReadOnly)
            };
        }
        let Some(medium) = &mut self.medium else {
            return if editor.is_none() {
                Ok(SharingView::idle(Local))
            } else {
                Err(ReadOnly)
            };
        };
        if self.grant.is_none() {
            let candidate = editor.map(|name| Owner {
                editor: name.to_owned(),
                generation: Uuid::new_v4().to_string(),
            });
            if let Some(owner) = medium.check(candidate.as_ref())? {
                return Ok(SharingView {
                    state: Busy,
                    editor: Some(owner.editor),
                    generation: None,
                });
            }
            let Some(owner) = candidate else {
                return Ok(SharingView::idle(Available));
            };
            let baseline = baseline(&root).inspect_err(|_| {
                let _ = medium.lease.unlock();
            })?;
            self.grant = Some(Grant { owner, baseline });
        }
        self.verify(&root)?;
        let grant = self.grant.as_ref().ok_or(ReadOnly)?;
        Ok(SharingView {
            state: Editing,
            editor: Some(grant.owner.editor.clone()),
            generation: Some(grant.owner.generation.clone()),
        })
    }

    pub fn release(
        &mut self,
        browser: &Browser,
        cursor: &str,
        generation: &str,
    ) -> Result<SharingView> {
        let root = self.checked_root(browser, cursor)?;
        let grant = self.grant.as_ref().ok_or(ReadOnly)?;
        if grant.owner.generation != generation {
            return Err(ReadOnly);
        }
        self.verify(&root)?;
        self.medium.as_ref().ok_or(ReadOnly)?.lease.unlock()?;
        self.grant = None;
        self.status(browser, cursor)
    }

    pub fn with_write<T, E: From<ProjectError>>(
        &mut self,
        browser: &Browser,
        cursor: &str,
        generation: Option<&str>,
        publish: impl FnOnce() -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E> {
        let root = self.checked_root(browser, cursor)?;
        if !root.writable {
            return Err(ReadOnly.into());
        }
        if self.medium.is_none() {
            if generation.is_some() {
                return Err(ReadOnly.into());
            }
            return publish();
        }
        let grant = self.grant.as_ref().ok_or(ReadOnly)?;
        if generation != Some(&grant.owner.generation) {
            return Err(ReadOnly.into());
        }
        self.verify(&root)?;
        let saved = publish().inspect_err(|_| self.invalidate())?;
        let latest = self.checked_root(browser, cursor)?;
        let next = baseline(&latest).inspect_err(|_| self.invalidate())?;
        self.grant.as_mut().ok_or(ReadOnly)?.baseline = next;
        Ok(saved)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn save(
        &mut self,
        scope: &ProjectScope,
        browser: &Browser,
        cursor: &str,
        topic: &str,
        storage: StorageHint,
        private_only: bool,
        generation: Option<&str>,
    ) -> Result<ProjectView> {
        if self.medium.is_some() && (storage != StorageHint::Project || private_only) {
            return Err(ReadOnly);
        }
        self.with_write(browser, cursor, generation, || {
            scope.save(browser, cursor, topic, storage, private_only)
        })
    }
}

#[cfg(all(test, any(target_os = "macos", windows)))]
mod tests;
